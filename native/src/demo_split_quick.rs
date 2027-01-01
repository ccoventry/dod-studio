//! A demo's maps from its frame headers alone (`demo_split.rs`): each
//! directory entry's frames walked to their end, and each network message
//! looked through for the map it signs on to. Well under a second for a demo
//! whose full parse takes 5 to 10 s (#844).

use crate::demo_split::{
    MapSegment, PLAYBACK_ENTRY, SVC_SERVERINFO, TO_GAME_DIR, c_string, header_map, header_protocol,
    last_playback_entry, map_end, map_stem, memchr_seq,
};

/// One frame as [`quick_segments`] sees it: its time, and the map it signs
/// on to when it carries a `SvcServerInfo`.
struct QuickFrame {
    /// Where it starts in the file.
    at: usize,
    time: f32,
    signon: Option<(String, u32)>,
    /// A `NextSection`: the frame that closes its entry.
    closing: bool,
}

/// [`segments`](crate::demo_split::segments) from the file's bytes: each
/// directory entry's frames walked by their headers to the `NextSection`, a
/// network frame's message checked for a `SvcServerInfo` as
/// [`quick_maps`](crate::demo_split::quick_maps) recognises one. `None` when a
/// frame can't be walked.
pub fn quick_segments(bytes: &[u8]) -> Option<Vec<MapSegment>> {
    quick_lengths(bytes).map(|(segments, _)| segments)
}

/// How much of its demo a map takes, for telling its piece from another
/// recording with the piece's name.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stretch {
    /// Seconds of play, from the start of the map to where its piece ends.
    pub seconds: f32,
    /// Bytes its frames take, when they were walked.
    pub bytes: Option<u64>,
}

/// [`quick_segments`], and the [`Stretch`] of each of them. A map's own length ends
/// elsewhere when the recording closed long after its last frame, and in a
/// demo joined from two, where the next map starts in an entry on another
/// clock.
pub(crate) fn quick_lengths(bytes: &[u8]) -> Option<(Vec<MapSegment>, Vec<Stretch>)> {
    let demo = quick_walk(bytes)?;
    let starts = starts_of(&demo.entries);
    let played = (0..starts.len())
        .map(|i| Stretch {
            seconds: played_seconds(&demo, &starts, i),
            bytes: stretch_bytes(&demo, &starts, i),
        })
        .collect();
    let last = last_playback_entry(demo.types.iter().copied());
    let segments = segments_from_frames(
        &demo.entries,
        &starts,
        last,
        demo.header_map,
        demo.header_crc,
    );
    Some((segments, played))
}

/// Where each map starts: the first at entry 0, frame 0, a later one at each
/// signon past entry 0.
fn starts_of(entries: &[Vec<QuickFrame>]) -> Vec<(usize, usize)> {
    let mut starts = vec![(0usize, 0usize)];
    for (ei, frames) in entries.iter().enumerate().skip(1) {
        for (fi, f) in frames.iter().enumerate() {
            if f.signon.is_some() {
                starts.push((ei, fi));
            }
        }
    }
    starts
}

/// How many bytes the frames of map `i` of `starts` take: up to the next map's
/// first, or the last frame of the demo. `None` in a demo whose entries are not
/// in the file's order.
fn stretch_bytes(demo: &QuickDemo, starts: &[(usize, usize)], i: usize) -> Option<u64> {
    let start_of = |&(ei, fi): &(usize, usize)| demo.entries.get(ei)?.get(fi).map(|f| f.at);
    let end = match starts.get(i + 1) {
        Some(next) => start_of(next)?,
        None => demo
            .entries
            .iter()
            .filter_map(|e| e.last())
            .map(|f| f.at)
            .max()?,
    };
    end.checked_sub(start_of(&starts[i])?)
        .map(|bytes| bytes as u64)
}

/// How many seconds of play map `i` of `starts` has, or 0 without a playback
/// frame.
fn played_seconds(demo: &QuickDemo, starts: &[(usize, usize)], i: usize) -> f32 {
    let (ei, fi) = starts[i];
    let next = starts.get(i + 1).copied();
    let (next_e, next_f) = next.unwrap_or((demo.entries.len(), 0));
    // The last playback entry with a frame of this map.
    let last = (0..demo.entries.len().min(next_e + 1))
        .rev()
        .find(|&e| demo.types.get(e) == Some(&PLAYBACK_ENTRY) && (e < next_e || next_f > 0));
    let Some(frames) = last.and_then(|e| demo.entries.get(e)) else {
        return 0.0;
    };
    let whole = last != Some(next_e);
    let frames = if whole {
        &frames[..]
    } else {
        &frames[..next_f]
    };
    // A first map whose entry the next one doesn't start in keeps that entry
    // as it is, closing frame included; any other piece closes on its last.
    let keeps_closing = i == 0 && whole && next.is_some();
    let end = frames.iter().rfind(|f| keeps_closing || !f.closing);
    let start = if i == 0 {
        0.0
    } else {
        demo.entries[ei][fi].time
    };
    end.map_or(0.0, |f| (f.time - start).max(0.0))
}

/// A demo's directory entries as [`quick_walk`] reads them.
struct QuickDemo {
    entries: Vec<Vec<QuickFrame>>,
    types: Vec<i32>,
    header_map: String,
    header_crc: u32,
}

/// Walks every frame of the demo in `bytes` by its header. `None` when one
/// can't be walked.
fn quick_walk(bytes: &[u8]) -> Option<QuickDemo> {
    let i32_at = |at: usize| dod::le::i32_at(bytes, at);
    let protocol = header_protocol(bytes)?;
    // As `segments` reads the parsed header's map_name.
    let header_map = header_map(bytes.get(16..276)?);
    let header_crc = i32_at(536)? as u32;
    let directory = usize::try_from(i32_at(540)?).ok()?;
    let count = i32_at(directory)?;
    if !(1..=crate::patch::MAX_DIR_ENTRIES).contains(&count) {
        return None;
    }
    let count = usize::try_from(count).ok()?;
    let mut needle = vec![SVC_SERVERINFO];
    needle.extend_from_slice(&protocol.to_le_bytes());
    let mut entries: Vec<Vec<QuickFrame>> = Vec::with_capacity(count);
    let mut types = Vec::with_capacity(count);
    for e in 0..count {
        let entry = directory + 4 + e * 92;
        types.push(i32_at(entry)?);
        let mut at = usize::try_from(i32_at(entry + 84)?).ok()?;
        let mut frames = Vec::new();
        loop {
            let kind = *bytes.get(at)?;
            let time = dod::le::f32_at(bytes, at + 1)?;
            let body = at + 9;
            let (next, signon) = match kind {
                0 | 1 => {
                    let size = usize::try_from(i32_at(body + 464)?).ok()?;
                    let msg = bytes.get(body + 468..body + 468 + size)?;
                    (body + 468 + size, signon_in(msg, &needle))
                }
                2 => (body, None),
                3 => (body + 64, None),
                4 => (body + 32, None),
                5 => (body, None),
                6 => (body + 84, None),
                7 => (body + 8, None),
                8 => {
                    let sample = usize::try_from(i32_at(body + 4)?).ok()?;
                    (body + 8 + sample + 16, None)
                }
                9 => (body + 4 + usize::try_from(i32_at(body)?).ok()?, None),
                _ => return None,
            };
            frames.push(QuickFrame {
                at,
                time,
                signon,
                closing: kind == 5,
            });
            at = next;
            if kind == 5 {
                break;
            }
        }
        entries.push(frames);
    }
    Some(QuickDemo {
        entries,
        types,
        header_map,
        header_crc,
    })
}

/// The map a network message signs on to, when it carries a `SvcServerInfo`
/// that passes [`quick_maps`](crate::demo_split::quick_maps)' checks: (map, the checksum it carries).
fn signon_in(msg: &[u8], needle: &[u8]) -> Option<(String, u32)> {
    let printable = |s: &[u8]| s.iter().all(|&b| (0x20..0x7f).contains(&b));
    let mut at = 0;
    while let Some(found) = memchr_seq(msg.get(at..)?, needle) {
        let start = at + found;
        at = start + 1;
        let Some((game_dir, next)) = c_string(msg, start + TO_GAME_DIR, 32) else {
            continue;
        };
        if game_dir.is_empty() || !printable(game_dir) {
            continue;
        }
        let Some((_host, next)) = c_string(msg, next, 256) else {
            continue;
        };
        let Some((map_file, _)) = c_string(msg, next, 128) else {
            continue;
        };
        let map_file = String::from_utf8_lossy(map_file);
        if map_file.starts_with("maps/") && map_file.ends_with(".bsp") {
            let crc = dod::le::u32_at(msg, start + 9)?;
            return Some((map_stem(&map_file), crc));
        }
    }
    None
}

/// [`segments`](crate::demo_split::segments)' rules over walked frames: the first map starts at entry 0,
/// frame 0 and is the header's; a later one at each signon past entry 0.
/// The last map ends with entry `last` ([`last_playback_entry`]).
fn segments_from_frames(
    entries: &[Vec<QuickFrame>],
    starts: &[(usize, usize)],
    last: usize,
    header_map: String,
    header_crc: u32,
) -> Vec<MapSegment> {
    let end_of = |i: usize| -> (usize, usize) {
        starts
            .get(i + 1)
            .copied()
            .unwrap_or((last, entries.get(last).map_or(0, Vec::len)))
    };
    let frame_time = |(ei, fi): (usize, usize)| {
        entries
            .get(ei)
            .and_then(|e| e.get(fi).or_else(|| e.last()).map(|f| f.time))
    };
    let end_time = |(ei, fi): (usize, usize), start: f32| {
        let frames = entries.get(ei)?;
        let at = fi.min(frames.len().checked_sub(1)?);
        Some(map_end(
            frames[at].time,
            frames[at].closing,
            at.checked_sub(1).map(|b| frames[b].time),
            start,
        ))
    };
    starts
        .iter()
        .enumerate()
        .map(|(i, &(ei, fi))| {
            let (map, crc) = if i == 0 {
                (header_map.clone(), header_crc)
            } else {
                entries[ei][fi].signon.clone().unwrap_or_default()
            };
            let end = end_of(i);
            let start = if i == 0 {
                0.0
            } else {
                frame_time((ei, fi)).unwrap_or(0.0)
            };
            let frames = if i == 0 {
                entries.first().map_or(0, Vec::len) + if end.0 >= 1 { end.1 } else { 0 }
            } else {
                end.1.saturating_sub(fi)
            };
            MapSegment {
                index: i,
                map,
                map_checksum: crc,
                start_seconds: start,
                end_seconds: end_time((end.0, end.1.saturating_sub(1)), start).unwrap_or(0.0),
                frames,
            }
        })
        .collect()
}
