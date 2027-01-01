//! How much of the hull's 18-unit origin step the watched player's drawn
//! origin shows (issues #1144, #1791, #1792).
//!
//! A crouch on the ground lowers the replicated origin 18 units between two
//! snapshots, and the engine draws the player part way between them for one
//! snapshot's length, `ex_interp` later. The crouch ease
//! ([`super::crouch`]) needs that part, to take it out of the camera.
//!
//! The height alone can't give it: on a slope, on stairs or in a crouch
//! tapped and let go, the same height is drawn in more than one place. So
//! this does what the engine does. It keeps the player's snapshots as the
//! engine's position history has them (`cl_entity_t::ph`, on
//! `curstate.animtime`'s clock), each with how much of the step it stands
//! for (0 standing, [`super::crouch::HULL_STEP`] crouched), finds the two
//! the engine is drawing between, and goes the same part of the way between
//! their two values.
//!
//! Which two is worked out from the drawn origin ([`super::history`]). Where
//! two pairs fit equally well, both show the same part of the step unless the
//! player was moving straight up or down as well.

use super::crouch::HULL_STEP;
use super::history::{Entry, between};

/// Snapshots kept at most: about 100 a second at an `ex_interp` of up to 1 s
/// (`ds_demo_ex_interp_max`), as `super::prone_pitch`.
const KEPT: usize = 128;
/// Kept snapshots this much older than the draw time are dropped (the
/// newest one at or before it always stays, to interpolate from).
const KEEP_BEHIND_SECONDS: f64 = 0.1;
/// `CL_UpdatePositions` pushes no entry for an animtime within this of the
/// last one's.
const SAME_TIME_SECONDS: f64 = 0.001;
#[derive(Clone, Copy, Debug)]
struct Kept {
    time: f64,
    origin: [f32; 3],
    /// How much of the hull's step this origin has in it.
    shown: f32,
}

const UNUSED: Kept = Kept {
    time: 0.0,
    origin: [0.0; 3],
    shown: 0.0,
};

#[derive(Debug)]
pub(crate) struct HullShown {
    /// Oldest first; the first `count` are in use.
    kept: [Kept; KEPT],
    count: usize,
    /// What the newest snapshot stands for: 0 standing, [`HULL_STEP`]
    /// crouched. Kept apart from its entry, which the engine doesn't push
    /// when the animtime did not change.
    newest: f32,
}

impl HullShown {
    pub(crate) const fn new() -> Self {
        Self {
            kept: [UNUSED; KEPT],
            count: 0,
            newest: 0.0,
        }
    }

    /// Forgets every entry: a new player, a seek or a teleport.
    pub(crate) fn clear(&mut self) {
        self.count = 0;
    }

    /// The step is over, wherever the drawn origin is: every entry kept
    /// stands for `small_hull`.
    pub(crate) fn settle(&mut self, small_hull: bool) {
        self.newest = step_of(small_hull);
        for kept in &mut self.kept[..self.count] {
            kept.shown = self.newest;
        }
    }

    /// The next snapshot, in the hull it was sent in. A flip in the air
    /// calls [`Self::settle`] first, so it has no step to cross.
    pub(crate) fn push(&mut self, entry: Entry, small_hull: bool) {
        self.newest = step_of(small_hull);
        let time = f64::from(entry.time);
        let last = self.kept[..self.count].last();
        if last.is_some_and(|last| (time - last.time).abs() <= SAME_TIME_SECONDS) {
            return;
        }
        // Animtimes are on a 0.01 s grid, so at 100 snapshots a second one
        // can come out before the last: it takes the place of those it is
        // before, and the entries stay in order. A new load's clock is
        // before all of them.
        while self.count > 0 && self.kept[self.count - 1].time >= time {
            self.count -= 1;
        }
        if self.count == KEPT {
            self.kept.copy_within(1.., 0);
            self.count -= 1;
        }
        self.kept[self.count] = Kept {
            time,
            origin: entry.origin,
            shown: self.newest,
        };
        self.count += 1;
    }

    /// How much of the step the engine's `drawn` origin has in it, with the
    /// draw time worked out as `at`.
    pub(crate) fn at(&self, at: f64, drawn: [f32; 3]) -> f32 {
        let kept = &self.kept[..self.count];
        let entry = |i: usize| (kept[i].time, kept[i].origin);
        between(kept.len(), entry, at, drawn).map_or(self.newest, |between| {
            let (older, newer) = (kept[between.older].shown, kept[between.older + 1].shown);
            // Past the newest entry the step has been shown whole: the camera
            // follows the engine's carry-on, as the game's own does.
            older + (newer - older) * between.along.min(1.0) as f32
        })
    }

    /// Drops the entries too old to matter at the draw time `at`.
    pub(crate) fn forget_before(&mut self, at: f64) {
        let keep_from = at - KEEP_BEHIND_SECONDS;
        let old = self.kept[..self.count]
            .iter()
            .skip(1)
            .take_while(|k| k.time <= keep_from)
            .count();
        if old > 0 {
            self.kept.copy_within(old..self.count, 0);
            self.count -= old;
        }
    }
}

fn step_of(small_hull: bool) -> f32 {
    if small_hull { HULL_STEP } else { 0.0 }
}

#[cfg(test)]
#[path = "hull_shown_tests.rs"]
mod tests;
