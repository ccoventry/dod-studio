//! The in-eye camera's height through a crouch, eased on the demo clock the
//! way the player's own view eases it (issue #1144).
//!
//! ## What the two views do
//!
//! Surveyed on 11 POV demos from 6 players against their halves' HLTV demos
//! (`wsod25_grp2_h1_*`, `wsod25_grp4_h1_*`) and 12 more POVs from 12 other
//! players (`solifotw-*`), with `analysis/examples/crouch_eye_probe.rs`:
//!
//! - **Going down**, POV eases the camera the whole 22 units (58 to 36 above
//!   the feet) over 0.4 s from the key, while the player is still in the
//!   standing hull: `22 x smoothstep(t / 0.4)`, half-way at 0.20 s in all 18
//!   players. The server flips `usehull` when that ease ends, and the flip is
//!   the first thing an HLTV demo shows. From it the game's in-eye camera
//!   drops 4 at once and 18 more as the interpolated origin falls into the
//!   small hull: about 0.1 s, four times faster than POV.
//! - **Getting up**, POV rises in 0.11 s (5 units at once, then about
//!   160 u/s), and the game's in-eye camera in about the same time.
//! - **In the air** (most of the flips: crouch-jumps, and ducks held after a
//!   duck-tap) the origin doesn't move at the flip and both views drop 4 at
//!   once. Left as the game does it. A duck-tap
//!   (`docs/goldsrc_dod_quirks.md`) lifts the origin 18 in one snapshot
//!   while he still stands, and the duck held in the air after it would read
//!   as a crouch's step against that pop, so a flip after that much motion
//!   never counts as on the ground ([`is_ground_flip`], #1900).
//!
//! An HLTV demo has nothing earlier than the flip to start from, so the ease
//! starts there: the same speed as POV, finishing 0.4 s after POV does.
//!
//! ## How
//!
//! The game's camera is the interpolated origin plus 18 or 22. This keeps a
//! "depth" into the crouch, 0 standing to 22 crouched, eased on the demo
//! clock, and the part of the hull's 18-unit origin step the interpolated
//! origin already shows, `shown`. The height to add to that origin is then
//! `22 + shown - depth`: 22 standing, 18 crouched, and in between a camera
//! that moves only as `depth` does, whatever the interpolation is doing.
//! The same value goes in both of the game's heights, so it doesn't matter
//! which branch the latest snapshot's `usehull` picks.
//!
//! `shown` is worked out the way the engine draws the origin: the two
//! snapshots it is drawing between, and how far between them it is
//! ([`super::hull_shown`]). `docs/goldsrc_spectator_camera.md` has how often
//! that is wrong over real demos.

use super::history::Entry;
use super::hull_shown::HullShown;
use crate::engine::ClEntityS;

/// The standing eye, above the origin.
const STAND_EYE: f32 = 22.0;
/// How much the camera drops into a crouch: the hull's 18-unit origin step
/// plus the 4 between the two eyes.
const FULL_DEPTH: f32 = 22.0;
/// The hull's origin step: the small hull's origin is this much lower.
pub(crate) const HULL_STEP: f32 = 18.0;
/// POV's duck time: the camera reaches crouch height this long after the key.
const DUCK_SECONDS: f64 = 0.4;
/// Getting up, POV's camera rises this much on the first frame...
const STAND_FIRST_FRAME: f32 = 5.0;
/// ...and the rest at this rate.
const STAND_UNITS_PER_SECOND: f32 = 160.0;
/// An origin step at a flip within this of 18 units, against the motion
/// before it, is the hull changing on the ground. In the survey the on-ground
/// flips were 16-19 and the in-air ones within about 10 of 0.
const STEP_TOLERANCE: f32 = 3.5;
/// A flip into the small hull after the origin moved further than this in
/// the snapshot before it is not a crouch on the ground, whatever its step
/// says. Over 17 HLTV demos and 106 players (#1900) the flips the step test
/// reads as on the ground split cleanly: 14,163 came after at most 5.12
/// units of motion (slopes and flat ground), 1,507 after 14.38-20.25, none
/// in between. Of those 1,507, 1,479 are a duck-tap's pop (14.47-20.25)
/// then the duck in the air, and 28 come one snapshot after a crouched player stood up on the
/// ground, small again with no step (going prone fits): not crouches either.
/// Stand-ups keep the step test alone: the 216 it reads as on the ground
/// after more than this come at the end of a crouched fall (most of them
/// landing as he stands), a different shape from the duck-tap's.
///
/// The limit is per snapshot, so it depends on the demo's snapshot rate: a
/// pop is 18 units at any rate, but a slope's motion grows with the
/// interval. The survey's snapshots were 0.009-0.054 s apart (109 down to
/// 18.5 a second). The steepest ground crouch in a wider survey of 40 HLTV
/// halves rose 5.59 units in 0.035 s (about 160 a second; in
/// `philan_day3_hltv-playoffs-soul_vs_under_harrington_half1`, soul!
/// stamp at 15:02.24 on the bar), 8.6 at 0.054 s, and a pop tapped part-way
/// down that slope loses up to the same 8.6, so 9 sits between the two at
/// the slowest rate surveyed (the smallest pop from standing seen was
/// 14.47). Below about 18 snapshots a second a steep slope's crouch
/// passes the limit and is dropped: the camera then does what the game's
/// does (the 0.1 s drop, not POV's ease), which is safe.
/// `crouch_motion_split_over_real_hltv_demos` (ignored) prints this split
/// and each demo's snapshot interval.
const CROUCH_MOTION_LIMIT: f32 = 9.0;
/// A frame further than this from the last, either way, is a seek: the
/// camera settles where the game puts it, with no ease across it.
const SEEK_SECONDS: f64 = 0.25;
/// The drawn origin moving further than this in one frame is a teleport (a
/// respawn), not a crouch.
const TELEPORT_UNITS: f32 = 64.0;
/// Two snapshots further apart than this don't say what the motion between
/// them was.
const SNAPSHOT_GAP_SECONDS: f32 = 0.1;
/// Look-ahead (#1154): a ground crouch known from the demo file starts its
/// ease this long before its flip arrives, so it ends where POV's does. The
/// flip comes 0.40 s after the key; 0.41 against arrival scored best over
/// 267 crouches of 5 players (0.38-0.43 within 7 points of it).
const LEAD_SECONDS: f64 = 0.41;
/// How far ahead of the newest snapshot the caller looks for a flip.
pub(crate) const LOOK_AHEAD_SECONDS: f32 = 0.6;
/// A flip looked ahead to that hasn't arrived this long after it was due
/// isn't coming (the file and the playback disagree): the camera goes back up.
const LATE_SECONDS: f64 = 0.15;
/// A looked-ahead flip still at least this far off that the file no longer
/// puts within this of where it did isn't coming: the clock difference
/// `crate::lookahead` reads every 0.1 s moved under it (a seek), and the
/// camera goes back up at once rather than wait out [`LATE_SECONDS`].
/// Re-reading the difference moves a flip by about 0.01 s.
const WITHDRAWN_SECONDS: f64 = 0.1;
/// A looked-ahead ease first seen more than this after it should have
/// started is left to the flip: starting it there would drop the camera
/// part of the way at once. A flip enters the look-ahead window at least
/// 0.19 s before its ease starts, so only a timeline landing, a seek or a
/// hitch gets here.
const MISSED_START_SECONDS: f64 = 0.1;

/// One frame's look at the watched player.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    /// `ref_params_s::time`, the demo clock.
    pub time: f64,
    /// How far behind `time` the engine draws: `ex_interp`.
    pub interp: f64,
    /// Entity index of the player whose eyes the camera is in.
    pub target: i32,
    /// The interpolated origin, where the game draws the player this frame.
    pub drawn: [f32; 3],
    /// The newest snapshot of the player.
    pub newest: Seen,
    /// The newest snapshot's predecessor, so a frame that two snapshots
    /// arrived in still sees the flip between them.
    pub previous: Seen,
    /// The engine's position history, for the snapshots a frame that more
    /// than two arrived in never sees.
    pub history: History,
    /// When his next ground crouch's flip will arrive, on this clock
    /// (`time`), when the demo file says one comes within
    /// [`LOOK_AHEAD_SECONDS`] of the newest snapshot (`crate::lookahead`);
    /// `None` without a timeline.
    pub upcoming_down: Option<f64>,
}

/// The engine's position history of the watched player, oldest first.
#[derive(Clone, Copy, Debug)]
pub(crate) struct History {
    entries: [Entry; ClEntityS::POSITIONS],
    /// How many are in use, from the first.
    count: usize,
}

impl History {
    /// From the engine's entries, newest first; those past
    /// [`ClEntityS::POSITIONS`] are left out.
    pub(crate) fn new(newest_first: impl Iterator<Item = Entry>) -> Self {
        let unused = Entry {
            time: 0.0,
            origin: [0.0; 3],
        };
        let mut history = Self {
            entries: [unused; ClEntityS::POSITIONS],
            count: 0,
        };
        for (slot, entry) in history.entries.iter_mut().zip(newest_first) {
            *slot = entry;
            history.count += 1;
        }
        history.entries[..history.count].reverse();
        history
    }

    /// The entries pushed after `noted`'s and before `previous`'s. A snapshot
    /// whose animtime did not change has no entry of its own: the one with its
    /// time stands for it. A time alone doesn't name an entry, since the
    /// history's clock steps back at 100 updates a second.
    fn hidden(&self, noted: Entry, previous: Entry) -> &[Entry] {
        let find = |entries: &[Entry], wanted: Entry| {
            let same = entries.iter().rposition(|entry| *entry == wanted);
            same.or_else(|| entries.iter().rposition(|entry| entry.time == wanted.time))
        };
        let entries = &self.entries[..self.count];
        let Some(end) = find(entries, previous) else {
            return &[];
        };
        match find(&entries[..end], noted) {
            Some(start) => &entries[start + 1..end],
            None => &[],
        }
    }
}

/// A snapshot as the game holds it, and its entry in the engine's position
/// history.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen {
    pub snapshot: Snapshot,
    pub entry: Entry,
}

/// What one snapshot says about the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Snapshot {
    /// `entity_state_t::msg_time` in game; the look-ahead's timeline reader
    /// (`crate::lookahead::timeline`) fills it with the packet's `svc_time`
    /// instead. Only differences between snapshots are used.
    pub msg_time: f32,
    /// `entity_state_t::origin[2]`.
    pub z: f32,
    /// `usehull == 1`.
    pub small_hull: bool,
}

/// Where `depth` is heading.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ease {
    /// Not moving.
    Still,
    /// Down along POV's curve, `phase` seconds into it at `since`.
    Down { since: f64, phase: f64 },
    /// Up at POV's rate from `from` at `since`.
    Up { since: f64, from: f32 },
}

#[derive(Debug)]
pub(crate) struct CrouchEase {
    target: i32,
    last_time: f64,
    last_drawn_z: f32,
    /// The two newest snapshots seen, newest last.
    snapshots: [Option<Seen>; 2],
    /// How much of the hull's step the drawn origin shows.
    hull: HullShown,
    depth: f32,
    ease: Ease,
    /// When this ease started watching (a new player or a seek): a
    /// look-ahead ease that would have begun before it isn't started.
    started_at: f64,
    /// The flip a look-ahead ease is running for, until it arrives.
    pre_eased: Option<f64>,
}

impl Default for CrouchEase {
    fn default() -> Self {
        Self::new()
    }
}

/// The motion the player already had before a flip, so a slope or a fall
/// isn't read as part of its step: from `older` to `before`, 0 across a gap.
/// Where the hull changed between those two as well (a crouch held for one
/// snapshot), its own step is not motion: read as motion, the 18 units down
/// made the stand-up after them look like a 36-unit step, and the camera
/// followed the drawn origin down and back up (#1792's case 1).
fn motion_before(older: Option<Snapshot>, before: Snapshot) -> f32 {
    let Some(older) = older.filter(|o| before.msg_time - o.msg_time <= SNAPSHOT_GAP_SECONDS) else {
        return 0.0;
    };
    let motion = before.z - older.z;
    let step = match (older.small_hull, before.small_hull) {
        (false, true) => -HULL_STEP,
        (true, false) => HULL_STEP,
        _ => 0.0,
    };
    // In the air the hull changes with no step: whichever leaves less.
    if (motion - step).abs() < motion.abs() {
        motion - step
    } else {
        motion
    }
}

/// Whether the hull flip from `before` to `flip` came on the ground (the
/// origin steps the hull's 18 units, against the motion before it) rather
/// than in the air (no step). `older` is the snapshot before `before`, for
/// that motion; `None` when there is none. A flip into the small hull after
/// more than [`CROUCH_MOTION_LIMIT`] of motion either way is never on the
/// ground (a duck-tap's pop, #1900), and flips across a snapshot gap
/// ([`SNAPSHOT_GAP_SECONDS`]) never are. The crouch ease and the
/// look-ahead's list of ground crouches (`crate::lookahead::timeline`) both
/// read flips this way, so the two agree on which crouches ease.
pub(crate) fn is_ground_flip(older: Option<Snapshot>, before: Snapshot, flip: Snapshot) -> bool {
    if flip.msg_time - before.msg_time > SNAPSHOT_GAP_SECONDS {
        return false;
    }
    let motion = motion_before(older, before);
    // A duck-tap's pop is an 18-unit rise in one snapshot, and the duck that
    // follows it in the air barely moves the origin: taken out as motion,
    // the pop makes that duck look like a crouch's 18-unit step (#1900).
    if flip.small_hull && motion.abs() > CROUCH_MOTION_LIMIT {
        return false;
    }
    let expected = if flip.small_hull {
        -HULL_STEP
    } else {
        HULL_STEP
    };
    ((flip.z - before.z - motion) - expected).abs() <= STEP_TOLERANCE
}

/// `3x^2 - 2x^3`, POV's duck curve, for `x` in 0..=1.
fn smoothstep(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The `x` in 0..=1 where [`smoothstep`] is `y`.
fn smoothstep_inverse(y: f64) -> f64 {
    let y = y.clamp(0.0, 1.0);
    0.5 - ((1.0 - 2.0 * y).asin() / 3.0).sin()
}

impl CrouchEase {
    pub(crate) const fn new() -> Self {
        Self {
            target: 0,
            last_time: f64::NEG_INFINITY,
            last_drawn_z: 0.0,
            snapshots: [None; 2],
            hull: HullShown::new(),
            depth: 0.0,
            ease: Ease::Still,
            started_at: f64::NEG_INFINITY,
            pre_eased: None,
        }
    }

    /// The camera goes where the game puts it for `small_hull`, at once.
    pub(crate) fn settle(&mut self, small_hull: bool) {
        self.hull.settle(small_hull);
        self.depth = if small_hull { FULL_DEPTH } else { 0.0 };
        self.ease = Ease::Still;
        self.pre_eased = None;
    }

    /// The height to add to the drawn origin this frame. Call once per
    /// rendered frame; a second call for the same `time` changes nothing.
    pub(crate) fn eye_height(&mut self, frame: &Frame) -> f32 {
        let now = if self.starts_over(frame) {
            let small_hull = frame.newest.snapshot.small_hull;
            self.hull.clear();
            self.target = frame.target;
            self.snapshots = [Some(frame.previous), Some(frame.newest)];
            self.hull.push(frame.previous.entry, small_hull);
            self.hull.push(frame.newest.entry, small_hull);
            self.settle(small_hull);
            self.started_at = frame.time;
            frame.time
        } else {
            // An HLTV demo's clock steps back a few milliseconds several
            // times a second above its packet rate (#927); the ease holds
            // still through those rather than run backwards.
            let now = frame.time.max(self.last_time);
            self.note_hidden(frame, now);
            self.note_snapshot(frame.previous, now);
            self.note_snapshot(frame.newest, now);
            now
        };
        self.last_time = now;
        self.last_drawn_z = frame.drawn[2];
        let drawn_at = frame.time - frame.interp;
        self.look_ahead(frame, now);
        self.depth = self.depth_at(now);
        self.hull.forget_before(drawn_at);
        STAND_EYE + self.hull.at(drawn_at, frame.drawn) - self.depth
    }

    /// A new player, a seek or a teleport: nothing before it says anything
    /// about the camera now.
    fn starts_over(&self, frame: &Frame) -> bool {
        let gap = frame.time - self.last_time;
        let newest = self.snapshots[1];
        frame.target != self.target
            || !(-SEEK_SECONDS..=SEEK_SECONDS).contains(&gap)
            || newest.is_some_and(|s| frame.newest.snapshot.msg_time < s.snapshot.msg_time)
            || (frame.drawn[2] - self.last_drawn_z).abs() > TELEPORT_UNITS
    }

    /// Notes the snapshots that arrived this frame before the two it sees,
    /// from the engine's position history: a frame longer than two snapshots
    /// (a hitch, or 20 to 30 fps at 100 updates a second). Without them a
    /// flip among them was judged across the gap, and the step was taken out
    /// of the camera before it was drawn (#1792).
    ///
    /// The history has no hull. Where it changed over them it is taken to
    /// have changed at the entry whose height moved most like the hull's step;
    /// a crouch that both starts and ends among them is not seen.
    fn note_hidden(&mut self, frame: &Frame, now: f64) {
        let Some(noted) = self.snapshots[1] else {
            return;
        };
        let (from, to) = (noted.snapshot, frame.previous.snapshot);
        if to.msg_time <= from.msg_time {
            return;
        }
        let hidden = frame.history.hidden(noted.entry, frame.previous.entry);
        if hidden.is_empty() {
            return;
        }
        let height = |i: usize| match i.checked_sub(1) {
            None => from.z,
            Some(i) => hidden.get(i).map_or(to.z, |entry| entry.origin[2]),
        };
        let step = if to.small_hull { -HULL_STEP } else { HULL_STEP };
        let unlike_the_step = |i: usize| (height(i) - height(i - 1) - step).abs();
        let first_in_the_new_hull = (1..=hidden.len() + 1)
            .min_by(|&a, &b| unlike_the_step(a).total_cmp(&unlike_the_step(b)))
            .unwrap_or(1);
        let apart = (to.msg_time - from.msg_time) / (hidden.len() + 1) as f32;
        for (i, &entry) in (1..).zip(hidden) {
            let snapshot = Snapshot {
                msg_time: from.msg_time + apart * i as f32,
                z: entry.origin[2],
                small_hull: if i < first_in_the_new_hull {
                    from.small_hull
                } else {
                    to.small_hull
                },
            };
            self.note_snapshot(Seen { snapshot, entry }, now);
        }
    }

    fn note_snapshot(&mut self, seen: Seen, now: f64) {
        let snapshot = seen.snapshot;
        let [older, newest] = self.snapshots;
        let newest_snapshot = newest.map(|n| n.snapshot);
        if newest_snapshot.is_some_and(|n| snapshot.msg_time <= n.msg_time) {
            return;
        }
        self.snapshots = [newest, Some(seen)];
        let older = older.map(|o| o.snapshot);
        let flipped = newest_snapshot.filter(|n| n.small_hull != snapshot.small_hull);
        let on_the_ground = flipped.is_some_and(|before| is_ground_flip(older, before, snapshot));
        if flipped.is_some() && !on_the_ground {
            // In the air (or after a gap): the game's own heights are right.
            self.settle(snapshot.small_hull);
        }
        self.hull.push(seen.entry, snapshot.small_hull);
        if !on_the_ground {
            return;
        }
        self.depth = self.depth_at(now);
        self.pre_eased = None;
        self.ease = if snapshot.small_hull {
            Ease::Down {
                since: now,
                phase: smoothstep_inverse(f64::from(self.depth / FULL_DEPTH)) * DUCK_SECONDS,
            }
        } else {
            Ease::Up {
                since: now,
                from: self.depth,
            }
        };
    }

    /// Starts the ease into a ground crouch the demo file says is coming, so
    /// it ends as the flip arrives (POV's ease ends at the flip), and backs
    /// out of one whose flip didn't come or that the file stops promising.
    /// Only from standing still, and only for an ease this view was there to
    /// see start: after a seek into the middle of one, or a timeline that
    /// lands mid-crouch, the flip is waited for.
    fn look_ahead(&mut self, frame: &Frame, now: f64) {
        if let Some(flip) = self.pre_eased {
            let withdrawn = now < flip - WITHDRAWN_SECONDS
                && frame
                    .upcoming_down
                    .is_none_or(|next| (next - flip).abs() > WITHDRAWN_SECONDS);
            if withdrawn || now > flip + LATE_SECONDS {
                self.pre_eased = None;
                self.depth = self.depth_at(now);
                self.ease = Ease::Up {
                    since: now,
                    from: self.depth,
                };
            }
            return;
        }
        let Some(flip) = frame.upcoming_down else {
            return;
        };
        let standing = !frame.newest.snapshot.small_hull && self.depth_at(now) <= 0.0;
        let start = flip - LEAD_SECONDS;
        let on_time = (start..=start + MISSED_START_SECONDS).contains(&now);
        if standing && on_time && start >= self.started_at {
            self.pre_eased = Some(flip);
            self.ease = Ease::Down {
                since: start,
                phase: 0.0,
            };
        }
    }

    fn depth_at(&self, now: f64) -> f32 {
        match self.ease {
            Ease::Still => self.depth,
            Ease::Down { since, phase } => {
                let x = (phase + (now - since).max(0.0)) / DUCK_SECONDS;
                (smoothstep(x) * f64::from(FULL_DEPTH)) as f32
            }
            Ease::Up { since, from } => {
                let risen =
                    STAND_FIRST_FRAME + STAND_UNITS_PER_SECOND * (now - since).max(0.0) as f32;
                // POV's own rise, from full depth, minus what this one has
                // left to rise: a partial crouch comes up along the same line.
                let pov_left = (FULL_DEPTH - risen).max(0.0);
                pov_left.min(from)
            }
        }
    }
}

#[cfg(test)]
#[path = "crouch_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "crouch_replay_tests.rs"]
mod replay_tests;
