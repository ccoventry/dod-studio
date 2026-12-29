use super::*;

/// A player standing on flat ground at z 100 (standing origin), 30
/// snapshots a second, drawn 0.1 s behind the newest snapshot.
struct Sim {
    ease: CrouchEase,
    /// (msg_time, z, small_hull)
    snapshots: Vec<Snapshot>,
    /// What the demo file says about ground crouches: their flips'
    /// `msg_time`s (look-ahead, #1154). Empty: no timeline.
    timeline: Vec<f32>,
    /// How long after its `msg_time` a snapshot reaches the game. In
    /// #1791's in-game traces (POST and PRE) the frame that first saw a new
    /// snapshot was from 0.04 s before to 0.06 s after its `msg_time`; the
    /// three late flips the fix handled on POST were 0.034, 0.045 and
    /// 0.048 s after.
    arrives_after: f32,
    /// `ex_interp`: the game draws the origin this far behind the clock.
    interp: f32,
    /// How long before its `msg_time` a snapshot's entry in the engine's
    /// position history is: 0.007 s at the median in game, up to 0.041 s.
    entries_early: f32,
    /// How far the engine's draw time is from the clock less `ex_interp`:
    /// up to a snapshot either way in game (`prone_pitch`).
    draws_off: f32,
    /// How fast the player moves across the ground, units a second.
    walks: f32,
}

const SNAP: f32 = 1.0 / 30.0;
const INTERP: f32 = 0.1;

impl Sim {
    fn new() -> Self {
        Self {
            ease: CrouchEase::new(),
            snapshots: vec![],
            timeline: vec![],
            arrives_after: 0.0,
            interp: INTERP,
            entries_early: 0.0,
            draws_off: 0.0,
            walks: 0.0,
        }
    }

    fn snap(&mut self, t: f32, z: f32, small_hull: bool) {
        self.snapshots.push(Snapshot {
            msg_time: t,
            z,
            small_hull,
        });
    }

    /// The newest snapshot the game has at `t`.
    fn newest_seen(&self, t: f32) -> usize {
        self.snapshots
            .iter()
            .rposition(|s| s.msg_time + self.arrives_after <= t)
            .unwrap_or(0)
    }

    /// The two snapshots the game draws the origin between at `t`, and how
    /// far between them: at `t - interp` over the entries it has. Past the
    /// newest it carries on along the last two for up to a fifth of their
    /// gap, then holds: what the per-frame traces showed on POST and PRE at
    /// `ex_interp 0.05` (3.6 units past an 18-unit step at most, #1793).
    fn between(&self, t: f32) -> (usize, usize, f32) {
        let r = t - self.interp + self.draws_off;
        let newest = self.newest_seen(t);
        let at = |k: usize| self.snapshots[k].msg_time - self.entries_early;
        let i = (0..newest + 1).rposition(|k| at(k) <= r).unwrap_or(0);
        let (a, b, most) = if i < newest {
            (i, i + 1, 1.0)
        } else if i > 0 {
            (i - 1, i, 1.2)
        } else {
            return (i, i, 0.0);
        };
        (a, b, ((r - at(a)) / (at(b) - at(a))).clamp(0.0, most))
    }

    /// The game's drawn height at `t`.
    fn drawn(&self, t: f32) -> f32 {
        let (a, b, f) = self.between(t);
        let (a, b) = (self.snapshots[a].z, self.snapshots[b].z);
        a + (b - a) * f
    }

    /// The hull's step as the drawn origin has it at `t`, by the snapshots'
    /// hulls alone: right where every flip is on the ground.
    fn step_drawn(&self, t: f32) -> f32 {
        let (a, b, f) = self.between(t);
        let step = |k: usize| {
            if self.snapshots[k].small_hull {
                HULL_STEP
            } else {
                0.0
            }
        };
        step(a) + (step(b) - step(a)) * f.min(1.0)
    }

    /// Snapshot `n` as the hook reads it.
    fn seen(&self, n: usize) -> Seen {
        let snapshot = self.snapshots[n];
        Seen {
            snapshot,
            entry: Entry {
                time: snapshot.msg_time - self.entries_early,
                origin: [self.walks * snapshot.msg_time, 0.0, snapshot.z],
            },
        }
    }

    /// Camera height above the ground (standing origin 100 = feet 64).
    fn camera(&mut self, t: f32) -> f32 {
        let n = self.newest_seen(t);
        let newest = self.seen(n);
        let (a, b, f) = self.between(t);
        let (a, b) = (self.seen(a).entry.origin, self.seen(b).entry.origin);
        let drawn: [f32; 3] = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * f);
        // Snapshots arrive `arrives_after` past their msg_time here.
        let after = newest.snapshot.msg_time;
        let upcoming_down = self
            .timeline
            .iter()
            .copied()
            .find(|f| *f > after && *f <= after + LOOK_AHEAD_SECONDS)
            .map(|f| f64::from(f + self.arrives_after));
        let frame = Frame {
            time: f64::from(t),
            interp: f64::from(self.interp),
            target: 3,
            drawn,
            newest,
            previous: self.seen(n.saturating_sub(1)),
            history: History::new((0..=n).rev().map(|k| self.seen(k).entry)),
            upcoming_down,
        };
        drawn[2] + self.ease.eye_height(&frame) - 64.0
    }

    /// The part of the hull's step the ease takes out of the camera at `t`.
    fn step_shown(&mut self, t: f32) -> f32 {
        let added = self.camera(t) - (self.drawn(t) - 64.0);
        added - STAND_EYE + self.ease.depth
    }
}

/// Every frame from `window.0` to `window.1` at `fps` takes out what the
/// drawn origin has of the hull's step, give or take `within` units.
fn assert_step_shown_as_drawn(
    sim: &mut Sim,
    window: (f32, f32),
    fps: f32,
    within: f32,
    case: &str,
) {
    let mut t = window.0;
    while t <= window.1 {
        let (shown, drawn) = (sim.step_shown(t), sim.step_drawn(t));
        assert!(
            (shown - drawn).abs() <= within,
            "{case}, {t:.3}: {shown:.2} of the step taken out, {drawn:.2} drawn"
        );
        t += 1.0 / fps;
    }
}

/// Snapshots every 1/30 s from 0 to `end`, crouched (origin 82) from
/// `down` to `up`.
fn crouch(down: f32, up: f32, end: f32) -> Sim {
    let mut sim = Sim::new();
    let mut i = 0;
    loop {
        let t = i as f32 * SNAP;
        if t > end {
            break;
        }
        let small = t >= down && t < up;
        sim.snap(t, if small { 82.0 } else { 100.0 }, small);
        i += 1;
    }
    sim
}

fn run(sim: &mut Sim, from: f32, to: f32, fps: f32) -> Vec<(f32, f32)> {
    let mut out = vec![];
    let mut t = from;
    while t <= to {
        out.push((t, sim.camera(t)));
        t += 1.0 / fps;
    }
    out
}

fn snapshot(msg_time: f32, z: f32, small_hull: bool) -> Snapshot {
    Snapshot {
        msg_time,
        z,
        small_hull,
    }
}

/// The same, with its history entry at its message's time.
fn seen(msg_time: f32, z: f32, small_hull: bool) -> Seen {
    Seen {
        snapshot: snapshot(msg_time, z, small_hull),
        entry: Entry {
            time: msg_time,
            origin: [0.0, 0.0, z],
        },
    }
}

#[test]
fn a_flip_with_the_hull_step_is_on_the_ground() {
    let older = Some(snapshot(1.0, 100.0, false));
    assert!(is_ground_flip(
        older,
        snapshot(1.033, 100.0, false),
        snapshot(1.066, 82.0, true)
    ));
}

#[test]
fn a_flip_without_the_step_is_in_the_air() {
    let older = Some(snapshot(1.0, 100.0, false));
    assert!(!is_ground_flip(
        older,
        snapshot(1.033, 110.0, false),
        snapshot(1.066, 119.0, true)
    ));
}

#[test]
fn a_slope_is_taken_out_of_the_step() {
    // Walking down a slope 3 units a snapshot, then crouching.
    let older = Some(snapshot(1.0, 106.0, false));
    assert!(is_ground_flip(
        older,
        snapshot(1.033, 103.0, false),
        snapshot(1.066, 82.0, true)
    ));
}

/// `wsod25_ply2_m1_h1_hltv`, icyHOT seanality, the second duck-tap at
/// 26:42:68 on the viewdemo bar (demo file time 1572.64-1572.70; the bar's
/// clock, `svc_time`, is 30.01 s later): standing, the tap's pop (+17.66 in
/// one snapshot, still the standing hull), then the duck in the air one
/// snapshot later, the origin 1.13 lower. Against the pop the duck reads as
/// an 18.79-unit step.
#[test]
fn a_duck_right_after_a_duck_taps_pop_is_in_the_air() {
    assert!(!is_ground_flip(
        Some(snapshot(1572.6411, -411.97, false)),
        snapshot(1572.6721, -394.31, false),
        snapshot(1572.7045, -395.44, true)
    ));
}

/// The smallest pop from standing in #1900's survey, 14.47 units in a
/// 0.065 s snapshot (`hltv-ktps5-wk5-gold-saints-over-vs-bandits-half1`),
/// with a duck after it that reads as a 17.5-unit step: the step test calls
/// it on the ground, the limit doesn't.
#[test]
fn a_duck_after_the_smallest_pop_surveyed_is_in_the_air() {
    assert!(!is_ground_flip(
        Some(snapshot(1.0, 100.0, false)),
        snapshot(1.065, 114.47, false),
        snapshot(1.13, 111.44, true)
    ));
}

/// A pop tapped part-way down a steep slope is smaller than 18: here the
/// slope took 5.6 off it in the same snapshot (the steepest ground crouch
/// in 40 HLTV halves rose 5.59 in one: `philan_day3_hltv-playoffs-soul_vs_under_harrington_half1`,
/// soul! stamp at 15:02.24 on the bar), and the duck after it, 2.5 lower,
/// reads as a 14.9-unit step, inside the step test's tolerance. None was in
/// the survey; it pins the limit's upper side well under the smallest pop
/// seen.
#[test]
fn a_duck_after_a_pop_tapped_down_a_slope_is_in_the_air() {
    assert!(!is_ground_flip(
        Some(snapshot(1.0, 100.0, false)),
        snapshot(1.035, 112.4, false),
        snapshot(1.07, 109.9, true)
    ));
}

/// Falling 14 units a snapshot, with the origin a further 18 lower at the
/// flip: the step test reads that as a crouch's step against the fall. A
/// ground crouch takes 0.4 s on the ground, so it never moves this fast
/// before its flip, whichever way: the limit is on the size of the motion.
#[test]
fn a_flip_after_a_fast_fall_is_not_on_the_ground() {
    assert!(!is_ground_flip(
        Some(snapshot(1.0, 100.0, false)),
        snapshot(1.035, 86.0, false),
        snapshot(1.07, 54.0, true)
    ));
}

/// The same player's first duck-tap, at 26:41:80 on the bar: the duck comes
/// two snapshots after the pop, so the motion before it is the start of the
/// fall. The step test alone already reads this one right (a -3.03 step
/// against -1.00 of motion); kept so the duck-tap's other shape stays pinned.
#[test]
fn a_duck_two_snapshots_after_a_duck_taps_pop_is_in_the_air() {
    assert!(!is_ground_flip(
        Some(snapshot(1571.7937, -394.00, false)),
        snapshot(1571.8268, -395.00, false),
        snapshot(1571.8597, -398.03, true)
    ));
}

#[test]
fn a_crouch_walking_up_or_down_a_slope_is_on_the_ground() {
    // 5 units a snapshot either way: about the most any ground crouch in
    // #1900's survey moved before its flip (5.12).
    for rise in [5.0, -5.0] {
        assert!(
            is_ground_flip(
                Some(snapshot(1.0, 100.0, false)),
                snapshot(1.033, 100.0 + rise, false),
                snapshot(1.066, 82.0 + 2.0 * rise, true)
            ),
            "{rise}"
        );
    }
}

/// The slowest snapshots in #1900's survey were 0.054 s apart (18.5 a
/// second): there the steepest slope surveyed (about 160 units a second)
/// moves the origin 8.6 a snapshot, still a ground crouch.
#[test]
fn at_the_slowest_snapshot_rate_surveyed_a_slope_crouch_is_on_the_ground() {
    for rise in [8.6, -8.6] {
        assert!(
            is_ground_flip(
                Some(snapshot(1.0, 100.0, false)),
                snapshot(1.054, 100.0 + rise, false),
                snapshot(1.108, 82.0 + 2.0 * rise, true)
            ),
            "{rise}"
        );
    }
}

/// At the same 0.054 s a pop is as big as ever, so the duck after it is
/// still in the air.
#[test]
fn at_the_slowest_snapshot_rate_surveyed_a_duck_after_a_pop_is_in_the_air() {
    assert!(!is_ground_flip(
        Some(snapshot(1.0, 100.0, false)),
        snapshot(1.054, 114.5, false),
        snapshot(1.108, 111.5, true)
    ));
}

#[test]
fn a_crouch_held_for_one_snapshot_flips_on_the_ground_both_ways() {
    let (stand, crouched) = (snapshot(1.0, 100.0, false), snapshot(1.033, 82.0, true));
    assert!(is_ground_flip(None, stand, crouched));
    assert!(is_ground_flip(
        Some(stand),
        crouched,
        snapshot(1.066, 100.0, false)
    ));
}

/// A crouched player standing for one snapshot, then in the small hull with
/// no step (going prone fits, #1900): not a crouch.
#[test]
fn a_small_hull_with_no_step_after_a_stand_up_is_not_on_the_ground() {
    assert!(!is_ground_flip(
        Some(snapshot(1.0, 82.0, true)),
        snapshot(1.033, 100.0, false),
        snapshot(1.066, 100.0, true)
    ));
}

#[test]
fn a_duck_for_one_snapshot_in_the_air_is_in_the_air_both_ways() {
    // Falling 3 units a snapshot.
    let (stand, ducked) = (snapshot(1.0, 100.0, false), snapshot(1.033, 97.0, true));
    assert!(!is_ground_flip(None, stand, ducked));
    assert!(!is_ground_flip(
        Some(stand),
        ducked,
        snapshot(1.066, 94.0, false)
    ));
}

#[test]
fn a_stand_up_at_the_end_of_a_crouched_fall_is_still_read_by_its_step() {
    // Falling crouched 10 units a snapshot, landing as he stands: the stand-up
    // keeps the step test alone.
    assert!(is_ground_flip(
        Some(snapshot(1.0, 100.0, true)),
        snapshot(1.033, 90.0, true),
        snapshot(1.066, 98.0, false)
    ));
}

#[test]
fn a_gap_says_nothing() {
    assert!(!is_ground_flip(
        None,
        snapshot(1.0, 100.0, false),
        snapshot(1.3, 82.0, true)
    ));
}

#[test]
fn the_smoothstep_inverse_undoes_it() {
    for x in [0.0, 0.1, 0.25, 0.5, 0.8, 1.0] {
        assert!((smoothstep_inverse(smoothstep(x)) - x).abs() < 1e-6, "{x}");
    }
}

#[test]
fn standing_and_crouched_rest_at_the_games_own_heights() {
    let mut sim = crouch(1.0, 10.0, 3.0);
    // 58 = 36 below the standing origin... feet 64, eye 22 above 100.
    assert!((sim.camera(0.5) - 58.0).abs() < 1e-3);
    run(&mut sim, 0.5, 2.0, 120.0);
    assert!((sim.camera(2.0) - 36.0).abs() < 1e-3, "{}", sim.camera(2.0));
}

#[test]
fn going_down_follows_povs_curve_from_the_flip() {
    let down = 1.0;
    for fps in [60.0, 120.0, 300.0] {
        let mut sim = crouch(down, 10.0, 3.0);
        let frames = run(&mut sim, 0.5, 2.0, fps);
        // The flip arrives with the first crouched snapshot at or after 1.0.
        // The ease starts on the first frame that sees the flip.
        let flip = (down / SNAP).ceil() * SNAP;
        let seen = frames.iter().find(|(t, _)| *t >= flip).unwrap().0;
        for (t, cam) in frames {
            let since = f64::from(t - seen);
            let want = 58.0 - 22.0 * smoothstep(since / DUCK_SECONDS) as f32;
            assert!(
                (cam - want).abs() < 0.6,
                "{fps} fps at {t:.3}: camera {cam:.2}, POV's curve {want:.2}"
            );
        }
    }
}

#[test]
fn half_way_down_takes_the_same_time_at_any_frame_rate() {
    let mut halves = vec![];
    for fps in [60.0, 120.0, 300.0] {
        let mut sim = crouch(1.0, 10.0, 3.0);
        let frames = run(&mut sim, 0.9, 2.0, fps);
        let half = frames.iter().find(|(_, c)| *c <= 47.0).unwrap().0;
        halves.push(half);
    }
    for h in &halves {
        // Two 60 fps frames: the frame that sees the flip, and the frame
        // that finds the camera past half-way.
        assert!((h - halves[0]).abs() <= 2.0 / 60.0 + 1e-4, "{halves:?}");
    }
}

#[test]
fn getting_up_rises_at_povs_rate() {
    let mut sim = crouch(1.0, 2.0, 3.0);
    let frames = run(&mut sim, 1.0, 2.6, 300.0);
    let flip = (2.0 / SNAP).ceil() * SNAP;
    let up = frames
        .iter()
        .find(|(t, c)| *t >= flip && *c >= 57.9)
        .unwrap()
        .0;
    // POV: 17 to go after the first frame, at 160 u/s, about 0.11 s.
    assert!((up - flip - 0.106).abs() < 0.01, "{}", up - flip);
    // And never below crouch height or above standing on the way.
    assert!(frames.iter().all(|(_, c)| (35.9..=58.1).contains(c)));
}

#[test]
fn a_crouch_let_go_half_way_down_comes_straight_back_up() {
    // Down at 1.0, up at 1.2: the ease is about half-way.
    let mut sim = crouch(1.0, 1.2, 3.0);
    let frames = run(&mut sim, 0.9, 2.0, 300.0);
    let lowest = frames.iter().map(|(_, c)| *c).fold(f32::MAX, f32::min);
    assert!(lowest > 44.0 && lowest < 52.0, "lowest {lowest}");
    // No jump between frames anywhere: at most POV's own first-frame rise.
    for w in frames.windows(2) {
        assert!((w[1].1 - w[0].1).abs() <= 5.01, "{w:?}");
    }
    assert!((frames.last().unwrap().1 - 58.0).abs() < 1e-3);
}

#[test]
fn a_crouch_in_the_air_is_left_to_the_game() {
    // A jump: the origin rises and falls smoothly, and the hull flips
    // with no step in it.
    let mut sim = Sim::new();
    for i in 0..90 {
        let t = i as f32 * SNAP;
        let z = 100.0 + (60.0 * (t - 1.0) - 400.0 * (t - 1.0) * (t - 1.0)).max(0.0);
        sim.snap(t, z, t >= 1.05);
    }
    for (t, cam) in run(&mut sim, 0.5, 2.5, 120.0) {
        let drawn = sim.drawn(t);
        let snapshot_small = t >= (1.05 / SNAP).ceil() * SNAP;
        let game = drawn + if snapshot_small { 18.0 } else { 22.0 } - 64.0;
        assert!(
            (cam - game).abs() < 1e-3,
            "{t:.3}: {cam} vs the game's {game}"
        );
    }
}

#[test]
fn a_seek_settles_without_an_ease() {
    let mut sim = crouch(1.0, 10.0, 6.0);
    run(&mut sim, 0.5, 1.1, 120.0);
    // Jump ahead to 5.0, crouched: straight to crouch height.
    assert!((sim.camera(5.0) - 36.0).abs() < 1e-3);
}

#[test]
fn a_crouch_at_the_top_of_a_climb_waits_for_the_drawn_origin() {
    // Rising 16 units a snapshot up to z 180, then crouching there: the
    // drawn origin is still well below 180 when the flip arrives.
    let mut sim = Sim::new();
    for i in 0..90 {
        let t = i as f32 * SNAP;
        let (z, small) = match i {
            0..30 => (100.0, false),
            30..35 => (100.0 + 16.0 * (i - 29) as f32, false),
            35 => (180.0, false),
            _ => (162.0, true),
        };
        sim.snap(t, z, small);
    }
    let frames = run(&mut sim, 0.8, 2.5, 300.0);
    // The climb moves the drawn origin 1.6 units a frame at 300 fps; the
    // ease far less. The hull's 18-unit step must not show as a jump.
    for w in frames.windows(2) {
        assert!((w[1].1 - w[0].1).abs() < 2.0, "{w:?}");
    }
    let last = frames.last().unwrap().1;
    assert!((last - (162.0 + 18.0 - 64.0)).abs() < 1e-3, "{last}");
}

#[test]
fn a_clock_stepping_back_a_moment_keeps_the_ease_going() {
    let mut sim = crouch(1.0, 10.0, 3.0);
    run(&mut sim, 0.9, 1.15, 120.0);
    let before = sim.camera(1.15);
    // HLTV playback's clock steps back a millisecond or two (#927).
    let back = sim.camera(1.1485);
    assert!((back - before).abs() < 0.3, "{before} then {back}");
    assert!(back > 37.0, "settled at crouch height: {back}");
}

#[test]
fn a_seek_back_settles_without_an_ease() {
    let mut sim = crouch(1.0, 10.0, 6.0);
    run(&mut sim, 0.5, 5.0, 60.0);
    // Back to just after the flip, before the ease would be done.
    let mut ease_from_scratch = crouch(1.0, 10.0, 6.0);
    let settled = ease_from_scratch.camera(1.1);
    assert!((sim.camera(1.1) - settled).abs() < 1e-3);
    assert!((settled - 36.0).abs() < 1e-3);
}

/// A backward seek rewinds to the start and steps
/// forward 5 s a frame (#1137); landing just after a flip, the camera is
/// where the game puts it, not part-way down an ease.
#[test]
fn stepping_forward_in_five_second_steps_lands_at_the_games_height() {
    let mut sim = crouch(11.0, 30.0, 14.0);
    for t in [0.0, 5.0, 10.0] {
        sim.camera(t);
    }
    let landing = 11.1;
    let cam = sim.camera(landing);
    let game = sim.drawn(landing) + 18.0 - 64.0;
    assert!(
        (cam - game).abs() < 1e-3,
        "camera {cam} vs the game's {game}"
    );
}

#[test]
fn a_new_player_starts_where_the_game_has_him() {
    let mut sim = crouch(1.0, 10.0, 3.0);
    run(&mut sim, 0.5, 1.15, 120.0);
    let mut frame = Frame {
        time: 1.16,
        interp: f64::from(INTERP),
        target: 7,
        drawn: [0.0, 0.0, 82.0],
        newest: seen(1.15, 82.0, true),
        previous: seen(1.12, 82.0, true),
        history: History::new(std::iter::empty()),
        upcoming_down: None,
    };
    assert_eq!(sim.ease.eye_height(&frame), 18.0);
    frame.time += 0.01;
    assert_eq!(sim.ease.eye_height(&frame), 18.0);
}

#[test]
fn walking_down_a_slope_crouched_keeps_the_resting_height() {
    // Crouched and moving down 3 units a snapshot.
    let mut sim = Sim::new();
    for i in 0..60 {
        let t = i as f32 * SNAP;
        sim.snap(t, 82.0 - 3.0 * i as f32, true);
    }
    for (t, _) in run(&mut sim, 0.5, 1.8, 120.0) {
        let frame_h = sim.camera(t) - (sim.drawn(t) - 64.0);
        assert!((frame_h - 18.0).abs() < 1e-3, "{t}: {frame_h}");
    }
}

/// The crouch from `crouch(down, ..)` as the demo file has it: the flip
/// is the first small-hull snapshot.
fn with_timeline(mut sim: Sim, down: f32) -> Sim {
    let flip = sim
        .snapshots
        .iter()
        .find(|s| s.msg_time >= down)
        .unwrap()
        .msg_time;
    sim.timeline = vec![flip];
    sim
}

#[test]
fn looking_ahead_the_ease_ends_as_the_flip_arrives() {
    for fps in [60.0, 120.0, 300.0] {
        let mut sim = with_timeline(crouch(1.0, 10.0, 3.0), 1.0);
        let flip = sim.timeline[0];
        let frames = run(&mut sim, 0.2, 2.0, fps);
        let start = f64::from(flip) - LEAD_SECONDS;
        for (t, cam) in frames {
            // POV's curve, ending at the flip (within a frame either way).
            let want = 58.0 - 22.0 * smoothstep((f64::from(t) - start) / DUCK_SECONDS) as f32;
            assert!(
                (cam - want).abs() < 22.0 * 1.5 / 0.4 / fps + 0.6,
                "{fps} fps at {t:.3}: camera {cam:.2}, POV's curve {want:.2}"
            );
        }
    }
}

#[test]
fn looking_ahead_doesnt_start_an_ease_it_missed_the_start_of() {
    // Starts watching 0.2 s before the flip, half-way through where the
    // look-ahead ease would be: it waits for the flip, as without one.
    let mut sim = with_timeline(crouch(1.0, 10.0, 3.0), 1.0);
    let flip = sim.timeline[0];
    let frames = run(&mut sim, flip - 0.2, flip - 0.01, 120.0);
    assert!(
        frames.iter().all(|(_, cam)| (cam - 58.0).abs() < 1e-3),
        "{frames:?}"
    );
}

#[test]
fn a_looked_ahead_flip_that_never_comes_lets_the_camera_back_up() {
    // The file says he crouches at 1.0; the playback has him stand.
    let mut sim = crouch(100.0, 100.0, 3.0);
    sim.timeline = vec![1.0];
    let frames = run(&mut sim, 0.2, 2.0, 120.0);
    let lowest = frames.iter().map(|f| f.1).fold(f32::MAX, f32::min);
    assert!(lowest < 45.0, "the ease never started: {lowest}");
    let (_, end) = frames.last().unwrap();
    assert!((end - 58.0).abs() < 1e-3, "still down at the end: {end}");
}

#[test]
fn a_looked_ahead_flip_the_file_stops_promising_lets_the_camera_up_at_once() {
    // Half-way down into a crouch due at 1.0, a seek moves the clock
    // difference and the file has no crouch coming any more: the camera
    // is back up in POV's stand-up time, not after the flip was due.
    let mut sim = crouch(100.0, 100.0, 3.0);
    sim.timeline = vec![1.0];
    let before = run(&mut sim, 0.2, 0.75, 120.0);
    let (_, at_seek) = before.last().unwrap();
    assert!(*at_seek < 52.0, "the ease never started: {at_seek}");
    sim.timeline.clear();
    let after = run(&mut sim, 0.76, 0.9, 120.0);
    let (_, end) = after.last().unwrap();
    assert!((end - 58.0).abs() < 1e-3, "still down at 0.9: {end}");
}

#[test]
fn a_looked_ahead_ease_first_seen_late_waits_for_the_flip() {
    // The timeline lands 0.16 s after this crouch's ease should have
    // started: starting it there would drop the camera 8 units at once.
    let mut sim = crouch(1.0, 10.0, 3.0);
    let flip = sim
        .snapshots
        .iter()
        .find(|s| s.small_hull)
        .unwrap()
        .msg_time;
    let start = flip - LEAD_SECONDS as f32;
    run(&mut sim, 0.2, start + 0.15, 120.0);
    sim.timeline = vec![flip];
    let frames = run(&mut sim, start + 0.16, flip - 0.01, 120.0);
    assert!(
        frames.iter().all(|(_, cam)| (cam - 58.0).abs() < 1e-3),
        "{frames:?}"
    );
}

/// The demo file's ground crouches over the sim's snapshots, read the way
/// `lookahead::timeline` reads them: every flip into the small hull that
/// [`is_ground_flip`] calls on the ground.
fn with_ground_crouches(mut sim: Sim) -> Sim {
    let s = &sim.snapshots;
    sim.timeline = (1..s.len())
        .filter(|&k| {
            let older = k.checked_sub(2).map(|o| s[o]);
            s[k].small_hull && !s[k - 1].small_hull && is_ground_flip(older, s[k - 1], s[k])
        })
        .map(|k| s[k].msg_time)
        .collect();
    sim
}

/// The camera's height above the drawn origin, and the game's own at the
/// same frame (22 standing, 18 in the small hull, by the newest snapshot).
fn added_and_games(sim: &mut Sim, t: f32) -> (f32, f32) {
    let added = sim.camera(t) - (sim.drawn(t) - 64.0);
    let small = sim.snapshots[sim.newest_seen(t)].small_hull;
    (added, if small { 18.0 } else { 22.0 })
}

/// `wsod25_ply2_m1_h1_hltv`, icyHOT seanality, 26:41:67-26:42:97 on the
/// viewdemo bar (#1900), times from demo file time 1571.6 (the bar's clock,
/// `svc_time`, is 30.01 s later): standing in a doorway, two duck-taps,
/// each followed by a duck held in the air and a crouched landing; he
/// stands up on the ground between them.
const SEANALITY_DUCK_TAPS: [(f32, f32, bool); 40] = [
    (0.0625, -411.97, false),
    (0.0962, -411.97, false),
    (0.1288, -411.97, false),
    (0.1610, -411.97, false),
    (0.1937, -394.00, false),
    (0.2268, -395.00, false),
    (0.2597, -398.03, true),
    (0.2918, -399.81, true),
    (0.3236, -403.06, true),
    (0.3564, -408.53, true),
    (0.3889, -413.66, true),
    (0.4221, -419.34, true),
    (0.4552, -429.97, true),
    (0.4863, -429.97, true),
    (0.5185, -429.97, true),
    (0.5503, -411.97, false),
    (0.5833, -411.97, false),
    (0.6166, -411.97, false),
    (0.6487, -411.97, false),
    (0.6822, -411.97, false),
    (0.7145, -411.97, false),
    (0.7486, -411.97, false),
    (0.7807, -411.97, false),
    (0.8149, -411.97, false),
    (0.8475, -411.97, false),
    (0.8813, -411.97, false),
    (0.9140, -411.97, false),
    (0.9469, -411.97, false),
    (0.9779, -411.97, false),
    (1.0096, -411.97, false),
    (1.0411, -411.97, false),
    (1.0721, -394.31, false),
    (1.1045, -395.44, true),
    (1.1382, -398.03, true),
    (1.1701, -400.81, true),
    (1.2014, -405.66, true),
    (1.2333, -410.12, true),
    (1.2650, -415.31, true),
    (1.2993, -423.53, true),
    (1.3336, -429.97, true),
];

#[test]
fn the_demo_file_lists_no_ground_crouch_for_a_duck_tap() {
    let mut sim = Sim::new();
    for (t, z, small) in SEANALITY_DUCK_TAPS {
        sim.snap(t, z, small);
    }
    assert!(with_ground_crouches(sim).timeline.is_empty());
}

#[test]
fn the_camera_stays_at_standing_height_before_a_duck_tap() {
    // Before #1900 the look-ahead read the second tap's duck as a ground
    // crouch and eased the camera 22 units down over the 0.4 s before it,
    // while he still stood. Both taps are now left to the game, at any frame
    // rate, with the look-ahead and without, seen on time or late. The ground
    // stand-up between them eases as it should, so each tap is watched on
    // its own: from before the first, and from after that stand-up's step
    // is drawn through, early enough for a look-ahead ease to start in it
    // (`a_listed_duck_tap_would_sink_the_camera_in_the_watched_window`).
    for (from, to) in [(0.07, 0.54), (SECOND_TAP_WATCHED_FROM, 1.45)] {
        for fps in [20.0, 60.0, 144.0, 300.0] {
            for arrives_after in [0.0, 0.02, 0.05] {
                for look_ahead in [false, true] {
                    let mut sim = seanality_duck_taps(arrives_after);
                    if look_ahead {
                        sim = with_ground_crouches(sim);
                    }
                    assert_game_heights(
                        &mut sim,
                        (from, to),
                        fps,
                        &format!("{fps} fps, {arrives_after} s late, look-ahead {look_ahead}"),
                    );
                }
            }
        }
    }
}

/// Where the camera starts watching the second duck-tap: the stand-up before
/// it is drawn through by 0.65, and a look-ahead ease for its duck (flip at
/// 1.1045) would start from about 0.69.
const SECOND_TAP_WATCHED_FROM: f32 = 0.66;

fn seanality_duck_taps(arrives_after: f32) -> Sim {
    let mut sim = Sim::new();
    sim.arrives_after = arrives_after;
    for (t, z, small) in SEANALITY_DUCK_TAPS {
        sim.snap(t, z, small);
    }
    sim
}

#[test]
fn a_listed_duck_tap_would_sink_the_camera_in_the_watched_window() {
    // The bug's listing put back by hand: the look-ahead then eases the
    // camera down before the second tap's duck inside the window the test
    // above watches, so that test would see the sink if the file listed it.
    for fps in [20.0, 60.0, 144.0, 300.0] {
        let mut sim = seanality_duck_taps(0.0);
        sim.timeline = vec![1.1045];
        let mut lowest = f32::MAX;
        let mut t = SECOND_TAP_WATCHED_FROM;
        while t < 1.1045 {
            lowest = lowest.min(added_and_games(&mut sim, t).0);
            t += 1.0 / fps;
        }
        assert!(lowest < 12.0, "{fps} fps: lowest {lowest:.2} added");
    }
}

/// Every frame from `window.0` to `window.1` at `fps` adds exactly the
/// game's own height to the drawn origin.
fn assert_game_heights(sim: &mut Sim, window: (f32, f32), fps: f32, case: &str) {
    let mut t = window.0;
    while t <= window.1 {
        let (added, games) = added_and_games(sim, t);
        assert!(
            (added - games).abs() < 1e-3,
            "{case}, {t:.3}: {added:.2} added, the game's {games}"
        );
        t += 1.0 / fps;
    }
}

#[test]
fn a_crouch_walking_up_a_slope_still_eases_ahead_of_its_flip() {
    // Rising 5 units a snapshot, then crouching without stopping: the
    // look-ahead still lists it and the camera follows POV's curve.
    let mut sim = Sim::new();
    for i in 0..90 {
        let t = i as f32 * SNAP;
        let small = i >= 45;
        let z = 100.0 + 5.0 * i as f32 - if small { 18.0 } else { 0.0 };
        sim.snap(t, z, small);
    }
    let mut sim = with_ground_crouches(sim);
    assert_eq!(sim.timeline, vec![45.0 * SNAP]);
    let flip = sim.timeline[0];
    let start = f64::from(flip) - LEAD_SECONDS;
    for (t, _) in run(&mut sim, 0.6, flip - 0.01, 120.0) {
        let (added, _) = added_and_games(&mut sim, t);
        let want = 22.0 - 22.0 * smoothstep((f64::from(t) - start) / DUCK_SECONDS) as f32;
        assert!(
            (added - want).abs() < 22.0 * 1.5 / 0.4 / 120.0 + 0.6,
            "{t:.3}: {added:.2} added, POV's curve {want:.2}"
        );
    }
}

#[test]
fn a_crouch_walking_up_stairs_is_left_to_the_game() {
    // Walking up 16-unit stairs at the duck's slower pace, a step every 6
    // snapshots (0.2 s), with the flip in the snapshot right after a step or
    // in the same one: the step puts 16 units in one snapshot and none in the
    // others, so the flip never shows the hull's 18 against the motion and
    // the camera does what the game's does.
    for flip in [31, 30] {
        let mut sim = Sim::new();
        for i in 0..60 {
            let t = i as f32 * SNAP;
            let small = i >= flip;
            let stairs = (i / 6).min(7) as f32;
            let z = 100.0 + 16.0 * stairs - if small { 18.0 } else { 0.0 };
            sim.snap(t, z, small);
        }
        let mut sim = with_ground_crouches(sim);
        assert!(sim.timeline.is_empty(), "flip {flip}: {:?}", sim.timeline);
        assert_game_heights(&mut sim, (0.5, 1.9), 120.0, &format!("stairs, flip {flip}"));
    }
}

/// The first snapshot at or after `t`: when a flip at `t` arrives.
fn arrival(sim: &Sim, t: f32) -> f32 {
    sim.snapshots
        .iter()
        .find(|s| s.msg_time >= t)
        .unwrap()
        .msg_time
}

/// Frames at 120 a second from `from` to `to`, with none inside `gap`:
/// the game hitching.
fn run_with_hitch(sim: &mut Sim, from: f32, to: f32, gap: (f32, f32)) -> Vec<(f32, f32)> {
    let mut frames = run(sim, from, gap.0, 120.0);
    frames.extend(run(sim, gap.1, to, 120.0));
    frames
}

/// The camera stays between crouch and standing height, with and without
/// the look-ahead, however the drawn origin crosses the step.
fn assert_between_crouch_and_standing(frames: &[(f32, f32)]) {
    for (t, cam) in frames {
        assert!(
            (35.5..=58.5).contains(cam),
            "{t:.3}: camera {cam:.2}, outside crouch (36) to standing (58)"
        );
    }
}

#[test]
fn a_hitch_over_a_crouchs_flip_keeps_the_camera_at_crouch_height() {
    // #1791: the frame that sees the flip is 0.09 s after the one before,
    // so the drawn origin is already 4 units into the step on it. Read as
    // "not at the step yet", none of the step was shown for 0.35 s and
    // the camera sat 18 units under crouch height.
    for look_ahead in [false, true] {
        let mut sim = crouch(1.0, 10.0, 3.0);
        let flip = arrival(&sim, 1.0);
        if look_ahead {
            sim.timeline = vec![flip];
        }
        let frames = run_with_hitch(&mut sim, 0.2, 2.0, (flip - 0.005, flip + 0.085));
        assert_between_crouch_and_standing(&frames);
        let (_, end) = frames.last().unwrap();
        assert!((end - 36.0).abs() < 1e-3, "look-ahead {look_ahead}: {end}");
    }
}

#[test]
fn a_hitch_over_a_stand_ups_flip_keeps_the_camera_at_standing_height() {
    let mut sim = crouch(1.0, 2.0, 3.0);
    let flip = arrival(&sim, 2.0);
    let frames = run_with_hitch(&mut sim, 1.0, 2.6, (flip - 0.005, flip + 0.085));
    assert_between_crouch_and_standing(&frames);
    let (_, end) = frames.last().unwrap();
    assert!((end - 58.0).abs() < 1e-3, "{end}");
}

#[test]
fn frames_further_apart_than_the_snapshots_keep_the_crouch_height() {
    // #1791's demo: snapshots about every 0.053 s, drawn at 20 frames a
    // second (an in-game run with `host_framerate 0.05` dropped the
    // camera 18 units under crouch height this way).
    // Every phase of the frames against the snapshots, with snapshots seen
    // 0.03 s late and 0.05 s late (the latest the traces had).
    for phase in 0..10 {
        for arrives_after in [0.03, 0.05] {
            for look_ahead in [false, true] {
                let mut sim = Sim::new();
                sim.arrives_after = arrives_after;
                for i in 0..60 {
                    let t = i as f32 * 0.053;
                    let small = (1.0..2.5).contains(&t);
                    sim.snap(t, if small { 82.0 } else { 100.0 }, small);
                }
                if look_ahead {
                    sim.timeline = vec![arrival(&sim, 1.0)];
                }
                let frames = run(&mut sim, 0.2 + phase as f32 * 0.005, 3.0, 20.0);
                assert_between_crouch_and_standing(&frames);
                let case =
                    format!("phase {phase}, {arrives_after} s late, look-ahead {look_ahead}");
                assert_crouched_then_standing(&frames, (1.6, 2.4), 2.85, &case);
            }
        }
    }
}

/// Exactly crouch height (36) through `crouched`, and standing height (58)
/// from `standing_from` on.
fn assert_crouched_then_standing(
    frames: &[(f32, f32)],
    crouched: (f32, f32),
    standing_from: f32,
    case: &str,
) {
    for (t, cam) in frames {
        if (crouched.0..crouched.1).contains(t) {
            assert!(
                (cam - 36.0).abs() < 0.6,
                "{case}, {t:.3}: camera {cam:.2}, not crouched"
            );
        }
        if *t >= standing_from {
            assert!(
                (cam - 58.0).abs() < 0.6,
                "{case}, {t:.3}: camera {cam:.2}, not standing"
            );
        }
    }
}

/// Snapshots every `every` s from 0 to `end`, crouched (origin 82) from
/// `down` to `up`.
fn crouch_every(every: f32, down: f32, up: f32, end: f32) -> Sim {
    let mut sim = Sim::new();
    let mut i = 0;
    loop {
        let t = i as f32 * every;
        if t > end {
            break;
        }
        let small = t >= down && t < up;
        sim.snap(t, if small { 82.0 } else { 100.0 }, small);
        i += 1;
    }
    sim
}

#[test]
fn a_flip_seen_late_with_no_hitch_keeps_the_crouch_height() {
    // Snapshots 0.08 s apart, each seen 0.04 s late, smooth 144 fps: the
    // frame that sees the flip has the drawn origin already 4.5 units into
    // the step. The commonest way a normal frame rate meets #1791.
    for look_ahead in [false, true] {
        let mut sim = crouch_every(0.08, 1.0, 2.0, 3.2);
        sim.arrives_after = 0.04;
        if look_ahead {
            sim.timeline = vec![arrival(&sim, 1.0)];
        }
        let frames = run(&mut sim, 0.2, 3.0, 144.0);
        let case = format!("look-ahead {look_ahead}");
        assert_within_the_games_overshoot(&frames, &case);
        assert_crouched_then_standing(&frames, (1.55, 2.0), 2.3, &case);
    }
}

/// Between crouch and standing height, give or take the game's own
/// overshoot past a step when the render time runs past the newest snapshot
/// (a fifth of 18, see [`Sim::drawn`]), which moves the camera with it.
/// Anything further is the ease.
fn assert_within_the_games_overshoot(frames: &[(f32, f32)], case: &str) {
    for (t, cam) in frames {
        assert!(
            (31.9..=62.1).contains(cam),
            "{case}, {t:.3}: camera {cam:.2}, outside crouch (36) to standing (58) and the overshoot"
        );
    }
}

#[test]
fn a_flip_seen_late_at_a_50_ms_interpolation_keeps_the_crouch_height() {
    // `ex_interp 0.05`: the drawn origin runs past the newest snapshot
    // until the next arrives, so the frame that sees the flip jumps most of
    // the way across the step at once. In game, dev's rule left the camera
    // 18 under crouch height or 18 over standing for 0.3 s on most ground
    // crouches this way, on POST and PRE (#1793).
    for (every, arrives_after) in [(0.08, 0.04), (0.053, 0.03), (1.0 / 30.0, 0.02)] {
        for fps in [60.0, 144.0] {
            let mut sim = crouch_every(every, 1.0, 2.0, 3.2);
            sim.arrives_after = arrives_after;
            sim.interp = 0.05;
            let frames = run(&mut sim, 0.2, 3.0, fps);
            let case = format!("snapshots {every} s apart, {arrives_after} s late, {fps} fps");
            assert_within_the_games_overshoot(&frames, &case);
            assert_crouched_then_standing(&frames, (1.55, 2.0), 2.3, &case);
        }
    }
}

#[test]
fn two_flips_in_one_frame_show_the_second_as_it_is_drawn() {
    // One frame, 0.09 s after the last, sees a crouch with no origin step
    // (read as in the air: the ease settles) and the stand-up after it,
    // already 4 units across.
    let mut ease = CrouchEase::new();
    let mut frame = Frame {
        time: 1.00,
        interp: f64::from(INTERP),
        target: 3,
        drawn: [0.0, 0.0, -400.0],
        newest: seen(0.98, -400.0, false),
        previous: seen(0.95, -400.0, false),
        history: History::new(std::iter::empty()),
        upcoming_down: None,
    };
    assert_eq!(ease.eye_height(&frame), 22.0);
    frame.time = 1.05;
    assert_eq!(ease.eye_height(&frame), 22.0);
    frame.previous = seen(1.02, -400.0, true);
    frame.newest = seen(1.05, -382.0, false);
    for i in 0..30 {
        frame.time = 1.127 + f64::from(i) / 120.0;
        let along = ((frame.time as f32 - INTERP - 1.02) / 0.03).clamp(0.0, 1.2);
        frame.drawn[2] = -400.0 + 18.0 * along;
        let added = ease.eye_height(&frame);
        let want = STAND_EYE + HULL_STEP * (1.0 - along.min(1.0)) - ease.depth;
        assert!((added - want).abs() < 0.01, "{}: {added}", frame.time);
    }
}

/// `wsod25_grp1_h1_hltv`, dicE Gorilla, about 2313.6 s on the server clock:
/// walking down a slope, a duck-tap's pop (up 17.5 in one snapshot), then the
/// hull flips with a 1-unit drop as he ducks in the air. Before #1900 the
/// ground test read that as a crouch's 18-unit step (#1792's case 2). It is
/// left to the game, with the look-ahead and without.
#[test]
fn a_duck_after_a_duck_taps_pop_on_a_slope_is_left_to_the_game() {
    for look_ahead in [false, true] {
        let mut sim = duck_tap_on_a_slope();
        if look_ahead {
            sim = with_ground_crouches(sim);
            assert!(sim.timeline.is_empty(), "{:?}", sim.timeline);
        }
        assert_game_heights(
            &mut sim,
            (0.15, 0.5),
            60.0,
            &format!("look-ahead {look_ahead}"),
        );
    }
}

/// The snapshots of [`a_duck_after_a_duck_taps_pop_on_a_slope_is_left_to_the_game`].
fn duck_tap_on_a_slope() -> Sim {
    let mut sim = Sim::new();
    sim.arrives_after = 0.02;
    for (t, z, small) in [
        (0.000, -506.0, false),
        (0.035, -507.5, false),
        (0.070, -509.0, false),
        (0.105, -510.5, false),
        (0.140, -512.50, false),
        (0.180, -515.38, false),
        (0.216, -517.38, false),
        (0.239, -518.81, false),
        (0.278, -501.31, false),
        (0.302, -502.34, true),
        (0.339, -504.56, true),
        (0.374, -507.78, true),
        (0.408, -511.97, true),
        (0.435, -516.03, true),
        (0.474, -523.09, true),
        (0.500, -527.22, true),
    ] {
        sim.snap(t, z, small);
    }
    sim
}

/// `wsod25_grp1_h1_hltv`, gskiLL motiv, 425.87-426.42 s on the server clock:
/// a 0.1 s crouch walking up a gentle ramp. The crouched origin rises off
/// the down step's end, which it was once waited to reach: the camera stayed
/// up to 18 above standing height for 0.35 s (#1792's case 1).
#[test]
fn a_short_crouch_on_a_rising_ramp_shows_its_steps_as_they_are_drawn() {
    let mut sim = Sim::new();
    sim.arrives_after = 0.02;
    // Times from 425.8652 s.
    for (t, z, small) in [
        (0.0000, -536.97, false),
        (0.0365, -536.62, false),
        (0.0584, -536.50, false),
        (0.0901, -536.22, false),
        (0.1212, -535.97, false),
        (0.1546, -553.69, true),
        (0.1895, -553.25, true),
        (0.2244, -552.94, true),
        (0.2582, -534.66, false),
        (0.2928, -534.19, false),
        (0.3239, -533.50, false),
        (0.3572, -532.06, false),
        (0.3907, -531.03, false),
        (0.4153, -530.50, false),
        (0.4579, -527.97, false),
        (0.4891, -527.97, false),
        (0.5210, -527.97, false),
        (0.5551, -527.97, false),
        (0.5898, -527.97, false),
        (0.6248, -527.97, false),
        (0.6598, -527.97, false),
        (0.6948, -527.97, false),
        (0.7348, -527.97, false),
        (0.7748, -527.97, false),
    ] {
        sim.snap(t, z, small);
    }
    for fps in [20.0, 60.0, 144.0] {
        sim.ease = CrouchEase::new();
        assert_step_shown_as_drawn(&mut sim, (0.05, 0.75), fps, 0.1, &format!("{fps} fps"));
    }
}

/// `ktps9qf-dice_clinic_m2_harr_h1_hltv`, dicE stealthlol, 501.70-502.14 s
/// on the server clock: a crouched fall lands at -351.84, bounces and
/// settles at -351.19, and the stand-up's flip follows one snapshot later.
/// On its way down to the landing the drawn origin passes -351.19, the
/// stand-up step's start, in an earlier interval: not the step (#1792's
/// case 4).
#[test]
fn a_stand_up_right_after_a_crouched_landing_shows_its_step_as_it_is_drawn() {
    const SNAPSHOTS: [(f32, f32, bool); 40] = [
        (0.7003, -328.84, true),
        (0.7087, -330.75, true),
        (0.7182, -333.78, true),
        (0.7368, -339.59, true),
        (0.7462, -342.94, true),
        (0.7546, -346.03, true),
        (0.7641, -348.28, true),
        (0.7725, -351.84, true),
        (0.7910, -347.97, true),
        (0.8005, -348.53, true),
        (0.8089, -349.12, true),
        (0.8174, -349.50, true),
        (0.8259, -349.88, true),
        (0.8353, -350.22, true),
        (0.8527, -351.19, true),
        (0.8622, -335.59, false),
        (0.8705, -335.81, false),
        (0.8789, -336.03, false),
        (0.8884, -336.19, false),
        (0.9070, -336.34, false),
        (0.9158, -336.25, false),
        (0.9245, -336.12, false),
        (0.9331, -335.97, false),
        (0.9427, -335.78, false),
        (0.9603, -334.78, false),
        (0.9688, -334.44, false),
        (0.9774, -333.94, false),
        (0.9951, -333.19, false),
        (1.0121, -332.31, false),
        (1.0206, -331.72, false),
        (1.0292, -331.19, false),
        (1.0384, -330.81, false),
        (1.0555, -329.84, false),
        (1.0651, -329.28, false),
        (1.0736, -328.84, false),
        (1.0831, -328.69, false),
        (1.0923, -328.25, false),
        (1.1093, -327.94, false),
        (1.1178, -327.88, false),
        (1.1263, -327.84, false),
    ];
    for fps in [60.0, 120.0, 144.0, 300.0] {
        for arrives_after in [0.0, 0.02] {
            for phase in 0..8 {
                let mut sim = Sim::new();
                sim.arrives_after = arrives_after;
                for (t, z, small) in SNAPSHOTS {
                    sim.snap(t, z, small);
                }
                let from = 0.75 + phase as f32 * 0.002;
                let case = format!("{fps} fps, {arrives_after} s late, phase {phase}");
                assert_step_shown_as_drawn(&mut sim, (from, 1.12), fps, 0.6, &case);
            }
        }
    }
}

/// A crouch held for one snapshot, on flat ground (#1792's case 1).
#[test]
fn a_crouch_tapped_for_one_snapshot_shows_both_steps_as_they_are_drawn() {
    for phase in 0..10 {
        for fps in [20.0, 60.0, 144.0] {
            let mut sim = crouch(1.0, 1.0 + 0.5 * SNAP, 2.0);
            assert_eq!(sim.snapshots.iter().filter(|s| s.small_hull).count(), 1);
            let from = 0.5 + phase as f32 * 0.005;
            let case = format!("{fps} fps, phase {phase}");
            assert_step_shown_as_drawn(&mut sim, (from, 1.9), fps, 0.1, &case);
        }
    }
}

/// Snapshots 1/30 s apart of a player moving `rise` units a snapshot up to
/// the one at 1.0, then flat, whose hull is `small` up to a flip `after`
/// snapshots later and the other from it on.
fn ramp_then_flip(rise: f32, small: bool, after: usize) -> Sim {
    let mut sim = Sim::new();
    for i in 0..90 {
        let small = small != (i > 30 + after);
        let ground = 100.0 + rise * i.min(30) as f32;
        sim.snap(
            i as f32 * SNAP,
            ground - if small { HULL_STEP } else { 0.0 },
            small,
        );
    }
    sim
}

/// #1792's case 3: the drawn origin comes toward the step's start from the
/// side the step goes to, and the first frame after the flip is already
/// inside it, so its height alone doesn't say it left the ramp.
#[test]
fn a_flip_seen_late_at_the_end_of_a_ramp_shows_its_step_as_it_is_drawn() {
    // A crouch at the top of a ramp climbed standing, and a stand-up at the
    // bottom of one crouch-walked down.
    for (rise, small) in [(3.0, false), (-3.0, true)] {
        for after in [0, 1] {
            for walks in [0.0, 90.0] {
                let case = format!("rising {rise}, flip {after} later, walking {walks}");
                let sim = || {
                    let mut sim = ramp_then_flip(rise, small, after);
                    sim.walks = walks;
                    sim
                };
                let flip = (31 + after) as f32 * SNAP;
                // 120 fps with a hitch over the flip. It swallows the first
                // snapshot after it too, so a walking player's way between
                // the ones either side is a guess: within a unit.
                let within = if walks > 0.0 { 1.0 } else { 0.1 };
                let mut hitched = sim();
                run(&mut hitched, 0.5, flip - 0.005, 120.0);
                assert_step_shown_as_drawn(&mut hitched, (flip + 0.085, 2.5), 120.0, within, &case);
                // 20 fps, snapshots seen 0.03 s late.
                for phase in 0..5 {
                    let mut slow = sim();
                    slow.arrives_after = 0.03;
                    let from = 0.5 + phase as f32 * 0.01;
                    assert_step_shown_as_drawn(&mut slow, (from, 2.5), 20.0, 0.1, &case);
                }
            }
        }
    }
}

#[test]
fn a_crouch_one_snapshot_after_the_last_stair_shows_its_step_as_it_is_drawn() {
    let mut sim = Sim::new();
    for i in 0..90 {
        let small = i >= 32;
        let stairs = if i >= 30 { 18.0 } else { 0.0 };
        let hull = if small { HULL_STEP } else { 0.0 };
        sim.snap(i as f32 * SNAP, 100.0 + stairs - hull, small);
    }
    let flip = 32.0 * SNAP;
    run(&mut sim, 0.5, flip - 0.005, 120.0);
    assert_step_shown_as_drawn(&mut sim, (flip + 0.085, 2.5), 120.0, 0.1, "after a stair");
}

/// With the engine drawing up to a snapshot away from where the clock puts
/// it, and its entries up to 0.041 s before their messages, a crouch and the
/// stand-up after it on flat ground are read right, and on a walked ramp
/// within the ramp's own rise a snapshot.
#[test]
fn a_draw_time_a_snapshot_off_the_clock_keeps_the_step_as_it_is_drawn() {
    for draws_off in [-0.03, -0.015, 0.015, 0.03] {
        for entries_early in [0.007, 0.041] {
            for (rise, within) in [(0.0, 0.1), (3.0, 3.0)] {
                let mut sim = ramp_then_flip(rise, false, 0);
                sim.walks = 90.0;
                sim.draws_off = draws_off;
                sim.entries_early = entries_early;
                let case = format!("{draws_off} s off, entries {entries_early} s early, {rise} up");
                assert_step_shown_as_drawn(&mut sim, (0.5, 2.5), 144.0, within, &case);
            }
        }
    }
}

/// On flat ground at 100 updates a second, crouched from 1.0 s to 2.0 s.
fn crouch_at_a_hundred_updates() -> Sim {
    let mut sim = Sim::new();
    for i in 0..300 {
        let t = i as f32 * 0.01;
        let small = (1.0..2.0).contains(&t);
        sim.snap(t, if small { 82.0 } else { 100.0 }, small);
    }
    sim
}

/// A 20 fps frame at 100 updates a second never sees three of the five
/// snapshots it brings (#1792): the crouch and the stand-up are read from the
/// engine's position history.
#[test]
fn a_flip_among_snapshots_no_frame_sees_is_still_followed() {
    for (fps, phase) in [(20.0, 0.0), (20.0, 0.013), (20.0, 0.031), (30.0, 0.007)] {
        let mut sim = crouch_at_a_hundred_updates();
        let case = format!("{fps} fps from {phase}");
        assert_step_shown_as_drawn(&mut sim, (0.5 + phase, 2.6), fps, 0.01, &case);
    }
}

/// One 0.12 s frame over the flip: the snapshots either side of it are too
/// far apart to say anything about the step between them (#1792).
#[test]
fn a_hitch_over_a_crouch_on_flat_ground_still_eases_it() {
    for flip in [1.0, 2.0] {
        let mut sim = crouch_at_a_hundred_updates();
        for (from, to) in [(flip - 0.4, flip - 0.06), (flip + 0.06, flip + 0.4)] {
            let case = format!("the flip at {flip}, from {from}");
            assert_step_shown_as_drawn(&mut sim, (from, to), 300.0, 0.01, &case);
        }
    }
}

/// The history names no hull, and at 100 updates a second its clock steps
/// back, so two snapshots can have entries at one time: the crouch is in the
/// first of them here (`dodstudio_benchmark_anzio.dem`, at 128.49 s).
#[test]
fn the_snapshots_hidden_are_told_by_more_than_their_time() {
    let at = |time: f32, z: f32| Entry {
        time,
        origin: [0.0, 0.0, z],
    };
    let entries = [
        at(1.47, 100.0),
        at(1.46, 100.0),
        at(1.47, 82.0),
        at(1.50, 94.0),
        at(1.51, 94.0),
    ];
    let history = History::new(entries.into_iter().rev());
    assert_eq!(history.hidden(entries[0], entries[4]), &entries[1..4]);
    assert_eq!(history.hidden(entries[1], entries[4]), &entries[2..4]);
    // One whose animtime did not change has no entry: its time stands for it.
    assert_eq!(history.hidden(entries[1], at(1.51, 95.0)), &entries[2..4]);
    // Nothing between, or nothing known.
    assert!(history.hidden(entries[3], entries[4]).is_empty());
    assert!(history.hidden(at(0.5, 100.0), entries[4]).is_empty());
}

/// Another player's entries say nothing of this one's, even where the two
/// stood in the same place at the same time.
#[test]
fn a_switch_of_player_forgets_the_last_one_s_step() {
    let mut sim = crouch(1.0, 10.0, 3.0);
    run(&mut sim, 0.5, 1.02, 120.0);
    let frame = |time: f64, z: f32, newest: Seen, previous: Seen| Frame {
        time,
        interp: f64::from(INTERP),
        target: 7,
        drawn: [0.0, 0.0, z],
        newest,
        previous,
        history: History::new(std::iter::empty()),
        upcoming_down: None,
    };
    let (standing, crouched) = (seen(1.03, 100.0, false), seen(1.06, 82.0, true));
    let first = frame(1.04, 100.0, standing, seen(1.0, 100.0, false));
    assert_eq!(sim.ease.eye_height(&first), 22.0);
    // Half way through the crouch, with the engine drawing 0.02 s ahead of
    // its clock: the last player's crouch was drawn there then.
    let half_way = frame(1.125, 91.0, crouched, standing);
    let shown = sim.ease.eye_height(&half_way) - STAND_EYE + sim.ease.depth;
    assert!((shown - 9.0).abs() < 0.01, "{shown}");
}
