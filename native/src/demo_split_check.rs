//! What a split checks and stamps on each piece beyond the one map it reads
//! back as (`demo_split.rs`): that it holds every frame the demo has of that
//! map, how long it is to be, and when it was recorded.

use std::path::Path;
use std::time::{Duration, SystemTime};

use analysis::fnv1a::Fnv1a;
use dem::types::{Demo, Frame, FrameData};

use crate::demo_split::{MapSegment, PLAYBACK_ENTRY, signon_end, starts};

/// How far a piece's length may be from its map's and still be that map's: an
/// older build's piece can close a frame or two off.
const SAME_LENGTH_SECS: f32 = 1.0;

/// The longest that can be recorded after a map in one demo.
const LONGEST_REST: Duration = Duration::from_secs(24 * 60 * 60);

/// What a map's frames hold, for telling a piece that has them all from one
/// that lost some: how many there are, and a hash of every network message.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Content {
    pub frames: usize,
    hash: u64,
}

/// The frames of `frames`, less the ones a split adds or leaves out itself
/// (`DemoStart`, `NextSection`). `bytes` is the file they were parsed from.
fn content_of<'a>(frames: impl Iterator<Item = &'a Frame>, bytes: &[u8]) -> Content {
    let mut count = 0;
    let mut hash = Fnv1a::new();
    for frame in frames {
        if matches!(
            frame.frame_data,
            FrameData::DemoStart | FrameData::NextSection
        ) {
            continue;
        }
        count += 1;
        let FrameData::NetworkMessage(message) = &frame.frame_data else {
            continue;
        };
        let span = message.1.source_span.clone().unwrap_or_default();
        hash.update(&(span.len() as u64).to_le_bytes());
        hash.update(bytes.get(span).unwrap_or_default());
    }
    Content {
        frames: count,
        hash: hash.finish(),
    }
}

/// Whether the entry `at` of `demo` holds frames of its maps: the loading and
/// the playback entry of a recording, and any other playback entry. The one
/// HLAE's demo tools add holds none (#1541).
fn holds_map_frames(demo: &Demo, at: usize) -> bool {
    at < 2 || demo.directory.entries[at].type_ == PLAYBACK_ENTRY
}

/// What `demo`, parsed from `bytes`, holds of its map `index`: from the map's
/// start to the next map's, in every directory entry between them. A demo
/// `appenddemo` made has entries past the usual two, and a map can run on in
/// them. `None` when there is no such map.
pub(crate) fn content_of_map(demo: &Demo, bytes: &[u8], index: usize) -> Option<Content> {
    let starts = starts(demo);
    let from = *starts.get(index)?;
    let entries = &demo.directory.entries;
    let to = starts.get(index + 1).copied().unwrap_or((entries.len(), 0));
    let frames = entries
        .iter()
        .enumerate()
        .filter(|&(at, _)| at == from.0 || holds_map_frames(demo, at))
        .flat_map(|(at, entry)| {
            entry
                .frames
                .iter()
                .enumerate()
                .map(move |(f, x)| ((at, f), x))
        })
        .filter(|&(at, _)| from <= at && at < to)
        .map(|(_, frame)| frame);
    Some(content_of(frames, bytes))
}

/// How long the piece of map `index` is: the map's own length for the first,
/// which starts with the demo. A later one starts after its signon, which the
/// piece holds as its loading part.
pub(crate) fn piece_seconds(demo: &Demo, segs: &[MapSegment], index: usize) -> f32 {
    let Some(seg) = segs.get(index) else {
        return 0.0;
    };
    let starts = starts(demo);
    let after_signon = || {
        let &(entry, frame) = starts.get(index).filter(|_| index > 0)?;
        let frames = demo.directory.entries.get(entry)?.frames.get(frame..)?;
        frames.get(signon_end(frames)? + 1).map(|f| f.time)
    };
    let start = after_signon().unwrap_or(seg.start_seconds);
    (seg.end_seconds - start).max(0.0)
}

/// Whether a demo of `seconds` can be the piece of a map that is to be
/// `expected` long. A longer or shorter one is another recording that has the
/// piece's name.
pub(crate) fn is_piece_length(seconds: f32, expected: f32) -> bool {
    (seconds - expected).abs() <= SAME_LENGTH_SECS
}

/// When map `index` ended, for a demo that ended at `recorded`: its modified
/// time, less the maps after this one. Rename Demos names a demo by this date
/// and orders a match's halves by it, so a piece is dated as if it had been
/// recorded on its own. A demo that says more than [`LONGEST_REST`] follows
/// has a frame the damage it was repaired from stamped far ahead: its piece is
/// dated as the demo is.
pub(crate) fn map_ended(
    recorded: SystemTime,
    segs: &[MapSegment],
    index: usize,
) -> Option<SystemTime> {
    let after = segs.last()?.end_seconds - segs.get(index)?.end_seconds;
    let after = Duration::try_from_secs_f32(after.max(0.0)).ok();
    recorded.checked_sub(after.filter(|a| *a <= LONGEST_REST).unwrap_or_default())
}

/// Dates the piece at `path` as recorded at `ended`, best effort: a piece
/// keeps today's date where the drive refuses.
pub(crate) fn date_piece(path: &Path, ended: Option<SystemTime>) {
    if let Some(ended) = ended
        && let Err(e) = std::fs::File::options()
            .write(true)
            .open(path)
            .and_then(|file| file.set_modified(ended))
    {
        crate::log_markdown(&crate::messages::demo_split::piece_not_dated(
            path.display(),
            e,
        ));
    }
}

#[cfg(test)]
#[path = "demo_split_check_tests.rs"]
mod tests;
