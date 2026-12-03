//! Render While Capturing's hold watcher (#861, #1497): while a batch holds
//! before a clip, it looks at the clip's drive every second and lets the
//! batch go, stops it, or keeps waiting. The decisions live here; what they
//! read and do (the drive, the Render tab, the game's hold) sits behind
//! [`WatchEnv`], so tests run the loop without a game, a drive or the app
//! (#1613).

use native::hlcr::capture_room::{RoomDecision, StopDebounce, hold_seconds};
use std::time::{Duration, Instant};

/// A hold with nothing queued or rendering this long can't end on its own.
pub(super) const IDLE_HOLD_LIMIT: Duration = Duration::from_secs(60);

/// One look at the drive before a clip boundary.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Check {
    pub decision: RoomDecision,
    pub resume: bool,
    pub needed: u64,
    pub free: u64,
    pub next_bytes: u64,
    pub writing: u64,
}

/// What one look of the watcher found.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Look {
    /// The game said it is holding.
    pub held: bool,
    /// A recorded take hasn't settled: its size isn't learned yet, so no
    /// hold gives up while one is.
    pub settling: bool,
    /// `None`: the drive can't be read, or no clip is left to hold for.
    pub check: Option<Check>,
}

/// Why a hold that can't end on its own stops the batch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Stuck {
    /// Every pending take rendered and deleted would still leave the clip
    /// this short.
    CannotFit { short_bytes: u64 },
    /// Nothing has been queued or rendering for [`IDLE_HOLD_LIMIT`], with
    /// the clip this short.
    Idle { short_bytes: u64 },
}

/// What the watcher reads and does. Block indexes are the batch's, from 0.
pub(super) trait WatchEnv {
    fn now(&self) -> Instant;
    /// Waits until the next look.
    fn pause(&self);
    /// The batch was cancelled, or its hold lifted elsewhere.
    fn is_over(&self) -> bool;
    /// The block the hold waits to have room for; `None` ends the watch.
    fn watching(&self) -> Option<usize>;
    /// A clip started meanwhile and moved the watch from block `from` on to
    /// block `next`. `last` is the last look at `from`'s boundary, if any:
    /// what the clip that started had to record with, against what the hold
    /// waited for (#1613).
    fn send_moved(&self, from: usize, next: usize, last: Option<&Check>);
    /// Measures the drive for block `next` (and learns from finished
    /// renders on the way).
    fn look(&self, next: usize) -> Look;
    /// The clip is short of room: frees space on its drive when take
    /// cleanup waits for need to delete.
    fn make_room(&self, next: usize, check: &Check);
    /// Ends the watch on block `next` and lifts the hold; false when a clip
    /// started meanwhile and moved the watch on, and nothing changed.
    fn release(&self, next: usize) -> bool;
    fn has_pending_renders(&self) -> bool;
    /// The hold on block `next` ended with `free_bytes` free after `waited`.
    fn send_going_on(&self, next: usize, free_bytes: u64, waited: Duration);
    /// Cancels the batch before block `next`, saying why.
    fn stop_batch(&self, next: usize, why: Stuck);
    fn send_status(&self, held: bool, short_bytes: u64, eta_secs: Option<f64>);
    /// The watch ends with the hold still on (cancelled, stopped here, or
    /// the batch finished): forgets the watch and the drive renders favour.
    fn end_unreleased(&self);
    /// Clears the hold line in the frontend.
    fn send_cleared(&self);
}

/// What the watch has measured for the block it waits on; starts over when
/// the watch moves to another block, maybe on another drive.
#[derive(Default)]
struct Measured {
    idle_since: Option<Instant>,
    cannot_fit: StopDebounce,
    first_free: Option<(Instant, u64)>,
    /// The last look that could measure the drive.
    last_check: Option<Check>,
}

/// Watches a held batch until it may go on, has to stop, or ends. Waits for
/// the block [`WatchEnv::watching`] names, read at every look: a clip that
/// starts meanwhile moves it on.
pub(super) fn run_watch(env: &impl WatchEnv) {
    let started = env.now();
    let mut measured = Measured::default();
    let mut watched: Option<usize> = None;
    let mut released = false;
    loop {
        if env.is_over() {
            break;
        }
        let Some(next) = env.watching() else {
            break;
        };
        if watched != Some(next) {
            if let Some(from) = watched {
                env.send_moved(from, next, measured.last_check.as_ref());
                measured = Measured::default();
            }
            watched = Some(next);
        }
        let look = env.look(next);
        let Some(check) = look.check else {
            // Can't read the drive, or the clip recording is the last:
            // don't hold on a guess.
            if env.release(next) {
                released = true;
                break;
            }
            continue;
        };
        measured.last_check = Some(check.clone());
        let free = check.free;
        let (at, free0) = *measured.first_free.get_or_insert((env.now(), free));
        let rate = (free > free0)
            .then(|| (free - free0) as f64 / env.now().duration_since(at).as_secs_f64().max(1.0));
        let short = check.needed.saturating_sub(free);

        if short > 0 {
            env.make_room(next, &check);
        }

        if check.resume {
            if !env.release(next) {
                continue;
            }
            env.send_going_on(next, free, env.now().duration_since(started));
            released = true;
            break;
        }
        let renders = env.has_pending_renders();
        measured.idle_since = if renders {
            None
        } else {
            measured.idle_since.or(Some(env.now()))
        };
        // "Can't fit" must last (`STOP_DEBOUNCE`): a take between losing
        // its rows and its files, or a render that just errored, can say so
        // for a moment.
        let now = env.now();
        let may_give_up = look.held && !look.settling;
        let gave_up = measured.cannot_fit.should_stop(
            may_give_up && matches!(check.decision, RoomDecision::CannotFit { .. }),
            free,
            now,
        );
        let idle = measured
            .idle_since
            .is_some_and(|t| now.duration_since(t) >= IDLE_HOLD_LIMIT);
        if may_give_up && (gave_up || idle) {
            let why = match check.decision {
                RoomDecision::CannotFit { short_bytes } => Stuck::CannotFit { short_bytes },
                _ => Stuck::Idle { short_bytes: short },
            };
            env.stop_batch(next, why);
            break;
        }
        env.send_status(look.held, short, hold_seconds(short, rate));
        env.pause();
    }
    if !released {
        env.end_unreleased();
    }
    env.send_cleared();
}

#[cfg(test)]
#[path = "capture_room_watch_tests.rs"]
mod tests;
