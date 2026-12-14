use super::*;

/// A load's age well inside [`LOAD_TIMEOUT`].
const SOON: Duration = Duration::from_secs(5);

fn player_clock(active: bool, loading: bool) -> crate::demo_seek::Clock {
    crate::demo_seek::Clock {
        active,
        loading,
        paused: false,
        now: 0.0,
        start: 0.0,
        end: 100.0,
        time_scale: 1.0,
    }
}

#[test]
fn a_load_still_going_after_three_minutes_runs_out_of_time() {
    let loading = player_clock(true, true);
    let past = LOAD_TIMEOUT + Duration::from_secs(1);
    assert_eq!(
        load_now(SETTLE_FRAMES, true, past, Some(&loading)),
        LoadNow::TimedOut
    );
    // Never seen loading, or the player not up yet: still out of time.
    assert_eq!(
        load_now(SETTLE_FRAMES, false, past, None),
        LoadNow::TimedOut
    );
    assert_eq!(
        load_now(SETTLE_FRAMES, true, LOAD_TIMEOUT, Some(&loading)),
        LoadNow::Waiting
    );
}

#[test]
fn a_load_that_ended_just_past_three_minutes_is_not_timed_out() {
    let past = LOAD_TIMEOUT + Duration::from_secs(1);
    // Read on the frame the time ran out: it plays.
    let read = player_clock(true, false);
    assert_eq!(
        load_now(SETTLE_FRAMES, true, past, Some(&read)),
        LoadNow::Read
    );
    // Stopped by itself: only its highlight fails; there is no load to stop.
    let stopped = player_clock(false, false);
    assert_eq!(
        load_now(SETTLE_FRAMES, true, past, Some(&stopped)),
        LoadNow::Stopped
    );
}

#[test]
fn a_load_waited_for_is_read_once_the_player_holds_the_demo() {
    let read = player_clock(true, false);
    assert_eq!(
        load_now(SETTLE_FRAMES, true, SOON, Some(&read)),
        LoadNow::Read
    );
    // Before the settle frames the player may still show the last demo.
    assert_eq!(
        load_now(SETTLE_FRAMES - 1, true, SOON, Some(&read)),
        LoadNow::Waiting
    );
    let loading = player_clock(true, true);
    assert_eq!(
        load_now(SETTLE_FRAMES, true, SOON, Some(&loading)),
        LoadNow::Waiting
    );
}

#[test]
fn a_load_that_stops_while_the_review_waits_fails_at_once() {
    let stopped = player_clock(false, false);
    assert_eq!(
        load_now(SETTLE_FRAMES, true, SOON, Some(&stopped)),
        LoadNow::Stopped
    );
    assert_eq!(load_now(SETTLE_FRAMES, true, SOON, None), LoadNow::Stopped);
    // Never seen loading: it may not have begun yet, so the timeout decides.
    assert_eq!(
        load_now(SETTLE_FRAMES, false, SOON, Some(&stopped)),
        LoadNow::Waiting
    );
}
