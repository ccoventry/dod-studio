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

#[test]
fn viewdemo_reaches_a_demo_from_the_game_folder() {
    let dod = r"C:\Steam\common\Half-Life\dod";
    assert_eq!(
        viewdemo_line(dod, r"C:\Steam\common\Half-Life\dod\demos\a b.dem").unwrap(),
        "viewdemo \"demos/a b.dem\"\n"
    );
    assert_eq!(
        viewdemo_line(dod, r"c:/steam/common/Half-Life/dod/x.dem").unwrap(),
        "viewdemo \"x.dem\"\n"
    );
    assert_eq!(
        viewdemo_line(dod, r"C:\Users\me\Downloads\m.dem").unwrap(),
        "viewdemo \"../../../../Users/me/Downloads/m.dem\"\n"
    );
}

#[test]
fn a_demo_on_another_drive_goes_by_its_full_path_when_the_hook_opens_it() {
    let dod = r"C:\Steam\common\Half-Life\dod";
    assert_eq!(
        viewdemo_line_with(dod, r"F:\WSOD 25\demos\m.dem", Ok(())).unwrap(),
        "viewdemo \"F:/WSOD 25/demos/m.dem\"\n"
    );
    assert!(
        viewdemo_line_with(dod, r"F:\Grüße\m.dem", Ok(()))
            .unwrap_err()
            .contains("can't open")
    );
    // A demo at the drive's root.
    assert_eq!(
        viewdemo_line_with(dod, "d:/m.dem", Ok(())).unwrap(),
        "viewdemo \"d:/m.dem\"\n"
    );
    let off = viewdemo_line_with(dod, r"F:\Downloads\m.dem", Err("it is off".into()));
    assert!(
        off.unwrap_err()
            .contains("another drive than the game, and it is off")
    );
    // No drive letter to open it by: a network path.
    assert!(
        viewdemo_line_with(dod, r"\\server\share\m.dem", Ok(()))
            .unwrap_err()
            .contains("another drive")
    );
    let long = format!(r"F:\{}\m.dem", "d".repeat(240));
    assert!(
        viewdemo_line_with(dod, &long, Ok(()))
            .unwrap_err()
            .contains("too long")
    );
}
