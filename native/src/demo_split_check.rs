//! What a split checks and stamps on each piece beyond the one map it reads
//! back as (`demo_split_run.rs`): that it holds every frame the demo has of that
//! map, how long it is to be, and when it was recorded.

use std::path::Path;
use std::time::{Duration, SystemTime};

use analysis::fnv1a::Fnv1a;
use dem::types::{Demo, Frame, FrameData};
use hl_demo_auditor::repair::date_as_new;

use crate::demo_split::{
    MapSegment, PLAYBACK_ENTRY, extract, header_map, map_stem, segments, starts,
};
use crate::demo_split_quick::Stretch;

/// How far a piece's length may be from its map's and still be that map's: an
/// older build's piece can close a frame or two off.
const SAME_LENGTH_SECS: f32 = 1.0;

/// How far a piece's size may be from what its map takes in the demo: its own
/// header, directory and closing frames, a few hundred bytes.
pub(crate) const PIECE_OVERHEAD_BYTES: u64 = 16 * 1024;

/// Where a directory entry keeps its length in seconds.
const TRACK_TIME_POS: usize = 76;
/// Where it keeps the offset of its frames, and their length.
const ENTRY_OFFSET_POS: usize = 84;
const ENTRY_LENGTH_POS: usize = 88;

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

/// Refuses a demo that lost its directory (the game crashed while recording)
/// and is damaged too. Its frames are read up to the first that doesn't, and
/// that place passes for the end of the recording: the split wrote the maps
/// before it and called the demo split, with the rest in no piece. Where only
/// the last frame is cut short, that is where the recording ends. `demo` is
/// what `bytes` parsed to.
///
/// # Errors
/// That the demo needs a repair first, and where it breaks.
pub(crate) fn refuse_damage_taken_for_the_end(demo: &Demo, bytes: &[u8]) -> Result<(), String> {
    if !analysis::repair::lost_directory(bytes) {
        return Ok(());
    }
    // Where the frames stop by their headers; the parse can stop earlier.
    let Some(hole) = analysis::repair::find_first_hole(bytes) else {
        return Ok(());
    };
    let damage = dem::open_demo_from_bytes_tolerant_with_progress(bytes, &mut |_, _| {})
        .ok()
        .and_then(|(_, damage)| damage)
        .filter(|d| (d.byte_offset as u64) < hole.byte_offset);
    // What is left of a directory behind the recording is read as frames, which
    // the split would take for the end of the last map.
    let rest = bytes.get(hole.byte_offset as usize..).unwrap_or_default();
    let is_directory = hole.wrong_address
        || (hole.all_there
            && rest.len() >= crate::patch::FRAME_HEADER_SIZE
            && rest.iter().any(|b| *b != 0));
    if damage.is_none() && hole.cut_at_hole && !is_directory {
        return Ok(());
    }
    let last = demo.directory.entries.iter().rev().find_map(|e| {
        let frame = |f: &&Frame| !matches!(f.frame_data, FrameData::NextSection);
        e.frames.iter().rfind(frame)
    });
    // Without damage inside a frame it is the gap, wherever the frames made
    // of its bytes say they are.
    let at = damage.map_or(hole.after_secs, |_| last.map_or(0.0, |f| f.time));
    Err(crate::messages::repair::split_needs_repair(
        &analysis::integrity::clock(at),
    ))
}

/// How long the piece of map `index` is: cut out as the split does, so the two
/// can't disagree on where a map ends. The map's own length isn't it: a piece
/// leaves out a closing frame that came late, and holds its signon as its
/// loading part.
pub(crate) fn piece_seconds(demo: &Demo, index: usize) -> Option<f32> {
    let piece = extract(demo, index, &|_| None)?;
    segments(&piece).first().map(MapSegment::seconds)
}

/// Whether a demo of `seconds` can be the piece of a map that is to be
/// `expected` long. A longer or shorter one is another recording that has the
/// piece's name.
pub(crate) fn is_piece_length(seconds: f32, expected: f32) -> bool {
    (seconds - expected).abs() <= SAME_LENGTH_SECS
}

/// What a file under a piece's name says of itself in its header, its
/// directory and its loading entry: a few hundred bytes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PieceLabel {
    /// The map its header names, empty when it names none.
    map: String,
    /// The end time a split writes for its playback entry.
    plays: Option<f32>,
    /// How long its loading entry runs: the signon, which a later map's piece
    /// holds apart from its play.
    signon: Option<f32>,
    /// The file's size.
    bytes: u64,
}

/// Reads the [`PieceLabel`] of the file at `path`, `None` when it can't be
/// read.
pub(crate) fn piece_label(path: &Path) -> Option<PieceLabel> {
    use std::io::{Read, Seek, SeekFrom};
    /// A frame's header: its type, its time, its ordinal.
    const FRAME_HEADER: u64 = 9;
    let mut file = std::fs::File::open(path).ok()?;
    let mut read_at = |at: u64, buf: &mut [u8]| {
        file.seek(SeekFrom::Start(at)).ok()?;
        file.read_exact(buf).ok()
    };
    let mut header = [0u8; crate::patch::DEMO_HEADER_SIZE];
    read_at(0, &mut header)?;
    let directory = dod::le::u32_at(&header, crate::patch::DIRECTORY_OFFSET_POS)?;
    let mut entries = [0u8; 2 * crate::patch::DIR_ENTRY_SIZE];
    read_at(u64::from(directory) + 4, &mut entries)?;
    let (loading, playback) = entries.split_at(crate::patch::DIR_ENTRY_SIZE);
    let seconds = |bytes: &[u8], at: usize| dod::le::f32_at(bytes, at).filter(|s| s.is_finite());
    let plays = seconds(playback, TRACK_TIME_POS)
        .filter(|s| *s > 0.0 && dod::le::i32_at(playback, 0) == Some(PLAYBACK_ENTRY));
    let mut time_at = |at: u64| {
        let mut frame = [0u8; FRAME_HEADER as usize];
        read_at(at, &mut frame)?;
        seconds(&frame, 1)
    };
    let from = u64::from(dod::le::u32_at(loading, ENTRY_OFFSET_POS)?);
    let length = u64::from(dod::le::u32_at(loading, ENTRY_LENGTH_POS)?);
    // The entry closes on a frame at its last one's time.
    let closing = (from + length).checked_sub(FRAME_HEADER);
    let signon = closing.and_then(|at| Some(time_at(at)? - time_at(from)?));
    Some(PieceLabel {
        map: header_map(&header[16..276]),
        plays,
        signon: signon.filter(|s| *s >= 0.0),
        bytes: file.metadata().ok()?.len(),
    })
}

impl PieceLabel {
    /// Whether the file is of the map `map`, as far as its header says.
    pub fn is_of(&self, map: &str) -> bool {
        self.map.is_empty() || map_stem(&self.map) == map_stem(map)
    }

    /// Whether the file can be the piece of the map `index`, which takes
    /// `stretch` of its demo. For showing which maps are split, where the demo
    /// isn't parsed: the split itself asks [`is_piece_length`]. One that
    /// doesn't say how long it plays counts, and so does one of the right
    /// size, whatever it says: a wait between loading and play is in neither
    /// of a piece's times, and a split copies every frame.
    pub fn is_as_long(&self, stretch: Stretch, index: usize) -> bool {
        let as_big = |bytes: u64| self.bytes.abs_diff(bytes) <= PIECE_OVERHEAD_BYTES;
        if stretch.bytes.is_some_and(as_big) {
            return true;
        }
        let signon = if index == 0 { Some(0.0) } else { self.signon };
        self.plays
            .zip(signon)
            .is_none_or(|(plays, signon)| is_piece_length(plays + signon, stretch.seconds))
    }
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

/// Dates the piece at `path` as recorded at `ended` ([`date_as_new`]), best
/// effort: a piece keeps today's date where the drive refuses.
pub(crate) fn date_piece(path: &Path, ended: Option<SystemTime>) {
    if let Some(ended) = ended
        // A virus scan can hold the file just written for a moment (#2013).
        && let Err(e) = crate::sys::file_in_use::retry_while_in_use(|| {
            std::fs::File::options()
                .write(true)
                .open(path)?
                .set_modified(date_as_new(ended, SystemTime::now()))
        })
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
