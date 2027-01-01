//! Which takes a capture may still be writing, so Scan for Takes leaves them
//! out and take clean-up never deletes them. A take holds its first frame and
//! its `sound.wav` from its first moment, so by its shape alone it is as
//! renderable while the game records it as it is when done.
//!
//! Two things tell, together a [`CaptureLook`]:
//!
//! - The batch this Studio runs says which clip it records
//!   ([`WatchedBlocks`], from its `START_RECORD` and `STOP_RECORD`), whatever
//!   the capture mode, and until the clip's files are closed after the stop.
//! - A take of a batch that may be running says it by its own files: a sound
//!   file or an AVI whose writer hasn't finished it, or, for a batch nobody
//!   here watches (a second Studio window's, or one a restart left running,
//!   #545), a frame sequence with no sound (sound export off) that got a frame
//!   in the last moments. An OBS clip needs none of this: it gets the name the
//!   scan looks for only once OBS has closed it.
//!
//! Only files count, never a guess such as "the newest take": a manifest can
//! stay planned after its batch is over, and its finished takes stay listed.
//!
//! With no capture running none of it applies: a take whose sound was never
//! finished is then a cut-short one, listed as any other.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use lock_recover::lock_or_recover;

use super::scanner::{
    ClipData, avi_is_whole, collect_image_folders, is_take_folder, stream_video_path, take_wav,
};
use super::take_cleanup::folder_key;
use super::take_length::{is_unfinished_take, take_folders, wav_seconds};
use super::take_record::block_folder_of;
use crate::patch::types::CaptureBlock;

/// How long after its stop a clip counts as still being written when nobody
/// looks at its files: HLAE's FFmpeg closes the video a moment after. Also how
/// long after its newest frame a frame sequence with no sound does, for a
/// batch whose stops aren't heard here.
const CLOSES_WITHIN: Duration = Duration::from_secs(10);

/// How many looks in a row, or seconds it stood still between slow ones, say
/// a take is done.
const STEADY_LOOKS: u32 = 2;

/// As [`STEADY_LOOKS`] for a take whose AVI isn't closed: its FFmpeg may only
/// be slow to close it. One that died leaves it open for good, so the wait
/// ends, and Render While Capturing finds the take cut short.
const OPEN_VIDEO_LOOKS: u32 = 10;

/// How long after Render While Capturing gave up on a take that never settled
/// it is let go.
const SETTLE_MARGIN: Duration = Duration::from_secs(5);

/// How far a watched clip is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Recording,
    /// Stopped, and Render While Capturing looks at its files for as long as
    /// that takes ([`WatchedBlocks::settling`]).
    Settling,
    /// Stopped, and nobody looks at its files: it counts as closed then.
    ClosesAt(Instant),
}

struct Watched {
    block: PathBuf,
    stage: Stage,
}

impl Watched {
    fn is_written_at(&self, now: Instant) -> bool {
        !matches!(self.stage, Stage::ClosesAt(at) if at <= now)
    }
}

/// The block folders the batch this Studio runs is writing: the clip it
/// records, and the ones just stopped.
#[derive(Default)]
pub struct WatchedBlocks(Mutex<Vec<Watched>>);

impl WatchedBlocks {
    pub const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    /// A new batch: what the last one left is over.
    pub fn clear(&self) {
        lock_or_recover(&self.0).clear();
    }

    pub fn started(&self, block_folder: &Path) {
        lock_or_recover(&self.0).push(Watched {
            block: block_folder.to_path_buf(),
            stage: Stage::Recording,
        });
    }

    /// The clip recording stopped at `now`, and with it one before it whose own
    /// stop was never heard.
    pub fn stopped(&self, now: Instant) {
        let mut list = lock_or_recover(&self.0);
        list.retain(|w| w.is_written_at(now));
        for watched in list.iter_mut().filter(|w| w.stage == Stage::Recording) {
            watched.stage = Stage::ClosesAt(now + CLOSES_WITHIN);
        }
    }

    /// Render While Capturing starts to look at the take in `block_folder`,
    /// which just stopped: it calls [`Self::settled`] or
    /// [`Self::never_settled`] with the same folder when it is done. Only the
    /// folder it looks at waits for that, or a stopped clip that it took for
    /// another would count as being written until the batch ends.
    pub fn settling(&self, block_folder: &Path) {
        self.restage(block_folder, Stage::Settling, |stage| {
            matches!(stage, Stage::ClosesAt(_))
        });
    }

    /// Render While Capturing gave up on the take in `block_folder` at `now`:
    /// it was still changing.
    pub fn never_settled(&self, block_folder: &Path, now: Instant) {
        let closes = Stage::ClosesAt(now + SETTLE_MARGIN);
        self.restage(block_folder, closes, |stage| stage == Stage::Settling);
    }

    /// Puts the clips in `block_folder` that are at a stage `from` picks at `to`.
    fn restage(&self, block_folder: &Path, to: Stage, from: impl Fn(Stage) -> bool) {
        let key = key_of(block_folder);
        for watched in lock_or_recover(&self.0)
            .iter_mut()
            .filter(|w| from(w.stage) && key_of(&w.block) == key)
        {
            watched.stage = to;
        }
    }

    /// The take in `block_folder` stopped changing.
    pub fn settled(&self, block_folder: &Path) {
        let key = key_of(block_folder);
        lock_or_recover(&self.0).retain(|w| key_of(&w.block) != key);
    }

    /// The block folders being written at `now`.
    pub fn at(&self, now: Instant) -> Vec<PathBuf> {
        lock_or_recover(&self.0)
            .iter()
            .filter(|w| w.is_written_at(now))
            .map(|w| w.block.clone())
            .collect()
    }
}

fn key_of(folder: &Path) -> String {
    folder_key(&folder.to_string_lossy())
}

/// The key of the block folder `take_folder` belongs to.
fn block_key(take_folder: &Path) -> String {
    key_of(block_folder_of(take_folder).unwrap_or(take_folder))
}

/// Whether this Studio hears a batch's markers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchOf {
    ThisStudio,
    /// A second window's, or one from before a restart.
    Elsewhere,
}

/// A batch that may be running, as one of its blocks sees it.
#[derive(Debug, Clone, Copy)]
struct PlannedBy {
    capture_fps: i32,
    batch_of: BatchOf,
}

/// What captures may be writing at one moment. Empty when none runs.
#[derive(Debug, Default)]
pub struct CaptureLook {
    /// The blocks [`WatchedBlocks::at`] gave, by key.
    watched: HashMap<String, PathBuf>,
    /// Every block of the batches that may be running, by key.
    planned: HashMap<String, PlannedBy>,
}

impl CaptureLook {
    /// `watched`: what the batch this Studio runs is writing.
    pub fn new(watched: Vec<PathBuf>) -> Self {
        Self {
            watched: watched.into_iter().map(|b| (key_of(&b), b)).collect(),
            ..Self::default()
        }
    }

    /// Adds a batch that may be running: `blocks` as its manifest plans them.
    pub fn add_batch(&mut self, blocks: &[CaptureBlock], capture_fps: i32, batch_of: BatchOf) {
        let planned_by = PlannedBy {
            capture_fps,
            batch_of,
        };
        self.planned
            .extend(blocks.iter().map(|b| (key_of(&b.take_folder), planned_by)));
    }

    /// Whether a capture may still be writing the take at `take_folder`.
    /// Reads its files only when a batch that may be running planned it.
    pub fn may_be_writing(&self, take_folder: &Path) -> bool {
        let key = block_key(take_folder);
        if self.watched.contains_key(&key) {
            return true;
        }
        self.planned.get(&key).is_some_and(|by| {
            is_unfinished_take(take_folder)
                || holds_unfinished_avi(take_folder)
                || (by.batch_of == BatchOf::Elsewhere
                    && !holds_sound(take_folder)
                    && got_a_frame_since(take_folder, SystemTime::now() - CLOSES_WITHIN))
        })
    }

    /// The rate the take at `take_folder` is captured at, when a batch that
    /// may be running planned it: its own file doesn't say until the batch
    /// ends (#2010).
    pub fn capture_fps(&self, take_folder: &Path) -> Option<u32> {
        let fps = self.planned.get(&block_key(take_folder))?.capture_fps;
        u32::try_from(fps).ok().filter(|&fps| fps > 0)
    }

    /// The takes this Studio's batch is writing, by `folder_key`, for a
    /// clean-up that names the takes it leaves alone. Another batch's needs no
    /// naming: clean-up takes only rendered takes, and none is listed for a
    /// render while it is written.
    pub fn watched_take_keys(&self) -> HashSet<String> {
        self.watched
            .values()
            .flat_map(|block| take_folders(block))
            .filter(|folder| is_take_folder(folder))
            .map(|take| key_of(&take))
            .collect()
    }
}

/// The stream folders of the take at `take_folder`.
fn streams_of(take_folder: &Path) -> impl Iterator<Item = PathBuf> {
    take_folders(take_folder)
        .into_iter()
        .flat_map(|folder| collect_image_folders(&folder))
}

/// Whether one of the take's streams is an AVI its writer hasn't finished:
/// HLAE closes the sound file itself, and its FFmpeg the video a moment later.
fn holds_unfinished_avi(take_folder: &Path) -> bool {
    streams_of(take_folder)
        .filter_map(|stream| stream_video_path(&stream))
        .any(|video| {
            video
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("avi"))
                && !avi_is_whole(&video)
        })
}

/// Whether the take in `block_folder`, which held the same bytes for `steady`
/// looks in a row or that many seconds, is done changing. A video still open
/// is looked at for longer, or a scan would leave out the take just handed
/// over for its render.
pub fn is_settled(block_folder: &Path, steady: u32) -> bool {
    steady >= OPEN_VIDEO_LOOKS || (steady >= STEADY_LOOKS && !holds_unfinished_avi(block_folder))
}

/// Whether one of the take's frame sequences got a frame after `since`. A
/// time ahead of this computer's clock (a network drive's) counts as old, so
/// it never hides a take. One folder listing per stream.
fn got_a_frame_since(take_folder: &Path, since: SystemTime) -> bool {
    let now = SystemTime::now();
    streams_of(take_folder)
        .filter(|stream| stream_video_path(stream).is_none())
        .filter_map(|stream| std::fs::read_dir(stream).ok())
        .flat_map(|frames| frames.flatten())
        .filter_map(|frame| frame.metadata().ok()?.modified().ok())
        .any(|written| written > since && written <= now)
}

/// Whether the take has a sound file with sound in it: for one that isn't
/// unfinished, that its recording is over.
fn holds_sound(take_folder: &Path) -> bool {
    take_wav(take_folder)
        .and_then(|wav| wav_seconds(&wav))
        .is_some_and(|secs| secs > 0.0)
}

/// Takes the clips of takes being written out of `clips` and returns how many
/// takes that was; a HUD pair counts once. `looks` holds one from before the
/// scan's walk and one from after: a clip can start or stop while it walks.
pub fn leave_out_being_written(clips: &mut Vec<ClipData>, looks: &[CaptureLook]) -> usize {
    let being_written: HashSet<String> = clips
        .iter()
        .map(|clip| clip.take_folder.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .filter(|take| looks.iter().any(|l| l.may_be_writing(Path::new(take))))
        .collect();
    clips.retain(|clip| !being_written.contains(&clip.take_folder));
    being_written.len()
}

#[cfg(test)]
#[path = "take_writing_tests.rs"]
mod tests;
