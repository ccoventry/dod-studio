use super::*;
use std::ops::Range;

const TARGET: i32 = 3;
/// The body pitch of a player looking 8.6 degrees down.
const LOOKING_DOWN: f32 = 357.13;
const SNAPSHOT_SECONDS: f32 = 0.065;
const INTERP: f64 = 0.1;

/// A snapshot of a player moving across the ground a unit a snapshot;
/// a prone one crawls (`prone_forward`).
fn snapshot(index: u32, pitch: f32, prone: bool) -> Snapshot {
    let time = 100.0 + index as f32 * SNAPSHOT_SECONDS;
    Snapshot {
        time,
        msg_time: time,
        pitch,
        prone,
        crawl_body: prone,
        origin: [index as f32, 0.0],
    }
}

/// A snapshot of a prone player whose origin stays put: lying still
/// (`prone_idle`), or on his way down (`get_down`).
fn lying_still(index: u32, pitch: f32, getting_down: bool) -> Snapshot {
    Snapshot {
        crawl_body: getting_down,
        origin: [0.0, 0.0],
        ..snapshot(index, pitch, true)
    }
}

/// A frame drawn exactly on a snapshot's interpolated time, with the
/// pitch the engine would draw there: `ex_interp` after the snapshot
/// arrived. A crawl's first zeroed snapshot first seen on such a frame has
/// the draw time already past the last pitch sent, so its line starts at
/// the draw time (#1922); [`frame_arriving`] sees it as it arrives.
fn frame_at(newest: Snapshot, drawn: f32) -> Frame {
    Frame {
        time: f64::from(newest.msg_time) + INTERP,
        interp: INTERP,
        target: TARGET,
        newest,
        resume: None,
        drawn,
        drawn_origin: [0.0; 3],
        clock_offset: None,
    }
}

/// The frame on which a snapshot arrives, drawn `ex_interp` behind it,
/// with the pitch the engine would draw there.
fn frame_arriving(newest: Snapshot, drawn: f32) -> Frame {
    Frame {
        time: f64::from(newest.msg_time),
        ..frame_at(newest, drawn)
    }
}

fn resume_at(index: u32, pitch: f32) -> Resume {
    Resume {
        time: f64::from(snapshot(index, pitch, true).msg_time),
        pitch,
    }
}

#[test]
fn with_the_end_known_a_crawl_turns_toward_the_pitch_it_ends_on() {
    let mut hold = PronePitch::new();
    let before = snapshot(0, LOOKING_DOWN, true);
    hold.body_pitch(&frame_at(before, LOOKING_DOWN));
    let up = 1.0; // the body pitch of a player looking 3 degrees up
    let end = resume_at(10, up);
    let mut last = None;
    for i in 1..=5 {
        // Half-way through the crawl, on the clock, at the fifth.
        let newest = snapshot(i, 0.0, true);
        // The first seen as it arrives, as the engine first sees it.
        let mut frame = if i == 1 {
            frame_arriving(newest, 0.0)
        } else {
            frame_at(newest, 0.0)
        };
        frame.resume = Some(end);
        last = hold.body_pitch(&frame);
    }
    let expected = (wrap(LOOKING_DOWN) + up) / 2.0;
    let pitch = last.unwrap();
    assert!(
        (pitch - expected).abs() < 0.01,
        "{pitch} against {expected}"
    );
}

#[test]
fn the_turn_is_by_time_from_the_last_pitch_sent() {
    let run = Run {
        from: Some((10.0, -2.0)),
        to: Some(Resume {
            time: 12.0,
            pitch: 2.0,
        }),
    };
    assert_eq!(run.at(10.0), Some(-2.0));
    assert_eq!(run.at(11.0), Some(0.0));
    assert_eq!(run.at(12.0), Some(2.0));
    // Past the end it is the end's pitch, never beyond it.
    assert_eq!(run.at(13.0), Some(2.0));
}

#[test]
fn without_the_end_the_last_pitch_is_held() {
    let held = Run {
        from: Some((10.0, -2.0)),
        to: None,
    };
    assert_eq!(held.at(11.0), Some(-2.0));
    // An end from before the last pitch sent is not this run's.
    let stale = Run {
        from: Some((10.0, -2.0)),
        to: Some(Resume {
            time: 9.0,
            pitch: 2.0,
        }),
    };
    assert_eq!(stale.at(11.0), Some(-2.0));
}

#[test]
fn coming_onto_him_mid_crawl_takes_the_pitch_it_ends_on() {
    let to = Some(Resume {
        time: 12.0,
        pitch: 358.0,
    });
    assert_eq!(Run { from: None, to }.at(11.0), Some(-2.0));
    assert_eq!(
        Run {
            from: None,
            to: None
        }
        .at(11.0),
        None
    );
}

#[test]
fn a_player_who_is_not_prone_is_left_alone() {
    let mut hold = PronePitch::new();
    for i in 0..10 {
        let pitch = if i < 5 { LOOKING_DOWN } else { 0.0 };
        let s = snapshot(i, pitch, false);
        assert_eq!(hold.body_pitch(&frame_at(s, pitch)), None);
    }
}

#[test]
fn a_crawl_keeps_the_pitch_from_before_he_set_off() {
    let mut hold = PronePitch::new();
    for i in 0..4 {
        let s = snapshot(i, LOOKING_DOWN, true);
        assert_eq!(hold.body_pitch(&frame_at(s, LOOKING_DOWN)), None);
    }
    for i in 4..12 {
        let s = snapshot(i, 0.0, true);
        let pitch = hold.body_pitch(&frame_at(s, 0.0)).unwrap();
        assert!(
            (view_degrees(pitch) - view_degrees(LOOKING_DOWN)).abs() < 0.01,
            "{i}: {pitch}"
        );
    }
    assert!(hold.filling());
}

#[test]
fn a_get_down_from_a_standstill_sent_at_0_is_filled_in_too() {
    let mut hold = PronePitch::new();
    hold.body_pitch(&frame_at(lying_still(0, LOOKING_DOWN, false), LOOKING_DOWN));
    // The first snapshots of `get_down` send 0 before he moves at all:
    // his own view is off level there (docs/goldsrc_spectator_camera.md).
    let s = lying_still(1, 0.0, true);
    assert!(hold.wants_resume(&s));
    let pitch = hold.body_pitch(&frame_at(s, 0.0)).unwrap();
    assert!((pitch - wrap(LOOKING_DOWN)).abs() < 0.01, "{pitch}");
}

#[test]
fn a_pause_mid_crawl_refreshes_the_held_pitch() {
    let up = 1.0; // looking 3 degrees up
    let snapshots = [
        snapshot(0, LOOKING_DOWN, true),
        snapshot(1, 0.0, true),
        snapshot(2, up, true),
        snapshot(3, 0.0, true),
        snapshot(4, 0.0, true),
    ];
    // The first zeroed one after the pause seen as it arrives, with the draw
    // time short of the pause's history entry, and seen with the draw time
    // already past it, as at a short `ex_interp`: with no end in view the
    // pitch sent is held either way, not where the engine carries on to
    // along the step from the crawl's 0 to the pause (#2313).
    for arriving in [true, false] {
        let mut hold = PronePitch::new();
        let mut last = None;
        for (i, s) in snapshots.into_iter().enumerate() {
            let frame = if i == 3 && arriving {
                frame_arriving(s, up)
            } else {
                frame_at(s, s.pitch)
            };
            last = hold.body_pitch(&frame);
        }
        let last = last.unwrap();
        assert!((last - up).abs() < 0.001, "arriving {arriving}: {last}");
    }
}

#[test]
fn between_a_real_snapshot_and_a_zeroed_one_the_drawn_pitch_is_moved_back() {
    let mut hold = PronePitch::new();
    let real = snapshot(0, LOOKING_DOWN, true);
    hold.body_pitch(&frame_at(real, LOOKING_DOWN));
    let zeroed = snapshot(1, 0.0, true);
    // Drawn a third of the way from the real snapshot to the zeroed one:
    // the engine lerps -2.87 toward 0.
    let fraction = 1.0 / 3.0;
    let mut frame = frame_at(zeroed, wrap(LOOKING_DOWN) * (1.0 - fraction));
    frame.time = f64::from(real.msg_time) + f64::from(SNAPSHOT_SECONDS * fraction) + INTERP;
    let pitch = hold.body_pitch(&frame).unwrap();
    assert!((pitch - wrap(LOOKING_DOWN)).abs() < 0.01, "{pitch}");
}

#[test]
fn at_a_crawl_s_first_snapshot_the_engine_s_drawn_pitch_says_how_far_along_it_is() {
    let mut hold = PronePitch::new();
    let real = snapshot(0, LOOKING_DOWN, true);
    hold.body_pitch(&frame_at(real, LOOKING_DOWN));
    let zeroed = snapshot(1, 0.0, true);
    // Seen first as it arrives, as the engine first sees it.
    let mut arrives = frame_arriving(zeroed, LOOKING_DOWN);
    arrives.resume = Some(resume_at(10, 1.0));
    hold.body_pitch(&arrives);
    // By the clock three quarters of the way to the zeroed snapshot, but
    // the engine has only drawn a quarter of the way: the camera keeps
    // the pitch the engine was leaving, not a dip toward level.
    let mut frame = frame_at(zeroed, wrap(LOOKING_DOWN) * 0.75);
    frame.resume = Some(resume_at(10, 1.0));
    frame.time = f64::from(real.msg_time) + f64::from(SNAPSHOT_SECONDS * 0.75) + INTERP;
    let pitch = hold.body_pitch(&frame).unwrap();
    let shown_at_zeroed = hold.newest().unwrap().shown;
    let expected = wrap(LOOKING_DOWN) + (shown_at_zeroed - wrap(LOOKING_DOWN)) * 0.25;
    assert!((pitch - expected).abs() < 0.001, "{pitch} vs {expected}");
}

#[test]
fn the_engine_drawing_a_snapshot_ahead_of_the_clock_still_gets_the_fill_in() {
    let mut hold = PronePitch::new();
    let real = snapshot(0, LOOKING_DOWN, true);
    hold.body_pitch(&frame_at(real, LOOKING_DOWN));
    // He looks a little further down on the next one.
    let lower = snapshot(1, LOOKING_DOWN - 0.5, true);
    hold.body_pitch(&frame_at(lower, lower.pitch));
    let zeroed = snapshot(2, 0.0, true);
    // The clock says between the two real snapshots, but the engine has
    // drawn half way from the second toward the zeroed one: without the
    // fill-in the camera would dip half way to level for that frame.
    let mut frame = frame_at(zeroed, wrap(lower.pitch) * 0.5);
    frame.resume = Some(resume_at(10, 1.0));
    frame.time = f64::from(real.msg_time) + f64::from(SNAPSHOT_SECONDS * 0.5) + INTERP;
    let pitch = hold.body_pitch(&frame).unwrap();
    let shown_at_zeroed = hold.newest().unwrap().shown;
    let expected = wrap(lower.pitch) + (shown_at_zeroed - wrap(lower.pitch)) * 0.5;
    assert!((pitch - expected).abs() < 0.001, "{pitch} vs {expected}");
}

#[test]
fn switching_players_is_not_counted_as_a_seek() {
    let mut hold = PronePitch::new();
    hold.body_pitch(&frame_at(snapshot(0, LOOKING_DOWN, false), LOOKING_DOWN));
    let mut other = frame_at(snapshot(1, LOOKING_DOWN, false), LOOKING_DOWN);
    other.target = TARGET + 1;
    other.drawn_origin = [1000.0, 0.0, 0.0];
    hold.body_pitch(&other);
    assert_eq!(hold.restarts(), 0);
}

#[test]
fn after_the_crawl_the_engine_pitch_comes_back_untouched() {
    let mut hold = PronePitch::new();
    let snapshots = [
        snapshot(0, LOOKING_DOWN, true),
        snapshot(1, 0.0, true),
        snapshot(2, 0.0, true),
        snapshot(3, LOOKING_DOWN, true),
        snapshot(4, LOOKING_DOWN, true),
        snapshot(5, LOOKING_DOWN, true),
    ];
    let mut last = Some(0.0);
    for s in snapshots {
        last = hold.body_pitch(&frame_at(s, s.pitch));
    }
    // Drawn on the newest snapshot, whose neighbours were all real.
    assert_eq!(last, None);
    assert!(!hold.filling());
}

#[test]
fn a_new_player_starts_with_nothing_to_hold() {
    let mut hold = PronePitch::new();
    hold.body_pitch(&frame_at(snapshot(0, LOOKING_DOWN, true), LOOKING_DOWN));
    let mut other = frame_at(snapshot(1, 0.0, true), 0.0);
    other.target = TARGET + 1;
    // Set off before the camera was on him: no pitch of his was seen.
    assert_eq!(hold.body_pitch(&other), None);
}

#[test]
fn switching_from_a_standing_player_onto_a_crawl_takes_its_end() {
    let mut hold = PronePitch::new();
    hold.body_pitch(&frame_at(snapshot(0, LOOKING_DOWN, false), LOOKING_DOWN));
    // The next player is mid-crawl.
    let mut other = frame_at(snapshot(1, 0.0, true), 0.0);
    other.target = TARGET + 1;
    other.resume = Some(resume_at(10, 1.0));
    assert_eq!(hold.body_pitch(&other), Some(1.0));
}

#[test]
fn a_crawl_starting_from_standing_holds_the_standing_pitch() {
    let mut hold = PronePitch::new();
    for i in 0..3 {
        let s = snapshot(i, LOOKING_DOWN, false);
        hold.body_pitch(&frame_at(s, LOOKING_DOWN));
    }
    // The first snapshot he is prone in is already at 0 (`get_down`
    // while he walks on): `PRONE` from the frame before says standing.
    let pitch = hold.body_pitch(&frame_at(snapshot(3, 0.0, true), 0.0));
    assert!(
        (pitch.unwrap() - wrap(LOOKING_DOWN)).abs() < 0.01,
        "{pitch:?}"
    );
}

#[test]
fn a_new_load_turning_the_clock_back_forgets_the_held_pitch() {
    let mut hold = PronePitch::new();
    hold.body_pitch(&frame_at(snapshot(5, LOOKING_DOWN, true), LOOKING_DOWN));
    // A demo loaded again, landing mid-crawl.
    let frame = frame_at(snapshot(1, 0.0, true), 0.0);
    assert_eq!(hold.body_pitch(&frame), None);
}

/// A seek under `viewdemo`: `msg_time` runs on, the demo jumps.
fn seek_lands_mid_crawl(signal: impl Fn(&mut Frame), resume: Option<Resume>) -> Option<f32> {
    let mut hold = PronePitch::new();
    let mut before = frame_at(snapshot(0, LOOKING_DOWN, true), LOOKING_DOWN);
    before.clock_offset = Some(1000.0);
    hold.body_pitch(&before);
    let mut after = frame_at(snapshot(1, 0.0, true), 0.0);
    after.clock_offset = Some(1000.0);
    after.resume = resume;
    signal(&mut after);
    hold.body_pitch(&after)
}

#[test]
fn a_seek_into_a_crawl_starts_from_its_end_not_the_pitch_before() {
    let end = Some(resume_at(10, 1.0));
    let signals: [(&str, fn(&mut Frame)); 3] = [
        ("the clock difference moved", |f| {
            f.clock_offset = Some(1012.0);
        }),
        ("a frame-time gap", |f| f.time += 1.0),
        ("a teleport", |f| f.drawn_origin = [900.0, 0.0, 0.0]),
    ];
    for (name, signal) in signals {
        // Drawn at the newest snapshot: the only one kept after the
        // seek.
        let pitch = seek_lands_mid_crawl(
            |f| {
                signal(f);
                f.interp = f.time - f64::from(f.newest.msg_time);
            },
            end,
        );
        assert_eq!(pitch, Some(1.0), "{name}");
        // Without the end there is nothing to show but what was sent.
        let pitch = seek_lands_mid_crawl(
            |f| {
                signal(f);
                f.interp = f.time - f64::from(f.newest.msg_time);
            },
            None,
        );
        assert_eq!(pitch, None, "{name}");
    }
}

#[test]
fn without_a_seek_the_pitch_before_is_kept() {
    let pitch = seek_lands_mid_crawl(|_| {}, None).unwrap();
    assert!((pitch - wrap(LOOKING_DOWN)).abs() < 0.01, "{pitch}");
}

#[test]
fn an_end_seen_part_way_starts_its_line_without_a_jump() {
    let mut hold = PronePitch::new();
    hold.body_pitch(&frame_at(snapshot(0, LOOKING_DOWN, true), LOOKING_DOWN));
    let end = resume_at(40, 1.0);
    let mut shown = Vec::new();
    for i in 1..40 {
        let mut frame = frame_at(snapshot(i, 0.0, true), 0.0);
        // The end comes into view at the 10th, is missed once at the 20th.
        frame.resume = (i >= 10 && i != 20).then_some(end);
        hold.body_pitch(&frame);
        shown.push((
            f64::from(frame.newest.msg_time),
            hold.newest().unwrap().shown,
        ));
    }
    // No step between two snapshots is more than the change still to
    // come spread over the time still to go.
    for pair in shown.windows(2) {
        let [(t0, p0), (t1, p1)] = pair else { continue };
        let left = (wrap(end.pitch) - p0).abs();
        let allowed = left * ((t1 - t0) / (end.time - t0)) as f32 + 1e-4;
        assert!(
            (p1 - p0).abs() <= allowed,
            "{t0}: {p0} -> {p1}, allowed {allowed}"
        );
    }
    // Up to the end coming into view it held.
    assert!((shown[8].1 - wrap(LOOKING_DOWN)).abs() < 1e-4);
    let last = shown.last().unwrap().1;
    assert!(last > wrap(LOOKING_DOWN) && last < 1.0, "{last}");
}

#[test]
fn a_pitch_of_zero_while_standing_is_real() {
    // Standing, looking down and then level; then prone and moving: the
    // pitch filled in is the level one, whether
    // seen as it arrives or with the draw time already past the level one's
    // history entry, where the engine carries on along the look down to
    // level: with no end in view the line holds the level pitch sent.
    for arriving in [true, false] {
        let mut hold = PronePitch::new();
        hold.body_pitch(&frame_at(snapshot(0, LOOKING_DOWN, false), LOOKING_DOWN));
        hold.body_pitch(&frame_at(snapshot(1, 0.0, false), 0.0));
        let crawl = snapshot(2, 0.0, true);
        let frame = if arriving {
            frame_arriving(crawl, 0.0)
        } else {
            frame_at(crawl, 0.0)
        };
        assert_eq!(hold.body_pitch(&frame), None, "arriving {arriving}");
    }
}

#[test]
fn a_hundred_updates_a_second_and_a_long_interp_keep_enough() {
    let mut hold = PronePitch::new();
    let interp = 0.2;
    let step = 0.01;
    let frame = |i: u32, pitch: f32, drawn: f32| {
        // Drawn `interp` behind the snapshot that just came in.
        Frame {
            time: 100.0 + f64::from(i) * step,
            interp,
            target: TARGET,
            newest: Snapshot {
                time: (100.0 + f64::from(i) * step) as f32,
                msg_time: (100.0 + f64::from(i) * step) as f32,
                pitch,
                prone: true,
                crawl_body: true,
                origin: [i as f32, 0.0],
            },
            resume: None,
            drawn,
            drawn_origin: [0.0; 3],
            clock_offset: None,
        }
    };
    for i in 0..50 {
        hold.body_pitch(&frame(i, LOOKING_DOWN, LOOKING_DOWN));
    }
    // Twenty snapshots into the crawl the engine still draws the real
    // pitch from before it (0.2 s behind): nothing to move.
    for i in 50..69 {
        let drawn_at = hold.body_pitch(&frame(i, 0.0, wrap(LOOKING_DOWN)));
        assert_eq!(drawn_at, None, "{i}");
    }
    // Once it draws the zeroed ones, the pitch is the one held, not
    // twice it.
    for i in 71..90 {
        let pitch = hold.body_pitch(&frame(i, 0.0, 0.0)).unwrap();
        assert!((pitch - wrap(LOOKING_DOWN)).abs() < 0.01, "{i}: {pitch}");
    }
    assert!(hold.count < KEPT);
}

#[test]
fn a_draw_time_older_than_anything_kept_is_left_alone() {
    let mut hold = PronePitch::new();
    let mut frame = frame_at(snapshot(0, LOOKING_DOWN, true), LOOKING_DOWN);
    frame.interp = INTERP * 2.0;
    frame.time = f64::from(frame.newest.msg_time) + INTERP;
    assert_eq!(hold.body_pitch(&frame), None);
}

#[test]
fn only_the_snapshots_near_the_draw_time_are_kept() {
    let mut hold = PronePitch::new();
    for i in 0..(KEPT as u32 * 3) {
        hold.body_pitch(&frame_at(snapshot(i, LOOKING_DOWN, true), LOOKING_DOWN));
    }
    // 0.1 s behind the draw time at 0.065 s a snapshot, and the draw time
    // itself sits on a snapshot.
    assert!(hold.count <= 4, "{}", hold.count);
    let oldest = hold.kept[0].time;
    let newest = hold.newest().unwrap().time;
    assert!(oldest < newest);
}

#[test]
fn the_look_ahead_and_the_hook_read_one_rule() {
    assert!(sent_as_zero(true, true, 0.0));
    assert!(!sent_as_zero(false, true, 0.0));
    assert!(!sent_as_zero(true, false, 0.0));
    assert!(!sent_as_zero(true, true, 359.1));
    assert!(moved_across([0.0, 0.0], [0.125, 0.0]));
    assert!(!moved_across([3.0, 4.0], [3.0, 4.0]));
}

#[test]
fn lying_still_at_0_is_left_as_sent() {
    let mut hold = PronePitch::new();
    hold.body_pitch(&frame_at(lying_still(0, LOOKING_DOWN, false), LOOKING_DOWN));
    // He lies still with his mouse untouched and the server sends 0
    // (`wsod25_ply2_m1_h1_hltv`, player 10 at 6:05): nothing to fill in,
    // the camera shows what was sent, as his own view would.
    for i in 1..=5 {
        let s = lying_still(i, 0.0, false);
        assert!(!hold.wants_resume(&s));
        let mut frame = frame_at(s, 0.0);
        frame.resume = Some(resume_at(40, 1.0));
        assert_eq!(hold.body_pitch(&frame), None, "{i}");
    }
    assert!(!hold.filling());
}

/// The filled-in pitch of the kept snapshot whose history entry is
/// `snapshot`'s.
fn shown(hold: &PronePitch, snapshot: Snapshot) -> f32 {
    let time = f64::from(snapshot.time);
    hold.kept[..hold.count]
        .iter()
        .find(|k| k.time == time)
        .unwrap()
        .shown
}

/// Snapshots 1..=`newest` after a real one at 0, zeroed until `end`
/// arrives; the last frame drawn half way between `between` and the one
/// after, where the engine draws `drawn`. Gives the pitch shown and the
/// one half way between the two snapshots' filled-in pitches.
fn half_way(drawn: f32, newest: u32, between: u32, end: Resume) -> (f32, f32) {
    let mut hold = PronePitch::new();
    hold.body_pitch(&frame_at(snapshot(0, LOOKING_DOWN, true), LOOKING_DOWN));
    let mut got = None;
    for i in 1..=newest {
        let arrived = f64::from(snapshot(i, 0.0, true).msg_time) >= end.time;
        let pitch = if arrived { end.pitch } else { 0.0 };
        let mut frame = frame_at(snapshot(i, pitch, true), 0.0);
        frame.resume = (!arrived).then_some(end);
        if i == newest {
            frame.time = f64::from(snapshot(between, 0.0, true).time)
                + f64::from(SNAPSHOT_SECONDS) * 0.5
                + INTERP;
            frame.drawn = drawn;
        }
        got = hold.body_pitch(&frame);
    }
    let expected = (shown(&hold, snapshot(between, 0.0, true))
        + shown(&hold, snapshot(between + 1, 0.0, true)))
        / 2.0;
    (got.unwrap(), expected)
}

#[test]
fn half_way_between_a_crawl_s_first_two_zeroed_snapshots_the_pitch_is_half_way() {
    let (got, expected) = half_way(0.0, 2, 1, resume_at(10, 1.0));
    assert!((got - expected).abs() < 0.001, "{got} vs {expected}");
}

#[test]
fn half_way_between_a_crawl_s_last_two_zeroed_snapshots_the_pitch_is_half_way() {
    let (got, expected) = half_way(0.0, 6, 4, resume_at(6, 1.0));
    assert!((got - expected).abs() < 0.001, "{got} vs {expected}");
}

#[test]
fn mid_crawl_the_pitch_goes_by_the_clock() {
    let (got, expected) = half_way(0.0, 5, 3, resume_at(10, 1.0));
    assert!((got - expected).abs() < 0.001, "{got} vs {expected}");
}

#[test]
fn between_zeroed_snapshots_the_pitch_follows_the_line_whatever_the_history_clock() {
    // Messages 0.033 s apart; the history's entries on a 0.01 s grid
    // and jittering by one step, as the engine's animtime does.
    let at = |i: u32, pitch: f32| {
        let msg_time = 100.0 + f64::from(i) * 0.033;
        let history = (msg_time * 100.0).floor() / 100.0 - 0.01 * f64::from(i % 2);
        Snapshot {
            time: history as f32,
            msg_time: msg_time as f32,
            ..snapshot(i, pitch, true)
        }
    };
    let end = Resume {
        time: f64::from(at(30, 0.0).msg_time),
        pitch: 1.0,
    };
    let slope = f64::from(wrap(end.pitch) - wrap(LOOKING_DOWN))
        / (end.time - f64::from(at(0, 0.0).msg_time));
    let mut hold = PronePitch::new();
    hold.body_pitch(&frame_at(at(0, LOOKING_DOWN), LOOKING_DOWN));
    let mut last: Option<(f64, f32)> = None;
    for i in 1..29 {
        let newest = at(i, 0.0);
        let mut time = f64::from(newest.msg_time);
        while time < f64::from(newest.msg_time) + 0.033 {
            let frame = Frame {
                time,
                resume: Some(end),
                ..frame_at(newest, 0.0)
            };
            let shown = hold.body_pitch(&frame);
            // Once the draw time is between two zeroed snapshots.
            if i > 3 {
                let shown = shown.unwrap();
                if let Some((t0, p0)) = last {
                    let allowed = (slope * (time - t0)).abs() as f32 * 1.01 + 1e-4;
                    assert!(
                        (shown - p0).abs() <= allowed,
                        "{time}: {p0} -> {shown}, allowed {allowed}"
                    );
                }
                last = Some((time, shown));
            }
            time += 0.006;
        }
    }
}

#[test]
fn where_a_new_line_starts_the_pitch_stays_between_the_two_snapshots() {
    // The history's entries 0.02 s before their messages.
    let at = |i: u32, pitch: f32| Snapshot {
        time: snapshot(i, pitch, true).time - 0.02,
        ..snapshot(i, pitch, true)
    };
    let mut hold = PronePitch::new();
    hold.body_pitch(&frame_at(at(0, LOOKING_DOWN), LOOKING_DOWN));
    // No end in view for two snapshots (held), then the end comes in.
    hold.body_pitch(&frame_at(at(1, 0.0), 0.0));
    hold.body_pitch(&frame_at(at(2, 0.0), 0.0));
    let mut frame = frame_at(at(3, 0.0), 0.0);
    frame.resume = Some(resume_at(10, 1.0));
    // Drawn just after the second's history entry, before its message.
    frame.time = f64::from(at(2, 0.0).time) + 0.005 + INTERP;
    let pitch = hold.body_pitch(&frame).unwrap();
    let (held, lined) = (shown(&hold, at(2, 0.0)), shown(&hold, at(3, 0.0)));
    assert!(
        pitch >= held.min(lined) - 1e-5 && pitch <= held.max(lined) + 1e-5,
        "{pitch} outside {held}..{lined}"
    );
}

#[test]
fn before_a_line_starts_the_pitch_does_not_run_back_past_its_start() {
    let at = |i: u32, pitch: f32| Snapshot {
        time: snapshot(i, pitch, true).time - 0.02,
        ..snapshot(i, pitch, true)
    };
    let mut hold = PronePitch::new();
    hold.body_pitch(&frame_at(at(0, LOOKING_DOWN), LOOKING_DOWN));
    hold.body_pitch(&frame_at(at(1, 0.0), 0.0));
    // The end comes into view on the second zeroed snapshot: its line
    // starts there, at its message time.
    let mut second = frame_at(at(2, 0.0), 0.0);
    second.resume = Some(resume_at(10, 1.0));
    hold.body_pitch(&second);
    let mut frame = frame_at(at(3, 0.0), 0.0);
    frame.resume = Some(resume_at(10, 1.0));
    // Drawn after the second's history entry but before its message.
    frame.time = f64::from(at(2, 0.0).time) + 0.005 + INTERP;
    let pitch = hold.body_pitch(&frame).unwrap();
    assert!(pitch >= wrap(LOOKING_DOWN) - 1e-5, "{pitch}");
}

#[test]
fn switching_onto_a_crawl_takes_its_end_before_the_draw_time_reaches_it() {
    let mut hold = PronePitch::new();
    hold.body_pitch(&frame_at(snapshot(0, LOOKING_DOWN, false), LOOKING_DOWN));
    // Drawn `ex_interp` behind the only snapshot kept of the new player,
    // which the engine already draws: its end at once, not a level
    // camera for `ex_interp` and then a jump.
    let mut other = frame_at(snapshot(1, 0.0, true), 0.0);
    other.target = TARGET + 1;
    other.resume = Some(resume_at(10, 1.0));
    other.time = f64::from(other.newest.msg_time);
    assert_eq!(hold.body_pitch(&other), Some(1.0));
    // Still drawing the real pitch from before it: left alone.
    let mut hold = PronePitch::new();
    let mut early = frame_at(snapshot(1, 0.0, true), LOOKING_DOWN);
    early.resume = Some(resume_at(10, 1.0));
    early.time = f64::from(early.newest.msg_time);
    assert_eq!(hold.body_pitch(&early), None);
}

#[test]
fn just_after_a_switch_a_get_down_drawn_ahead_of_the_draw_time_is_filled_in() {
    // `wsod25_ply2_m1_h1_hltv`, player 10 at 6:04: switched onto him as
    // he gets down from a standstill. The engine's clock runs ahead of
    // the draw time just after the switch, so it already draws the
    // zeroed snapshots while the draw time is still before the first
    // one kept: they hold the pitch he had, not a level camera for
    // `ex_interp`.
    let mut hold = PronePitch::new();
    let mut real = frame_at(lying_still(0, LOOKING_DOWN, false), LOOKING_DOWN);
    real.target = TARGET + 1;
    hold.body_pitch(&real);
    let mut ahead = |index: u32| {
        let mut frame = frame_at(lying_still(index, 0.0, true), 0.0);
        frame.target = TARGET + 1;
        frame.time = f64::from(real.newest.time);
        hold.body_pitch(&frame)
    };
    assert_eq!(ahead(1), Some(wrap(LOOKING_DOWN)));
    assert_eq!(ahead(2), Some(wrap(LOOKING_DOWN)));
}

#[test]
fn a_seek_on_a_frame_without_a_new_snapshot_looks_at_that_snapshot_afresh() {
    let mut hold = PronePitch::new();
    let mut before = frame_at(snapshot(0, 0.0, true), 0.0);
    before.clock_offset = Some(1000.0);
    hold.body_pitch(&before);
    assert!(!hold.is_new(TARGET, before.newest.time));
    // The demo player's clock jumped: the hook starts the frame first,
    // so the snapshot it holds counts as new and is judged again.
    let mut seek = before;
    seek.clock_offset = Some(1012.0);
    seek.time += 0.01;
    hold.begin_frame(seek.target, seek.time, seek.drawn_origin, seek.clock_offset);
    assert!(hold.is_new(TARGET, seek.newest.time));
    seek.resume = Some(resume_at(10, 1.0));
    seek.interp = seek.time - f64::from(seek.newest.time);
    assert_eq!(hold.body_pitch(&seek), Some(1.0));
    assert_eq!(hold.restarts(), 1);
}

/// A one-snapshot pause mid-crawl, then a crawl whose end comes at
/// snapshot `end_at`, where the look-ahead gives `stale` as the end on
/// the first `stale_for` zeroed snapshots. Gives the pitch shown one
/// snapshot before the end.
fn after_a_pause(seconds: f32, stale_late: f64, stale_for: u32, end_at: u32) -> f32 {
    let at = |index: u32, pitch: f32| Snapshot {
        time: 100.0 + index as f32 * seconds,
        msg_time: 100.0 + index as f32 * seconds,
        ..snapshot(index, pitch, true)
    };
    let frame = |newest: Snapshot, resume: Option<Resume>| Frame {
        resume,
        time: f64::from(newest.time) + INTERP,
        ..frame_at(newest, newest.pitch)
    };
    let mut hold = PronePitch::new();
    let pause = at(0, LOOKING_DOWN);
    hold.body_pitch(&frame(pause, None));
    let stale = Resume {
        time: f64::from(pause.msg_time) + stale_late,
        pitch: LOOKING_DOWN,
    };
    let real_end = Resume {
        time: f64::from(at(end_at, 0.0).msg_time),
        pitch: 2.0,
    };
    for i in 1..end_at {
        let resume = if i <= stale_for { stale } else { real_end };
        hold.body_pitch(&frame(at(i, 0.0), Some(resume)));
    }
    hold.newest().unwrap().shown
}

#[test]
fn an_end_that_has_already_arrived_does_not_stand_for_the_run() {
    // The look-ahead's lookup runs about a snapshot behind: on the first
    // zeroed snapshot after the pause it gives the pause itself.
    let shown = after_a_pause(0.033, -0.006, 1, 31);
    assert!(shown > 1.5, "{shown}");
}

#[test]
fn an_end_given_a_little_late_is_replaced_once_it_has_passed() {
    // At 100 updates a second (POST) the pause came back placed 0.035 s
    // after it arrived ("from -2.32 at 19.621 to -2.32 at 19.656").
    let shown = after_a_pause(0.01, 0.035, 3, 101);
    assert!(shown > 1.5, "{shown}");
}

/// Messages 0.033 s apart, as in `wsod25_grp2_h1_hltv`.
const MESSAGES: f64 = 0.033;
/// A [`Scene`]'s frames are this far apart.
const FRAME: f64 = 0.006;

/// How far past its newest history entry the engine carried on along the
/// newest two, in times their step, as measured in game on #2313 (PC step 5:
/// on the line up to 1.2, then exactly 1.2 for up to 7 frames in a row, at
/// five crawl starts on PRE and POST). The tests' own copy, not
/// [`PAST_NEWEST`], so the module's value is checked against the measurement
/// rather than against itself: change both only with a new measurement.
const MEASURED_CAP: f64 = 1.2;

/// A stretch of snapshots drawn every 6 ms the engine's way: between the
/// history entries either side of the draw time, by the pitches sent, and
/// past the newest on along the newest two, to `cap` times their step.
struct Scene {
    /// How long before its message snapshot `i`'s history entry is.
    gap: fn(u32) -> f64,
    /// Snapshot `i`'s pitch as sent, and whether it is a real one (he is
    /// still; else he crawls and it is sent as 0).
    sent: fn(u32) -> (f32, bool),
    /// The snapshot the look-ahead gives as the end while snapshot `i` is
    /// the newest.
    end: fn(u32) -> Option<u32>,
    count: u32,
    /// How far past its newest entry the engine carries on, in times the
    /// newest two's step: [`MEASURED_CAP`], or another to see what a cap
    /// unlike the module's [`PAST_NEWEST`] would do.
    cap: f64,
    /// A stall: snapshot `.0` and every one after it arrive `.1` seconds late,
    /// their history entries with them (a lag spike).
    stall: Option<(u32, f64)>,
    /// `ex_interp`: how far behind the clock it is drawn.
    interp: f64,
}

impl Scene {
    /// Each frame's time and the pitch the camera shows.
    fn play(&self) -> Vec<(f64, f32)> {
        let message = |i: u32| {
            let late = self
                .stall
                .filter(|&(from, _)| i >= from)
                .map_or(0.0, |(_, seconds)| seconds);
            100.0 + f64::from(i) * MESSAGES + late
        };
        let mut origin = 0.0;
        let snapshots: Vec<Snapshot> = (0..self.count)
            .map(|i| {
                let (pitch, real) = (self.sent)(i);
                if !real {
                    origin += 1.0;
                }
                Snapshot {
                    time: (message(i) - (self.gap)(i)) as f32,
                    msg_time: message(i) as f32,
                    pitch,
                    prone: true,
                    crawl_body: !real,
                    origin: [origin, 0.0],
                }
            })
            .collect();
        let mut hold = PronePitch::new();
        let mut shown = Vec::new();
        let mut time = message(0);
        while time < message(self.count - 1) + self.interp.max(MESSAGES) {
            let newest = snapshots
                .iter()
                .rposition(|s| f64::from(s.msg_time) <= time)
                .unwrap();
            let at = time - self.interp;
            let history = &snapshots[..=newest];
            let after = history
                .iter()
                .position(|s| f64::from(s.time) > at)
                .unwrap_or(newest);
            let (older, newer) = (history[after.saturating_sub(1)], history[after]);
            let span = f64::from(newer.time - older.time);
            let fraction = if span > 0.0 {
                ((at - f64::from(older.time)) / span).clamp(0.0, self.cap) as f32
            } else {
                1.0
            };
            let drawn = wrap(older.pitch) + (wrap(newer.pitch) - wrap(older.pitch)) * fraction;
            let resume = (self.end)(newest as u32).map(|end| Resume {
                time: f64::from(snapshots[end as usize].msg_time),
                pitch: snapshots[end as usize].pitch,
            });
            let frame = Frame {
                time,
                resume,
                drawn,
                interp: self.interp,
                ..frame_at(snapshots[newest], drawn)
            };
            shown.push((time, hold.body_pitch(&frame).unwrap_or(drawn)));
            time += FRAME;
        }
        shown
    }

    /// Plays it and checks every frame-to-frame step: none over `factor`
    /// times the line's `slope` (body degrees a second), none back against
    /// it. Gives the pitch shown last.
    fn check(&self, name: &str, slope: f64, factor: f64) -> f32 {
        self.check_between(name, slope, factor, f64::NEG_INFINITY..f64::INFINITY)
    }

    /// [`Self::check`] on the steps between frames whose draw times are
    /// both in `draws`.
    fn check_between(&self, name: &str, slope: f64, factor: f64, draws: Range<f64>) -> f32 {
        let shown = self.play();
        for pair in shown.windows(2) {
            let [(t0, p0), (t1, p1)] = pair else { continue };
            if !draws.contains(&(t0 - self.interp)) || !draws.contains(&(t1 - self.interp)) {
                continue;
            }
            let allowed = (slope.abs() * (t1 - t0) * factor) as f32 + 1e-4;
            assert!(
                (p1 - p0).abs() <= allowed,
                "{name}: {t0:.4}: {p0} -> {p1}, allowed {allowed}"
            );
            assert!(
                (p1 - p0) * slope.signum() as f32 >= -1e-4,
                "{name}: {t0:.4}: {p0} -> {p1} is back against the line"
            );
        }
        shown.last().unwrap().1
    }
}

/// Snapshot `i`'s history entry in a [`Scene`] whose entries are `gap`
/// before their messages, as the snapshot carries it.
fn entry(i: u32, gap: f64) -> f64 {
    f64::from((100.0 + f64::from(i) * MESSAGES - gap) as f32)
}

/// The line's slope from `from` to `to` over `snapshots` messages.
fn slope_of(from: f32, to: f32, snapshots: u32) -> f64 {
    f64::from(wrap(to) - wrap(from)) / (f64::from(snapshots) * MESSAGES)
}

/// What is left over the slope where a run ends: the line reaches the end at
/// its message, the engine draws the end at its history entry, so the last
/// snapshot before it turns the gap's worth more (#1895). Moving the line's
/// ends onto the history clock too is #1921.
fn over_the_end(gap: f64) -> f64 {
    1.0 + gap / MESSAGES
}

/// A line from snapshot 0, looking down, to a one-snapshot pause at 10,
/// then a crawl with no end in view yet.
fn line_pause_hold(gap: fn(u32) -> f64) -> Scene {
    Scene {
        gap,
        sent: |i| match i {
            0 => (LOOKING_DOWN, true),
            10 => (1.0, true),
            _ => (0.0, false),
        },
        end: |i| (i < 10).then_some(10),
        count: 14,
        cap: MEASURED_CAP,
        stall: None,
        interp: INTERP,
    }
}

#[test]
fn a_crawl_resuming_after_a_pause_turns_by_the_line_then_holds() {
    // POST, `wsod25_grp2_h1_hltv`, player 3 at 8:18.5: history entries up
    // to 0.017 s before their messages.
    let gaps: [(f64, fn(u32) -> f64); 3] = [(0.0, |_| 0.0), (0.007, |_| 0.007), (0.017, |_| 0.017)];
    for (gap, gaps) in gaps {
        let slope = slope_of(LOOKING_DOWN, 1.0, 10);
        let last = line_pause_hold(gaps).check(&format!("gap {gap}"), slope, over_the_end(gap));
        // After the pause it holds the pitch the pause sent.
        assert!((last - 1.0).abs() < 1e-4, "{gap}: {last}");
    }
}

#[test]
fn uneven_gaps_keep_a_crawl_on_its_line() {
    // Entries alternately on their message and 0.017 s before it, as the
    // engine's 0.01 s animtime grid gives them.
    let scene = line_pause_hold(|i| if i % 2 == 0 { 0.0 } else { 0.017 });
    scene.check(
        "alternating",
        slope_of(LOOKING_DOWN, 1.0, 10),
        over_the_end(0.017),
    );
}

#[test]
fn a_new_line_after_the_pause_starts_without_a_step() {
    // The run after the pause gets its end a snapshot late, as the
    // look-ahead's lookup gives it: a line from the pause to 3.0 at 20.
    let scene = Scene {
        gap: |_| 0.017,
        sent: |i| match i {
            0 => (LOOKING_DOWN, true),
            10 => (1.0, true),
            i if i >= 20 => (3.0, true),
            _ => (0.0, false),
        },
        end: |i| match i {
            // Snapshot 11, the first zeroed one after the pause, gets none.
            0..=9 => Some(10),
            12..=19 => Some(20),
            _ => None,
        },
        count: 24,
        cap: MEASURED_CAP,
        stall: None,
        interp: INTERP,
    };
    let steeper = slope_of(LOOKING_DOWN, 1.0, 10).max(slope_of(1.0, 3.0, 9));
    let last = scene.check("new line", steeper, over_the_end(0.017));
    assert!((last - 3.0).abs() < 1e-4, "{last}");
}

#[test]
fn a_crawl_ending_on_a_level_look_has_no_step() {
    // He stops looking exactly level: the pair across the end is sent alike
    // (0 and 0) and goes by the draw time, on the clock the filled-in
    // pitches are read on.
    for (gap, gaps) in [(0.007, (|_| 0.007) as fn(u32) -> f64), (0.020, |_| 0.020)] {
        let scene = Scene {
            gap: gaps,
            sent: |i| match i {
                0 => (LOOKING_DOWN, true),
                i if i >= 10 => (0.0, true),
                _ => (0.0, false),
            },
            end: |i| (i < 10).then_some(10),
            count: 14,
            cap: MEASURED_CAP,
            stall: None,
            interp: INTERP,
        };
        let slope = slope_of(LOOKING_DOWN, 0.0, 10);
        let last = scene.check(&format!("ends level, gap {gap}"), slope, over_the_end(gap));
        assert!(last.abs() < 1e-4, "{gap}: {last}");
    }
}

#[test]
fn a_crawl_starting_from_a_level_look_has_no_step() {
    for (gap, gaps) in [(0.007, (|_| 0.007) as fn(u32) -> f64), (0.020, |_| 0.020)] {
        let scene = Scene {
            gap: gaps,
            sent: |i| match i {
                0 => (0.0, true),
                i if i >= 10 => (3.0, true),
                _ => (0.0, false),
            },
            end: |i| (i < 10).then_some(10),
            count: 14,
            cap: MEASURED_CAP,
            stall: None,
            interp: INTERP,
        };
        let slope = slope_of(0.0, 3.0, 10);
        let last = scene.check(
            &format!("starts level, gap {gap}"),
            slope,
            over_the_end(gap),
        );
        assert!((last - 3.0).abs() < 1e-4, "{gap}: {last}");
    }
}

/// How much steeper than its slope a line can turn where it starts at the
/// draw time: up to a message and a frame after the last pitch sent, of a
/// line `snapshots` messages long (#1922).
fn started_late(snapshots: u32) -> f64 {
    let line = f64::from(snapshots) * MESSAGES;
    line / (line - MESSAGES - FRAME)
}

#[test]
fn a_short_ex_interp_starts_a_crawl_without_a_step() {
    // `ex_interp` under about a message interval (the engine's floor is
    // 1000 / `cl_updaterate` ms): the draw time passes each newest entry,
    // which the engine carries on past, before the next arrives, and has
    // already passed the last pitch sent's history entry when the crawl's
    // first zeroed snapshot is seen. Without the start at the draw time the camera
    // stepped where a crawl started, 2.7 times the slope in one frame at
    // 0.02 and 6.0 at 0. History entries on their messages here: with them
    // early, the end's own step is #1921. Checked up to the pause's entry:
    // past it the engine carries on along the line's end (`PAST_NEWEST`), a
    // step a crawl's end takes on dev too; the start after the pause is
    // a_crawl_going_on_after_a_pause_starts_from_the_pitch_the_engine_drew.
    let slope = slope_of(LOOKING_DOWN, 1.0, 10);
    for interp in [0.033, 0.02, 0.01, 0.0] {
        let scene = Scene {
            interp,
            ..line_pause_hold(|_| 0.0)
        };
        let last = scene.check_between(
            &format!("ex_interp {interp}"),
            slope,
            started_late(10),
            f64::NEG_INFINITY..entry(10, 0.0),
        );
        // After the pause, with no end in view, it holds the pitch the pause
        // sent, not where the engine carried on to (#2313).
        assert!((last - 1.0).abs() < 1e-4, "{interp}: {last}");
    }
    // At 0 the end is drawn as it arrives, so entries early show the start
    // alone.
    let early = Scene {
        interp: 0.0,
        ..line_pause_hold(|_| 0.017)
    };
    early.check_between(
        "entries early, ex_interp 0",
        slope,
        started_late(10),
        f64::NEG_INFINITY..entry(10, 0.017),
    );
}

#[test]
fn a_short_ex_interp_starts_a_crawl_from_a_level_look_without_a_step() {
    // The pair across the start is sent alike (0 and 0), and the first
    // zeroed snapshot's line reads the 0 sent there: still filled in, so the
    // camera follows the line on past it.
    let slope = slope_of(0.0, 3.0, 10);
    for interp in [0.033, 0.02, 0.01, 0.0] {
        let scene = Scene {
            gap: |_| 0.0,
            sent: |i| match i {
                0 => (0.0, true),
                i if i >= 10 => (3.0, true),
                _ => (0.0, false),
            },
            end: |i| (i < 10).then_some(10),
            count: 14,
            cap: MEASURED_CAP,
            stall: None,
            interp,
        };
        // Up to the end's entry, as above.
        scene.check_between(
            &format!("ex_interp {interp}"),
            slope,
            started_late(10),
            f64::NEG_INFINITY..entry(10, 0.0),
        );
        let last = scene.play().last().unwrap().1;
        assert!((last - 3.0).abs() < 1e-4, "{interp}: {last}");
    }
}

#[test]
fn at_the_stock_ex_interp_a_crawl_starts_from_the_real_snapshot_s_entry() {
    // Entries 0.017 s before their messages, as on real demos: at
    // `ex_interp 0.1` the crawl's first zeroed snapshot arrives with the
    // draw time well short of the last pitch sent, so the line starts at
    // its message and, between the two, the camera turns from the real
    // snapshot's history entry by the pitch the engine draws, as it did
    // before #1922. Starting it at the message instead held the camera for
    // three frames and then turned it at the full slope.
    let gap = 0.017;
    let scene = line_pause_hold(|_| 0.017);
    let entry = |i: u32| f64::from((100.0 + f64::from(i) * MESSAGES - gap) as f32);
    let (real, zeroed) = (entry(0), entry(1));
    let looking_down = wrap(LOOKING_DOWN);
    // The first zeroed snapshot's own pitch: its line, from the real one's
    // message to the end's, read at its history entry.
    let line_from = f64::from(100.0_f32);
    let line_to = f64::from((100.0 + 10.0 * MESSAGES) as f32);
    let along = ((zeroed - line_from) / (line_to - line_from)) as f32;
    let at_zeroed = looking_down + (1.0 - looking_down) * along;
    let mut between = 0;
    let mut turned_before_its_message = false;
    for (time, pitch) in scene.play() {
        let at = time - INTERP;
        if at <= real || at >= zeroed {
            continue;
        }
        between += 1;
        // The pitch the engine draws there and, by the same fraction, the
        // camera's.
        let fraction = ((at - real) / (zeroed - real)) as f32;
        let expected = looking_down + (at_zeroed - looking_down) * fraction;
        assert!(
            (pitch - expected).abs() < 1e-4,
            "{at:.4}: {pitch} vs {expected}"
        );
        if at < line_from && pitch - looking_down > 1e-3 {
            turned_before_its_message = true;
        }
    }
    assert!(between >= 5, "{between} frames between the two");
    assert!(turned_before_its_message);
}

/// A body pitch from a view pitch in degrees (down positive).
fn body(view: f32) -> f32 {
    wrap(-view / 3.0)
}

#[test]
fn a_crawl_going_on_after_a_pause_starts_from_the_pitch_the_engine_drew() {
    // PC step 5 on #2313 (PRE and POST, `wsod25_grp2_h1_hltv`, player 3 at
    // 8:19:35, `ex_interp` 0.02 and 0.01): the last two pitches sent before
    // the crawl went on were 0 (the crawl before the pause) and -1.19 view
    // degrees, the engine drew -1.42 past the pause's entry, and the line
    // started at -1.19: the camera turned back 0.237 degrees, 4 times the
    // line's slope, in one frame. Here the player goes on looking up the
    // same way.
    let scene = |interp: f64, gap: fn(u32) -> f64| Scene {
        gap,
        sent: |i| match i {
            0 => (body(2.0), true),
            10 => (body(-1.19), true),
            i if i >= 20 => (body(-4.4), true),
            _ => (0.0, false),
        },
        end: |i| match i {
            0..=9 => Some(10),
            11..=19 => Some(20),
            _ => None,
        },
        count: 24,
        cap: MEASURED_CAP,
        stall: None,
        interp,
    };
    // The engine's own numbers: past the pause's entry it carries the step
    // from 0 to -1.19 on to -1.43, then stops.
    let past = wrap(body(-1.19)) * MEASURED_CAP as f32;
    assert!(
        (view_degrees(past) + 1.42).abs() < 0.01,
        "{}",
        view_degrees(past)
    );
    let slope = slope_of(body(-1.19), body(-4.4), 10);
    // At 0.04 with entries early the draw time is past the pause's entry but
    // short of its message as the crawl goes on: the engine draws past the
    // entry all the same.
    for interp in [0.04, 0.02, 0.01] {
        for (gap, gaps) in [(0.0, (|_| 0.0) as fn(u32) -> f64), (0.017, |_| 0.017)] {
            let name = format!("ex_interp {interp}, gap {gap}");
            let scene = scene(interp, gaps);
            // From the moment the engine passes the pause's entry, which it
            // carries on past, until the next crawl is well under way: never
            // back against the line.
            let draws = entry(10, gap)..entry(14, gap);
            scene.check_between(&name, slope, f64::INFINITY, draws.clone());
            // Once the next crawl's first zeroed snapshot is in, no step is
            // steeper than a line started a message and a frame late.
            let arrived = f64::from((100.0 + 11.0 * MESSAGES) as f32) - interp;
            scene.check_between(&name, slope, started_late(9), arrived..draws.end);
            if interp == 0.04 && gap == 0.0 {
                // Short of the pause's entry: the line starts at its
                // message, from the pitch it sent.
                continue;
            }
            // It goes on from the pitch the engine drew, not the one sent.
            let first = scene
                .play()
                .into_iter()
                .find(|&(time, _)| time - interp >= arrived)
                .unwrap()
                .1;
            assert!(
                (view_degrees(first) - view_degrees(past)).abs() < 0.06,
                "{name}: {} against {}",
                view_degrees(first),
                view_degrees(past)
            );
        }
    }
}

#[test]
fn a_crawl_starting_while_the_player_turns_starts_from_the_pitch_the_engine_drew() {
    // PC step 5 on #2313 (`wsod25_grp4_h2_hltv`, player 2 at 3:55:73): the
    // pitch was changing on the real snapshots just before the crawl, and
    // the line, started at the last pitch sent, turned back against itself
    // for a frame (+0.046 degrees against a slope of -0.105).
    let scene = |interp: f64| Scene {
        gap: |_| 0.007,
        sent: |i| match i {
            // Looking up a degree a snapshot.
            0..=3 => (body(3.0 - i as f32), true),
            i if i >= 14 => (body(-6.0), true),
            _ => (0.0, false),
        },
        end: |i| (i < 14).then_some(14),
        count: 18,
        cap: MEASURED_CAP,
        stall: None,
        interp,
    };
    let slope = slope_of(body(0.0), body(-6.0), 10);
    for interp in [0.02, 0.01, 0.0] {
        let name = format!("ex_interp {interp}");
        scene(interp).check_between(
            &name,
            slope,
            f64::INFINITY,
            entry(3, 0.007)..entry(8, 0.007),
        );
    }
}

#[test]
fn past_the_newest_entry_the_engine_is_taken_to_carry_on_to_1_2_times_the_step() {
    // The measured cap (#2313's PC step 5), written out rather than read
    // from `PAST_NEWEST`, so a change to it or its source is a deliberate
    // change here too.
    let mut hold = PronePitch::new();
    let older = snapshot(0, body(0.0), false);
    let newer = snapshot(1, body(-1.0), false);
    for s in [older, newer] {
        hold.note(s, None, f64::from(s.time));
    }
    let (from, span) = (f64::from(older.time), f64::from(newer.time - older.time));
    assert_eq!(hold.drawn_past_newest(f64::from(newer.time)), None);
    for (fraction, expected) in [(1.1, -1.1), (1.2, -1.2), (1.5, -1.2), (3.0, -1.2)] {
        let drawn = hold.drawn_past_newest(from + fraction * span).unwrap();
        assert!(
            (view_degrees(drawn) - expected).abs() < 1e-3,
            "{fraction}: {} against {expected}",
            view_degrees(drawn)
        );
    }
}

/// The engine caps a fix is checked at besides the measured one: none (1.0)
/// and some past it.
const OTHER_CAPS: [f64; 4] = [1.0, 1.1, 1.5, 2.0];

#[test]
fn with_no_end_in_view_a_short_ex_interp_holds_the_pitch_sent() {
    // The reviewer's probe on #2313: a crawl, one real snapshot (a pause), a
    // crawl whose end the look-ahead hasn't given. The engine's carry-on is
    // along the step from the crawl's 0 to the pause, an artifact: starting
    // the line there held 18 view degrees down for 15 sent at `ex_interp
    // 0.02` (6 for 5) until the end came into view. Whatever the engine's
    // cap, the pitch sent is held.
    let pauses: [(f32, fn(u32) -> (f32, bool)); 2] = [
        (15.0, |i| match i {
            0 => (body(0.0), true),
            10 => (body(15.0), true),
            _ => (0.0, false),
        }),
        (5.0, |i| match i {
            0 => (body(0.0), true),
            10 => (body(5.0), true),
            _ => (0.0, false),
        }),
    ];
    for (view, sent) in pauses {
        for interp in [0.04, 0.02, 0.01] {
            for (gap, gaps) in [(0.0, (|_| 0.0) as fn(u32) -> f64), (0.017, |_| 0.017)] {
                for cap in std::iter::once(MEASURED_CAP).chain(OTHER_CAPS) {
                    let scene = Scene {
                        gap: gaps,
                        sent,
                        end: |i| (i < 10).then_some(10),
                        count: 18,
                        cap,
                        stall: None,
                        interp,
                    };
                    let last = scene.play().last().unwrap().1;
                    assert!(
                        (view_degrees(last) - view).abs() < 1e-3,
                        "{view} at ex_interp {interp}, gap {gap}, cap {cap}: {}",
                        view_degrees(last)
                    );
                }
            }
        }
    }
    // A look turning 3 view degrees up a snapshot just before a crawl with
    // no end: it holds the -4.00 sent, not the -4.60 the engine carried on
    // to.
    for interp in [0.02, 0.01] {
        for cap in std::iter::once(MEASURED_CAP).chain(OTHER_CAPS) {
            let scene = Scene {
                gap: |_| 0.0,
                sent: |i| match i {
                    0..=4 => (body(8.0 - 3.0 * i as f32), true),
                    _ => (0.0, false),
                },
                end: |_| None,
                count: 12,
                cap,
                stall: None,
                interp,
            };
            let last = scene.play().last().unwrap().1;
            assert!(
                (view_degrees(last) + 4.0).abs() < 1e-3,
                "turning, ex_interp {interp}, cap {cap}: {}",
                view_degrees(last)
            );
        }
    }
}

#[test]
fn an_engine_cap_unlike_the_measured_one_moves_a_crawl_s_start_by_no_more_than_the_difference() {
    // The line at a short `ex_interp` starts from where the module takes the
    // engine to have carried on to (`PAST_NEWEST`), so the camera's start
    // rests on that measurement. This bounds how much: were the engine's cap
    // another, the first frame of the crawl would step by no more than the
    // difference times the last step, for a look turning 3 view degrees a
    // snapshot into a crawl, with its end in view. It is only an upper bound
    // (past 1.2 the frame can fall after the engine has already stopped), so
    // the measured value itself is guarded by the direct test,
    // `past_the_newest_entry_the_engine_is_taken_to_carry_on_to_1_2_times_the_step`.
    let turning = 3.0_f32;
    let scene = |interp: f64, cap: f64| Scene {
        gap: |_| 0.0,
        sent: |i| match i {
            0..=3 => (body(9.0 - 3.0 * i as f32), true),
            i if i >= 14 => (body(-6.0), true),
            _ => (0.0, false),
        },
        end: |i| (i < 14).then_some(14),
        count: 18,
        cap,
        stall: None,
        interp,
    };
    // The line's slope, in view degrees a frame, at its steepest.
    let slope = f64::from((view_degrees(body(-6.0)) - view_degrees(body(0.0))).abs())
        / (10.0 * MESSAGES)
        * started_late(10)
        * FRAME;
    for interp in [0.02, 0.01] {
        for cap in std::iter::once(MEASURED_CAP).chain(OTHER_CAPS) {
            let shown = scene(interp, cap).play();
            let arrived = f64::from((100.0 + 4.0 * MESSAGES) as f32);
            let first = shown.iter().position(|&(time, _)| time >= arrived).unwrap();
            let step = (view_degrees(shown[first].1) - view_degrees(shown[first - 1].1)).abs();
            let allowed = slope as f32 + (cap - PAST_NEWEST).abs() as f32 * turning + 1e-3;
            assert!(
                step <= allowed,
                "ex_interp {interp}, engine cap {cap}: the start stepped {step}, \
                 allowed {allowed}; if the engine's cap was measured anew, change \
                 PAST_NEWEST and MEASURED_CAP together"
            );
        }
    }
}

#[test]
fn at_the_stock_ex_interp_a_crawl_after_a_late_snapshot_starts_without_a_step() {
    // A lag spike: the crawl's first zeroed snapshot comes 0.12 s after the
    // last real one, so at `ex_interp 0.1` the draw time is already past the
    // last real entry as it arrives and the line starts at the draw time, as
    // at a short `ex_interp` (#2313). The look was turning a degree a
    // snapshot just before.
    for (gap, gaps) in [(0.0, (|_| 0.0) as fn(u32) -> f64), (0.017, |_| 0.017)] {
        let scene = Scene {
            gap: gaps,
            sent: |i| match i {
                0..=3 => (body(3.0 - i as f32), true),
                i if i >= 14 => (body(-6.0), true),
                _ => (0.0, false),
            },
            end: |i| (i < 14).then_some(14),
            count: 18,
            cap: MEASURED_CAP,
            stall: Some((4, 0.12 - MESSAGES)),
            interp: INTERP,
        };
        let slope = slope_of(body(0.0), body(-6.0), 10);
        // From the last real entry until well into the crawl.
        let draws = entry(3, gap)..entry(8, gap) + 0.12 - MESSAGES;
        scene.check_between(&format!("gap {gap}"), slope, started_late(10), draws);
    }
}

/// A crawl from a level look to a one-snapshot pause at 10, 2.98 view
/// degrees down (`wsod25_grp2_h1_hltv`, player 3 at 8:19:55), then a crawl
/// on to 6 down at 20. On the first zeroed snapshot after the pause the
/// look-ahead, a snapshot behind, gives the pause itself as the end; from
/// the next it gives `then`.
fn pause_then_stale_end(interp: f64, gap: fn(u32) -> f64, then: fn(u32) -> Option<u32>) -> Scene {
    Scene {
        gap,
        sent: |i| match i {
            0 => (body(0.0), true),
            10 => (body(2.98), true),
            i if i >= 20 => (body(6.0), true),
            _ => (0.0, false),
        },
        end: then,
        count: 24,
        cap: MEASURED_CAP,
        stall: None,
        interp,
    }
}

#[test]
fn a_crawl_after_a_pause_whose_end_comes_a_snapshot_late_starts_from_the_carry_on() {
    // At a short `ex_interp` the draw time is past the pause's entry as the
    // next crawl's first zeroed snapshot arrives, and the engine is carrying
    // on along the step from the crawl's 0 to the pause, to a fifth past it
    // (3.58 for 2.98 sent). That snapshot's end, the pause itself, has
    // passed, so it is dropped; the line still starts from the carry-on,
    // and the real end a snapshot later starts it again from there. Holding
    // the pitch sent instead turned the camera back 0.60 view degrees in one
    // frame, as on dev (PC step 5 on #2313).
    let slope = slope_of(body(2.98), body(6.0), 10);
    for interp in [0.02, 0.01] {
        for (gap, gaps) in [(0.0, (|_| 0.0) as fn(u32) -> f64), (0.017, |_| 0.017)] {
            let name = format!("ex_interp {interp}, gap {gap}");
            let scene = pause_then_stale_end(interp, gaps, |i| match i {
                0..=11 => Some(10),
                12..=19 => Some(20),
                _ => None,
            });
            // From the pause's entry, which the engine carries on past, to
            // the end's: never back against the line. To the last zeroed
            // snapshot's entry, after the next crawl's first zeroed snapshot
            // is in: no step steeper than a line started a message and a
            // frame late (past it the end's own step is #1921).
            scene.check_between(&name, slope, f64::INFINITY, entry(10, gap)..entry(20, gap));
            let arrived = f64::from((100.0 + 11.0 * MESSAGES) as f32) - interp;
            scene.check_between(&name, slope, started_late(9), arrived..entry(19, gap));
            let last = scene.play().last().unwrap().1;
            assert!((view_degrees(last) - 6.0).abs() < 1e-3, "{name}: {last}");
        }
    }
}

#[test]
fn with_only_a_passed_end_a_crawl_after_a_pause_holds_the_carry_on() {
    // The trade-off of starting from the carry-on wherever the look-ahead
    // gave an end: where it gives only the passed pause and no end after it
    // (the next crawl runs past the look-ahead), the camera holds where the
    // engine carried the view, a fifth of the pause's step past the pitch
    // sent, instead of stepping back to it. With no end given at all it
    // holds the pitch sent, as before #1922.
    let carried = 2.98 * MEASURED_CAP as f32;
    for interp in [0.02, 0.01] {
        for (gap, gaps) in [(0.0, (|_| 0.0) as fn(u32) -> f64), (0.017, |_| 0.017)] {
            let name = format!("ex_interp {interp}, gap {gap}");
            let stale = pause_then_stale_end(interp, gaps, |i| (i < 20).then_some(10));
            stale.check_between(
                &name,
                slope_of(body(0.0), body(2.98), 10),
                f64::INFINITY,
                entry(10, gap)..entry(20, gap),
            );
            // Well into the next crawl, short of its last zeroed snapshot.
            let held = |scene: &Scene| {
                let shown = scene.play();
                let mid: Vec<f32> = shown
                    .iter()
                    .filter(|&&(time, _)| {
                        (entry(14, gap)..entry(19, gap)).contains(&(time - interp))
                    })
                    .map(|&(_, pitch)| view_degrees(pitch))
                    .collect();
                assert!(mid.len() > 10, "{name}: {} frames", mid.len());
                mid
            };
            for pitch in held(&stale) {
                assert!(
                    (pitch - carried).abs() < 1e-3,
                    "{name}: {pitch} against {carried}"
                );
            }
            let none = pause_then_stale_end(interp, gaps, |i| (i < 10).then_some(10));
            for pitch in held(&none) {
                assert!((pitch - 2.98).abs() < 1e-3, "{name}, no end: {pitch}");
            }
        }
    }
}
