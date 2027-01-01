use super::*;

/// What a `viewdemo` stores (`u8::from` of the value, or unknown) reads back
/// as it was: `anim_fix` tells a forced load from a plain one by it.
#[test]
fn the_loaded_value_reads_back() {
    assert_eq!(loaded_from(u8::from(false)), Some(false));
    assert_eq!(loaded_from(u8::from(true)), Some(true));
    assert_eq!(loaded_from(UNKNOWN), None);
}

/// A POV demo loaded with `dem_forcehltv 0`, playing, the recorder entity 5,
/// and the user has just typed `dem_forcehltv 1`.
fn pov_typed_1() -> Seen {
    Seen {
        setting_on: true,
        active: true,
        loaded_with: Some(false),
        wanted: Some(true),
        local: Some(5),
        ..Seen::default()
    }
}

#[test]
fn a_pov_demo_switches_to_hltv_in_eye_on_its_recorder() {
    assert_eq!(
        decide(&pov_typed_1()),
        Decision::Switch {
            to: true,
            recorder: Some(5),
        }
    );
}

#[test]
fn back_to_pov_needs_no_camera() {
    let seen = Seen {
        loaded_with: Some(true),
        wanted: Some(false),
        spectate_only: true,
        local: Some(14),
        ..pov_typed_1()
    };
    assert_eq!(
        decide(&seen),
        Decision::Switch {
            to: false,
            recorder: None,
        }
    );
}

#[test]
fn the_same_value_or_no_demo_does_nothing() {
    let same = Seen {
        wanted: Some(false),
        ..pov_typed_1()
    };
    assert_eq!(decide(&same), Decision::Nothing);
    let idle = Seen {
        active: false,
        ..pov_typed_1()
    };
    assert_eq!(decide(&idle), Decision::Nothing);
    let off = Seen {
        setting_on: false,
        ..pov_typed_1()
    };
    assert_eq!(decide(&off), Decision::Nothing);
    let unread = Seen {
        wanted: None,
        ..pov_typed_1()
    };
    assert_eq!(decide(&unread), Decision::Nothing);
}

#[test]
fn a_review_or_a_batch_keeps_its_demo() {
    for seen in [
        Seen {
            review: true,
            ..pov_typed_1()
        },
        Seen {
            batch: true,
            ..pov_typed_1()
        },
    ] {
        assert!(
            matches!(decide(&seen), Decision::Say(ref s) if s.contains("next viewdemo")),
            "{seen:?}"
        );
    }
}

#[test]
fn an_hltv_demo_loaded_with_0_is_hltv_already() {
    let seen = Seen {
        spectate_only: true,
        ..pov_typed_1()
    };
    assert!(matches!(decide(&seen), Decision::Say(ref s) if s.contains("HLTV demo")));
}

/// A demo started from the launch line, before the `viewdemo` wrap was in:
/// the value it was loaded with is not known.
fn unknown_load(spectate_only: bool, wanted: bool) -> Seen {
    Seen {
        loaded_with: None,
        spectate_only,
        wanted: Some(wanted),
        ..pov_typed_1()
    }
}

#[test]
fn an_unknown_load_playing_as_pov_was_loaded_with_0() {
    assert!(matches!(
        decide(&unknown_load(false, true)),
        Decision::Switch { to: true, .. }
    ));
    // `dem_forcehltv 0` on it changes nothing.
    assert_eq!(decide(&unknown_load(false, false)), Decision::Nothing);
}

#[test]
fn an_unknown_load_playing_as_hltv_stays_for_1_and_goes_to_pov_for_0() {
    // An HLTV demo, or a POV one forced: 1 is what it has either way.
    assert_eq!(decide(&unknown_load(true, true)), Decision::Nothing);
    // Back to POV: a forced POV demo switches (an HLTV demo reloads as it was).
    assert_eq!(
        decide(&unknown_load(true, false)),
        Decision::Switch {
            to: false,
            recorder: None,
        }
    );
}

fn back(at: f64, paused: bool, speed: f32, recorder: Option<i32>) -> Back {
    Back {
        at,
        paused,
        speed,
        recorder,
        then: None,
    }
}

#[test]
fn the_way_back_is_the_clock_when_nothing_is_under_way() {
    assert_eq!(
        way_back(true, Some(5), None, 600.5, false, 0.5),
        back(600.5, false, 0.5, Some(5))
    );
    assert_eq!(
        way_back(false, Some(5), None, 600.5, true, 1.0),
        back(600.5, true, 1.0, None)
    );
}

#[test]
fn a_switch_during_a_switch_keeps_the_first_ones_way_back() {
    // The first went to HLTV from a paused POV demo at 10:05 at half speed;
    // the demo now sits held at its start, so the clock and pause say nothing.
    let first = back(605.0, true, 0.5, Some(5));
    assert_eq!(
        way_back(false, None, Some(first.clone()), 12.0, true, 1.0),
        back(605.0, true, 0.5, None)
    );
    // And to HLTV again: the recorder comes from the first switch's way back.
    assert_eq!(
        way_back(true, None, Some(first), 12.0, true, 1.0),
        back(605.0, true, 0.5, Some(5))
    );
}

#[test]
fn a_stage_under_way_carries_its_way_back() {
    let plan = Plan {
        to: true,
        name: "x".into(),
        back: back(605.0, false, 1.0, Some(5)),
    };
    let loading = Stage::Loading {
        plan: plan.clone(),
        since: Instant::now(),
        repaused: 0,
    };
    assert_eq!(loading.carry(), Some(plan.back.clone()));
    let noticed = Stage::Noticed {
        to: true,
        recorder: None,
        carry: None,
        since: Instant::now(),
    };
    assert_eq!(noticed.carry(), None);
}

#[test]
fn a_seek_typed_during_the_load_moves_the_landing() {
    assert_eq!(moved_target(605.0, 300.0, false), 300.0);
    assert_eq!(moved_target(605.0, -30.0, true), 575.0);
}

/// The demo has just loaded again, so the way back passes over everything the
/// client is told of its players.
#[test]
fn the_seek_back_never_skips_what_lies_between() {
    let _held = crate::demo_seek::tests::hold_queue_for_test();
    let asked = crate::demo_seek::tests::seeks_with_skip_between_on(|| {
        let _ = seek_back(600.0);
    });
    assert_eq!(asked, [(600.0, false)]);
}

#[test]
fn the_camera_counts_only_once_it_has_held() {
    let mut c = Camera::default();
    assert_eq!(camera_step(&mut c, 1, false), CameraStep::Try);
    // In-eye for two frames, then undone: tried again, the count restarts.
    assert_eq!(camera_step(&mut c, 2, true), CameraStep::Wait);
    assert_eq!(camera_step(&mut c, 3, true), CameraStep::Wait);
    assert_eq!(camera_step(&mut c, 4, false), CameraStep::Wait);
    assert_eq!(
        camera_step(&mut c, 1 + CAMERA_EVERY, false),
        CameraStep::Try
    );
    let mut frame = 2 + CAMERA_EVERY;
    for _ in 1..CAMERA_STABLE {
        assert_eq!(camera_step(&mut c, frame, true), CameraStep::Wait);
        frame += 1;
    }
    assert_eq!(camera_step(&mut c, frame, true), CameraStep::Done);
    assert_eq!(c.tries, 2);
}

#[test]
fn the_camera_gives_up_after_its_tries() {
    let mut c = Camera::default();
    let mut tries = 0;
    for frame in 1..=CAMERA_EVERY * (CAMERA_TRIES + 2) {
        match camera_step(&mut c, frame, false) {
            CameraStep::Try => tries += 1,
            CameraStep::Wait => {}
            CameraStep::Done => break,
        }
    }
    assert_eq!(tries, CAMERA_TRIES);
}

#[test]
fn the_camera_line_targets_before_and_after_the_mode() {
    assert_eq!(
        camera_line(5),
        "ds_spec_target 5; spec_mode 4; ds_spec_target 5\n"
    );
}

#[test]
fn the_name_is_its_own() {
    assert!(NAME.starts_with("ds_demo_"));
    for other in [
        crate::demo_seek::SEEK_TO_NAME,
        crate::demo_seek::SEEK_BY_NAME,
        crate::demo_seek::SKIP_BETWEEN_NAME,
        crate::demo_reload::NAME,
    ] {
        assert!(!other.starts_with(NAME) && !NAME.starts_with(other));
    }
}
