use super::late_load::played_past;
use super::*;
use crate::fast_load::Pace;

/// A command the engine refused is logged without a password's value
/// (#1955).
#[test]
fn a_refused_password_command_is_logged_without_its_value() {
    assert_eq!(
        refused_line("rcon_password hunter2"),
        "the engine refused: rcon_password <hidden>"
    );
    assert_eq!(refused_line("ds_hud 0"), "the engine refused: ds_hud 0");
}

fn file(lines: &[&str]) -> String {
    std::iter::once(HEADER)
        .chain(lines.iter().copied())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_batch_demo_never_seen_loading_is_skipped_with_nothing_stopped() {
    use crate::review_load::{NEVER_STARTED, PLAYER_UNREAD};
    for pace in [Pace::Fast, Pace::SettingOff, Pace::NotPatched] {
        assert_eq!(timed_out(false, true, pace), (NEVER_STARTED, false));
        assert_eq!(timed_out(false, false, pace), (PLAYER_UNREAD, false));
    }
    // Seen loading: the load is stopped, then the demo skipped (#1994).
    assert_eq!(timed_out(true, true, Pace::Fast), (LOAD_TIMEOUT_SKIP, true));
}

#[test]
fn a_batch_demo_stopped_while_fast_load_is_off_names_it_as_the_cause() {
    // Still stopped and skipped: Studio's watchdog would end the whole batch.
    let (why, stop) = timed_out(true, true, Pace::SettingOff);
    assert!(stop);
    assert!(why.contains("ds_demo_fast_load is 0"), "{why}");
    assert!(!why.contains("cloud drive"), "{why}");
}

thread_local! {
    /// The lines the batch ran on this test's thread ([`run`]).
    static RAN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Called by [`run`] in test builds: keeps the line for this thread's test,
/// and takes it as the engine would.
pub(super) fn record_run(line: &str) -> bool {
    RAN.with(|ran| ran.borrow_mut().push(line.to_string()));
    true
}

/// The demos (`viewdemo` lines) and `end` lines run since the last call.
fn taken_loads_and_ends() -> Vec<String> {
    let ran = RAN.with(|ran| std::mem::take(&mut *ran.borrow_mut()));
    ran.into_iter()
        .filter(|l| l.contains("viewdemo") || l.starts_with("the end"))
        .collect()
}

/// A demo saved over while the batch ran is another recording: it is never
/// opened, and the batch goes on, or ends as after any last demo.
#[test]
fn a_batch_skips_a_changed_demo_and_goes_on() {
    // A file that is there, with a stamp it can't have.
    let there = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let dod = crate::texture_hires::game_dir();
    let in_dod = |name: &str| dod.join(name).to_string_lossy().into_owned();
    let demo = |demo: String, handed: Option<&str>| DemoPlan {
        demo,
        handed: handed.and_then(DemoStamp::parse),
        ..DemoPlan::default()
    };
    let batch = |demos: Vec<DemoPlan>| {
        Some(Batch {
            plan: Plan {
                demos,
                end: vec!["the end".to_string()],
                after_configs: None,
            },
            at: 0,
            phase: Phase::Playing {
                cursor: Cursor { next: 0 },
                beat: Instant::now(),
            },
            started: Instant::now(),
            skipped: Vec::new(),
        })
    };

    let mut guard = batch(vec![
        demo(in_dod("a.dem"), None),
        demo(there.to_string(), Some("1:1")),
        demo(in_dod("c.dem"), Some("1:1")),
    ]);
    go_to(&mut guard, 1);
    let running = guard.as_ref().expect("the batch goes on");
    assert_eq!(running.at, 2);
    assert_eq!(
        running.skipped,
        [format!("demo 2 of 3 skipped: {}", demo_check::CHANGED)]
    );
    let ran = taken_loads_and_ends();
    assert_eq!(ran.len(), 1, "{ran:?}");
    assert!(ran[0].contains("c.dem"), "{ran:?}");

    // The last demo changed: the batch ends as after any other.
    let mut guard = batch(vec![
        demo(in_dod("a.dem"), None),
        demo(there.to_string(), Some("1:1")),
    ]);
    go_to(&mut guard, 1);
    assert!(guard.is_none());
    assert_eq!(taken_loads_and_ends(), ["the end"]);
}

/// A hook DLL older than the check line skips it with the other comments, so
/// it plays the same batch.
#[test]
fn a_demos_check_line_gives_its_file_as_studio_saw_it() {
    let plan = parse(&file(&[
        "//check\t1:1",
        "demo\tC:/demos/a.dem",
        "//check\t52428800:1766620800123456700",
        "next\t320",
        "demo\tC:/demos/b.dem",
        "//check\tnot a stamp",
        "next\t10",
        "demo\tC:/demos/c.dem",
        "next\t10",
    ]))
    .unwrap();
    let handed: Vec<_> = plan.demos.iter().map(|d| d.handed).collect();
    let first = DemoStamp::parse("52428800:1766620800123456700");
    assert!(first.is_some());
    assert_eq!(handed, [first, None, None]);
    assert!(demo_check::BATCH_LINE.starts_with("//"));
}

/// A hook DLL older than these lines skips them with the other comments.
#[test]
fn a_batch_asks_for_the_configs_with_the_lines_to_run_after_them() {
    let plan = parse(&file(&[
        "//configs",
        "//after_configs\texec dodstudio_helper.cfg",
        "//after_configs\tds_capture_stay_behind 1",
        "demo\tC:/demos/a.dem",
        "next\t10",
    ]))
    .unwrap();
    assert_eq!(
        plan.after_configs.as_deref(),
        Some(
            [
                "exec dodstudio_helper.cfg".to_string(),
                "ds_capture_stay_behind 1".to_string()
            ]
            .as_slice()
        )
    );
    assert_eq!(plan.demos.len(), 1);
    for line in [configs_again::ASK_LINE, configs_again::AFTER_LINE] {
        assert!(line.starts_with("//"));
    }

    let not_asked = parse(&file(&["demo\tC:/demos/a.dem", "next\t10"])).unwrap();
    assert_eq!(not_asked.after_configs, None);
}

thread_local! {
    /// The configs this test's game folder has.
    static PRESENT: std::cell::RefCell<Vec<&'static str>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Called by `configs_again` in test builds.
pub(super) fn present_configs() -> Vec<&'static str> {
    PRESENT.with(|present| present.borrow().clone())
}

/// Every line run since the last call, each `viewdemo` as its demo's name.
fn taken() -> Vec<String> {
    let ran = RAN.with(|ran| std::mem::take(&mut *ran.borrow_mut()));
    ran.into_iter()
        .map(
            |line| match ["a.dem", "b.dem"].iter().find(|d| line.contains(**d)) {
                Some(demo) => format!("load {demo}"),
                None => line,
            },
        )
        .collect()
}

/// A batch of two demos in a game with both configs.
fn two_demos(after_configs: Option<Vec<String>>) -> Option<Batch> {
    PRESENT.with(|present| *present.borrow_mut() = vec!["autoexec.cfg", "config.cfg"]);
    let dod = crate::texture_hires::game_dir();
    let demo = |name: &str| DemoPlan {
        demo: dod.join(name).to_string_lossy().into_owned(),
        ..DemoPlan::default()
    };
    Some(Batch {
        plan: Plan {
            demos: vec![demo("a.dem"), demo("b.dem")],
            after_configs,
            ..Plan::default()
        },
        at: 0,
        phase: Phase::Playing {
            cursor: Cursor { next: 0 },
            beat: Instant::now(),
        },
        started: Instant::now(),
        skipped: Vec::new(),
    })
}

/// What [`poll`] does with a batch in [`Phase::Configs`] on one frame.
fn configs_frame(guard: &mut Option<Batch>) {
    let phase = guard.as_ref().map(|b| b.phase.clone());
    let Some(Phase::Configs { left, frames }) = phase else {
        panic!("not running the configs: {phase:?}");
    };
    configs_again::poll(guard, left, frames + 1);
}

/// Each demo, the first and the later ones, gets the configs one frame apart,
/// then Studio's lines, and only then loads.
#[test]
fn every_demo_loads_after_the_configs_and_studios_lines() {
    let mut guard = two_demos(Some(vec!["ds_capture_stay_behind 1".to_string()]));
    for (at, demo) in ["load a.dem", "load b.dem"].into_iter().enumerate() {
        go_to(&mut guard, at);
        assert_eq!(taken(), ["exec autoexec.cfg"]);
        configs_frame(&mut guard);
        assert_eq!(taken(), ["exec config.cfg"]);
        configs_frame(&mut guard);
        assert!(taken().is_empty());
        configs_frame(&mut guard);
        assert_eq!(taken(), ["ds_capture_stay_behind 1", demo]);
    }
}

/// More lines than the engine's buffer holds go out over several frames, and
/// the demo's load, last of all, still gets there.
#[test]
fn many_lines_are_spread_over_frames_ahead_of_the_load() {
    let lines: Vec<String> = (0..1000).map(|n| format!("setting_{n} \"0.5\"")).collect();
    let mut guard = two_demos(Some(lines.clone()));
    let mut all = Vec::new();
    let mut sent = 0;
    loop {
        configs_again::send_after(&mut guard, sent);
        let ran = taken();
        let bytes: usize = ran.iter().map(|line| line.len() + 1).sum();
        assert!(bytes < 9 * 1024, "{bytes} bytes in one frame");
        all.extend(ran);
        match guard.as_ref().map(|b| b.phase.clone()) {
            Some(Phase::AfterConfigs { sent: next }) => sent = next,
            _ => break,
        }
    }
    assert_eq!(all.pop().as_deref(), Some("load a.dem"));
    assert_eq!(all, lines);
}

#[test]
fn the_configs_count_as_settling_until_the_lines_after_them_have_run() {
    let loading = |frames| Phase::Loading {
        since: Instant::now(),
        frames,
        seen_loading: false,
    };
    let configs = Phase::Configs {
        left: Vec::new(),
        frames: 1,
    };
    assert!(configs_again::settles(&configs, true));
    assert!(configs_again::settles(
        &Phase::AfterConfigs { sent: 3 },
        true
    ));
    assert!(configs_again::settles(&loading(1), true));
    assert!(!configs_again::settles(&loading(2), true));
    assert!(!configs_again::settles(&loading(0), false));
}

#[test]
fn the_configs_run_again_only_while_the_setting_is_on() {
    let both = || vec!["autoexec.cfg", "config.cfg"];
    assert_eq!(configs_again::to_run(true, both), both());
    assert!(configs_again::to_run(false, both).is_empty());
}

#[test]
fn the_log_says_why_the_configs_do_not_run_again() {
    let off = configs_again::not_run_again(false);
    assert!(off.ends_with("ds_capture_rerun_configs is 0"), "{off}");
    let none = configs_again::not_run_again(true);
    assert!(none.ends_with("the game folder has neither"), "{none}");
}

#[test]
fn a_batch_that_does_not_ask_loads_its_demos_at_once() {
    let mut guard = two_demos(None);
    go_to(&mut guard, 0);
    assert_eq!(taken(), ["load a.dem"]);
}

#[test]
fn a_game_with_neither_config_loads_its_demos_at_once() {
    let mut guard = two_demos(Some(Vec::new()));
    PRESENT.with(|present| present.borrow_mut().clear());
    go_to(&mut guard, 0);
    assert_eq!(taken(), ["load a.dem"]);
}

#[test]
fn a_batch_file_parses_into_sorted_demo_sections() {
    let plan = parse(&file(&[
        "// two demos",
        "demo\tC:/demos/a b.dem",
        "init\tmirv_movie_fps 60",
        "at\t310.5\techo late",
        "seek\t300\t305",
        "at\t300\techo first",
        "next\t320",
        "",
        "demo\tC:/demos/c.dem",
        "at\t10\techo c",
        "end\tsys_capture_done_path",
    ]))
    .unwrap();
    assert_eq!(plan.demos.len(), 2);
    let a = &plan.demos[0];
    assert_eq!(a.demo, "C:/demos/a b.dem");
    assert_eq!(a.init, ["mirv_movie_fps 60"]);
    let got: Vec<_> = a.entries.iter().map(|e| (e.at, e.action.clone())).collect();
    assert_eq!(
        got,
        [
            (300.0, Action::Seek(305.0)),
            (300.0, Action::Run("echo first".into())),
            (310.5, Action::Run("echo late".into())),
            (320.0, Action::Next),
        ]
    );
    assert_eq!(plan.end, ["sys_capture_done_path"]);
}

#[test]
fn every_demo_line_before_the_first_demo_is_an_error_not_a_panic() {
    for line in [
        "init\techo",
        "at\t1\techo",
        "seek\t5\t1",
        "back\t5\t1",
        "next\t1",
    ] {
        let e = parse(&file(&[line])).unwrap_err();
        assert!(
            e.contains("line 2") && e.contains("before any"),
            "{line}: {e}"
        );
    }
}

#[test]
fn a_bad_batch_file_says_which_line() {
    assert!(parse("hello").unwrap_err().contains("not a batch file"));
    assert!(parse(HEADER).unwrap_err().contains("no demos"));
    let e = parse(&file(&["at\t1\techo"])).unwrap_err();
    assert!(e.contains("line 2") && e.contains("before any"), "{e}");
    let e = parse(&file(&["demo\tx.dem", "at\tsoon\techo"])).unwrap_err();
    assert!(e.contains("line 3") && e.contains("not a time"), "{e}");
    let e = parse(&file(&["demo\tx.dem", "at\t1"])).unwrap_err();
    assert!(e.contains("needs 2"), "{e}");
    let e = parse(&file(&["demo\tx.dem", "jump\t1"])).unwrap_err();
    assert!(e.contains("unknown line"), "{e}");
    let e = parse(&file(&["demo\tx.dem", "seek\t5\t-1"])).unwrap_err();
    assert!(e.contains("0 or more"), "{e}");
}

fn entries(text: &[&str]) -> Vec<Entry> {
    let mut lines = vec!["demo\tx.dem"];
    lines.extend_from_slice(text);
    parse(&file(&lines)).unwrap().demos.remove(0).entries
}

#[test]
fn commands_run_once_in_order_and_a_seek_comes_after_them() {
    let e = entries(&[
        "at\t1\ta",
        "seek\t5\t20",
        "at\t5\tb",
        "at\t21\tc",
        "next\t30",
    ]);
    let mut cursor = Cursor { next: 0 };
    assert_eq!(cursor.due(&e, 0.5), (vec![], Then::Play));
    assert_eq!(cursor.due(&e, 1.0), (vec!["a".to_string()], Then::Play));
    assert_eq!(cursor.due(&e, 1.5), (vec![], Then::Play));
    // The command at the seek's own time still runs, before the seek.
    assert_eq!(
        cursor.due(&e, 5.0),
        (vec!["b".to_string()], Then::Seek(20.0))
    );
    assert_eq!(cursor.due(&e, 20.0), (vec![], Then::Play));
    assert_eq!(cursor.due(&e, 21.0), (vec!["c".to_string()], Then::Play));
    assert_eq!(cursor.due(&e, 31.0), (vec![], Then::Next));
}

/// #1993: a demo on Google Drive played for 45 s while it loaded, and was at
/// 1210.6 s with its first clip at 1202 s: the clip recorded no frames.
#[test]
fn a_demo_that_played_past_its_first_clip_while_it_loaded_goes_back() {
    let far = entries(&[
        "at\t0\techo DEMO_START",
        "seek\t0\t1160",
        "at\t1160\tsys_fast_forward",
        "at\t1190\tsys_normal_speed",
        "at\t1197\tsys_record_start",
        "next\t1210",
    ]);
    assert_eq!(played_past(&far, 1150.0, 1210.6), Some(1160.0));
    // From there the clip's lines run in their own time.
    let mut cursor = Cursor { next: 0 };
    assert_eq!(
        cursor.due(&far, 1160.0),
        (
            vec!["echo DEMO_START".to_string(), "sys_fast_forward".into()],
            Then::Play
        )
    );
    // Loaded in time: the opening jump is still ahead, nothing goes back.
    assert_eq!(played_past(&far, 1150.0, 1152.0), None);
    // A little past the jump's end, with the clip's run-up still ahead: the
    // run-up is only shorter.
    assert_eq!(played_past(&far, 1150.0, 1165.0), None);
}

#[test]
fn a_first_clip_near_the_recordings_start_goes_back_only_when_it_was_passed() {
    // Its run-up starts before the recording does.
    let near = entries(&[
        "seek\t0\t1130",
        "at\t1130\tsys_fast_forward",
        "at\t1160\tsys_normal_speed",
        "at\t1167\tsys_record_start",
        "next\t1180",
    ]);
    assert_eq!(played_past(&near, 1150.0, 1151.0), None);
    assert_eq!(played_past(&near, 1150.0, 1165.0), Some(1150.0));
    // A batch file with no opening jump.
    let plain = entries(&["at\t1160\ta", "next\t1180"]);
    assert_eq!(played_past(&plain, 1150.0, 1159.0), None);
    assert_eq!(played_past(&plain, 1150.0, 1160.0), Some(1150.0));
    // The second pass starts earlier than the first one's lines, and waits
    // for its `back`.
    let passes = entries(&[
        "at\t1160\ta",
        "back\t1170\t1155",
        "at\t1156\tb",
        "next\t1180",
    ]);
    assert_eq!(played_past(&passes, 1150.0, 1158.0), None);
}

#[test]
fn a_seek_that_is_not_ahead_plays_on() {
    let e = entries(&["seek\t5\t5.2", "seek\t6\t4", "next\t9"]);
    let mut cursor = Cursor { next: 0 };
    assert_eq!(cursor.due(&e, 5.0), (vec![], Then::Play));
    assert_eq!(cursor.due(&e, 6.0), (vec![], Then::Play));
}

#[test]
fn a_clock_that_goes_back_reruns_nothing() {
    let e = entries(&["at\t1\ta", "at\t2\tb", "next\t9"]);
    let mut cursor = Cursor { next: 0 };
    assert_eq!(cursor.due(&e, 2.0).0, ["a", "b"]);
    assert_eq!(cursor.due(&e, 0.5), (vec![], Then::Play));
    assert_eq!(cursor.due(&e, 2.0), (vec![], Then::Play));
}

/// An Original, then its Variant over the same stretch (#1085).
fn two_passes() -> Vec<Entry> {
    entries(&[
        "at\t10\toriginal start",
        "at\t17\toriginal stop",
        "back\t17.5\t5",
        "at\t17\tvariant stop",
        "at\t10\tvariant start",
        "next\t18",
    ])
}

#[test]
fn each_pass_sorts_on_its_own_and_back_ends_it() {
    let got: Vec<_> = two_passes().into_iter().map(|e| (e.at, e.action)).collect();
    assert_eq!(
        got,
        [
            (10.0, Action::Run("original start".into())),
            (17.0, Action::Run("original stop".into())),
            (17.5, Action::Back(5.0)),
            (10.0, Action::Run("variant start".into())),
            (17.0, Action::Run("variant stop".into())),
            (18.0, Action::Next),
        ]
    );
}

#[test]
fn a_back_goes_back_and_the_next_pass_runs_on_the_new_clock() {
    let e = two_passes();
    let mut cursor = Cursor { next: 0 };
    assert_eq!(cursor.due(&e, 10.0).0, ["original start"]);
    assert_eq!(cursor.due(&e, 17.0).0, ["original stop"]);
    // Every line of the next pass is due by this clock: none of them run.
    assert_eq!(cursor.due(&e, 17.6), (vec![], Then::Back(5.0)));
    // Landed at 5: the variant runs at its own times.
    assert_eq!(cursor.due(&e, 5.0), (vec![], Then::Play));
    assert_eq!(cursor.due(&e, 10.0).0, ["variant start"]);
    assert_eq!(cursor.due(&e, 17.0).0, ["variant stop"]);
    assert_eq!(cursor.due(&e, 18.0), (vec![], Then::Next));
}

#[test]
fn a_back_that_cannot_end_its_pass_is_refused() {
    let e = parse(&file(&["demo\tx.dem", "at\t20\tlate", "back\t17\t5"])).unwrap_err();
    assert!(e.contains("line 4") && e.contains("comes before"), "{e}");
    let e = parse(&file(&["demo\tx.dem", "next\t9", "back\t17\t5"])).unwrap_err();
    assert!(e.contains("line 4") && e.contains("never run"), "{e}");
    let e = parse(&file(&["demo\tx.dem", "back\t17"])).unwrap_err();
    assert!(e.contains("needs 2"), "{e}");
    // A `back` must land before its own time.
    let e = parse(&file(&["demo\tx.dem", "back\t17\t20"])).unwrap_err();
    assert!(e.contains("line 3") && e.contains("must go back"), "{e}");
    let e = parse(&file(&["demo\tx.dem", "back\t17\t17"])).unwrap_err();
    assert!(e.contains("must go back"), "{e}");
    // A `back` in another demo's section starts its own count.
    assert!(
        parse(&file(&[
            "demo\tx.dem",
            "next\t9",
            "demo\ty.dem",
            "back\t17\t5"
        ]))
        .is_ok()
    );
}

#[test]
fn a_back_is_a_clip_boundary() {
    assert!(holds_at(&Then::Back(5.0), &[], true));
    assert!(!holds_at(&Then::Back(5.0), &[], false));
}

#[test]
fn a_held_batch_gives_up_on_studio_only_after_it_has_been_gone_a_while() {
    assert!(!studio_gone(true, None), "Studio is reading");
    assert!(!studio_gone(true, Some(Duration::from_secs(2))), "a moment");
    assert!(studio_gone(true, Some(HELD_ALONE)));
    assert!(
        !studio_gone(false, Some(Duration::from_secs(600))),
        "no events pipe: no telling, so the hold stays"
    );
}

#[test]
fn a_hold_stops_only_at_a_clip_boundary() {
    let none: Vec<String> = vec![];
    let ff = vec!["sys_fast_forward".to_string()];
    assert!(holds_at(&Then::Seek(20.0), &none, true));
    assert!(holds_at(&Then::Next, &none, true));
    assert!(!holds_at(&Then::Play, &none, true), "mid-clip: plays on");
    assert!(
        !holds_at(&Then::Play, &["startmovie x".to_string()], true),
        "a clip's own lines: plays on"
    );
    assert!(!holds_at(&Then::Seek(20.0), &none, false));
    assert!(!holds_at(&Then::Next, &none, false));
    assert!(!holds_at(&Then::Play, &ff, false));
}

#[test]
fn a_gap_too_short_to_seek_over_is_a_boundary_too() {
    // Two clips close together: no seek, only the fast-forward between
    // them, after the first one's recording stopped.
    let ff = vec!["sys_fast_forward".to_string()];
    assert!(holds_at(&Then::Play, &ff, true));
}

#[test]
fn a_clip_waits_for_its_recording_until_studio_answers_leaves_or_times_out() {
    let a_moment = Duration::from_millis(80);
    assert_eq!(recording_wait(false, false, a_moment), RecordingWait::Wait);
    assert_eq!(recording_wait(true, false, a_moment), RecordingWait::Go);
    assert_eq!(
        recording_wait(true, true, RECORDING_WAIT_MAX),
        RecordingWait::Go,
        "a go-ahead that made it counts"
    );
    assert_eq!(
        recording_wait(false, true, a_moment),
        RecordingWait::StudioGone
    );
    assert_eq!(
        recording_wait(false, false, RECORDING_WAIT_MAX),
        RecordingWait::TimedOut
    );
}

#[test]
fn the_wait_line_is_the_batch_command_studio_writes() {
    assert_eq!(
        WAIT_FOR_RECORDING_LINE,
        "ds_capture_batch wait_for_recording"
    );
    let wait = format!("at\t4\t{WAIT_FOR_RECORDING_LINE}");
    let e = entries(&["at\t4\techo a", wait.as_str()]);
    let mut cursor = Cursor { next: 0 };
    let (lines, then) = cursor.due(&e, 4.0);
    assert_eq!(then, Then::Play);
    assert_eq!(lines, ["echo a", WAIT_FOR_RECORDING_LINE]);
}

/// A Watch in Game batch (#2113, `native::patch::watch_batch`): its `next`
/// is the clip's last recorded frame, so the clip's own lines at that time
/// run first, the batch is done on that frame, and its `end` lines, the
/// pause, run then.
#[test]
fn a_watch_batch_is_done_on_the_clips_last_frame_and_ends_in_its_pause() {
    let plan = parse(&file(&[
        "demo\tD:/x.dem",
        "at\t108.000\tr_drawviewmodel 0",
        "at\t104.000\techo \"[dod-studio] SPEED_FLUSH - Tick 4\"",
        "next\t108.000",
        "end\tdem_pause 1",
        "end\techo \"[dod-studio] WATCH_PAUSED 108.000\"",
    ]))
    .unwrap();
    assert_eq!(
        plan.end,
        ["dem_pause 1", "echo \"[dod-studio] WATCH_PAUSED 108.000\""]
    );
    let e = &plan.demos[0].entries;
    let mut cursor = Cursor { next: 0 };
    assert_eq!(cursor.due(e, 107.99).1, Then::Play);
    assert_eq!(
        cursor.due(e, 108.004),
        (vec!["r_drawviewmodel 0".to_string()], Then::Next)
    );
}

#[test]
fn next_stops_the_frame_at_the_demo_end() {
    let e = entries(&["at\t1\ta", "next\t2", "at\t3\tafter"]);
    let mut cursor = Cursor { next: 0 };
    assert_eq!(cursor.due(&e, 5.0), (vec!["a".to_string()], Then::Next));
}

#[test]
fn a_batch_demo_stopped_on_a_build_without_fast_loading_says_so() {
    let (why, stop) = timed_out(true, true, Pace::NotPatched);
    assert!(stop);
    assert!(why.contains("fast loading isn't available"), "{why}");
    assert!(!why.contains("cloud drive"), "{why}");
}
