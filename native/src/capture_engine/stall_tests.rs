use super::*;

fn ago(secs: u64) -> Instant {
    Instant::now() - Duration::from_secs(secs)
}

/// A batch that has shown nothing unusual gets the floor. Five minutes is
/// the number that has to clear an unfocused game's stalled fast-forward.
#[test]
fn quiet_batch_waits_the_floor() {
    assert_eq!(marker_stall_deadline(Duration::ZERO), MARKER_STALL_FLOOR);
    assert_eq!(
        marker_stall_deadline(Duration::from_secs(30)),
        MARKER_STALL_FLOOR
    );
}

/// A demo whose breadcrumbs are genuinely further apart than the floor
/// must not be killed for being slow — it has already demonstrated the gap
/// is legitimate.
#[test]
fn adapts_to_a_batch_with_long_legitimate_gaps() {
    let observed = Duration::from_secs(240);
    assert_eq!(
        marker_stall_deadline(observed),
        Duration::from_secs(720),
        "three times the longest gap already survived"
    );
}

/// The adaptive term only ever widens the window. Narrowing it would make
/// a fast batch trip on its first slow stretch.
#[test]
fn never_shortens_below_the_floor() {
    for secs in [0, 1, 10, 99, 100, 101] {
        assert!(marker_stall_deadline(Duration::from_secs(secs)) >= MARKER_STALL_FLOOR);
    }
}

/// The longest gap between markers widens the stall deadline, except a
/// gap that spans a hold; a `go` restarts the count.
#[test]
fn the_marker_clock_skips_gaps_that_span_a_hold() {
    let t0 = ago(100);
    let mut clock = MarkerClock::default();
    clock.on_marker(t0, false);
    assert_eq!(clock.longest_gap, Duration::ZERO, "nothing to measure from");
    clock.on_marker(t0 + Duration::from_secs(10), false);
    assert_eq!(clock.longest_gap, Duration::from_secs(10));
    clock.on_marker(t0 + Duration::from_secs(70), true);
    assert_eq!(clock.longest_gap, Duration::from_secs(10), "held");
    assert_eq!(clock.last_marker_at, Some(t0 + Duration::from_secs(70)));
    clock.on_go(t0 + Duration::from_secs(90));
    assert_eq!(clock.last_marker_at, Some(t0 + Duration::from_secs(90)));
    clock.on_marker(t0 + Duration::from_secs(95), false);
    assert_eq!(clock.longest_gap, Duration::from_secs(10));
}

/// A hold lifted before the batch's first marker is no sign that it started
/// (#1214).
#[test]
fn a_go_before_the_first_marker_leaves_the_clock_unset() {
    let mut clock = MarkerClock::default();
    clock.on_go(Instant::now());
    assert_eq!(clock, MarkerClock::default());
}

#[test]
fn a_stall_mid_batch_is_only_called_with_the_game_up_and_not_held() {
    use StallCheck::{Obs, Patched, StartOnly};
    let quiet = MarkerClock {
        last_marker_at: Some(ago(301)),
        longest_gap: Duration::from_secs(5),
        ..MarkerClock::default()
    };
    let stall = stalled(Obs, false, &quiet, Some(ago(400)), true).expect("stalled");
    assert!(!stall.never_started);
    assert_eq!(Some(stall.since), quiet.last_marker_at);
    assert_eq!(
        stalled(StartOnly, false, &quiet, Some(ago(400)), true),
        None
    );
    assert_eq!(stalled(Obs, true, &quiet, Some(ago(400)), true), None);
    assert_eq!(stalled(Obs, false, &quiet, Some(ago(400)), false), None);

    // A patched batch's is one in every mode.
    assert_eq!(
        stalled(Patched, false, &quiet, Some(ago(400)), true),
        Some(stall)
    );

    // Not yet past the deadline, which a long gap already seen widens.
    let recent = MarkerClock {
        last_marker_at: Some(ago(200)),
        longest_gap: Duration::ZERO,
        ..MarkerClock::default()
    };
    assert_eq!(stalled(Obs, false, &recent, Some(ago(400)), true), None);
    let slow_demo = MarkerClock {
        last_marker_at: Some(ago(400)),
        longest_gap: Duration::from_secs(200),
        ..MarkerClock::default()
    };
    assert_eq!(stalled(Obs, false, &slow_demo, Some(ago(500)), true), None);
}

/// No marker at all counts from the batch's start in the game, and says the
/// demo never started; before that there is nothing to count from.
#[test]
fn a_batch_with_no_markers_counts_from_its_start() {
    let none = MarkerClock::default();
    let stall = stalled(StallCheck::Obs, false, &none, Some(ago(301)), true).expect("stalled");
    assert!(stall.never_started);
    assert_eq!(stalled(StallCheck::Obs, false, &none, None, true), None);
    assert_eq!(
        stalled(StallCheck::Obs, false, &none, Some(ago(10)), true),
        None
    );
}

/// Where a stall mid-batch isn't checked, only a batch with no marker at
/// all is called stalled, `FIRST_MARKER_DEADLINE` after its start in the game
/// (#1214); not while held, nor with the game gone.
#[test]
fn without_the_mid_batch_check_only_a_demo_that_never_started_is_a_stall() {
    let none = MarkerClock::default();
    let over = FIRST_MARKER_DEADLINE.as_secs() + 1;
    let stall =
        stalled(StallCheck::StartOnly, false, &none, Some(ago(over)), true).expect("stalled");
    assert!(stall.never_started);
    // A patched batch's start is given as long.
    let patched = stalled(StallCheck::Patched, false, &none, Some(ago(over)), true);
    assert!(patched.expect("stalled").never_started);
    let under = FIRST_MARKER_DEADLINE.as_secs() - 1;
    assert_eq!(
        stalled(StallCheck::StartOnly, false, &none, Some(ago(under)), true),
        None
    );
    assert_eq!(
        stalled(StallCheck::StartOnly, false, &none, None, true),
        None
    );
    assert_eq!(
        stalled(StallCheck::StartOnly, true, &none, Some(ago(over)), true),
        None
    );
    assert_eq!(
        stalled(StallCheck::StartOnly, false, &none, Some(ago(over)), false),
        None
    );
    let started = MarkerClock {
        last_marker_at: Some(ago(3600)),
        longest_gap: Duration::ZERO,
        ..MarkerClock::default()
    };
    assert_eq!(
        stalled(
            StallCheck::StartOnly,
            false,
            &started,
            Some(ago(4000)),
            true
        ),
        None
    );
}

#[test]
fn a_stall_says_whether_the_demo_ever_started() {
    let stall = |secs, never_started| Stall {
        since: ago(secs),
        never_started,
    };
    let clock = MarkerClock::default();
    let (line, reason) = stall_texts(stall(301, true), &clock);
    assert_eq!(
        line,
        "[HLAE] No console markers for 5 min 1 s with hl.exe still running — treating the batch as stalled. Playback never produced a single marker, so the demo most likely failed to load."
    );
    assert!(
        reason.starts_with("the demo never started: the game came up, but no demo began"),
        "{reason}"
    );
    assert!(reason.contains("hook DLL is up to date"), "{reason}");
    assert!(
        reason.contains("demo file is still where Studio found it"),
        "{reason}"
    );
    let (line, reason) = stall_texts(stall(30, false), &clock);
    assert!(line.starts_with("[HLAE] No console markers for 30.0 s with hl.exe still running"));
    assert!(line.ends_with("a frozen engine all look like this from out here."));
    assert!(reason.starts_with("the batch stopped progressing"));
}
