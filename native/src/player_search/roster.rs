//! Who is in a demo, read fast (#2061): the type, the map, the length, the
//! recorder and every player, without parsing the demo, and which recording
//! it is (`super::recording`, #2075).
//!
//! A full analysis takes seconds per demo; a search across a few thousand
//! demos needs a read that costs little more than reading the file once. The
//! read walks the file's bytes for two messages, which GoldSrc writes byte
//! aligned and uncompressed:
//!
//! - `svc_serverinfo` (`dod::server_info::read_server_info`): its player index
//!   is the recording client's slot, for every map the demo signs on to;
//! - `svc_updateuserinfo` (id 13): slot, user id, then the userinfo string
//!   (`\name\m00cat\*sid\7656...`). A candidate counts only when the string
//!   reads as one: it starts with `\`, holds no control bytes, splits into
//!   key/value pairs and has a `name`.
//!
//! The slot's own userinfo says what the recording is: `*hltv 1` there means
//! the HLTV proxy recorded it, anything else is the POV recorder. Checked on
//! the 492 demos of the PRE install's `dod\` folder (56 HLTV, 436 POV, 2026-12-16)
//! against the analyzer's players files: every type and recorder agreed, and
//! the players matched in all but one, a demo that runs into a second match
//! whose six new players the analyzer's file leaves out and this read lists.

use crate::demo_split::map_stem;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// `svc_updateuserinfo`'s message id.
pub(super) const SVC_UPDATE_USER_INFO: u8 = 13;
/// `svc_serverinfo`'s message id.
const SVC_SERVER_INFO: u8 = 11;
/// From `svc_updateuserinfo`'s id to its string: the slot (1 byte) and the
/// user id (4).
const USER_INFO_STRING_AT: usize = 6;
/// The engine's `MAX_INFO_STRING`: no userinfo is longer.
pub(super) const MAX_USER_INFO: usize = 256;
/// From `svc_serverinfo`'s id to its game folder string.
pub(super) const GAME_DIR_AT: usize = 32;
/// The longest map file name a server info is believed to carry.
const MAX_MAP_FILE: usize = 128;
/// GoldSrc's `MAX_CLIENTS`.
const MAX_SLOTS: u8 = 32;
/// Bytes [`signon_info`] reads after the game folder: the game folder (32),
/// the host name (256) and the map file, each with its NUL.
const SIGNON_STRINGS: usize = 33 + 257 + MAX_MAP_FILE + 1;
/// Bytes a message may need past its id: a server info up to its map file,
/// longer than any userinfo. A chunk's last this many bytes are scanned with
/// the next chunk, so no message is cut.
const MESSAGE_REACH: usize = GAME_DIR_AT + SIGNON_STRINGS;
/// Bytes read at a time: a 450 MB demo is never held whole.
const CHUNK_BYTES: usize = 4 * 1024 * 1024;
/// The header's length, where the frames start.
const HEADER_BYTES: usize = dod::server_info::DEMO_HEADER_LEN;
/// A directory entry's size and where its fields sit.
const DIRECTORY_ENTRY_BYTES: usize = 92;
const ENTRY_TRACK_TIME_AT: usize = 76;
/// The LOADING entry's type; every other entry is playback.
const LOADING_ENTRY: i32 = 0;
/// More entries than any demo has: a directory claiming more is not one.
const MAX_DIRECTORY_ENTRIES: usize = dem::demo_parser::MAX_DIRECTORY_ENTRIES as usize;

/// POV or HLTV, as the rest of the app names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DemoType {
    #[serde(rename = "POV")]
    Pov,
    #[serde(rename = "HLTV")]
    Hltv,
}

/// One player seen in a demo.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RosterPlayer {
    /// The SteamID64, when the userinfo had a real one (`*sid`).
    pub steam_id: Option<String>,
    /// Every name the player had, first one first.
    pub names: Vec<String>,
    /// The player who recorded this POV demo. Never set in an HLTV demo.
    pub recorder: bool,
}

/// Who is in a demo and what kind of recording it is.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Roster {
    pub demo_type: DemoType,
    /// The header's map.
    pub map: String,
    /// Every map the demo signs on to, in order (`demo_split::quick_maps`'s
    /// list): Find by Player tells a multi-map demo's Split Maps pieces
    /// from the demo itself with it (#2076).
    #[serde(default)]
    pub maps: Vec<String>,
    /// Whether the demo was read whole for this: false in a roster a version
    /// 1 cache saved, which has no `maps`, and in one that may be of another
    /// file with the demo's key (`RosterCache`). Both are read again when a
    /// copy is on this PC.
    #[serde(default)]
    pub maps_read: bool,
    /// Which recording this is, the same for its trims and cuts
    /// ([`super::recording`], #2075); `None` when the start could not be read.
    #[serde(default)]
    pub recording: Option<String>,
    /// Whether `recording` was looked for: false in a roster a version 1 or
    /// 2 cache saved, whose demo is read again for it, from its start only.
    #[serde(default)]
    pub recording_read: bool,
    /// The server it was recorded on, from the same start read as
    /// `recording` (#2119); `None` when that start has no key, and in a
    /// roster a version 3 cache saved until its start is read again.
    #[serde(default)]
    pub server: Option<super::recording::ServerStart>,
    /// The playback length from the directory; `None` when the demo has no
    /// directory (never finished recording) or it gives no time.
    pub length_secs: Option<f32>,
    /// The HLTV proxy's name, for an HLTV demo.
    pub hltv_name: Option<String>,
    /// Players in the order first seen (the HLTV proxy is not one).
    pub players: Vec<RosterPlayer>,
}

impl Roster {
    /// The POV demo's recorder.
    pub fn recorder(&self) -> Option<&RosterPlayer> {
        self.players.iter().find(|p| p.recorder)
    }
}

/// Why a demo could not be read.
#[derive(Debug)]
pub enum RosterError {
    /// Opening or reading the file failed.
    Io(std::io::Error),
    /// The file does not start with `HLDEMO`.
    NotADemo,
    /// The search was cancelled while this demo was read.
    Cancelled,
}

impl std::fmt::Display for RosterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::NotADemo => f.write_str(crate::messages::player_search::NOT_A_DEMO),
            Self::Cancelled => f.write_str(crate::messages::player_search::CANCELLED),
        }
    }
}

/// Reads `path`'s roster, a chunk at a time; stops early when `cancel` is
/// set. Opens and reads the whole file, then its directory.
pub fn read_roster(path: &Path, cancel: &AtomicBool) -> Result<Roster, RosterError> {
    let mut file = std::fs::File::open(path).map_err(RosterError::Io)?;
    let roster = scan(&mut file, CHUNK_BYTES, cancel)?;
    Ok(roster)
}

/// The scan behind [`read_roster`] over any reader, `chunk_bytes` at a time
/// (tests use small chunks to cut messages across chunks).
fn scan<R: Read + Seek>(
    reader: &mut R,
    chunk_bytes: usize,
    cancel: &AtomicBool,
) -> Result<Roster, RosterError> {
    let mut header = [0u8; HEADER_BYTES];
    reader.read_exact(&mut header).map_err(|e| match e.kind() {
        std::io::ErrorKind::UnexpectedEof => RosterError::NotADemo,
        _ => RosterError::Io(e),
    })?;
    if !header.starts_with(b"HLDEMO\0") {
        return Err(RosterError::NotADemo);
    }
    let mut seen = Seen::default();
    let mut buf: Vec<u8> = Vec::with_capacity(chunk_bytes + MESSAGE_REACH);
    let mut chunk = vec![0u8; chunk_bytes.max(1)];
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(RosterError::Cancelled);
        }
        let read = read_fully(reader, &mut chunk).map_err(RosterError::Io)?;
        let at_end = read < chunk.len();
        buf.extend_from_slice(&chunk[..read]);
        // Messages starting in the last MESSAGE_REACH bytes wait for the
        // next chunk, unless there is none.
        let limit = if at_end {
            buf.len()
        } else {
            buf.len().saturating_sub(MESSAGE_REACH)
        };
        seen.scan(&buf, limit);
        buf.drain(..limit);
        if at_end {
            break;
        }
    }
    // A read error leaves the key unread, so the next search tries its
    // start again; a start with no key is read for good.
    let start = super::recording::read_start(reader);
    let recording_read = start.is_ok();
    let start = start.ok().flatten();
    Ok(Roster {
        map: header_map(&header),
        length_secs: read_length(reader, &header),
        recording_read,
        server: start.as_ref().and_then(|s| s.server.clone()),
        recording: start.map(|s| s.key),
        ..seen.into_roster()
    })
}

/// Fills `chunk` unless the reader ends first; returns how much it read.
fn read_fully<R: Read>(reader: &mut R, chunk: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < chunk.len() {
        match reader.read(&mut chunk[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

/// The header's map name (260 bytes from offset 16), up to its first NUL.
fn header_map(header: &[u8]) -> String {
    let field = &header[16..276];
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

/// The playback entries' track times, summed, as `analysis`' `playback_time`
/// reads them; `None` when there is no directory or it gives no time. The
/// analyzer also falls back to frame times; this read does not, so a demo
/// written by HLAE's tools (every track time 0, #1541) shows no length.
fn read_length<R: Read + Seek>(reader: &mut R, header: &[u8]) -> Option<f32> {
    let offset = u64::try_from(dod::le::i32_at(header, 540)?).ok()?;
    if offset < HEADER_BYTES as u64 {
        return None;
    }
    reader.seek(SeekFrom::Start(offset)).ok()?;
    let mut count = [0u8; 4];
    reader.read_exact(&mut count).ok()?;
    let count = usize::try_from(i32::from_le_bytes(count)).ok()?;
    if count == 0 || count > MAX_DIRECTORY_ENTRIES {
        return None;
    }
    let mut entries = vec![0u8; count * DIRECTORY_ENTRY_BYTES];
    reader.read_exact(&mut entries).ok()?;
    let total: f32 = entries
        .as_chunks::<DIRECTORY_ENTRY_BYTES>()
        .0
        .iter()
        .filter(|e| dod::le::i32_at(&e[..], 0) != Some(LOADING_ENTRY))
        .filter_map(|e| dod::le::f32_at(&e[..], ENTRY_TRACK_TIME_AT))
        .filter(|t| t.is_finite() && *t > 0.0)
        .sum();
    (total > 0.0).then_some(total)
}

/// What the scan has found so far.
#[derive(Default)]
struct Seen {
    /// The recording client's slot, from the latest server info.
    slot: Option<u8>,
    hltv: bool,
    hltv_name: Option<String>,
    /// The map of each server info, in order.
    maps: Vec<String>,
    players: Vec<SeenPlayer>,
}

struct SeenPlayer {
    /// The SteamID64, a `*fid`, or the slot and user id: whatever names the
    /// player best within this demo.
    id: String,
    player: RosterPlayer,
}

impl Seen {
    /// Every message starting before `limit` in `buf`.
    fn scan(&mut self, buf: &[u8], limit: usize) {
        for at in 0..limit {
            match buf[at] {
                SVC_SERVER_INFO => {
                    if let Some((slot, map)) = signon_info(&buf[at..]) {
                        self.slot = Some(slot);
                        self.maps.push(map);
                    }
                }
                SVC_UPDATE_USER_INFO => {
                    if let Some(info) = UserInfo::read(&buf[at..]) {
                        self.add(info);
                    }
                }
                _ => {}
            }
        }
    }

    fn add(&mut self, info: UserInfo) {
        let own_slot = self.slot == Some(info.slot);
        if info.value("*hltv") == Some("1") {
            // The recording proxy's name wins over another proxy on the
            // same server (a league's beside a broadcast's).
            if own_slot {
                self.hltv = true;
                self.hltv_name = Some(info.name().to_string());
            } else {
                self.hltv_name
                    .get_or_insert_with(|| info.name().to_string());
            }
            return;
        }
        let steam_id = info.value("*sid").filter(|s| is_steam_id64(s));
        let id = match (steam_id, info.value("*fid")) {
            (Some(sid), _) => sid.to_string(),
            (None, Some(fid)) if !fid.is_empty() && fid != "0" => format!("PLAYER_{fid}"),
            _ => format!("CONNECTION_{}_{}", info.slot, info.user_id),
        };
        let name = info.name().to_string();
        let found = match self.players.iter().position(|p| p.id == id) {
            Some(i) => &mut self.players[i].player,
            None => {
                self.players.push(SeenPlayer {
                    id,
                    player: RosterPlayer {
                        steam_id: steam_id.map(str::to_string),
                        names: Vec::new(),
                        recorder: false,
                    },
                });
                let last = self.players.len() - 1;
                &mut self.players[last].player
            }
        };
        if !found.names.contains(&name) {
            found.names.push(name);
        }
        found.recorder |= own_slot;
    }

    fn into_roster(self) -> Roster {
        let hltv = self.hltv;
        Roster {
            demo_type: if hltv { DemoType::Hltv } else { DemoType::Pov },
            map: String::new(),
            maps: self.maps,
            maps_read: true,
            recording: None,
            recording_read: false,
            server: None,
            length_secs: None,
            hltv_name: if hltv { self.hltv_name } else { None },
            players: self
                .players
                .into_iter()
                .map(|p| RosterPlayer {
                    recorder: p.player.recorder && !hltv,
                    ..p.player
                })
                .collect(),
        }
    }
}

/// The recording client's slot and the map's name when `bytes` starts with a `svc_serverinfo`:
/// [`dod::server_info::read_server_info`]'s checks, and its map file after the
/// game folder and the host name reads `maps/<name>.bsp`, as
/// `demo_split::quick_maps` asks. Without the map check, stray bytes in a
/// big POV demo (game folder ",", slot 0) read as a server info whose slot
/// held the HLTV proxy, and the demo read as HLTV (`solifotw-monday1.dem`).
fn signon_info(bytes: &[u8]) -> Option<(u8, String)> {
    let (slot, map, _) = signon_fields(bytes)?;
    Some((slot, map))
}

/// How many bytes the `svc_serverinfo` at the start of `bytes` takes through
/// its map's file name, when [`signon_info`] reads one there: the part
/// [`super::recording`] keys a recording by.
pub(super) fn server_info_len(bytes: &[u8]) -> Option<usize> {
    signon_fields(bytes).map(|(_, _, len)| len)
}

/// The map of the `svc_serverinfo` at the start of `bytes`, as [`signon_info`] reads it.
pub(super) fn server_info_map(bytes: &[u8]) -> Option<String> {
    signon_info(bytes).map(|(_, map)| map)
}

/// [`signon_info`]'s slot and map, and the length through the map string's NUL.
fn signon_fields(bytes: &[u8]) -> Option<(u8, String, usize)> {
    let info = dod::server_info::read_server_info(bytes)?;
    let strings = bytes.get(GAME_DIR_AT..)?;
    let strings = &strings[..strings.len().min(SIGNON_STRINGS)];
    let mut fields = strings.splitn(4, |&b| b == 0);
    let (game_dir, host, map) = (fields.next()?, fields.next()?, fields.next()?);
    // The rest after the map string must exist, or the map was cut short.
    fields.next()?;
    let len = GAME_DIR_AT + game_dir.len() + host.len() + map.len() + 3;
    (map.len() <= MAX_MAP_FILE && map.starts_with(b"maps/") && map.ends_with(b".bsp")).then(|| {
        (
            info.player_index,
            map_stem(&String::from_utf8_lossy(map)),
            len,
        )
    })
}

/// A 17-digit SteamID64, as `analysis::player::steam_id_of` takes one. The
/// HLTV proxy's `*sid` is 17 digits too, but its userinfo never gets here.
pub(super) fn is_steam_id64(text: &str) -> bool {
    text.len() == 17 && text.starts_with("7656") && text.bytes().all(|b| b.is_ascii_digit())
}

/// One `svc_updateuserinfo` that reads as one.
pub(super) struct UserInfo {
    slot: u8,
    /// The server's connection counter for the player: the same for as
    /// long as they stay connected, across map loads; another number after a
    /// reconnect or a server restart (`super::same_match` compares it).
    pub(super) user_id: i32,
    pairs: Vec<(String, String)>,
}

impl UserInfo {
    /// The message at the start of `bytes`, or `None` when it isn't one.
    pub(super) fn read(bytes: &[u8]) -> Option<Self> {
        let slot = *bytes.get(1)?;
        if slot >= MAX_SLOTS {
            return None;
        }
        let user_id = dod::le::i32_at(bytes, 2)?;
        let rest = bytes.get(USER_INFO_STRING_AT..)?;
        if rest.first() != Some(&b'\\') {
            return None;
        }
        let window = &rest[..rest.len().min(MAX_USER_INFO + 1)];
        let end = window.iter().position(|&b| b == 0)?;
        let text = &window[..end];
        if text.iter().any(|&b| b < 0x20 || b == 0x7f) {
            return None;
        }
        let text = String::from_utf8_lossy(text);
        let fields: Vec<&str> = text.trim_matches('\\').split('\\').collect();
        if !fields.len().is_multiple_of(2) {
            return None;
        }
        let pairs: Vec<(String, String)> = fields
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[key, value]| (key.to_string(), value.to_string()))
            .collect();
        pairs.iter().any(|(k, _)| k == "name").then_some(Self {
            slot,
            user_id,
            pairs,
        })
    }

    pub(super) fn value(&self, key: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    fn name(&self) -> &str {
        self.value("name").unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "roster_tests.rs"]
mod tests;
