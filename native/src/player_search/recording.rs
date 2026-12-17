//! Which recording a demo file holds, across its trims and cuts (#2075).
//!
//! Find by Player groups exact copies by their file key (size and the hash of
//! the first 64 KB). A trim, a cut, a repaired copy or a Split Maps first
//! piece of the same recording has another size, so it needs a key of its
//! own that every one of them shares and no other recording has:
//!
//! - the first `svc_serverinfo`, from its id through the map's file name:
//!   protocol, the server's spawn count (map loads since it started), the
//!   map checksum, the recording client's slot, the game folder, the server's
//!   name and the map;
//! - the first message of the playback section (after the LOADING section's
//!   `NextSection` frame) that starts with `svc_time`, whole: the server
//!   clock when the recording began, then that frame's entities.
//!
//! Neither half is enough alone. The LOADING section is the client's saved
//! signon from when it joined the map, replayed into every demo it records
//! there: two recordings by one player on one map load carry the same signon
//! bytes and the same signon clock (`ktps8w10qf-stealth_soul_m1_saints_h1`, a
//! 20 s recording, and `_h2`, 21 minutes). The spawn count starts again when
//! a server restarts, so it repeats across days. An HLTV proxy's clock is
//! rounded: its recordings start at 30.03-30.06 s (LAN) or 60.01-60.05 s
//! (KTP), so the start time alone joined 8 pairs of different matches.
//!
//! Surveyed on 1,906 demo files (2026-12-17): the PRE and POST movie
//! installs' libraries, the 2025 LAN HLTV set, two community sets (58 POV
//! recorders, 487 HLTV demos from 42 proxies), Studio's own cut and repaired
//! copies and Split Maps pieces. They held 1,137 recordings; 66 keys join
//! files of different sizes, each a copy, end trim, cut, repair, patched copy
//! or Split Maps first piece of one recording, and no key joins two
//! recordings. The first playback message sat 33-75 KB into nearly every
//! file, the furthest 2.6 MB, so the read walks frames until it finds it,
//! up to [`SEARCH_BYTES`].
//!
//! A cut that keeps the start keeps the key. One that drops the start of the
//! recording begins at another server time and gets a key of its own, as
//! does a demo whose first playback frame was rewritten.

use super::roster::server_info_len;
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
/// How far into a file the walk looks: well past the 2.6 MB the survey's
/// furthest first playback frame sat at.
pub const SEARCH_BYTES: u64 = 16 * 1024 * 1024;
/// The `NextSection` frame that ends the LOADING section.
const NEXT_SECTION: u8 = 5;

/// The recording key of the demo `reader` holds, as hex text; `None` when the
/// frames up to [`SEARCH_BYTES`] hold no server info and no playback
/// `svc_time` after it (a damaged or cut-short start, a demo HLAE rewrote
/// without one), or a frame can't be walked.
pub fn recording_key<R: Read + Seek>(reader: &mut R) -> Option<String> {
    let start = find_start(reader)?;
    Some(key_text(&start.server_info, &start.message))
}

/// What the key is made of, and where each part sits in the file (the
/// offsets are for the tests, which edit those bytes).
#[cfg_attr(not(test), allow(dead_code))]
pub(super) struct Start {
    pub(super) server_info: Vec<u8>,
    pub(super) server_info_at: u64,
    pub(super) message: Vec<u8>,
    pub(super) message_at: u64,
}

/// The first server info and the first playback `svc_time` message after
/// it, by walking the frames from the header.
pub(super) fn find_start<R: Read + Seek>(reader: &mut R) -> Option<Start> {
    reader.seek(SeekFrom::Start(HEADER_BYTES)).ok()?;
    let mut walk = Walk {
        reader,
        pos: HEADER_BYTES,
    };
    let mut server_info: Option<(Vec<u8>, u64)> = None;
    let mut in_playback = false;
    while walk.pos < SEARCH_BYTES {
        let mut header = [0u8; FRAME_HEADER_BYTES];
        walk.read(&mut header)?;
        match header[0] {
            0 | 1 => {
                let mut info = [0u8; NETMSG_INFO_BYTES];
                walk.read(&mut info)?;
                let length = usize::try_from(dod::le::i32_at(&info, NETMSG_LENGTH_AT)?).ok()?;
                if length > MAX_MESSAGE {
                    return None;
                }
                let wanted = server_info.is_none() || in_playback;
                if !wanted {
                    walk.skip(length)?;
                    continue;
                }
                let message_at = walk.pos;
                let mut message = vec![0u8; length];
                walk.read(&mut message)?;
                match server_info {
                    None => {
                        server_info = first_server_info(&message)
                            .map(|(at, info)| (info, message_at + at as u64));
                    }
                    Some(_) if message.first() == Some(&SVC_TIME) && length >= 5 => {
                        let (server_info, server_info_at) = server_info?;
                        return Some(Start {
                            server_info,
                            server_info_at,
                            message,
                            message_at,
                        });
                    }
                    Some(_) => {}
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
                let sample = usize::try_from(dod::le::i32_at(&sound, 4)?).ok()?;
                walk.skip(sample.checked_add(16)?)?;
            }
            9 => {
                let mut size = [0u8; 4];
                walk.read(&mut size)?;
                walk.skip(usize::try_from(i32::from_le_bytes(size)).ok()?)?;
            }
            _ => return None,
        }
    }
    None
}

/// Where the first `svc_serverinfo` in `message` starts, and its bytes
/// through its map's file name.
fn first_server_info(message: &[u8]) -> Option<(usize, Vec<u8>)> {
    (0..message.len()).find_map(|at| {
        let len = server_info_len(&message[at..])?;
        Some((at, message[at..at + len].to_vec()))
    })
}

/// The key's text: FNV-1a over the server info then the playback message.
fn key_text(server_info: &[u8], message: &[u8]) -> String {
    let mut hash = analysis::fnv1a::Fnv1a::new();
    hash.update(server_info);
    hash.update(message);
    format!("{:016x}", hash.finish())
}

/// A reader walked forward, its position counted.
struct Walk<'a, R> {
    reader: &'a mut R,
    pos: u64,
}

impl<R: Read + Seek> Walk<'_, R> {
    fn read(&mut self, into: &mut [u8]) -> Option<()> {
        self.reader.read_exact(into).ok()?;
        self.pos += into.len() as u64;
        Some(())
    }

    fn skip(&mut self, bytes: usize) -> Option<()> {
        let bytes = i64::try_from(bytes).ok()?;
        self.pos = self.reader.seek(SeekFrom::Current(bytes)).ok()?;
        Some(())
    }
}

#[cfg(test)]
#[path = "recording_tests.rs"]
mod tests;
