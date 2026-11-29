use super::*;

/// A POV demo loaded with `dem_forcehltv 0`, playing, the recorder entity 5,
/// and the user has just typed `dem_forcehltv 1`.
fn pov_typed_1() -> Seen {
    Seen {
        setting_on: true,
        active: true,
        loaded_with: Some(false),
        wanted: Some(true),
        now: 302.345,
        local: Some(5),
        ..Seen::default()
    }
}

#[test]
fn a_pov_demo_switches_to_hltv_in_eye_on_its_recorder() {
    assert_eq!(
        decide(&pov_typed_1()),
        Decision::Switch(Switch {
            to: true,
            at: 302.345,
            recorder: Some(5),
            paused: false,
        })
    );
}

#[test]
fn back_to_pov_needs_no_camera_and_keeps_a_pause() {
    let seen = Seen {
        loaded_with: Some(true),
        wanted: Some(false),
        spectate_only: true,
        local: Some(14),
        paused: true,
        ..pov_typed_1()
    };
    assert_eq!(
        decide(&seen),
        Decision::Switch(Switch {
            to: false,
            at: 302.345,
            recorder: None,
            paused: true,
        })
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

#[test]
fn an_unknown_load_still_switches() {
    // A demo started before the viewdemo wrap was in (from the launch line).
    let seen = Seen {
        loaded_with: None,
        ..pov_typed_1()
    };
    assert!(matches!(decide(&seen), Decision::Switch(_)));
}

#[test]
fn a_switch_during_a_switch_goes_back_to_the_first_ones_time() {
    let seen = Seen {
        loaded_with: Some(true),
        wanted: Some(false),
        spectate_only: true,
        now: 12.0,
        waiting_target: Some(302.345),
        ..pov_typed_1()
    };
    assert!(matches!(decide(&seen), Decision::Switch(Switch { at, .. }) if at == 302.345));
}

#[test]
fn the_line_reloads_paused_then_seeks_with_the_camera_and_play_after() {
    let line = switch_line(
        "viewdemo \"solifotw-pb2\"\n",
        &Switch {
            to: true,
            at: 302.345,
            recorder: Some(5),
            paused: false,
        },
    );
    assert_eq!(
        line,
        "viewdemo \"solifotw-pb2\"\ndem_pause 1\nds_demo_seek_to 302.345 \"spec_mode 4; ds_spec_target 5; dem_pause 0\"\n"
    );
    // Back to POV while paused: no camera, and paused again once back.
    let pov = switch_line(
        "viewdemo \"x\"\n",
        &Switch {
            to: false,
            at: -1.0,
            recorder: None,
            paused: true,
        },
    );
    assert_eq!(
        pov,
        "viewdemo \"x\"\ndem_pause 1\nds_demo_seek_to 0.000 \"dem_pause 1\"\n"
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
