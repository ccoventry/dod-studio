//! Which recording a demo file holds, across its trims and cuts (#2075).
//!
//! Find by Player groups exact copies by their file key (size and the hash of
//! the first 64 KB). A trim, a cut, a repaired copy or a Split Maps first
//! piece of the same recording has another size, so it needs a key of its
//! own that every one of them shares and no other recording has:
//!
//! - the first `svc_serverinfo`, from the spawn count through the map's file
//!   name: the server's spawn count (map loads since it started), the map
//!   checksum, the client DLL hash, the player count, the recording client's
//!   slot, the game folder, the server's name and the map. The protocol
//!   before it is left out: the old-build fix rewrites it in a copy (#1540);
//! - the playback section's messages (after the LOADING section's
//!   `NextSection` frame), from the first that starts with `svc_time`: at
//!   least [`PLAYBACK_MESSAGES`], and on through the first longer than
//!   [`CONTENT_BYTES`]. The first is the server clock when the recording
//!   began; the last is the first frame with entities in it.
//!
//! Neither half is enough alone. The LOADING section is the client's saved
//! signon from when it joined the map, replayed into every demo it records
//! there: two recordings by one player on one map load carry the same signon
//! bytes and the same signon clock (`ktps8w10qf-stealth_soul_m1_saints_h1`, a
//! 20 s recording, and `_h2`, 21 minutes). The spawn count starts again when
//! a server restarts, so it repeats across days. An HLTV proxy's clock is
//! rounded: its recordings start at 30.03-30.06 s (LAN) or 60.01-60.05 s
//! (KTP), so the start time alone joined 8 pairs of different matches. And
//! an HLTV demo's first playback messages are often the clock alone: 38 of
//! the survey's 254 HLTV recordings start with a 12-byte message, and in one
//! the first message with entities is the 787th, so the key reads on to it.
//!
//! Surveyed on 1,906 demo files (2026-12-17): the PRE and POST movie
//! installs' libraries, the 2025 LAN HLTV set, two community sets, Studio's
//! own cut and repaired copies and Split Maps pieces (487 HLTV demos from 41
//! proxy names; POV demos by 51 recorders with a SteamID, and 16 without
//! one). `native/examples/recording_key_survey.rs` found 1,138 recordings
//! in them; 66 keys join files of different sizes, each a copy, end trim,
//! cut, repair, patched copy or Split Maps first piece of one recording,
//! and no key joins two recordings (a key of the first playback message
//! alone joined none either). One file has no key. The key's last message
//! ended 38 KB to 2.6 MB into a file (median 65 KB, 34 files past 128 KB),
//! so the read walks frames up to [`SEARCH_BYTES`].
//!
//! A cut that keeps the start keeps the key; one cut before the key's last
//! message has none, never a shorter key. One that drops the start of the
//! recording begins at another server time and gets a key of its own, as
//! does a copy whose key bytes were rewritten: the decal probes' first
//! playback frames, the forcehltv copy's player count in the server info.
//!
//! A very short trim of an HLTV demo whose start is clock-only may have no
//! key either and stay a row of its own: the key's last message came more
//! than 1 s into the playback in 85 of the survey's 1,559 distinct files,
//! more than 5 s in 21 (9 recordings, all HLTV), at most 10.0 s.

use super::roster::{
    SVC_UPDATE_USER_INFO, UserInfo, is_steam_id64, server_info_len, server_info_map,
};
use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};

/// `svc_time`'s message id.
const SVC_TIME: u8 = 7;
/// The demo header, where the frames start.
const HEADER_BYTES: u64 = dod::server_info::DEMO_HEADER_LEN as u64;
/// A frame's header: type, time, frame number.
const FRAME_HEADER_BYTES: usize = 9;
/// A network frame's fixed part before its message: the 464-byte demo info,
/// then the message length.
const NETMSG_INFO_BYTES: usize = 468;
const NETMSG_LENGTH_AT: usize = 464;
/// No real message is longer: a longer length is damage.
const MAX_MESSAGE: usize = 2_097_152;
/// How far into a file the walk looks: well past the 2.6 MB where the
/// survey's furthest key ended.
pub const SEARCH_BYTES: u64 = 16 * 1024 * 1024;
/// The `NextSection` frame that ends the LOADING section.
const NEXT_SECTION: u8 = 5;
/// The fewest playback messages the key holds, from the first that starts
/// with `svc_time`.
pub const PLAYBACK_MESSAGES: usize = 8;
/// The key holds playback messages until one is longer than this: a frame
/// with entities in it. A shorter one carries the clock and next to nothing
/// else (12 bytes in an HLTV demo whose players stand still, for up to 786
/// messages in the survey), so it tells two matches that start at one
/// server time apart no better than the clock does.
pub const CONTENT_BYTES: usize = 64;

/// The recording key of the demo `reader` holds, as hex text. `Ok(None)` when
/// the frames up to [`SEARCH_BYTES`] hold no server info followed by every
/// playback message the key holds (the module doc: a damaged start, a cut
/// before the last of them, a demo HLAE rewrote without one), or a
/// frame can't be walked: that demo has no key. An error reading the file
/// (a drive gone, a file locked) is returned, so the caller can try again.
pub fn recording_key<R: Read + Seek>(reader: &mut R) -> std::io::Result<Option<String>> {
    Ok(read_start(reader)?.map(|start| start.key))
}

/// The server a recording was made on, from its first server info (#2119):
/// what Find by Player's same-match test compares
/// (`super::same_match`).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ServerStart {
    /// The server's name as the recording's server info gives it. An HLTV
    /// demo carries the proxy's view of it (`Philly Lan Server 1:0`,
    /// `KTP - Denver 2 - HLTV`).
    pub name: String,
    /// The server's spawn count: map loads since it started. Every recording
    /// of one map load carries the same, HLTV demos too.
    pub spawn_count: i32,
    /// Each player's user id at the start, by SteamID64: the userinfo of
    /// everyone connected when the recording signed on, which the LOADING
    /// section replays. A user id is the server's connection counter: a
    /// player keeps it across map loads for as long as they stay connected,
    /// and gets another after a reconnect or a server restart, so two
    /// recordings of one server run carry the same ones whatever the server
    /// is called. An HLTV demo relays the game server's. Empty for players
    /// without a SteamID64.
    #[serde(default)]
    pub user_ids: BTreeMap<String, i32>,
}

/// A recording's key and its server, read from its start.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordingStart {
    pub key: String,
    pub server: Option<ServerStart>,
    /// The map it begins on, by its name alone.
    pub map: String,
}

/// [`recording_key`]'s read, with the server the start names.
pub fn read_start<R: Read + Seek>(reader: &mut R) -> std::io::Result<Option<RecordingStart>> {
    match find_start(reader) {
        Ok(start) => Ok(Some(RecordingStart {
            key: key_text(&start.server_info, &start.messages),
            map: server_info_map(&start.server_info).unwrap_or_default(),
            server: server_of(&start.server_info).map(|server| ServerStart {
                user_ids: start.user_ids,
                ..server
            }),
        })),
        Err(Stop::NoKey) => Ok(None),
        Err(Stop::Io(e)) => Err(e),
    }
}

/// Where the spawn count sits in a server info, after its id and protocol.
const SPAWN_COUNT_AT: usize = 5;

/// The server name and spawn count of a server info's bytes (from its id
/// through its map's file name, as [`find_start`] keeps them).
fn server_of(server_info: &[u8]) -> Option<ServerStart> {
    let spawn_count = dod::le::i32_at(server_info, SPAWN_COUNT_AT)?;
    let mut fields = server_info
        .get(super::roster::GAME_DIR_AT..)?
        .split(|&b| b == 0);
    let (_game_dir, host) = (fields.next()?, fields.next()?);
    Some(ServerStart {
        name: String::from_utf8_lossy(host).trim().to_string(),
        spawn_count,
        user_ids: BTreeMap::new(),
    })
}

/// Adds the user id of each player with a SteamID64 whose
/// `svc_updateuserinfo` is in `bytes` (the same byte scan as the roster's,
/// `super::roster::UserInfo`), keeping the first one a player shows.
fn add_user_ids(bytes: &[u8], into: &mut BTreeMap<String, i32>) {
    for at in 0..bytes.len() {
        if bytes[at] != SVC_UPDATE_USER_INFO {
            continue;
        }
        let Some(info) = UserInfo::read(&bytes[at..]) else {
            continue;
        };
        if let Some(sid) = info.value("*sid").filter(|s| is_steam_id64(s)) {
            into.entry(sid.to_string()).or_insert(info.user_id);
        }
    }
}

/// What the key is made of, and where each part sits in the file (the
/// offsets are for the tests, which edit those bytes).
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the offsets are read only by the tests")
)]
pub(super) struct Start {
    pub(super) server_info: Vec<u8>,
    pub(super) server_info_at: u64,
    /// The playback messages the key holds (at least [`PLAYBACK_MESSAGES`],
    /// through the first longer than [`CONTENT_BYTES`]), each as its length
    /// then its bytes.
    pub(super) messages: Vec<u8>,
    /// Where each of those messages starts in the file, and its length.
    pub(super) message_spans: Vec<(u64, usize)>,
    /// The user ids the LOADING section gives after the server info
    /// ([`ServerStart::user_ids`]).
    pub(super) user_ids: BTreeMap<String, i32>,
}

/// Why [`find_start`] found no start.
pub(super) enum Stop {
    /// The bytes hold none: damaged, cut short, or not frames.
    NoKey,
    /// The file could not be read.
    Io(std::io::Error),
}

/// The first server info and the playback messages after it, by walking the
/// frames from the header.
pub(super) fn find_start<R: Read + Seek>(reader: &mut R) -> Result<Start, Stop> {
    reader
        .seek(SeekFrom::Start(HEADER_BYTES))
        .map_err(Stop::Io)?;
    let mut walk = Walk {
        reader,
        pos: HEADER_BYTES,
    };
    let mut server_info: Option<(Vec<u8>, u64)> = None;
    let mut in_playback = false;
    let mut key = KeyMessages::default();
    let mut user_ids = BTreeMap::new();
    while walk.pos < SEARCH_BYTES {
        let mut header = [0u8; FRAME_HEADER_BYTES];
        walk.read(&mut header)?;
        match header[0] {
            0 | 1 => {
                let mut info = [0u8; NETMSG_INFO_BYTES];
                walk.read(&mut info)?;
                let length = dod::le::i32_at(&info, NETMSG_LENGTH_AT)
                    .and_then(|l| usize::try_from(l).ok())
                    .filter(|l| *l <= MAX_MESSAGE)
                    .ok_or(Stop::NoKey)?;
                let message_at = walk.pos;
                let mut message = vec![0u8; length];
                walk.read(&mut message)?;
                let Some((info, info_at)) = &server_info else {
                    server_info = first_server_info(&message).map(|(at, info)| {
                        // The userinfo after it in the same message.
                        add_user_ids(&message[at + info.len()..], &mut user_ids);
                        (info, message_at + at as u64)
                    });
                    continue;
                };
                if !in_playback {
                    add_user_ids(&message, &mut user_ids);
                    continue;
                }
                if key.push(message_at, &message) {
                    return Ok(Start {
                        server_info: info.clone(),
                        server_info_at: *info_at,
                        messages: key.bytes,
                        message_spans: key.spans,
                        user_ids,
                    });
                }
            }
            2 => {}
            3 => walk.skip(64)?,
            4 => walk.skip(32)?,
            NEXT_SECTION => in_playback |= server_info.is_some(),
            6 => walk.skip(84)?,
            7 => walk.skip(8)?,
            8 => {
                let mut sound = [0u8; 8];
                walk.read(&mut sound)?;
                let sample = dod::le::i32_at(&sound, 4)
                    .and_then(|s| usize::try_from(s).ok())
                    .and_then(|s| s.checked_add(16))
                    .ok_or(Stop::NoKey)?;
                walk.skip(sample)?;
            }
            9 => {
                let mut size = [0u8; 4];
                walk.read(&mut size)?;
                let size = usize::try_from(i32::from_le_bytes(size)).map_err(|_| Stop::NoKey)?;
                walk.skip(size)?;
            }
            _ => return Err(Stop::NoKey),
        }
    }
    Err(Stop::NoKey)
}

/// The playback messages the key holds, gathered as the walk finds them.
#[derive(Default)]
struct KeyMessages {
    /// Each message as its length then its bytes.
    bytes: Vec<u8>,
    /// Where each message starts in the file, and its length.
    spans: Vec<(u64, usize)>,
    /// Whether one is longer than [`CONTENT_BYTES`].
    has_content: bool,
}

impl KeyMessages {
    /// Takes the playback message at `at` when the key has started or this
    /// one starts it (`svc_time` and its clock). True once the key is whole.
    fn push(&mut self, at: u64, message: &[u8]) -> bool {
        let starts = message.first() == Some(&SVC_TIME) && message.len() >= 5;
        if self.spans.is_empty() && !starts {
            return false;
        }
        self.bytes
            .extend_from_slice(&(message.len() as u32).to_le_bytes());
        self.bytes.extend_from_slice(message);
        self.spans.push((at, message.len()));
        self.has_content |= message.len() > CONTENT_BYTES;
        self.spans.len() >= PLAYBACK_MESSAGES && self.has_content
    }
}

/// Where the first `svc_serverinfo` in `message` starts, and its bytes
/// through its map's file name.
fn first_server_info(message: &[u8]) -> Option<(usize, Vec<u8>)> {
    (0..message.len()).find_map(|at| {
        let len = server_info_len(&message[at..])?;
        Some((at, message[at..at + len].to_vec()))
    })
}

/// Where the protocol number ends in a server info: the key leaves it out.
const PROTOCOL_END: usize = 5;

/// The key's text: FNV-1a over the server info from its spawn count (past
/// the protocol, which the old-build fix rewrites in a copy, #1540) then the
/// playback messages.
fn key_text(server_info: &[u8], messages: &[u8]) -> String {
    let mut hash = analysis::fnv1a::Fnv1a::new();
    hash.update(server_info.get(PROTOCOL_END..).unwrap_or_default());
    hash.update(messages);
    format!("{:016x}", hash.finish())
}

/// A reader walked forward, its position counted.
struct Walk<'a, R> {
    reader: &'a mut R,
    pos: u64,
}

impl<R: Read + Seek> Walk<'_, R> {
    /// Fills `into`; the file ending first is no key, any other error is
    /// the read failing.
    fn read(&mut self, into: &mut [u8]) -> Result<(), Stop> {
        self.reader.read_exact(into).map_err(|e| match e.kind() {
            std::io::ErrorKind::UnexpectedEof => Stop::NoKey,
            _ => Stop::Io(e),
        })?;
        self.pos += into.len() as u64;
        Ok(())
    }

    fn skip(&mut self, bytes: usize) -> Result<(), Stop> {
        let bytes = i64::try_from(bytes).map_err(|_| Stop::NoKey)?;
        self.pos = self
            .reader
            .seek(SeekFrom::Current(bytes))
            .map_err(Stop::Io)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "recording_tests.rs"]
mod tests;
