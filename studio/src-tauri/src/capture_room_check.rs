//! Render While Capturing's room check (#861): what the drive before a clip
//! boundary has free, and what the batch's recorded takes there will free
//! once rendered, as `capture_room::decide` weighs them.
//!
//! The takes are walked with the batch's state unlocked (#1614). The capture
//! event loop's `clip_started`, `clip_recorded`, `game_held` and
//! `clip_started_late` take the same lock, and a walk of image-sequence takes
//! (thousands of files each) on a slow drive held them up behind it, so clip
//! boundaries were handled late. What the walk needs is copied out under the
//! lock, and only what it found about finished renders goes back in.

use super::kept::{Counted, KeptTake, Wanted, count_kept};
use super::watch::Check;
use super::{GONE_BELOW_BYTES, RoomBlock, State, TakeFacts, clip_estimate, pending_take};
use crate::render_manager::TakeRender;
use lock_recover::lock_or_recover;
use native::hlcr::capture_room::{PendingTake, RoomDecision, RoomInputs, decide, resume_bytes};
use native::hlcr::take_cleanup::{AfterFinish, CleanupPolicy};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What a room check reads from the drive and the app; none of it is read
/// with the state locked.
pub(super) trait RoomDrive {
    /// Free bytes on the drive of the block at `folder`; `None`: unreadable.
    fn free_bytes(&self, folder: &Path) -> Option<u64>;
    /// What a capture keeps free on that drive.
    fn headroom_bytes(&self, folder: &Path) -> u64;
    /// What take cleanup does with a take once its clip is finished.
    fn policy(&self) -> CleanupPolicy;
    /// An export folder is on `volume`.
    fn exports_on(&self, volume: &str) -> bool;
    /// What the exports running now have claimed on `volume`: room a clip
    /// sent there from another drive would compete for (#1489).
    fn exports_reserved_on(&self, volume: &str) -> u64;
    /// What the take at `folder` holds on disk: a walk of every file in it.
    fn take_bytes(&self, folder: &Path) -> u64;
    /// The take's rows in the Render tab.
    fn renders_under(&self, folder: &Path) -> Vec<TakeRender>;
    /// Take cleanup is deleting it now.
    fn deleting_under(&self, folder: &Path) -> bool;
    /// The finished takes in the Destinations folders, of any batch, that
    /// clean-up may delete when a job needs their room: a walk of them all.
    fn kept_takes(&self) -> Vec<KeptTake>;
    /// What deleting the take at `folder` frees; `None` when clean-up would
    /// refuse to.
    fn deletion_bytes(&self, folder: &Path) -> Option<u64>;
    /// `block`'s capture drive is there for its take: not unplugged, not
    /// another volume on its letter, its folder link not leading nowhere
    /// (#2014, `drive::clip_drive_there`). A drive can be there with its
    /// free space unknown ([`free_bytes`] `None`), as a network share or a
    /// `subst` letter is.
    ///
    /// [`free_bytes`]: RoomDrive::free_bytes
    fn drive_is_there(&self, block: &RoomBlock) -> bool;
}

/// The clip recording now, or just recorded with its take not settled yet:
/// what it does to the drive it records to.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct RecordingClip {
    /// Its block.
    pub index: usize,
    pub volume: String,
    /// Its take's folder there.
    pub folder: PathBuf,
    /// What it still writes there.
    pub still_writes: u64,
}

impl RecordingClip {
    /// What it still writes to `volume`.
    fn still_writes_to(&self, volume: &str) -> u64 {
        if self.volume == volume {
            self.still_writes
        } else {
            0
        }
    }
}

/// Whether a check that can't fit the clip also counts the finished takes
/// clean-up keeps until their room is needed ([`count_kept`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum KeptRoom {
    Count,
    /// Finding them can take seconds: not before the hold is up.
    LeaveOut,
}

/// The clip boundary a check measures.
#[derive(Debug, Clone, Copy)]
pub(super) struct Boundary<'a> {
    /// The block after it.
    pub next: usize,
    /// The clip recording before it, if any.
    pub recording: Option<&'a RecordingClip>,
    pub kept: KeptRoom,
}

/// What a check copies out of the state before it walks the drive.
struct Snapshot {
    next_clip_bytes: u64,
    output_ratio: Option<f64>,
    /// The recorded takes on the drive checked, with when each was handed to
    /// the Render tab.
    takes: Vec<(usize, Option<Instant>)>,
}

impl Snapshot {
    /// `None` after the last block. Leaves out block `recording`, whose take
    /// the caller counts itself: it can settle between the caller's read of
    /// the state and this one, and would then count twice.
    fn of(
        state: &State,
        blocks: &[RoomBlock],
        next: usize,
        recording: Option<usize>,
    ) -> Option<Self> {
        let block = blocks.get(next)?;
        let takes = state
            .recorded
            .iter()
            .filter(|&&(index, _)| {
                Some(index) != recording
                    && blocks.get(index).is_some_and(|b| b.volume == block.volume)
            })
            .map(|&(index, _)| (index, state.handed_over.get(&index).copied()))
            .collect();
        Some(Self {
            next_clip_bytes: clip_estimate(&state.sizes, block),
            output_ratio: state.ratio.get(),
            takes,
        })
    }
}

/// One recorded take as the walk found it.
struct Measured {
    index: usize,
    handed_over: Option<Instant>,
    raw_bytes: u64,
    renders: Vec<TakeRender>,
    deleting: bool,
}

impl Measured {
    fn all_finished(&self) -> bool {
        !self.renders.is_empty() && self.renders.iter().all(|r| r.status == "Finished")
    }
}

/// `capture_room`'s answers for the takes counted.
struct Weighed {
    decision: RoomDecision,
    resume_bytes: u64,
    needed_bytes: u64,
    reclaimable_bytes: u64,
}

impl State {
    /// Notes when each measured take's renders were first seen all finished
    /// (`finished_seen`), and forgets it when a retry queued one again;
    /// returns how long each has been seen so, in `takes`' order. Takes
    /// recorded while the walk ran are left alone: the next look counts them.
    fn note_finished(&mut self, takes: &[(usize, bool)]) -> Vec<Option<Duration>> {
        takes
            .iter()
            .map(|&(index, all_finished)| {
                if all_finished {
                    let seen = *self.finished_seen.entry(index).or_insert_with(Instant::now);
                    Some(seen.elapsed())
                } else {
                    self.finished_seen.remove(&index);
                    None
                }
            })
            .collect()
    }
}

/// The decision for `boundary`, with what its recording clip still writes to
/// the next clip's drive to come. `None` after the last block, or when the
/// drive's free space can't be read. A clip with no figure at all
/// (`ClipFigure::Unknown`) is still checked, for the headroom alone.
///
/// With "Only when space is needed", a clip the recorded takes leave short is
/// decided again with every finished take clean-up would delete there
/// counted, unless `boundary.kept` leaves them out. They count for the
/// decision only: the hold resumes at, and asks clean-up for, the clip's own
/// need, so no finished take goes for a clip to spare (#1489).
///
/// Measuring notes what it found about finished renders (`finished_seen`),
/// which the next measure counts from. Locks `state` twice, briefly: to copy
/// out what the walk needs, and to note that. The batch may move on in
/// between (a clip starts, a take settles); the caller that acts on the
/// decision re-checks under the lock (`State::begin_hold`, `State::end_watch`).
pub(super) fn measure_room(
    state: &Mutex<State>,
    blocks: &[RoomBlock],
    boundary: Boundary,
    drive: &impl RoomDrive,
) -> Option<Check> {
    let Boundary {
        next,
        recording,
        kept,
    } = boundary;
    let snapshot = Snapshot::of(
        &lock_or_recover(state),
        blocks,
        next,
        recording.map(|r| r.index),
    )?;
    let block = &blocks[next];
    let writing_bytes = recording.map_or(0, |r| r.still_writes_to(&block.volume));
    let free_bytes = drive.free_bytes(&block.folder)?;
    let policy = drive.policy();
    let deletes = policy.after_finish == AfterFinish::Delete;
    let exports_here = drive.exports_on(&block.volume);
    let measured: Vec<Measured> = snapshot
        .takes
        .iter()
        .filter_map(|&(index, handed_over)| {
            let folder = &blocks.get(index)?.folder;
            // Measured now: a deleted take leaves its block folder with only
            // the render history in it.
            let raw_bytes = drive.take_bytes(folder);
            if raw_bytes < GONE_BELOW_BYTES {
                return None;
            }
            Some(Measured {
                index,
                handed_over,
                raw_bytes,
                renders: drive.renders_under(folder),
                deleting: drive.deleting_under(folder),
            })
        })
        .collect();
    let finished: Vec<(usize, bool)> = measured
        .iter()
        .map(|m| (m.index, m.all_finished()))
        .collect();
    let (since_finished, stuck) = {
        let mut state = lock_or_recover(state);
        let stuck: Vec<bool> = measured
            .iter()
            .map(|m| policy.makes_room() && state.kept.stuck_under(&blocks[m.index].folder))
            .collect();
        (state.note_finished(&finished), stuck)
    };
    let mut counted: Vec<Counted> = measured
        .iter()
        .zip(since_finished)
        .zip(stuck)
        .map(|((take, since_finished), stuck)| Counted {
            block: blocks[take.index].folder.clone(),
            take: pending_take(&TakeFacts {
                raw_bytes: take.raw_bytes,
                renders: &take.renders,
                volume: &block.volume,
                exports_here,
                deletes,
                since_handover: take.handed_over.map(|at| at.elapsed()),
                // Only clean-up deletes it, and it keeps failing to: it counts
                // as one finished long ago.
                since_finished: since_finished.map(|d| if stuck { Duration::MAX } else { d }),
                deleting: take.deleting,
            }),
        })
        .collect();
    // Before the kept takes are counted, which are all finished ones.
    let render_awaited = measured.iter().zip(&counted).any(|(take, counted)| {
        take.deleting || (counted.take.render_coming && !take.all_finished())
    });
    let headroom_bytes = drive.headroom_bytes(&block.folder);
    let weigh = |counted: &[Counted]| {
        let pending: Vec<PendingTake> = counted.iter().map(|c| c.take.clone()).collect();
        let inputs = RoomInputs {
            free_bytes,
            headroom_bytes,
            writing_bytes,
            next_clip_bytes: snapshot.next_clip_bytes,
            pending: &pending,
            output_ratio: snapshot.output_ratio,
        };
        Weighed {
            decision: decide(&inputs),
            resume_bytes: resume_bytes(&inputs),
            needed_bytes: inputs.needed_bytes(),
            reclaimable_bytes: inputs.reclaimable().0,
        }
    };
    let mut weighed = weigh(&counted);
    let mut kept_uncounted = false;
    if let RoomDecision::CannotFit { short_bytes } = weighed.decision
        && policy.makes_room()
    {
        match kept {
            KeptRoom::LeaveOut => kept_uncounted = true,
            KeptRoom::Count => {
                let wanted = Wanted {
                    volume: &block.volume,
                    bytes: short_bytes,
                };
                count_kept(state, wanted, &mut counted, drive);
                weighed = Weighed {
                    resume_bytes: weighed.resume_bytes,
                    ..weigh(&counted)
                };
            }
        }
    }
    Some(Check {
        decision: weighed.decision,
        resume_bytes: weighed.resume_bytes,
        needed_bytes: weighed.needed_bytes,
        reclaimable_bytes: weighed.reclaimable_bytes,
        free_bytes,
        next_clip_bytes: snapshot.next_clip_bytes,
        writing_bytes,
        finished_takes: finished.iter().filter(|&&(_, all)| all).count(),
        render_awaited,
        waiting_on: None,
        kept_uncounted,
    })
}

#[cfg(test)]
#[path = "capture_room_check_tests.rs"]
mod tests;
