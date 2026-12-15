//! Render While Capturing's wait for a recorded take to stop changing
//! (HLAE's FFmpeg closes the video a moment after the stop) before it is
//! handed to the Render tab (#861), and whether the take it settled into is
//! whole ([`judge`]).

use super::folder_bytes;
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

/// What a settled take is: only a whole one is handed to the Render tab.
/// The others are partial: never rendered (and so never deleted) from here,
/// nor learned from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Verdict {
    Whole,
    /// OBS started recording it after its first frame (#1109).
    StartedLate,
    /// Its own files show it partial, with why (#1105, #2014).
    Partial(PartialTake),
}

/// [`Verdict`] for the settled take at `folder`, captured at `capture_fps`.
/// `started_late`: OBS said so; `drive_went`: its drive was seen gone
/// between its clip's start and its settling. The files decide first: a
/// video short of its sound or with no frames, then a sound file HLAE never
/// finished, which a drive that went and came back leaves whether or not a
/// look saw it go (#2014). Only a take they prove nothing about (OBS, AGR,
/// no sound) needs `drive_went`, and is then partial unless they show it
/// whole.
pub(super) fn judge(
    folder: &Path,
    capture_fps: i32,
    started_late: bool,
    drive_went: bool,
) -> Verdict {
    use native::hlcr::take_length::{cut_off_take, short_take, unconfirmed_take};
    if started_late {
        return Verdict::StartedLate;
    }
    short_take(folder, capture_fps)
        .or_else(|| cut_off_take(folder, capture_fps))
        .or_else(|| {
            drive_went
                .then(|| unconfirmed_take(folder, capture_fps))
                .flatten()
        })
        .map_or(Verdict::Whole, Verdict::Partial)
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
