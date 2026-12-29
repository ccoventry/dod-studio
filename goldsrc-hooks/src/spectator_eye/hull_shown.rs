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
//! The engine draws at the frame's clock less `ex_interp`, but the time
//! worked out that way has been up to a snapshot off in game
//! (`super::prone_pitch`), so it only says where to look: of the pairs, the
//! one whose line passes nearest the drawn origin is taken, a pair further
//! from that time counting as further away ([`CLOCK_UNITS_PER_SECOND`]).
//! Where two pairs fit equally well, both show the same part of the step
//! unless the player was moving straight up or down as well.

use super::crouch::HULL_STEP;

/// Snapshots kept at most: about 100 a second at an `ex_interp` of up to 1 s
/// (`ds_demo_ex_interp_max`), as `super::prone_pitch`.
const KEPT: usize = 128;
/// Kept snapshots this much older than the draw time are dropped (the
/// newest one at or before it always stays, to interpolate from).
const KEEP_BEHIND_SECONDS: f64 = 0.1;
/// `CL_UpdatePositions` pushes no entry for an animtime within this of the
/// last one's.
const SAME_TIME_SECONDS: f64 = 0.001;
/// How many units off a pair's line a second off the draw time counts as.
/// Low against how fast a hull step (over 300 units a second) or a slope
/// moves the origin, so the drawn origin decides wherever it can.
const CLOCK_UNITS_PER_SECOND: f64 = 20.0;
/// Two origins closer together than this say nothing about how far between
/// them a drawn one is.
const STILL_UNITS: f32 = 0.01;
/// Past its newest entry the engine carries on along the newest two to this
/// many times their step ([`super::prone_pitch::PAST_NEWEST`]).
const PAST_NEWEST: f64 = super::prone_pitch::PAST_NEWEST;

/// One entry of the engine's position history.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Entry {
    /// `curstate.animtime`.
    pub time: f32,
    pub origin: [f32; 3],
}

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

    /// Whether a step is still to be crossed at the draw time `at`.
    pub(crate) fn in_flight(&self, at: f64) -> bool {
        let kept = &self.kept[..self.count];
        let from = kept.iter().rposition(|k| k.time <= at).unwrap_or(0);
        kept[from..].iter().any(|k| k.shown != self.newest)
    }

    /// How much of the step the engine's `drawn` origin has in it, with the
    /// draw time worked out as `at`.
    pub(crate) fn at(&mut self, at: f64, drawn: [f32; 3]) -> f32 {
        self.forget_before(at);
        let kept = &self.kept[..self.count];
        let last_pair = kept.len().saturating_sub(2);
        kept.windows(2)
            .enumerate()
            .filter_map(|(i, pair)| {
                let [older, newer] = pair else { return None };
                let most = if i == last_pair { PAST_NEWEST } else { 1.0 };
                Some(fit(older, newer, most, at, drawn))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(self.newest, |(_, shown)| shown)
    }

    fn forget_before(&mut self, at: f64) {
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

/// How badly the engine drawing between `older` and `newer` fits (units),
/// and how much of the hull's step it would show there. It draws up to
/// `most` times the way.
fn fit(older: &Kept, newer: &Kept, most: f64, at: f64, drawn: [f32; 3]) -> (f64, f32) {
    let span = newer.time - older.time;
    let step: [f32; 3] = std::array::from_fn(|k| newer.origin[k] - older.origin[k]);
    let gone: [f32; 3] = std::array::from_fn(|k| drawn[k] - older.origin[k]);
    let dot = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
    let length_squared = dot(step, step);
    let along = if length_squared > STILL_UNITS * STILL_UNITS {
        f64::from(dot(gone, step) / length_squared)
    } else {
        (at - older.time) / span
    }
    .clamp(0.0, most);
    let off: [f32; 3] = std::array::from_fn(|k| gone[k] - step[k] * along as f32);
    let misses = f64::from(dot(off, off).sqrt());
    let late = (older.time + along * span - at).abs();
    // Past the newest entry the step has been shown whole: the camera
    // follows the engine's carry-on, as the game's own does.
    let part = along.min(1.0) as f32;
    (
        misses + late * CLOCK_UNITS_PER_SECOND,
        older.shown + (newer.shown - older.shown) * part,
    )
}

#[cfg(test)]
#[path = "hull_shown_tests.rs"]
mod tests;
