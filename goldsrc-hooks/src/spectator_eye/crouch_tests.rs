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
    /// #1791's in-game runs the flips were first seen 0.01-0.03 s after it.
    arrives_after: f32,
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
        }
    }

    fn snap(&mut self, t: f32, z: f32, small_hull: bool) {
        self.snapshots.push(Snapshot {
            msg_time: t,
            z,
            small_hull,
        });
    }

    /// The game's drawn origin at `t`: lerp at `t - INTERP`.
    fn drawn(&self, t: f32) -> f32 {
        let r = t - INTERP;
        let i = self
            .snapshots
            .iter()
            .rposition(|s| s.msg_time <= r)
            .unwrap_or(0);
        let a = self.snapshots[i];
        let Some(b) = self.snapshots.get(i + 1) else {
            return a.z;
        };
        let f = ((r - a.msg_time) / (b.msg_time - a.msg_time)).clamp(0.0, 1.0);
        a.z + (b.z - a.z) * f
    }

    /// Camera height above the ground (standing origin 100 = feet 64).
    fn camera(&mut self, t: f32) -> f32 {
        let n = self
            .snapshots
            .iter()
            .rposition(|s| s.msg_time + self.arrives_after <= t)
            .unwrap_or(0);
        let snapshot = self.snapshots[n];
        let previous = self.snapshots[n.saturating_sub(1)];
        let drawn_z = self.drawn(t);
        // Snapshots arrive `arrives_after` past their msg_time here.
        let upcoming_down = self
            .timeline
            .iter()
            .copied()
            .find(|f| *f > snapshot.msg_time && *f <= snapshot.msg_time + LOOK_AHEAD_SECONDS)
            .map(|f| f64::from(f + self.arrives_after));
        let frame = Frame {
            time: f64::from(t),
            target: 3,
            drawn_z,
            snapshot,
            previous,
            upcoming_down,
        };
        drawn_z + self.ease.eye_height(&frame) - 64.0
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
        target: 7,
        drawn_z: 82.0,
        snapshot: Snapshot {
            msg_time: 1.15,
            z: 82.0,
            small_hull: true,
        },
        previous: Snapshot {
            msg_time: 1.12,
            z: 82.0,
            small_hull: true,
        },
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
    // Every phase of the frames against the snapshots.
    for phase in 0..10 {
        for look_ahead in [false, true] {
            let mut sim = Sim::new();
            sim.arrives_after = 0.03;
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
        }
    }
}
