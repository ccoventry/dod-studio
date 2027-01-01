//! Render While Capturing's room check after a clip starts (#861, #1614):
//! is there room for the clip after it? It runs on a worker thread of its
//! own, never the engine-event thread, since it walks the drive's recorded
//! takes. One worker at a time: clips that start while it measures are
//! checked together at the newest boundary, so walks never pile up on one
//! drive. What it reads and does sits behind [`StartEnv`], so tests run it
//! without the app.

use super::watch::{Check, OtherDrive, WatchStart};
use super::{HoldStart, State};
use lock_recover::lock_or_recover;
use native::hlcr::capture_room::RoomDecision;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

/// What the worker reads and does. Block indexes are the batch's, from 0.
pub(super) trait StartEnv {
    fn state(&self) -> &Mutex<State>;
    /// The batch was cancelled.
    fn cancel(&self) -> &AtomicBool;
    /// How many blocks the batch has.
    fn block_count(&self) -> usize;
    /// Measures the boundary before block `next`, with block `next - 1`
    /// recording; `None` when the drive can't be read or no block is left.
    /// Takes the state lock only briefly (`room_check::measure_room`). A
    /// clip that can never fit its drive, or whose drive can't be read, may
    /// be sent to another capture drive on the way: this re-points its link
    /// and rewrites the manifest file (#1489, `route::Router::check`).
    fn measure(&self, next: usize) -> Option<Check>;
    /// Called with the state lock held, as the hold begins for block `at`:
    /// raises the hold and puts the renders on that drive first, or on
    /// `waiting_on`, another drive the hold waits for (#1489). Reads no
    /// drive (#1614).
    fn raise_hold(&self, at: usize, waiting_on: Option<&OtherDrive>);
    /// The hold began where it was measured, before block `next`: what it
    /// needs.
    fn send_holding(&self, next: usize, check: &Check);
    /// The check for block `from`'s boundary wanted a hold, but the blocks in
    /// `slipped` started while it measured; the hold landed before block
    /// `at` (past the last block: nothing was left to hold for).
    fn send_slipped(&self, from: usize, slipped: &[usize], at: usize, check: &Check);
    /// Starts the hold's watcher.
    fn start_watch(&self, start: WatchStart);
}

/// The worker: checks the boundary after the newest clip that started, and
/// holds the batch there when the clip after it would not fit, until no
/// newer clip waits for a check, a hold is on, or the batch ends.
pub(super) fn run_checks(env: &impl StartEnv) {
    loop {
        let Some(next) = lock_or_recover(env.state()).next_check(env.cancel()) else {
            return;
        };
        let Some(check) = env.measure(next) else {
            continue;
        };
        if check.decision == RoomDecision::Continue {
            continue;
        }
        let start = {
            let mut state = lock_or_recover(env.state());
            let start = state.begin_hold(next, env.block_count(), env.cancel());
            if let HoldStart::Begun { at, .. } = start {
                // A hold that landed further on waits for another clip.
                env.raise_hold(at, check.waiting_on.as_ref().filter(|_| at == next));
            }
            start
        };
        send_start(env, next, &check, start);
    }
}

/// Says how the hold the check for block `next`'s boundary wanted began, and
/// starts its watcher.
fn send_start(env: &impl StartEnv, next: usize, check: &Check, start: HoldStart) {
    match start {
        HoldStart::Begun { at, slipped } if slipped.is_empty() => {
            env.send_holding(at, check);
            env.start_watch(WatchStart {
                next: at,
                announced: true,
                waiting_on: check.waiting_on.clone(),
            });
        }
        HoldStart::Begun { at, slipped } => {
            env.send_slipped(next, &slipped, at, check);
            env.start_watch(WatchStart {
                next: at,
                announced: false,
                waiting_on: None,
            });
        }
        HoldStart::NothingLeft { slipped } => {
            env.send_slipped(next, &slipped, env.block_count(), check);
        }
        HoldStart::Over => {}
    }
}

#[cfg(test)]
#[path = "capture_room_start_tests.rs"]
mod tests;
