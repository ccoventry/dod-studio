//! Which takes a capture may still be writing, so Scan for Takes leaves them
//! out and take clean-up never deletes them. A take holds its first frame and
//! its `sound.wav` from its first moment, so by its shape alone it is as
//! renderable while the game records it as it is when done.
//!
//! Three things tell, together a [`CaptureLook`]:
//!
//! - The batch this Studio runs says which clip it records
//!   ([`WatchedBlocks`], from its `START_RECORD` and `STOP_RECORD`), whatever
//!   the capture mode, and until the clip's files are closed after the stop.
//! - A take of a batch that may be running whose sound file was never
//!   finished ([`is_unfinished_take`]).
//! - A batch nobody here watches (a second Studio window's, or one a restart
//!   left running, #545): the newest take it has on disk, unless its sound
//!   says it is done. That covers a take with no wav (OBS, sound export off).
//!
//! With no capture running none of it applies: a take whose sound was never
//! finished is then a cut-short one, listed as any other.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use lock_recover::lock_or_recover;

use super::scanner::{ClipData, is_renderable_take, is_take_folder, take_wav};
use super::take_cleanup::folder_key;
use super::take_length::{is_unfinished_take, take_folders, wav_seconds};
use super::take_record::block_folder_of;
use crate::capture_engine::clip_verdict::recording_order;
use crate::patch::types::CaptureBlock;

/// How long after its stop a clip counts as still being written when nobody
/// looks at its files: HLAE's FFmpeg closes the video a moment after.
const CLOSES_WITHIN: Duration = Duration::from_secs(10);

/// The same when Render While Capturing looks at them and says when they are
/// done ([`WatchedBlocks::settled`]): just past the two minutes it looks for.
const SETTLES_WITHIN: Duration = Duration::from_secs(125);

/// Who notices that a stopped clip's files are closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClosedBy {
    /// Nobody: it counts as closed after [`CLOSES_WITHIN`].
    Time,
    /// Render While Capturing, which calls [`WatchedBlocks::settled`].
    Settling,
}

struct Watched {
    block: PathBuf,
    /// `None` while it records, then when it counts as closed.
    closed_at: Option<Instant>,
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
            closed_at: None,
        });
    }

    /// The clip recording stopped at `now`.
    pub fn stopped(&self, closed_by: ClosedBy, now: Instant) {
        let closes_in = match closed_by {
            ClosedBy::Time => CLOSES_WITHIN,
            ClosedBy::Settling => SETTLES_WITHIN,
        };
        let mut list = lock_or_recover(&self.0);
        list.retain(|w| w.closed_at.is_none_or(|at| at > now));
        for watched in list.iter_mut().filter(|w| w.closed_at.is_none()) {
            watched.closed_at = Some(now + closes_in);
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
            .filter(|w| w.closed_at.is_none_or(|at| at > now))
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

/// What captures may be writing at one moment. Empty when none runs.
#[derive(Debug, Default)]
pub struct CaptureLook {
    /// The blocks [`WatchedBlocks::at`] gave, by key.
    watched: HashMap<String, PathBuf>,
    /// Every block of the batches that may be running, with the rate its
    /// batch captures at.
    planned: HashMap<String, i32>,
    /// The newest take's block of each batch [`BatchOf::Elsewhere`], by key.
    newest: HashMap<String, PathBuf>,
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
        self.planned
            .extend(blocks.iter().map(|b| (key_of(&b.take_folder), capture_fps)));
        if batch_of == BatchOf::Elsewhere {
            let newest = recording_order(blocks)
                .into_iter()
                .rev()
                .map(|i| &blocks[i].take_folder)
                .find(|folder| is_renderable_take(folder));
            self.newest
                .extend(newest.map(|folder| (key_of(folder), folder.clone())));
        }
    }

    /// Whether a capture may still be writing the take at `take_folder`.
    /// Reads its sound file's header only when a capture may be running.
    pub fn may_be_writing(&self, take_folder: &Path) -> bool {
        let key = block_key(take_folder);
        self.watched.contains_key(&key)
            || (self.planned.contains_key(&key) && is_unfinished_take(take_folder))
            || (self.newest.contains_key(&key) && !holds_sound(take_folder))
    }

    /// The rate the take at `take_folder` is captured at, when a batch that
    /// may be running planned it: its own file doesn't say until the batch
    /// ends (#2010).
    pub fn capture_fps(&self, take_folder: &Path) -> Option<u32> {
        let fps = *self.planned.get(&block_key(take_folder))?;
        u32::try_from(fps).ok().filter(|&fps| fps > 0)
    }

    /// The takes being written that their own files can't tell, by
    /// `folder_key`, for a clean-up that names the takes it leaves alone.
    pub fn take_keys(&self) -> HashSet<String> {
        self.watched
            .values()
            .chain(self.newest.values())
            .flat_map(|block| take_folders(block))
            .filter(|folder| is_take_folder(folder) && self.may_be_writing(folder))
            .map(|take| key_of(&take))
            .collect()
    }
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
