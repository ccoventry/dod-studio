//! Render While Capturing's wait for a recorded take to stop changing
//! (HLAE's FFmpeg closes the video a moment after the stop) before it is
//! handed to the Render tab (#861).

use super::folder_bytes;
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
/// (`drive_there`, #2014) it keeps waiting, counting nothing: a drive back
/// within the limit hands over a take that recorded whole.
pub(super) fn settle(
    folder: &Path,
    drive_there: impl Fn() -> bool,
    cancel: &AtomicBool,
) -> Option<u64> {
    let started = Instant::now();
    settle_with(
        || drive_there().then(|| folder_bytes(folder)),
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
