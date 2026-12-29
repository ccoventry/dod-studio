use super::*;

/// An eye on no line, so only the body tells the place.
const NO_EYE: [f32; 3] = [f32::NAN; 3];

impl RecordedFrames {
    /// [`Self::at`] by the body alone.
    fn at_body(&self, time: f32, body: [f32; 3], player: Player) -> Option<f32> {
        let found = self.at(time, body, NO_EYE, player)?;
        assert!(!found.by_eye);
        Some(found.stair)
    }
}

/// [`carry`] under `viewdemo`.
fn carried(was: Carried, sample: &Sample, same_demo: bool, shaking: bool) -> (Carried, f32) {
    let player = Player::Viewdemo;
    carry(
        was,
        sample,
        Render {
            player,
            same_demo,
            shaking,
        },
    )
}

/// A living recorder on the ground with the body at height `z` and the
/// eye `below` under where it would stand, at client time `time`.
fn at(z: f32, below: f32, time: f32) -> Sample {
    Sample {
        time,
        body: [0.0, 0.0, z],
        eye: NO_EYE,
        eye_below: below,
        onground: true,
        own_eye: true,
        smoothing: false,
    }
}

fn in_the_air(z: f32, time: f32) -> Sample {
    Sample {
        onground: false,
        ..at(z, 0.0, time)
    }
}

fn dead(z: f32, time: f32) -> Sample {
    Sample {
        own_eye: false,
        onground: false,
        ..at(z, 0.0, time)
    }
}

fn close(got: f32, want: f32, within: f32) {
    assert!((got - want).abs() <= within, "{got} {want}");
}

#[test]
fn a_step_up_is_smoothed_as_the_recorders_client_smoothed_it() {
    // ktps9w9-m00cat-clinic-m2-harr-allies, 5:13:35 on the viewdemo bar:
    // level at -347.97, then a 16-unit step; the recorded client times
    // and the recorded eye under the body on each frame after the step.
    let times = [
        313.3286, 313.3427, 313.3549, 313.365, 313.3711, 313.3862, 313.3973, 313.4074, 313.4135,
        313.4276, 313.4398,
    ];
    let recorded = [
        -13.69, -12.12, -10.56, -9.69, -7.43, -5.69, -4.12, -3.31, -1.15, 0.0,
    ];
    let mut state = read(&at(-347.97, 0.0, times[0]));
    for (time, want) in times[1..].iter().zip(recorded) {
        let (next, below) = step(state, &at(-331.97, 0.0, *time));
        close(below, want, 0.25);
        state = next;
    }
}

#[test]
fn a_big_step_trails_by_at_most_18() {
    let state = read(&at(0.0, 0.0, 1.0));
    let (_, below) = step(state, &at(30.0, 0.0, 1.01));
    close(below, -18.0, 1e-4);
}

#[test]
fn a_hop_off_the_ground_is_not_smoothed() {
    // A duck tap: the body goes up 18 and leaves the ground the same
    // frame (wsod25_grp2_h1_stealth, 30:48:43), so the eye goes with it.
    let state = read(&at(244.0, 0.0, 5.0));
    let (state, below) = step(state, &in_the_air(262.0, 5.02));
    assert_eq!(below, 0.0);
    // And lands without any either: going down is never smoothed.
    let (_, below) = step(state, &at(244.0, 0.0, 5.3));
    assert_eq!(below, 0.0);
}

#[test]
fn the_smoothing_flag_turns_it_off() {
    let state = read(&at(0.0, 0.0, 1.0));
    let flagged = Sample {
        smoothing: true,
        ..at(16.0, 0.0, 1.01)
    };
    let (state, below) = step(state, &flagged);
    assert!(below == 0.0 && state.oldz == 16.0, "{below} {state:?}");
}

#[test]
fn a_step_after_standing_still_counts_only_the_last_frame() {
    // Level for 5 s: every frame stores its time, so the step a frame
    // later trails by the full step less one frame's climb, not by 0.
    let mut state = read(&at(0.0, 0.0, 0.0));
    for i in 1..=500 {
        (state, _) = step(state, &at(0.0, 0.0, i as f32 * 0.01));
    }
    let (_, below) = step(state, &at(16.0, 0.0, 5.01));
    close(below, -16.0 + 0.01 * SPEED, 1e-3);
}

#[test]
fn the_state_is_read_off_a_recorded_step() {
    let state = read(&at(-332.0, -9.69, 7.0));
    close(state.oldz, -341.69, 1e-3);
    assert_eq!(state.time, 7.0);
    // Carries on from there.
    let (_, below) = step(state, &at(-332.0, 0.0, 7.03));
    close(below, -5.19, 1e-3);
    // An eye above the body, or further under it than a step leaves it,
    // is something else: the body.
    assert_eq!(read(&at(10.0, 5.0, 1.0)).oldz, 10.0);
    assert_eq!(read(&at(10.0, -22.0, 1.0)).oldz, 10.0);
}

#[test]
fn a_clock_that_steps_back_or_a_nan_does_no_harm() {
    // The client clock settles back a little now and then.
    let state = Stair {
        oldz: -16.0,
        time: 3.0,
    };
    let (state, below) = step(state, &at(0.0, 0.0, 2.9));
    close(below, -16.0, 1e-4);
    assert_eq!(state.time, 2.9);
    let mut broken = at(0.0, 0.0, 3.0);
    broken.body[2] = f32::NAN;
    let (_, below) = step(state, &broken);
    assert_eq!(below, 0.0);
    let nan = Stair {
        oldz: f32::NAN,
        time: 2.99,
    };
    let (state, below) = step(nan, &at(0.0, 0.0, 3.0));
    assert!(below == 0.0 && state.oldz == 0.0);
}

#[test]
fn carry_follows_the_recorded_eye_outside_a_shake_and_works_it_out_inside() {
    let start = Carried::new(read(&at(0.0, 0.0, 1.0)));
    // Outside: read off the recorded eye, nothing drawn.
    let (state, drawn) = carried(start, &at(16.0, -14.0, 1.01), true, false);
    assert_eq!(drawn, 0.0);
    close(state.stair.oldz, 2.0, 1e-4);
    // Inside: carried on from there.
    let (state, drawn) = carried(state, &at(16.0, 0.0, 1.03), true, true);
    close(drawn, -14.0 + 0.02 * SPEED, 1e-3);
    close(state.stair.oldz, 16.0 - 14.0 + 0.02 * SPEED, 1e-3);
    assert_eq!(state.stair.time, 1.03);
}

#[test]
fn carry_reads_the_frame_again_after_a_seek() {
    let old = Stair {
        oldz: -500.0,
        time: 90.0,
    };
    let (state, drawn) = carried(Carried::new(old), &at(40.0, -6.0, 3.0), false, true);
    assert_eq!(drawn, 0.0);
    close(state.stair.oldz, 34.0, 1e-4);
    assert_eq!(state.stair.time, 3.0);
}

#[test]
fn a_respawn_inside_a_shake_is_not_smoothed() {
    // solifotw-m00cat1, 24:01:88: alive, dead for 2 s at -43.97 off the
    // ground inside a shake, then the spawn at 116.03 on the ground.
    let alive = at(100.0, 0.0, 10.0);
    let (mut state, _) = carried(Carried::new(read(&alive)), &alive, true, true);
    for i in 1..200 {
        let (next, drawn) = carried(state, &dead(-43.97, 10.0 + i as f32 * 0.01), true, true);
        assert_eq!(drawn, 0.0);
        state = next;
    }
    let (_, drawn) = carried(state, &at(116.03, 0.0, 12.007), true, true);
    assert_eq!(drawn, 0.0, "the client's smoothing stood still for 2 s");
}

#[test]
fn the_blend_into_a_respawn_is_not_smoothed() {
    // The demo player's renders between the last dead frame (-43.97) and
    // the first living one (116.03), all with the living one's time and
    // `onground`, then between that and the next recorded frame.
    let (mut state, _) = carried(
        Carried::new(read(&at(-43.97, 0.0, 12.0))),
        &dead(-43.97, 12.0),
        true,
        true,
    );
    for z in [-20.0, 36.0, 90.0, 110.0] {
        let (next, drawn) = carried(state, &at(z, 0.0, 12.007), true, true);
        assert_eq!(drawn, 0.0, "{z}");
        state = next;
    }
    let (state, drawn) = carried(state, &at(116.03, 0.0, 12.02), true, true);
    assert_eq!(drawn, 0.0, "the first render past the spawn frame");
    let (state, drawn) = carried(state, &at(116.03, 0.0, 12.02), true, true);
    assert_eq!(drawn, 0.0);
    // From there a step up is a step up again.
    let (_, drawn) = carried(state, &at(132.03, 0.0, 12.03), true, true);
    close(drawn, -16.0 + 0.01 * SPEED, 1e-3);
}

/// Every offset drawn under `playdemo` through a shake that holds a respawn:
/// dead at -44, then the spawn at 116, `recorded` frames a second. `late` is
/// how much later than the demo's clock the client's is on the frame after
/// the spawn.
fn playdemo_respawn(recorded: f32, late: f32, fps: f32, start: f32) -> Vec<f32> {
    let mut frames = RecordedFrames::default();
    frames.push(&at(-44.0, 0.0, 9.9));
    for i in 0..(1.4 * recorded) as usize {
        let time = 10.0 + i as f32 / recorded;
        let sample = if i < 40 {
            dead(-44.0, time)
        } else {
            at(116.0, 0.0, time)
        };
        frames.push(&sample);
    }
    let (spawn, after) = (10.0 + 40.0 / recorded, 10.0 + 41.0 / recorded);
    let mut state = Carried::new(read(&at(-44.0, 0.0, 9.9)));
    (0..(1.1 * fps) as usize)
        .map(|render| {
            let (time, body, _) = playdemo_view(&frames, start + render as f32 / fps, 1.0 / fps);
            let client = if time == after { time + late } else { time };
            let sample = Sample {
                body,
                ..if time < spawn {
                    dead(0.0, client)
                } else {
                    at(0.0, 0.0, client)
                }
            };
            let render = Render {
                player: Player::Playdemo,
                same_demo: true,
                shaking: true,
            };
            let (next, drawn) = carry(state, &sample, render);
            state = next;
            drawn
        })
        .collect()
}

#[test]
fn the_playdemo_blend_into_a_respawn_is_not_smoothed() {
    // The renders name the newest frame and draw up to a render more than
    // 0.02 s behind it; the last set's client clock runs 4 ms ahead after
    // the spawn.
    for (recorded, late) in [(88.0, 0.0), (66.0, 0.0), (60.0, 0.0), (60.0, 0.004)] {
        for fps in [30.0, 60.0, 120.0, 300.0] {
            for phase in 0..20 {
                let start = 10.1 + phase as f32 / (20.0 * fps);
                let drawn = playdemo_respawn(recorded, late, fps, start);
                assert!(
                    drawn.iter().all(|d| *d == 0.0),
                    "{recorded} recorded, {late} late, {fps} fps, phase {phase}: {drawn:?}"
                );
            }
        }
    }
}

#[test]
fn a_respawn_just_before_a_shake_is_not_smoothed_either() {
    let (state, _) = carried(
        Carried::new(read(&at(0.0, 0.0, 5.0))),
        &dead(0.0, 5.0),
        true,
        false,
    );
    let (state, _) = carried(state, &at(40.0, -9.0, 5.01), true, false);
    let (_, drawn) = carried(state, &at(100.0, 0.0, 5.01), true, true);
    assert_eq!(drawn, 0.0);
}

/// The crouch that ends on a step (ktps9w9-m00cat-clinic-m2-harr-allies,
/// 5:16:02 on the viewdemo bar): the body drops 18 as the crouch ends,
/// then steps up 12 on the next recorded frame, then stands.
fn crouch_then_step() -> RecordedFrames {
    let mut frames = RecordedFrames::default();
    for (time, z) in [
        (315.9926, -110.97),
        (315.9986, -110.97),
        (316.0127, -128.97),
        (316.0239, -116.97),
        (316.035, -116.97),
        (316.041, -116.97),
        (316.0552, -116.97),
        (316.0663, -116.97),
        (316.0775, -116.97),
        (316.0836, -116.97),
        (316.0977, -116.97),
        (316.1088, -116.97),
    ] {
        frames.push(&at(z, 0.0, time));
    }
    frames.finish();
    frames
}

#[test]
fn every_recorded_frame_gets_the_clients_smoothing() {
    let frames = crouch_then_step();
    let drawn: Vec<f32> = frames.frames.iter().map(|f| f.stair).collect();
    let want = [
        0.0, 0.0, 0.0, -10.32, -8.655, -7.755, -5.625, -3.96, -2.28, -1.365, 0.0, 0.0,
    ];
    for (got, want) in drawn.iter().zip(want) {
        close(*got, want, 0.02);
    }
}

#[test]
fn a_rendered_frame_between_the_drop_and_the_step_blends_them() {
    // The demo player hands over the step frame's time with the body a
    // third of the way up from the low point.
    let frames = crouch_then_step();
    let stair = frames
        .at_body(316.0239, [0.0, 0.0, -124.97], Player::Viewdemo)
        .unwrap();
    close(stair, -10.32 / 3.0, 0.02);
    // On the step frame itself, all of it: what 60 rendered frames a
    // second miss when they work it out from the blended body alone.
    close(
        frames
            .at_body(316.0239, [0.0, 0.0, -116.97], Player::Viewdemo)
            .unwrap(),
        -10.32,
        0.02,
    );
    // A render that has the frame's time but sits on neither line
    // through it is not this moment.
    assert!(
        frames
            .at_body(316.0239, [0.0, 0.0, -90.0], Player::Viewdemo)
            .is_none()
    );
    // A time no recorded frame has.
    assert!(
        frames
            .at_body(316.024, [0.0, 0.0, -116.97], Player::Viewdemo)
            .is_none()
    );
}

/// What `playdemo` hands over at clock `clock` (client time), rendering every
/// `every` seconds: the newest frame's time, and the body and the client's
/// offset blended between the two frames around `clock` less
/// [`PLAYDEMO_TRAILS_BY`], each stamped with the clock of the render that read
/// it.
fn playdemo_view(frames: &RecordedFrames, clock: f32, every: f32) -> (f32, [f32; 3], f32) {
    let read = frames.frames.partition_point(|f| f.time <= clock);
    let newest = &frames.frames[read - 1];
    // How long ago the render that read a frame was.
    let ago = |f: &Drawn| ((clock - f.time) / every).floor() * every;
    let older = frames.frames[..read]
        .iter()
        .rposition(|f| ago(f) >= PLAYDEMO_TRAILS_BY)
        .unwrap();
    let (a, b) = (&frames.frames[older], &frames.frames[older + 1]);
    let f = (ago(a) - PLAYDEMO_TRAILS_BY) / (ago(a) - ago(b));
    let lerp = |x: f32, y: f32| x + (y - x) * f;
    let body = [0, 1, 2].map(|i| lerp(a.body[i], b.body[i]));
    (newest.time, body, lerp(a.stair, b.stair))
}

#[test]
fn a_playdemo_body_behind_its_time_is_found() {
    // Running at 300 units a second along a curve, 88 frames a second,
    // over a 12-unit step.
    let mut frames = RecordedFrames::default();
    for i in 0..60 {
        let time = 5.0 + i as f32 / 88.0;
        let angle = i as f32 * 0.05;
        frames.push(&Sample {
            body: [
                68.0 * angle.cos(),
                68.0 * angle.sin(),
                if i < 30 { 0.0 } else { 12.0 },
            ],
            ..at(0.0, 0.0, time)
        });
    }
    frames.finish();
    let mut missed_beside = 0;
    for render in 0..30 {
        let clock = 5.1 + render as f32 / 60.0;
        let (time, body, want) = playdemo_view(&frames, clock, 1.0 / 60.0);
        close(
            frames.at_body(time, body, Player::Playdemo).unwrap(),
            want,
            0.05,
        );
        missed_beside += usize::from(frames.at_body(time, body, Player::Viewdemo).is_none());
    }
    // Next to the time alone, about half are not found: the flicker.
    assert!(missed_beside > 10, "{missed_beside}");
}

#[test]
fn a_playdemo_body_that_stands_is_placed_by_its_time() {
    // The crouch that ends on a step: the body stands from 316.0239 on
    // while the eye climbs. Placed by the newest frame it would be up to
    // 3 units too high.
    let frames = crouch_then_step();
    for clock in [316.056, 316.066, 316.072, 316.083] {
        let (time, body, want) = playdemo_view(&frames, clock, 1.0 / 300.0);
        close(
            frames.at_body(time, body, Player::Playdemo).unwrap(),
            want,
            1.0,
        );
    }
}

#[test]
fn a_repeated_time_gives_one_answer_whatever_the_rounding() {
    // Two frames with one client time, the body standing but for a rounding
    // step while the eye climbs: which of the two was nearer moved the drawn
    // height by 0.8 (seen in ktps9w9-m00cat-clinic-m2-harr-allies at 5:16.95).
    let mut frames = RecordedFrames::default();
    frames.push(&at(0.0, 0.0, 1.0));
    for (time, z) in [
        (1.01, 16.000_03),
        (1.02, 16.000_03),
        (1.03, 16.0),
        (1.04, 16.0),
        (1.04, 16.0),
        (1.05, 16.0),
    ] {
        frames.push(&at(z, 0.0, time));
    }
    frames.finish();
    let there = |z| {
        frames
            .at_body(1.04, [0.0, 0.0, z], Player::Playdemo)
            .unwrap()
    };
    close(there(16.000_03), there(16.0), 0.05);
    close(there(15.999_5), there(16.000_5), 0.05);
}

/// A 12-unit step up onto which the body stands while the eye climbs, with a
/// shake that moves the eye on every frame, two frames sharing a client time
/// and the body off by a rounding step: the eye is where the recorder's
/// client put it.
fn shaken_climb() -> RecordedFrames {
    let mut frames = RecordedFrames::default();
    let mut state: Option<Stair> = None;
    let mut time = 5.0;
    for i in 0..60_u8 {
        let n = f32::from(i);
        let z = match i {
            0..20 => 0.0,
            20..24 => 12.000_03,
            _ => 12.0,
        };
        let mut sample = at(z, 0.0, time);
        let (next, below) = state.map_or((read(&sample), 0.0), |s| step(s, &sample));
        state = Some(next);
        let shake = [
            (n * 1.7).sin() * 4.0,
            (n * 2.3).cos() * 3.0,
            (n * 0.9).sin() * 5.0,
        ];
        sample.eye = [shake[0], shake[1], z + 28.0 + below + shake[2]];
        frames.push(&sample);
        // The 27th carries the 26th's time.
        if i != 25 {
            time += [0.006, 0.014, 0.011][usize::from(i % 3)];
        }
    }
    frames.finish();
    frames
}

#[test]
fn a_standing_body_is_placed_by_the_recorded_eye() {
    let frames = shaken_climb();
    let mut climbing = 0;
    // Every line, the way each player may hand it over.
    for a in 1..frames.len() - 1 {
        let (from, to) = (frames.frames[a], frames.frames[a + 1]);
        for f in [0.0, 0.3, 0.5, 0.8, 1.0] {
            let lerp = |x: f32, y: f32| x + (y - x) * f;
            let body = [0, 1, 2].map(|i| lerp(from.body[i], to.body[i]));
            let eye = [0, 1, 2].map(|i| lerp(from.eye[i], to.eye[i]));
            let want = lerp(from.stair, to.stair);
            climbing += usize::from(want < -0.5);
            let newest = |later: usize| frames.frames.get(a + 1 + later).map(|f| f.time);
            let named = [
                (Some(to.time), Player::Viewdemo),
                (newest(0), Player::Playdemo),
                (newest(1), Player::Playdemo),
                (newest(4), Player::Playdemo),
            ];
            for (time, player) in named {
                let Some(time) = time else { continue };
                let found = frames.at(time, body, eye, player).unwrap();
                assert!(found.by_eye, "{a} {f} {player:?}");
                close(found.stair, want, 0.02);
            }
        }
    }
    assert!(climbing > 20, "{climbing}");
}

#[test]
fn an_eye_on_no_line_leaves_the_place_to_the_body() {
    let frames = shaken_climb();
    let (time, body) = (frames.frames[30].time, frames.frames[30].body);
    let elsewhere = [100.0, 0.0, 40.0];
    let found = frames.at(time, body, elsewhere, Player::Viewdemo).unwrap();
    let by_body = frames.at_body(time, body, Player::Viewdemo).unwrap();
    assert_eq!((found.by_eye, found.stair), (false, by_body));
    // Nor does one a little off its line, or a body off it with the eye on.
    let right = frames.frames[30].eye;
    let seen = |body, eye| {
        let found = frames.at(time, body, eye, Player::Viewdemo).unwrap();
        found.by_eye
    };
    assert!(seen(body, right));
    let from = frames.frames[29].eye;
    let (x, y) = (right[0] - from[0], right[1] - from[1]);
    let a_fifth = 0.2 / x.hypot(y);
    let aside = [right[0] - y * a_fifth, right[1] + x * a_fifth, right[2]];
    assert!(!seen(body, aside));
    let beside = [body[0], body[1] + 0.5, body[2]];
    assert!(!seen(beside, right));
}

/// Frames from (time, body height, eye).
fn seen_frames(all: &[(f32, f32, [f32; 3])]) -> RecordedFrames {
    let mut frames = RecordedFrames::default();
    for (time, z, eye) in all {
        frames.push(&Sample {
            eye: *eye,
            ..at(*z, 0.0, *time)
        });
    }
    frames.finish();
    frames
}

/// The offset between frames `a` and `a + 1`, `f` of the way on.
fn between(frames: &RecordedFrames, a: usize, f: f32) -> f32 {
    let (a, b) = frames.pair(a).unwrap();
    a.stair + (b.stair - a.stair) * f
}

#[test]
fn an_eye_that_comes_back_is_not_put_on_the_line_after_the_named_frame() {
    let up = |z: f32| [0.0, 0.0, z];
    let frames = seen_frames(&[
        (1.0, 0.0, up(28.0)),
        (1.01, 12.0, up(28.0)),
        (1.02, 12.0, up(34.0)),
        (1.03, 12.0, up(27.0)),
    ]);
    // On the way to the named frame, and on the way from it.
    let found = frames.at(1.02, up(12.0), up(28.3), Player::Viewdemo);
    close(found.unwrap().stair, between(&frames, 1, 0.05), 0.02);
}

#[test]
fn an_eye_that_comes_back_beside_its_way_out_is_put_on_the_right_one() {
    let eye = |i: u8| match i {
        6 => [0.0, 0.0, 40.0],
        7 => [5.0, 0.0, 40.0],
        8 => [0.0, 0.02, 40.0],
        _ => [100.0 + f32::from(i) * 10.0, 0.0, 40.0],
    };
    let all: Vec<_> = (0..12_u8)
        .map(|i| {
            let z = if i < 3 { 0.0 } else { 16.0 };
            (1.0 + f32::from(i) * 0.01, z, eye(i))
        })
        .collect();
    let frames = seen_frames(&all);
    let time = frames.frames[9].time;
    let found = frames.at(time, [0.0, 0.0, 16.0], [2.0, 0.0, 40.0], Player::Playdemo);
    close(found.unwrap().stair, between(&frames, 6, 0.4), 0.02);
}

#[test]
fn a_playdemo_body_too_far_from_its_time_is_not_found() {
    let mut frames = RecordedFrames::default();
    for i in 0..80 {
        frames.push(&Sample {
            body: [i as f32 * 4.0, 0.0, 0.0],
            ..at(0.0, 0.0, 1.0 + i as f32 * 0.01)
        });
    }
    frames.finish();
    let newest = frames.frames[60].time;
    let there = |i: f32| frames.at_body(newest, [i * 4.0, 0.0, 0.0], Player::Playdemo);
    assert!(there(30.0).is_some() && there(60.0).is_some());
    // Older than the views `playdemo` keeps, or not read yet.
    assert!(there(28.0).is_none() && there(62.0).is_none());
}

#[test]
fn the_glide_moves_on_every_rendered_frame() {
    // Two renders handed the same recorded time, the body blended a
    // little further along each: two offsets, not one.
    let mut frames = RecordedFrames::default();
    frames.push(&at(0.0, 0.0, 1.0));
    frames.push(&at(16.0, 0.0, 1.01));
    frames.push(&at(16.0, 0.0, 1.02));
    frames.push(&in_the_air(26.0, 1.03));
    frames.finish();
    let a = frames
        .at_body(1.03, [0.0, 0.0, 18.0], Player::Viewdemo)
        .unwrap();
    let b = frames
        .at_body(1.03, [0.0, 0.0, 22.0], Player::Viewdemo)
        .unwrap();
    assert!(b > a, "{a} {b}");
}

#[test]
fn frames_before_the_first_living_one_are_not_kept() {
    let mut frames = RecordedFrames::default();
    frames.push(&dead(0.0, 1.0));
    frames.push(&dead(0.0, 1.01));
    assert_eq!(frames.len(), 0);
    frames.push(&at(0.0, 0.0, 1.02));
    frames.push(&dead(0.0, 1.03));
    assert_eq!(frames.len(), 2);
}

#[test]
fn a_respawn_in_the_recorded_frames_is_not_smoothed() {
    let mut frames = RecordedFrames::default();
    frames.push(&at(100.0, 0.0, 10.0));
    for i in 1..200 {
        frames.push(&dead(-43.97, 10.0 + i as f32 * 0.01));
    }
    frames.push(&at(116.03, 0.0, 12.007));
    frames.finish();
    assert_eq!(
        frames.at_body(12.007, [0.0, 0.0, 116.03], Player::Viewdemo),
        Some(0.0)
    );
    assert_eq!(frames.len(), 201);
}

#[test]
fn a_clock_that_starts_over_is_still_found() {
    // Two stretches whose clocks overlap, as in solifotw-bewton.
    let mut frames = RecordedFrames::default();
    for (time, z) in [(50.0, 0.0), (50.01, 16.0), (50.02, 16.0)] {
        frames.push(&at(z, 0.0, time));
    }
    for (time, z) in [(10.0, 200.0), (10.01, 200.0), (50.01, 300.0)] {
        frames.push(&at(z, 0.0, time));
    }
    // Before `finish`, nothing: the caller works it out itself.
    let unsorted = frames.clone();
    assert!(
        frames
            .at_body(50.01, [0.0, 0.0, 16.0], Player::Viewdemo)
            .is_none()
    );
    frames.finish();
    close(
        frames
            .at_body(50.01, [0.0, 0.0, 16.0], Player::Viewdemo)
            .unwrap(),
        -16.0 + 0.01 * SPEED,
        1e-3,
    );
    // The clock went back, so no time passed for the climb (as the
    // client clamps it): the 184-unit rise trails by 18, then climbs.
    close(
        frames
            .at_body(10.01, [0.0, 0.0, 200.0], Player::Viewdemo)
            .unwrap(),
        -18.0 + 0.01 * SPEED,
        1e-3,
    );
    // The same time later in the file, at the body there.
    assert!(
        frames
            .at_body(50.01, [0.0, 0.0, 300.0], Player::Viewdemo)
            .is_some()
    );
    assert!(
        unsorted
            .at_body(10.01, [0.0, 0.0, 200.0], Player::Viewdemo)
            .is_none()
    );
}

#[test]
fn a_new_segment_starts_from_its_own_recorded_eye() {
    let mut frames = RecordedFrames::default();
    frames.push(&at(0.0, 0.0, 1.0));
    frames.new_segment();
    // The next entry's clock starts where the last one's ended: carried
    // on, the 52-unit rise with no time passed would trail by 18.
    frames.push(&at(52.0, 0.0, 1.0));
    frames.push(&at(52.0, -7.0, 1.01));
    frames.finish();
    assert_eq!(
        frames.at_body(1.0, [0.0, 0.0, 52.0], Player::Viewdemo),
        Some(0.0)
    );
}

#[test]
fn a_frame_with_no_moving_neighbour_gives_its_own() {
    let mut frames = RecordedFrames::default();
    frames.push(&at(0.0, 0.0, 1.0));
    frames.push(&at(16.0, 0.0, 1.01));
    frames.push(&at(16.0, 0.0, 1.02));
    frames.push(&at(16.0, 0.0, 1.03));
    frames.finish();
    close(
        frames
            .at_body(1.02, [0.0, 0.0, 16.0], Player::Viewdemo)
            .unwrap(),
        -16.0 + 0.02 * SPEED,
        1e-3,
    );
    assert!(
        frames
            .at_body(f32::NAN, [0.0, 0.0, 16.0], Player::Viewdemo)
            .is_none()
    );
}

#[test]
fn a_table_past_its_ceiling_keeps_no_more_frames() {
    let mut frames = RecordedFrames::with_ceiling(3);
    for i in 0..6 {
        frames.push(&at(i as f32 * 16.0, 0.0, 1.0 + i as f32 * 0.01));
    }
    assert_eq!(frames.len(), 3);
    frames.finish();
    // The kept frames are still found, the ones past them are not.
    close(
        frames
            .at_body(1.01, [0.0, 0.0, 16.0], Player::Viewdemo)
            .unwrap(),
        -16.0 + 0.01 * SPEED,
        1e-3,
    );
    assert!(
        frames
            .at_body(1.04, [0.0, 0.0, 64.0], Player::Viewdemo)
            .is_none()
    );
    // The default ceiling is the one the module documents.
    assert_eq!(RecordedFrames::default().ceiling, MAX_FRAMES);
    assert_eq!(MAX_FRAMES, 1_048_576);
    let frame = std::mem::size_of::<Drawn>() + std::mem::size_of::<u32>();
    assert_eq!(MAX_FRAMES * frame / 1_000_000, 37);
}

#[test]
fn after_one_frame_could_not_be_kept_no_later_one_is() {
    let mut frames = RecordedFrames::default();
    for i in 0..3 {
        frames.push(&at(0.0, 0.0, 1.0 + i as f32 * 0.01));
    }
    // The room for the fourth could not be had; for the fifth it could.
    frames.keep(&at(0.0, 0.0, 1.03), false);
    frames.push(&at(0.0, 0.0, 1.04));
    assert_eq!(frames.len(), 3);
}

#[test]
fn finish_does_not_move_the_frames() {
    let mut frames = RecordedFrames::default();
    for i in 0..5 {
        frames.push(&at(0.0, 0.0, 1.0 + i as f32 * 0.01));
    }
    let room = frames.frames.capacity();
    assert!(room > frames.len(), "the test needs room to spare");
    frames.finish();
    assert_eq!(frames.frames.capacity(), room);
}

#[test]
fn of_two_equally_near_frames_with_one_time_the_earlier_in_the_file_wins() {
    // Stretches whose clocks all repeat 1.01 on a 16-unit step: the
    // first climbed for 0.01 s to it, every later one's clock went back,
    // so it trails by the whole step. Enough of them that an unstable
    // sort without the file-order tie-break mixes them up.
    let mut frames = RecordedFrames::default();
    frames.push(&at(0.0, 0.0, 1.0));
    frames.push(&at(16.0, 0.0, 1.01));
    for k in 0..60 {
        frames.new_segment();
        frames.push(&at(0.0, 0.0, 2.0 + k as f32));
        frames.push(&at(16.0, 0.0, 1.01));
    }
    frames.finish();
    close(
        frames
            .at_body(1.01, [0.0, 0.0, 16.0], Player::Viewdemo)
            .unwrap(),
        -16.0 + 0.01 * SPEED,
        1e-3,
    );
}

#[test]
fn a_frame_with_no_time_is_not_kept_and_hides_no_other() {
    for nan in [f32::NAN, -f32::NAN] {
        let mut frames = RecordedFrames::default();
        frames.push(&at(0.0, 0.0, 1.0));
        frames.push(&at(0.0, 0.0, nan));
        frames.push(&at(16.0, 0.0, 1.01));
        frames.push(&at(16.0, 0.0, 1.02));
        assert_eq!(frames.len(), 3);
        frames.finish();
        for (time, z) in [(1.0, 0.0), (1.01, 16.0), (1.02, 16.0)] {
            assert!(
                frames
                    .at_body(time, [0.0, 0.0, z], Player::Viewdemo)
                    .is_some(),
                "{nan} {time}"
            );
        }
    }
}

#[test]
fn a_short_death_then_a_spawn_higher_up_is_smoothed_in_the_recorded_frames() {
    // As `carry` does: dead for 0.05 s, the state stands still, and the
    // spawn 30 higher trails by the most.
    let mut frames = RecordedFrames::default();
    frames.push(&at(0.0, 0.0, 20.0));
    frames.push(&dead(-40.0, 20.03));
    frames.push(&at(30.0, 0.0, 20.05));
    frames.finish();
    close(
        frames
            .at_body(20.05, [0.0, 0.0, 30.0], Player::Viewdemo)
            .unwrap(),
        -18.0,
        1e-4,
    );
}

#[test]
fn the_first_living_frame_draws_its_own_recorded_eye() {
    let mut frames = RecordedFrames::default();
    frames.push(&dead(0.0, 0.99));
    frames.push(&at(50.0, -7.0, 1.0));
    // The next a step sideways, so the two lines through it differ.
    let mut next = at(50.0, 0.0, 1.01);
    next.body[0] = 10.0;
    frames.push(&next);
    frames.finish();
    // With no frame before it, found through the pair with the next.
    close(
        frames
            .at_body(1.0, [0.0, 0.0, 50.0], Player::Viewdemo)
            .unwrap(),
        -7.0,
        1e-4,
    );
    // And the next climbs on from there.
    close(
        frames
            .at_body(1.01, [10.0, 0.0, 50.0], Player::Viewdemo)
            .unwrap(),
        -7.0 + 0.01 * SPEED,
        1e-3,
    );
}

#[test]
fn a_lone_frame_gives_nothing() {
    // No neighbour to blend with: the caller works it out itself.
    let mut frames = RecordedFrames::default();
    frames.push(&at(0.0, -5.0, 1.0));
    frames.finish();
    assert!(
        frames
            .at_body(1.0, [0.0, 0.0, 0.0], Player::Viewdemo)
            .is_none()
    );
}

#[test]
fn of_two_frames_with_one_time_the_nearer_line_wins() {
    let mut frames = RecordedFrames::default();
    // The first stretch: a 16-unit step at 1.01.
    for (time, z) in [(1.0, 0.0), (1.01, 16.0), (1.02, 16.0)] {
        frames.push(&at(z, 0.0, time));
    }
    // A later stretch whose clock repeats 1.01 standing at 16.6, level.
    frames.new_segment();
    for (time, z) in [(2.0, 16.6), (1.01, 16.6)] {
        frames.push(&at(z, 0.0, time));
    }
    frames.finish();
    // 0.5 off the first stretch's lines, 0.1 off the second's: the
    // second's level 0, not the first's step.
    assert_eq!(
        frames.at_body(1.01, [0.0, 0.0, 16.5], Player::Viewdemo),
        Some(0.0)
    );
    // Half a unit off the only line through it is still that moment.
    close(
        frames
            .at_body(1.02, [0.5, 0.0, 16.0], Player::Viewdemo)
            .unwrap(),
        -16.0 + 0.02 * SPEED,
        1e-3,
    );
}
