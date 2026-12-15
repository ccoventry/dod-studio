//! Render While Capturing's room check after a clip starts (#861, #1614):
//! is there room for the clip after it? It runs on a worker thread of its
//! own, never the engine-event thread, since it walks the drive's recorded
//! takes. One worker at a time: clips that start while it measures are
//! checked together at the newest boundary, so walks never pile up on one
//! drive. What it reads and does sits behind [`StartEnv`], so tests run it
//! without the app.
//!
//! Until a clip starts, a worker keeps looking at its capture drive (#2014):
//! from the check as the clip before starts, from the batch's start for
//! clip 1, and from the end of a hold on it. One unplugged meanwhile is
//! caught before the clip records into nothing, and the boundary is checked
//! again, which sends the clip to another capture drive or holds the batch
//! before it.

use super::watch::{Check, OtherDrive, WatchStart};
use super::{HoldStart, NextCheck, State};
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
    /// `waiting_on`, another drive the hold waits for (#1489); on none when
    /// it holds for that drive to come back (`drive_gone`, #2014). Reads no
    /// drive (#1614).
    fn raise_hold(&self, at: usize, waiting_on: Option<&OtherDrive>, drive_gone: bool);
    /// The hold began where it was measured, before block `next`: what it
    /// needs (`None`: the clip's drive can't be read, and no other capture
    /// drive can take it, #2014).
    fn send_holding(&self, next: usize, check: Option<&Check>);
    /// The check for block `from`'s boundary wanted a hold, but the blocks in
    /// `slipped` started while it measured; the hold landed before block
    /// `at` (past the last block: nothing was left to hold for). `check` as
    /// for [`StartEnv::send_holding`].
    fn send_slipped(&self, from: usize, slipped: &[usize], at: usize, check: Option<&Check>);
    /// Starts the hold's watcher.
    fn start_watch(&self, start: WatchStart);
    /// Waits until the next look at a clip's drive ([`watch_drive`]), or
    /// less when a clip starts or the batch ends meanwhile.
    fn wait_for_drive_look(&self);
    /// Block `next`'s capture drive is there (a drive letter that was
    /// unplugged, or a share that went, is not; one whose free space is only
    /// unknown is). Reads the drive with no lock held, so it may wait on a
    /// drive that is asleep.
    fn drive_is_there(&self, next: usize) -> bool;
    /// A look found the next clip's drive gone while the clip before may
    /// still record (#2014): notes that clip as written while its drive went
    /// when its own drive is gone too, so its take is judged so even if the
    /// drive is back before it stops. Reads that drive with no lock held.
    fn note_drive_gone(&self);
    /// Drops the cached free space of every drive, so the check after a
    /// drive went reads them all as they are now.
    fn forget_free_space(&self);
}

/// The worker: checks the boundary after the newest clip that started, and
/// holds the batch there when the clip after it would not fit, until no
/// newer clip waits for a check, a hold is on, or the batch ends. While the
/// clip after it is still to start, it watches that clip's drive
/// ([`watch_drive`]).
pub(super) fn run_checks(env: &impl StartEnv) {
    loop {
        // Bound first: a guard in the `match` would stay locked through the
        // check and the drive watch, which lock the state themselves.
        let next = lock_or_recover(env.state()).next_check(env.cancel());
        match next {
            Some(NextCheck::Check(next)) => {
                check_and_hold(env, next);
                watch_drive(env, next);
            }
            Some(NextCheck::Watch(next)) => watch_drive(env, next),
            None => return,
        }
    }
}

/// A worker that starts by watching block `next`'s drive, with no check
/// first: clip 1's from the batch's start, or a clip's whose hold just ended
/// (#2014); then it runs as [`run_checks`]. The caller set
/// `State::checking`.
pub(super) fn watch_then_check(env: &impl StartEnv, next: usize) {
    watch_drive(env, next);
    run_checks(env);
}

/// What a hold's watcher thread does once its watch ends: a hold let go with
/// its clip still to start hands that clip's drive watch on (#2014). This
/// thread takes it when no worker runs (`State::claim_drive_watch`); a
/// worker still running takes it on its way out.
pub(super) fn after_watch(env: &impl StartEnv) {
    let claimed = lock_or_recover(env.state()).claim_drive_watch();
    if let Some(next) = claimed {
        watch_then_check(env, next);
    }
}

/// Measures the boundary before block `next` and holds the batch there when
/// the clip can't go on: until it has room, or, when its drive isn't there
/// and no other capture drive took it, until that drive is back (#2014).
/// Going on then would record the clip into nothing. A drive that is there
/// with its free space unknown (a share, a `subst` letter) goes on unheld:
/// no hold on a guess (#1613).
fn check_and_hold(env: &impl StartEnv, next: usize) {
    let check = match env.measure(next) {
        Some(check) if check.decision == RoomDecision::Continue => return,
        Some(check) => Some(check),
        None if next < env.block_count() && !env.drive_is_there(next) => {
            env.note_drive_gone();
            None
        }
        None => return,
    };
    let check = check.as_ref();
    let waiting_on = check.and_then(|c| c.waiting_on.as_ref());
    let start = {
        let mut state = lock_or_recover(env.state());
        let start = state.begin_hold(next, env.block_count(), env.cancel());
        if let HoldStart::Begun { at, .. } = start {
            // A hold that landed further on waits for another clip.
            let here = at == next;
            env.raise_hold(at, waiting_on.filter(|_| here), check.is_none() && here);
        }
        start
    };
    send_start(env, next, check, start);
}

/// Looks at block `next`'s capture drive once per
/// [`StartEnv::wait_for_drive_look`] while its clip is still to start and
/// nothing else has taken over the boundary (`State::watches_drive`): a newer
/// clip to check, a hold, the batch's end. A drive that has gone gets the
/// boundary checked again (#2014): the check sends the clip to another
/// capture drive, or holds the batch before it, instead of letting it record
/// into nothing. A clip sent elsewhere is watched on its new drive.
fn watch_drive(env: &impl StartEnv, next: usize) {
    let watches =
        || lock_or_recover(env.state()).watches_drive(next, env.block_count(), env.cancel());
    while watches() {
        env.wait_for_drive_look();
        if !watches() || env.drive_is_there(next) {
            continue;
        }
        env.note_drive_gone();
        env.forget_free_space();
        check_and_hold(env, next);
    }
}

/// Says how the hold the check for block `next`'s boundary wanted began, and
/// starts its watcher. `check`: what the hold needs; `None` when it waits
/// for the clip's drive to be readable again.
fn send_start(env: &impl StartEnv, next: usize, check: Option<&Check>, start: HoldStart) {
    match start {
        HoldStart::Begun { at, slipped } if slipped.is_empty() => {
            env.send_holding(at, check);
            env.start_watch(WatchStart {
                next: at,
                announced: true,
                waiting_on: check.and_then(|c| c.waiting_on.clone()),
                drive_gone: check.is_none(),
            });
        }
        HoldStart::Begun { at, slipped } => {
            env.send_slipped(next, &slipped, at, check);
            env.start_watch(WatchStart {
                next: at,
                announced: false,
                waiting_on: None,
                drive_gone: false,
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
