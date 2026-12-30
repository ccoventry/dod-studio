use super::*;
use crate::pov_live_bob::NUDGE;

fn fade(duration: u16, hold: u16, flags: i16, rgba: [u8; 4]) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(&duration.to_le_bytes());
    v.extend_from_slice(&hold.to_le_bytes());
    v.extend_from_slice(&flags.to_le_bytes());
    v.extend_from_slice(&rgba);
    v
}

#[test]
fn the_red_flash_is_recognised() {
    assert!(is_head_hit_flash(&fade(12288, 8192, 0, [128, 0, 0, 200])));
}

#[test]
fn the_black_fades_pass() {
    // The respawn clear and the end-of-map fade.
    assert!(!is_head_hit_flash(&fade(4, 0, 0, [0, 0, 0, 0])));
    assert!(!is_head_hit_flash(&fade(4096, 61440, 5, [0, 0, 0, 0])));
    // Red but with flags set: not the server's flash.
    assert!(!is_head_hit_flash(&fade(12288, 8192, 1, [128, 0, 0, 200])));
    assert!(!is_head_hit_flash(&[128, 0, 0]));
}

fn view(vieworg: [f32; 3], simorg: [f32; 3], roll: f32) -> View {
    View {
        vieworg,
        viewangles: [10.0, 90.0, roll],
        forward: [0.0, 1.0, 0.0],
        right: [1.0, 0.0, 0.0],
        up: [0.0, 0.0, 1.0],
        frametime: 0.01,
        time: 5.0,
        intermission: 0,
        paused: 0,
        spectator: 0,
        onground: 1,
        waterlevel: 0,
        simvel: [0.0; 3],
        simorg,
        viewheight: [0.0, 0.0, 22.0],
        idealpitch: 0.0,
        cl_viewangles: [10.0, 90.0, 0.0],
        health: 100,
        crosshairangle: [0.0; 3],
        viewsize: 120.0,
        punchangle: [0.0; 3],
        maxclients: 32,
        viewentity: 3,
        playernum: 2,
    }
}

/// A 16-unit shake's rebuild with this bob scale and stair smoothing.
fn rebuild(bob_scale: f32, stair: f32) -> Rebuild {
    Rebuild {
        amplitude: 16.0,
        bob_scale,
        stair,
        eye: Eye::Own,
    }
}

#[test]
fn the_stair_sample_is_the_recorded_body_and_eye() {
    let recorded = view(
        [1.0, 2.0, 300.0 - 7.0 + 22.0 + NUDGE],
        [1.0, 2.0, 300.0],
        0.0,
    );
    let sample = stair_sample(&recorded, true);
    assert_eq!(sample.body, [1.0, 2.0, 300.0]);
    assert!((sample.eye_below + 7.0).abs() < 1e-4, "{sample:?}");
    assert!(sample.onground && sample.own_eye && !sample.smoothing);
    assert_eq!(sample.time, recorded.time);
    assert!(!stair_sample(&recorded, false).own_eye);
}

#[test]
fn the_rendered_frames_state_is_kept_between_frames() {
    // Outside a shake on a recorded step 14 under the body, then inside
    // one a frame later: carried on from the stored state, not from 0.
    let mut step = view(
        [0.0, 0.0, 16.0 + 22.0 - 14.0 + NUDGE],
        [0.0, 0.0, 16.0],
        0.0,
    );
    step.time = 40.0;
    assert_eq!(carry_recorders_stair(frame(&step, false, false)), None);
    let mut next = view([0.0, 0.0, 16.0 + 22.0 + NUDGE], [0.0, 0.0, 16.0], 0.0);
    next.time = 40.02;
    let (below, source) = carry_recorders_stair(frame(&next, true, true)).unwrap();
    assert!((below - (-14.0 + 0.02 * 150.0)).abs() < 1e-3, "{below}");
    assert_eq!(source, StairSource::Rendered);
}

/// A frame of the recorder's own view with no recorded frames to hand.
fn frame(view: &View, same_demo: bool, shaking: bool) -> StairFrame<'_> {
    StairFrame {
        view,
        frames: None,
        player: Player::Viewdemo,
        eye: Eye::Own,
        same_demo,
        shaking,
    }
}

/// A recorded 16-unit step at client time 5.01 (the `view` fixture's
/// clock is 5.0), level before and after, as read out of a demo.
fn recorded_step() -> RecordedFrames {
    let mut frames = RecordedFrames::default();
    for (time, z) in [(4.99, 0.0), (5.0, 0.0), (5.01, 16.0), (5.02, 16.0)] {
        frames.push(&Sample {
            time,
            body: [0.0, 0.0, z],
            eye: [0.0, 0.0, z + 22.0 + NUDGE],
            eye_below: 0.0,
            onground: true,
            own_eye: true,
            smoothing: false,
        });
    }
    frames.finish();
    frames
}

/// A state 10 under a body at 0, last worked out at 4.99.
const LOW: Carried = Carried::new(Stair {
    oldz: -10.0,
    time: 4.99,
});

#[test]
fn the_recorded_frames_are_asked_with_the_recorded_time_and_body() {
    let frames = recorded_step();
    let mut on_step = view([0.0, 0.0, 16.0 + 22.0 + NUDGE], [0.0, 0.0, 16.0], 0.0);
    on_step.time = 5.01;
    let asked = StairFrame {
        frames: Some(&frames),
        ..frame(&on_step, true, true)
    };
    let (_, stair) = stair_at(LOW, asked);
    let (stair, source) = stair.unwrap();
    assert_eq!(source, StairSource::Recorded);
    assert!((stair - (-16.0 + 0.01 * 150.0)).abs() < 1e-3, "{stair}");
    // Another time or another body is not that frame: worked out here.
    let mut later = on_step;
    later.time = 5.015;
    let (_, stair) = stair_at(
        LOW,
        StairFrame {
            view: &later,
            ..asked
        },
    );
    assert_eq!(stair.unwrap().1, StairSource::Rendered);
    let mut elsewhere = on_step;
    elsewhere.simorg = [40.0, 0.0, 16.0];
    let (_, stair) = stair_at(
        LOW,
        StairFrame {
            view: &elsewhere,
            ..asked
        },
    );
    assert_eq!(stair.unwrap().1, StairSource::Rendered);
}

#[test]
fn a_dead_or_spectated_view_leaves_the_state_alone() {
    let mut dead = view([0.0, 0.0, 22.0], [0.0, 0.0, 30.0], 0.0);
    dead.health = 0;
    let (state, stair) = stair_at(LOW, frame(&dead, true, true));
    assert_eq!(state.stair, LOW.stair);
    assert_eq!(stair, Some((0.0, StairSource::Rendered)));
    // A camera on no one's eye: nothing drawn either.
    let watched = view([0.0, 0.0, 52.0 + NUDGE], [0.0, 0.0, 30.0], 0.0);
    let spectated = StairFrame {
        eye: Eye::Camera,
        ..frame(&watched, true, true)
    };
    let (state, stair) = stair_at(LOW, spectated);
    assert_eq!((state.stair, stair), (LOW.stair, None));
    // The recorder's own living eye on the same frame does step it.
    let (state, _) = stair_at(LOW, frame(&watched, true, true));
    assert_ne!(state.stair, LOW.stair);
}

#[test]
fn outside_a_shake_or_after_a_seek_the_state_is_read_off_the_view() {
    // The recorded eye 6 under where it stands at 30.
    let eye = view([0.0, 0.0, 30.0 + 22.0 - 6.0 + NUDGE], [0.0, 0.0, 30.0], 0.0);
    let (state, stair) = stair_at(LOW, frame(&eye, true, false));
    assert_eq!(stair, None, "nothing to take out");
    assert!((state.stair.oldz - 24.0).abs() < 1e-4, "{state:?}");
    // A seek inside a shake: read again, nothing carried from before.
    let (state, stair) = stair_at(LOW, frame(&eye, false, true));
    assert!((state.stair.oldz - 24.0).abs() < 1e-4, "{state:?}");
    assert_eq!(stair, Some((0.0, StairSource::Rendered)));
}

#[test]
fn in_water_the_live_height_stays() {
    // The live eye 3 above where it stands: a water offset.
    let live = view([0.0, 0.0, 22.0 + 3.0 + NUDGE], [0.0; 3], 0.0);
    let mut recorded = view([2.0, -3.0, 22.0 + 4.0 + NUDGE], [0.0; 3], 0.0);
    recorded.waterlevel = 2;
    let (vieworg, _, _) = correction(&live, &recorded, rebuild(1.0, -5.0)).unwrap();
    assert!((vieworg[2] - (25.0 + NUDGE)).abs() < 1e-4, "{vieworg:?}");
    recorded.waterlevel = 1;
    let (vieworg, _, _) = correction(&live, &recorded, rebuild(1.0, -5.0)).unwrap();
    assert!((vieworg[2] - (17.0 + NUDGE)).abs() < 1e-4, "{vieworg:?}");
}

#[test]
fn the_recorded_frames_win_over_the_rendered_ones() {
    let found = |by_eye| Found {
        stair: -9.0,
        by_eye,
    };
    let picked = |by_eye| pick_stair(Some(found(by_eye)), -2.0);
    assert_eq!(picked(true), (-9.0, StairSource::Recorded));
    assert_eq!(picked(false), (-9.0, StairSource::Body));
    assert_eq!(pick_stair(None, -2.0), (-2.0, StairSource::Rendered));
}

#[test]
fn the_blast_shake_decodes() {
    // The DoD blast: amplitude 0xffff (just under 16), 1 s.
    let (amplitude, duration) = decode(u32::from_le_bytes([0xff, 0xff, 0x00, 0x10]));
    assert!((amplitude - 16.0).abs() < 0.01 && (duration - 1.0).abs() < 1e-6);
}

#[test]
fn the_window_opens_stretches_and_shuts() {
    let shut = [0.0; 3];
    assert!(!in_window(shut, 0.05), "no shake yet");
    let open = advance(shut, 10.0, Some((16.0, 1.0)));
    assert_eq!(open, [10.0, 11.0, 16.0]);
    assert!(in_window(open, 10.0) && in_window(open, 11.05));
    // The client clock stepping back just after the shake came in.
    assert!(in_window(open, 9.9));
    assert!(!in_window(open, 11.2) && !in_window(open, 9.0));
    // A second blast half way through runs the window on.
    assert_eq!(advance(open, 10.5, Some((8.0, 1.0))), [10.0, 11.5, 16.0]);
    // One after the first ended starts a new window.
    assert_eq!(advance(open, 20.0, Some((8.0, 1.0))), [20.0, 21.0, 8.0]);
    assert_eq!(advance(open, 10.5, None), open);
    assert_eq!(advance(open, 10.5, Some((0.0, 1.0))), open);
}

#[test]
fn the_shaken_view_goes_back_to_the_body_with_the_live_bob() {
    // Live: the eye plus a stair-smoothing dip of 3 and the nudge; the
    // recorder's own smoothing has the same dip.
    let live = view([100.0, 200.0, 319.0 + NUDGE], [100.0, 200.0, 300.0], 0.5);
    // Recorded: a few units of interpolation away, shaken by (5, -4, 6)
    // and 2 degrees of roll.
    let recorded = view([107.0, 196.0, 331.0], [102.0, 200.0, 303.0], 2.0);
    let (vieworg, gun, roll) = correction(&live, &recorded, rebuild(1.0, -3.0)).unwrap();
    let want = [102.0, 200.0, 322.0 + NUDGE];
    for i in 0..3 {
        assert!((vieworg[i] - want[i]).abs() < 1e-4, "{vieworg:?}");
        let fix = want[i] - recorded.vieworg[i];
        assert!((gun[i] - 0.9 * fix).abs() < 1e-4, "{gun:?}");
    }
    assert!((roll - 0.5).abs() < 1e-5, "{roll}");
}

#[test]
fn a_dead_or_far_off_view_is_left_alone() {
    let live = view([0.0, 0.0, 22.0], [0.0; 3], 0.0);
    let mut dead = view([5.0, 0.0, 22.0], [0.0; 3], 0.0);
    dead.health = 0;
    assert!(correction(&live, &dead, rebuild(1.0, 0.0)).is_none());
    let mut spectating = view([5.0, 0.0, 22.0], [0.0; 3], 0.0);
    spectating.spectator = 1;
    assert!(correction(&live, &spectating, rebuild(1.0, 0.0)).is_none());
    // Further off than a 16-unit shake can reach: not the shake.
    let far = view([60.0, 0.0, 22.0], [0.0; 3], 0.0);
    assert!(correction(&live, &far, rebuild(1.0, 0.0)).is_none());
    let near = view([20.0, 0.0, 22.0], [0.0; 3], 0.0);
    assert!(correction(&live, &near, rebuild(1.0, 0.0)).is_some());
}

#[test]
fn the_height_is_the_recorders_stair_smoothing_not_the_live_ones() {
    // A 16-unit step up the live body took a frame before the recorded
    // one (ktps9w9-m00cat-clinic-m2-harr-allies, 5:13:35): the live eye
    // trails its body by 16 while the recorded body hasn't stepped yet.
    let live = view(
        [0.0, 0.0, 16.0 + 22.0 - 16.0 + NUDGE],
        [0.0, 0.0, 16.0],
        0.0,
    );
    let recorded = view([2.0, -3.0, 22.0 + 4.0 + NUDGE], [0.0; 3], 0.0);
    let (vieworg, _, _) = correction(&live, &recorded, rebuild(1.0, 0.0)).unwrap();
    // As the recorder saw it, shake out: on the body, not 16 under it.
    assert!((vieworg[2] - (22.0 + NUDGE)).abs() < 1e-4, "{vieworg:?}");
    // The recorded body steps next frame; the recorder's eye trails it.
    let (vieworg, _, _) = correction(&live, &recorded, rebuild(1.0, -11.5)).unwrap();
    assert!(
        (vieworg[2] - (22.0 - 11.5 + NUDGE)).abs() < 1e-4,
        "{vieworg:?}"
    );
}

#[test]
fn take_out_puts_the_rebuilt_eye_with_the_recorders_stair_in_place() {
    let live = view([0.0, 0.0, 22.0 + NUDGE], [0.0; 3], 0.5);
    let mut recorded = view([2.0, -3.0, 22.0 + 4.0 + NUDGE], [0.0; 3], 2.0);
    let shaken = recorded.vieworg;
    let mut gun = [0.0; 3];
    take_out(
        &live,
        &mut recorded,
        &mut gun,
        rebuild(1.0, -11.5),
        StairSource::Recorded,
    );
    let want = [0.0, 0.0, 22.0 - 11.5 + NUDGE];
    for i in 0..3 {
        assert!(
            (recorded.vieworg[i] - want[i]).abs() < 1e-4,
            "{:?}",
            recorded.vieworg
        );
        assert!(
            (gun[i] - 0.9 * (want[i] - shaken[i])).abs() < 1e-4,
            "{gun:?}"
        );
    }
    assert!((recorded.viewangles[2] - 0.5).abs() < 1e-5);
}

#[test]
fn a_live_view_away_from_the_eye_is_not_used() {
    let recorded = view([5.0, 0.0, 22.0], [0.0; 3], 0.0);
    // The live view already in the death view, 30 units off the eye.
    let off = view([-12.0, -27.0, 18.0], [0.0; 3], 0.0);
    assert!(correction(&off, &recorded, rebuild(1.0, 0.0)).is_none());
    let mut dead = view([0.0, 0.0, 22.0], [0.0; 3], 0.0);
    dead.health = -36;
    assert!(correction(&dead, &recorded, rebuild(1.0, 0.0)).is_none());
    // A stair-smoothing dip is fine.
    let dip = view([0.0, 0.0, 6.0], [0.0; 3], 0.0);
    assert!(correction(&dip, &recorded, rebuild(1.0, 0.0)).is_some());
}

#[test]
fn the_live_bob_is_scaled_to_the_recorders() {
    // Live bob 1 unit along `right` (+x).
    let live = view([1.0, 0.0, 22.0], [0.0; 3], 0.0);
    let recorded = view([4.0, 3.0, 25.0], [0.0; 3], 0.0);
    let (none, _, _) = correction(&live, &recorded, rebuild(0.0, 0.0)).unwrap();
    assert!(none[0].abs() < 1e-5, "{none:?}");
    let (half, _, _) = correction(&live, &recorded, rebuild(0.5, 0.0)).unwrap();
    assert!((half[0] - 0.5).abs() < 1e-5, "{half:?}");

    // A recorder with no bob, then one with half the viewer's.
    let flat = view([0.0, 0.0, 22.0], [0.0; 3], 0.0);
    let halfway = view([0.5, 0.0, 22.0], [0.0; 3], 0.0);
    let mut sums = [0.0; 2];
    for _ in 0..200 {
        sums = learn(sums, &live, &flat);
    }
    assert!(bob_scale(sums).abs() < 1e-3);
    for _ in 0..2000 {
        sums = learn(sums, &live, &halfway);
    }
    assert!((bob_scale(sums) - 0.5).abs() < 1e-2, "{}", bob_scale(sums));
    // No live bob to compare with: none.
    assert_eq!(bob_scale([0.0; 2]), 0.0);
    // A NaN view is skipped, not summed in for good.
    let mut broken = live;
    broken.vieworg[0] = f32::NAN;
    let kept = learn(sums, &broken, &halfway);
    assert_eq!(kept, sums);
    assert_eq!(learn(sums, &live, &broken), sums);
}

#[test]
fn a_jump_in_the_clock_is_another_demo() {
    assert!(continues(10.0, 10.01));
    // Paused: the clock stands still.
    assert!(continues(10.0, 10.0));
    // A restart, a seek back, a demo whose clock starts later.
    assert!(!continues(10.0, 0.5));
    assert!(continues(10.0, 10.0 - 0.01), "settling back a little");
    assert!(continues(10.0, 10.0 - 0.14), "as measured in game");
    assert!(!continues(10.0, 9.0));
    assert!(!continues(10.0, 250.0));
    assert!(!continues(10.0, f32::NAN));
}

#[test]
fn a_shake_left_over_from_an_hltv_demo_is_stale() {
    // Dropped this frame, taken by the override one view later.
    assert!(fresh(101, 100));
    // Across the counter's wrap.
    assert!(fresh(2, u32::MAX));
    // Dropped where no override ran, seconds of frames ago.
    assert!(!fresh(5000, 100));
}

#[test]
fn roll_wraps() {
    assert!((wrap(350.0) + 10.0).abs() < 1e-4);
    assert!((wrap(-190.0) - 170.0).abs() < 1e-4);
    assert!((wrap(3.0) - 3.0).abs() < 1e-6);
}

#[test]
fn the_log_says_what_became_of_a_shake_message() {
    let open = [10.0, 11.0, 16.0];
    let opened = window_notes(Some(1), ([0.0; 3], open), (9.99, 10.0));
    assert_eq!(
        opened,
        ["shake window 10.000 to 11.000 at 10.000, the message waited 1 views"]
    );
    let late = window_notes(Some(PENDING_RUNS + 1), ([0.0; 3], [0.0; 3]), (9.99, 10.0));
    assert_eq!(
        late,
        ["shake message dropped at 10.000: it waited 17 views"]
    );
    // A clock that jumps shuts an open window; a shut one says nothing.
    let shut = window_notes(None, (open, [0.0; 3]), (10.4, 12.0));
    assert_eq!(
        shut,
        ["shake window shut: the clock went from 10.400 to 12.000"]
    );
    assert!(window_notes(None, ([0.0; 3], [0.0; 3]), (10.4, 12.0)).is_empty());
    assert!(window_notes(None, (open, open), (10.4, 10.41)).is_empty());
}

#[test]
fn only_first_person_and_the_own_view_are_an_eye() {
    assert_eq!(Eye::of(None), Eye::Own);
    assert_eq!(Eye::of(Some(0)), Eye::Own);
    assert_eq!(Eye::of(Some(4)), Eye::Watched);
    for mode in [1, 2, 3, 5] {
        assert_eq!(Eye::of(Some(mode)), Eye::Camera, "{mode}");
    }
}

#[test]
fn a_shake_felt_on_a_watched_teammate_is_taken_out() {
    // solifotw-bud 12:14.66: 100 health, the eye 6 across and 5 up off the
    // watched body, which stands level.
    let recorded = view(
        [6.0 + NUDGE, 2.0 + NUDGE, 4.0 + 22.0 + 5.0 + NUDGE],
        [0.0, 0.0, 4.0],
        3.0,
    );
    let watched = Rebuild {
        eye: Eye::Watched,
        ..rebuild(1.0, 0.0)
    };
    let live = view([NUDGE, NUDGE, 22.0 + NUDGE], [0.0; 3], 0.0);
    // A live view that is no eye (behind the player) gives no bob to take
    // across, and the eye is rebuilt on the watched body all the same.
    let behind = view([-60.0, 0.0, 60.0], [0.0; 3], 0.0);
    for live in [live, behind] {
        let (vieworg, _, roll) = correction(&live, &recorded, watched).unwrap();
        for (got, want) in vieworg.iter().zip([NUDGE, NUDGE, 26.0 + NUDGE]) {
            assert!((got - want).abs() < 1e-4, "{vieworg:?}");
        }
        assert_eq!(roll, 0.0);
    }
    // The recorder's own view does need a live eye, and a camera on no one's
    // eye is never touched.
    assert!(correction(&behind, &recorded, rebuild(1.0, 0.0)).is_none());
    let camera = Rebuild {
        eye: Eye::Camera,
        ..watched
    };
    assert!(correction(&live, &recorded, camera).is_none());
}

#[test]
fn a_watched_teammates_stairs_are_smoothed() {
    let frames = recorded_step();
    let mut on_step = view([0.0, 0.0, 16.0 + 22.0 + NUDGE], [0.0, 0.0, 16.0], 0.0);
    on_step.time = 5.01;
    let (_, stair) = stair_at(
        LOW,
        StairFrame {
            frames: Some(&frames),
            eye: Eye::Watched,
            ..frame(&on_step, true, true)
        },
    );
    let (stair, source) = stair.unwrap();
    assert_eq!(source, StairSource::Recorded);
    assert!((stair - (-16.0 + 0.01 * 150.0)).abs() < 1e-3, "{stair}");
}

#[test]
fn a_live_view_off_the_body_teaches_no_bob() {
    let sums = [2.0, 4.0];
    let recorded = view([1.0 + NUDGE, NUDGE, 22.0 + NUDGE], [0.0; 3], 0.0);
    // Behind the watched player and 5 to the side, which alone could be a bob.
    let behind = view([5.0, -60.0, 60.0], [0.0; 3], 0.0);
    assert_eq!(learn(sums, &behind, &recorded), sums);
    let on_it = view([5.0, 0.0, 22.0], [0.0; 3], 0.0);
    assert_ne!(learn(sums, &on_it, &recorded), sums);
}
