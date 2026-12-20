use super::*;
use crate::fast_load::Pace;
use std::time::Instant;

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
    // Loading now, though the frames before missed it: still a load.
    assert_eq!(
        load_now(SETTLE_FRAMES, false, past, Some(&loading)),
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

#[test]
fn a_load_never_seen_loading_after_three_minutes_fails_its_highlight() {
    let past = LOAD_TIMEOUT + Duration::from_secs(1);
    // `viewdemo` never opened the demo: no player, or one that isn't active.
    assert_eq!(
        load_now(SETTLE_FRAMES, false, past, None),
        LoadNow::NeverStarted
    );
    assert_eq!(
        load_now(
            SETTLE_FRAMES,
            false,
            past,
            Some(&player_clock(false, false))
        ),
        LoadNow::NeverStarted
    );
    // Inside the time it still waits for one.
    assert_eq!(load_now(SETTLE_FRAMES, false, SOON, None), LoadNow::Waiting);
}

#[test]
fn studio_reads_the_load_timeout_line_with_the_demo() {
    assert_eq!(LOAD_TIMEOUT_REASON, "load_timeout");
    // The line native's `start_and_end_are_parsed_and_other_markers_ignored`
    // reads.
    assert_eq!(
        load_timeout_label("G:/My Drive/a b.dem"),
        "REVIEW_END\tload_timeout\tG:/My Drive/a b.dem"
    );
}

#[test]
fn the_console_lines_name_the_highlight_and_the_demo() {
    let slow = slow_load_line(0, 4, "G:/a.dem", Pace::Fast);
    assert!(slow.starts_with("highlight 1 of 4 overall: G:/a.dem has been loading"));
    let ended = load_timeout_line(2, 4, "G:/a.dem");
    assert!(ended.starts_with("highlight 3 of 4 overall: G:/a.dem did not load in three minutes"));
    assert!(ended.contains("local disk"));
}

#[test]
fn a_load_out_of_time_is_only_waited_for_while_fast_load_is_off() {
    // At the engine's own pace a long local demo takes minutes, so it is
    // never stopped, only warned about (#1994).
    assert_eq!(
        with_fast_load(LoadNow::TimedOut, Pace::SettingOff),
        LoadNow::Waiting
    );
    assert_eq!(
        with_fast_load(LoadNow::TimedOut, Pace::NotPatched),
        LoadNow::Waiting
    );
    assert_eq!(
        with_fast_load(LoadNow::TimedOut, Pace::Fast),
        LoadNow::TimedOut
    );
    // Every other decision is the same either way.
    for now in [
        LoadNow::Waiting,
        LoadNow::Read,
        LoadNow::Stopped,
        LoadNow::NeverStarted,
    ] {
        for pace in [Pace::Fast, Pace::SettingOff, Pace::NotPatched] {
            assert_eq!(with_fast_load(now, pace), now);
        }
    }
}

#[test]
fn the_slow_lines_name_fast_load_as_the_cause_while_it_is_off() {
    let line = slow_load_line(0, 4, "G:/a.dem", Pace::SettingOff);
    assert!(line.starts_with("highlight 1 of 4 overall: G:/a.dem has been loading"));
    assert!(line.contains("ds_demo_fast_load is 0"), "{line}");
    assert!(!line.contains("cloud drive"), "{line}");
    assert!(!slow_load_line(0, 4, "G:/a.dem", Pace::Fast).contains("ds_demo_fast_load"));
    assert!(slow_status(Pace::SettingOff).contains("ds_demo_fast_load is 0"));
    assert!(slow_detail(Pace::SettingOff).contains("ds_demo_fast_load is 0"));
    assert_eq!(slow_status(Pace::Fast), SLOW_LOAD_STATUS);
    assert_eq!(slow_detail(Pace::Fast), SLOW_LOAD_DETAIL);
    // The box's status line holds 60 characters.
    assert!(slow_status(Pace::SettingOff).chars().count() <= 60);
}

#[test]
fn the_slow_lines_say_fast_loading_is_missing_when_the_patch_did_not_fit() {
    let line = slow_load_line(0, 4, "G:/a.dem", Pace::NotPatched);
    assert!(line.contains("fast loading isn't available"), "{line}");
    // Nothing to set: the setting is already on.
    assert!(!line.contains("set it to 1"), "{line}");
    assert!(slow_status(Pace::NotPatched).contains("no fast loading"));
    assert!(slow_status(Pace::NotPatched).chars().count() <= 60);
    assert!(slow_detail(Pace::NotPatched).contains("fast loading isn't available"));
    assert!(!slow_detail(Pace::NotPatched).contains("set 1"));
}

#[test]
fn the_three_minutes_start_again_when_fast_load_is_turned_on() {
    let since = Instant::now()
        .checked_sub(LOAD_TIMEOUT)
        .expect("the clock reaches back that far");
    let now = Instant::now();
    assert_eq!(load_since(since, Pace::SettingOff, Pace::Fast, now), now);
    assert_eq!(load_since(since, Pace::NotPatched, Pace::Fast, now), now);
    assert_eq!(load_since(since, Pace::Fast, Pace::Fast, now), since);
    assert_eq!(
        load_since(since, Pace::SettingOff, Pace::SettingOff, now),
        since
    );
    assert_eq!(load_since(since, Pace::Fast, Pace::SettingOff, now), since);
}

#[test]
fn a_demos_tab_row_is_always_quoted_so_a_semicolon_runs_nothing() {
    // Bare, the engine would end the command at the `;` and run `quit`.
    assert_eq!(
        viewdemo_row_line("pug;unbindall;quit.dem").unwrap(),
        "viewdemo \"pug;unbindall;quit.dem\"\n"
    );
    assert_eq!(
        viewdemo_row_line("demos/a b.dem").unwrap(),
        "viewdemo \"demos/a b.dem\"\n"
    );
    // A row the list already quoted keeps one pair of quotes.
    assert_eq!(
        viewdemo_row_line(" \"demos/a b.dem\" ").unwrap(),
        "viewdemo \"demos/a b.dem\"\n"
    );
}

#[test]
fn a_demos_tab_row_with_a_quote_or_a_line_break_is_refused() {
    assert!(viewdemo_row_line("a\"; quit; \"b.dem").is_err());
    assert!(viewdemo_row_line("a.dem\nquit").is_err());
    assert!(viewdemo_row_line("a.dem\rquit").is_err());
    assert!(viewdemo_row_line("  ").is_err());
    assert!(viewdemo_row_line("\"\"").is_err());
}
