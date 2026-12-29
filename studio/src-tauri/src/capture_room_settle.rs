//! Render While Capturing's wait for a recorded take to stop changing
//! (HLAE's FFmpeg closes the video a moment after the stop) before it is
//! handed to the Render tab (#861), whether a stop waits for it
//! ([`holds_a_stop`]), and whether the take it settled into is
//! whole ([`judge`]).

use super::{RoomBlock, folder_bytes};
use native::hlcr::take_length::PartialTake;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long a take may keep changing after `STOP_RECORD` before it is handed
/// over anyway: HLAE's FFmpeg closes the video a moment after the stop.
const SETTLE_LIMIT: Duration = Duration::from_secs(120);
/// How often a settling take is looked at.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// Waits for the take at `folder` to stop changing and returns what it
/// holds. `None` when it holds nothing, was still changing at
/// [`SETTLE_LIMIT`], or the batch was cancelled: a take that may still be
/// written is never handed over. While its drive isn't there
/// (`drive_there`, #2014) it keeps waiting, counting nothing, and says so
/// at each such look (`on_gone`): a take that settles once its drive is
/// back is what was left of it, whole only when [`judge`] can show it.
pub(super) fn settle(
    folder: &Path,
    drive_there: impl Fn() -> bool,
    on_gone: impl Fn(),
    cancel: &AtomicBool,
) -> Option<u64> {
    let started = Instant::now();
    settle_with(
        || {
            if drive_there() {
                Some(folder_bytes(folder))
            } else {
                on_gone();
                None
            }
        },
        || take_renderable(folder),
        || started.elapsed() < SETTLE_LIMIT && !cancel.load(Ordering::Relaxed),
        || std::thread::sleep(LOOK_EVERY),
    )
}

/// [`settle`]'s loop: `bytes` is one look at the take (`None`: its drive
/// isn't there), `renderable` whether the Render tab would admit it, `go_on`
/// whether to keep waiting, `wait` the pause between looks. Two looks in a
/// row with the same size after the first, and a take it admits, settle it.
pub(super) fn settle_with(
    mut bytes: impl FnMut() -> Option<u64>,
    mut renderable: impl FnMut() -> bool,
    mut go_on: impl FnMut() -> bool,
    mut wait: impl FnMut(),
) -> Option<u64> {
    let mut last = None;
    let mut steady = 0;
    while go_on() {
        match bytes() {
            // Gone: what it held before says nothing about what it holds
            // once back.
            None => {
                last = None;
                steady = 0;
            }
            Some(now) if now > 0 && Some(now) == last => {
                steady += 1;
                if steady >= 2 && renderable() {
                    return Some(now);
                }
            }
            Some(now) => {
                steady = 0;
                last = Some(now);
            }
        }
        wait();
    }
    None
}

/// Whether a take of the blocks `settling` still has to settle before the
/// batch may be stopped. One on a drive that isn't there (`there`, which
/// reads the drive: no lock is held across it) waits for the drive, not to
/// be measured, and holds up no stop (#2014): a drive gone for good would
/// hold one up as long as a take may settle.
pub(super) fn holds_a_stop(
    settling: &[usize],
    blocks: &[RoomBlock],
    there: impl Fn(&RoomBlock) -> bool,
) -> bool {
    settling
        .iter()
        .any(|&index| blocks.get(index).is_none_or(&there))
}

/// Whether the settled take at `folder`, captured at `capture_fps`, is
/// partial by its own files, and why: only a whole one is handed to the
/// Render tab (`capture_room_partial::held_back` also asks what OBS said of
/// it). `drive_went`: its drive was seen gone between its clip's start and
/// its settling. The files decide first, read once
/// (`take_length::partial_take`): a sound file HLAE never finished, which a
/// drive that went and came back leaves whether or not a look saw it go
/// (#2014), then a video short of its sound (or of `plan`, the batch's
/// plan for the block, for a take with no sound, #2300) or with no frames;
/// an AGR take's sound is judged so too, before the batch's end moves it.
/// Only a take they prove nothing about (OBS, no sound) needs
/// `drive_went`, and is then partial unless they show it whole.
pub(super) fn judge(
    folder: &Path,
    capture_fps: i32,
    plan: Option<&native::hlcr::take_plan::TakePlan>,
    drive_went: bool,
) -> Option<PartialTake> {
    native::hlcr::take_length::partial_take(folder, capture_fps, plan, drive_went)
}

/// HLAE writes the take into a numbered folder inside the block's.
fn take_renderable(folder: &Path) -> bool {
    native::hlcr::scanner::is_renderable_take(folder)
        || std::fs::read_dir(folder)
            .map(|entries| {
                entries
                    .flatten()
                    .any(|e| native::hlcr::scanner::is_renderable_take(&e.path()))
            })
            .unwrap_or(false)
}

#[cfg(test)]
#[path = "capture_room_settle_tests.rs"]
mod tests;
