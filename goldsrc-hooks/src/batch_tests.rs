use super::late_load::played_past;
use super::load_failed::{LOAD_TIMEOUT_SKIP, timed_out};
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

/// A demo saved over while the batch ran is another recording, and one that
/// is gone can only be waited for: neither is opened, and the batch goes on,
/// or ends as after any last demo.
#[test]
fn a_batch_skips_changed_and_gone_demos_at_once_and_goes_on() {
    // Files that are there: one with a stamp it can't have, and one beside
    // the game's folder, which `viewdemo` reaches wherever the tests build.
    let there = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let good = std::env::current_exe().unwrap();
    let good_name = good.file_name().unwrap().to_string_lossy().into_owned();
    let beside_it = |name: &str| good.with_file_name(name).to_string_lossy().into_owned();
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
            },
            at: 0,
            phase: Phase::Playing {
                cursor: Cursor { next: 0 },
                beat: Instant::now(),
            },
            started: Instant::now(),
            skipped: Vec::new(),
            said_complete: false,
            runs_out_at: None,
            fast_forwarding: false,
        })
    };

    let mut guard = batch(vec![
        demo(beside_it("a.dem"), None),
        demo(there.to_string(), Some("1:1")),
        demo(beside_it("c.dem"), Some("1:1")),
        demo(beside_it("d.dem"), None),
        demo(good.to_string_lossy().into_owned(), None),
    ]);
    go_to(&mut guard, 1);
    let running = guard.as_ref().expect("the batch goes on");
    assert_eq!(running.at, 4);
    assert_eq!(
        running.skipped,
        [
            format!("demo 2 of 5 skipped: {}", demo_check::CHANGED),
            format!("demo 3 of 5 skipped: {}", demo_check::GONE),
            format!("demo 4 of 5 skipped: {}", demo_check::GONE),
        ]
    );
    // One line in all, however many were skipped.
    let ran = taken();
    assert_eq!(ran.len(), 1, "{ran:?}");
    assert!(
        ran[0].starts_with("viewdemo") && ran[0].contains(&good_name),
        "{ran:?}"
    );

    // The last demo changed: the batch ends as after any other.
    let mut guard = batch(vec![
        demo(beside_it("a.dem"), None),
        demo(there.to_string(), Some("1:1")),
    ]);
    go_to(&mut guard, 1);
    assert!(guard.is_none());
    assert_eq!(taken_loads_and_ends(), ["the end"]);
}

/// A drive that is away as its demo's turn comes may be back for the next
/// one: this one is loaded and waited for, not the whole drive's skipped.
#[test]
fn a_demo_whose_folder_is_away_is_loaded_not_skipped() {
    let away = std::env::current_exe()
        .unwrap()
        .with_file_name("no such folder");
    let mut guard = batch_in_its_last_demo(&[&[]]);
    let batch = guard.as_mut().unwrap();
    batch.plan.demos = ["a.dem", "b.dem"]
        .map(|name| DemoPlan {
            demo: away.join(name).to_string_lossy().into_owned(),
            ..DemoPlan::default()
        })
        .into();
    go_to(&mut guard, 0);
    let batch = guard.expect("the batch goes on");
    assert!(matches!(batch.phase, Phase::Loading { .. }));
    assert_eq!((batch.at, batch.skipped.len()), (0, 0));
    let ran = taken();
    assert!(ran.len() == 1 && ran[0].contains("a.dem"), "{ran:?}");
}

/// A batch playing the last of `texts`' demos, each its timed lines, with
/// "the end" as its `end` line.
fn batch_in_its_last_demo(texts: &[&[&str]]) -> Option<Batch> {
    let demos: Vec<DemoPlan> = texts
        .iter()
        .map(|lines| DemoPlan {
            demo: "x.dem".into(),
            entries: entries(lines),
            ..DemoPlan::default()
        })
        .collect();
    Some(Batch {
        at: demos.len() - 1,
        plan: Plan {
            demos,
            end: vec!["the end".to_string()],
        },
        phase: Phase::Playing {
            cursor: Cursor { next: 0 },
            beat: Instant::now(),
        },
        started: Instant::now(),
        skipped: Vec::new(),
        said_complete: false,
        runs_out_at: None,
        fast_forwarding: false,
    })
}

const COMPLETE: &str = "echo \"[dod-studio] BATCH_COMPLETE\"";

/// A capture's last demo: a clip from 100 to 109.99 s, its post-roll cut at
/// the end of a demo that ends at 110 s.
const LAST_DEMO: &[&str] = &[
    "at\t95\tsys_normal_speed",
    "at\t100\tsys_record_start",
    "at\t100\techo \"[dod-studio] START_RECORD - Tick 5\"",
    "at\t109.99\tsys_record_stop",
    "at\t109.99\techo \"[dod-studio] STOP_RECORD - Tick 9\"",
    "at\t109.99\techo \"[dod-studio] BATCH_COMPLETE\"",
    "next\t109.99",
];

/// Everything the batch ran since the last look.
fn taken() -> Vec<String> {
    RAN.with(|ran| std::mem::take(&mut *ran.borrow_mut()))
}

/// Nobody hears the end of a batch otherwise: Studio takes a last clip cut
/// short for a whole one, and with Studio closed the game stays open.
#[test]
fn a_batch_whose_last_demo_is_skipped_still_says_it_is_complete() {
    let mut guard = batch_in_its_last_demo(&[LAST_DEMO]);
    skip(&mut guard, "the demo stopped playing".into());
    assert!(guard.is_none());
    let ran = taken();
    assert_eq!(ran[ran.len() - 2..], [COMPLETE, "the end"], "{ran:?}");
    assert!(says_batch_complete(COMPLETE));
    // As the engine echoes it, the marker the game's own quit waits for.
    assert!(crate::batch_end::is_batch_complete(
        "[dod-studio] BATCH_COMPLETE"
    ));

    // Said by the demo itself: not said again.
    let mut guard = batch_in_its_last_demo(&[LAST_DEMO]);
    guard.as_mut().unwrap().said_complete = true;
    finish(&mut guard);
    assert_eq!(taken(), ["the end"]);
}

/// The hook quits a game whose `BATCH_COMPLETE` no Studio reads, which would
/// close it over a Watch in Game.
#[test]
fn a_skipped_watch_never_says_the_batch_is_complete() {
    let mut guard = batch_in_its_last_demo(&[&["at\t95\tsys_normal_speed", "next\t108"]]);
    skip(&mut guard, "the demo stopped playing".into());
    let ran = taken();
    assert!(!ran.iter().any(|l| l.contains("BATCH_COMPLETE")), "{ran:?}");
    assert_eq!(ran.last().map(String::as_str), Some("the end"));
}

/// `mirv_recordmovie_stop` alone leaves an AGR clip's `.agr` recording into
/// the next demo.
#[test]
fn a_skip_stops_an_agr_recording_too() {
    let mut guard = batch_in_its_last_demo(&[LAST_DEMO]);
    skip(&mut guard, "the demo stopped playing".into());
    let ran = taken();
    assert_eq!(ran[..2], ["mirv_recordmovie_stop", "sys_record_stop"]);
}

/// The rest of the batch may have no pre-roll to end the fast-forward: the
/// game would go on drawing nothing.
#[test]
fn a_batch_that_leaves_a_fast_forwarded_gap_ends_the_fast_forward() {
    let gap: &[&str] = &[
        "at\t60\tsys_fast_forward",
        "at\t95\tsys_normal_speed",
        "next\t108",
    ];
    let leaves: [fn(&mut Option<Batch>); 2] = [
        |guard| skip(guard, "the demo stopped playing".into()),
        // Studio gone while the batch is held in the gap.
        |guard| end_without_studio(guard, "Studio is gone"),
    ];
    for leave in leaves {
        // In the gap: put back once, before the `end` lines.
        let mut guard = batch_in_its_last_demo(&[gap]);
        step_playing(&mut guard, Some(playing_at(70.0, 110.0)));
        taken();
        leave(&mut guard);
        assert!(guard.is_none());
        let ran = taken();
        assert_eq!(ran[ran.len() - 2..], ["sys_normal_speed", "the end"]);
        assert_eq!(ran.iter().filter(|l| *l == "sys_normal_speed").count(), 1);

        // Before it and after it: the user's settings are left alone.
        for now in [50.0, 100.0] {
            let mut guard = batch_in_its_last_demo(&[gap]);
            step_playing(&mut guard, Some(playing_at(now, 110.0)));
            taken();
            leave(&mut guard);
            let ran = taken();
            assert!(!ran.iter().any(|l| l == "sys_normal_speed"), "{ran:?}");
        }
    }
}

/// The next demo loads at normal speed, not in the last one's fast-forward.
#[test]
fn a_demo_skipped_in_a_fast_forwarded_gap_hands_over_at_normal_speed() {
    let gap: &[&str] = &["at\t60\tsys_fast_forward", "next\t108"];
    let mut guard = batch_in_its_last_demo(&[gap]);
    let good = std::env::current_exe().unwrap();
    guard.as_mut().unwrap().plan.demos.push(DemoPlan {
        demo: good.to_string_lossy().into_owned(),
        ..DemoPlan::default()
    });
    step_playing(&mut guard, Some(playing_at(70.0, 110.0)));
    skip(&mut guard, "the demo stopped playing".into());
    assert!(guard.is_some());
    let ran = taken();
    let [.., back, load] = ran.as_slice() else {
        panic!("{ran:?}");
    };
    assert_eq!(back, "sys_normal_speed");
    assert!(load.starts_with("viewdemo"), "{ran:?}");
}

/// A demo that is gone after its last clip runs its last lines, and those can
/// start a fast-forward too.
#[test]
fn a_fast_forward_among_a_gone_demos_last_lines_is_ended() {
    let mut guard = batch_in_its_last_demo(&[&[
        "at\t100\tsys_record_start",
        "at\t105\tsys_record_stop",
        "at\t106\tsys_fast_forward",
        "next\t108",
    ]]);
    demo_end::gone(&mut guard, Cursor { next: 2 });
    assert!(guard.is_none());
    assert_eq!(taken(), ["sys_fast_forward", "sys_normal_speed", "the end"]);
}

fn playing_at(now: f64, end: f64) -> crate::demo_seek::Clock {
    crate::demo_seek::Clock {
        active: true,
        loading: false,
        paused: false,
        now,
        start: 0.0,
        end,
        time_scale: 1.0,
    }
}

/// What a frame at `now` of a demo that ends at `end` runs of `entries`,
/// those due earlier having run.
fn frame_near_the_end(entries: &[Entry], now: f64, end: f64) -> (Vec<String>, Then, usize) {
    let mut cursor = Cursor { next: 0 };
    cursor.due(entries, now - 0.01);
    let until = demo_end::due_until(entries, cursor.next, &playing_at(now, end));
    let (lines, then) = cursor.due(entries, until);
    (lines, then, entries.len() - cursor.next)
}

/// Studio cuts such a clip's stop to 5 of the file's frames before the end,
/// some 10 ms in a POV demo.
#[test]
fn a_clip_that_stops_as_its_demo_ends_gets_its_stop() {
    let e = entries(LAST_DEMO);
    let (lines, then, left) = frame_near_the_end(&e, 109.96, 110.0);
    assert_eq!(lines.first().map(String::as_str), Some("sys_record_stop"));
    assert_eq!(lines.last().map(String::as_str), Some(COMPLETE));
    assert_eq!((then, left), (Then::Next, 0));
    // Not before the demo is at its end.
    let (lines, then, _) = frame_near_the_end(&e, 109.90, 110.0);
    assert_eq!((lines, then), (vec![], Then::Play));
}

/// Placed by the demo's average frame rate, the stop can be due past the end,
/// further the longer its Stop Trail: skipped, such a clip failed on every
/// try.
#[test]
fn a_demos_last_clip_gets_its_stop_however_late_it_is_due() {
    let e = entries(LAST_DEMO);
    for end in [109.1, 107.6, 105.0] {
        let (lines, then, left) = frame_near_the_end(&e, end, end);
        assert_eq!(lines.first().map(String::as_str), Some("sys_record_stop"));
        assert_eq!((then, left), (Then::Next, 0), "{end}");
    }
}

#[test]
fn a_demo_that_ends_with_a_clip_still_to_come_runs_nothing_early() {
    // The clip's recording has not started.
    let e = entries(LAST_DEMO);
    let (lines, then, left) = frame_near_the_end(&e, 97.0, 97.0);
    assert_eq!((lines, then, left), (vec![], Then::Play, 6));
    // Another clip still to come, even with the first one's stop due.
    let mut two = vec![
        "at\t90\tsys_record_start",
        "at\t94.5\tsys_record_stop",
        "at\t94.6\tsys_fast_forward",
    ];
    two.extend_from_slice(LAST_DEMO);
    let (lines, then, _) = frame_near_the_end(&entries(&two), 94.0, 94.0);
    assert_eq!((lines, then), (vec![], Then::Play));
}

/// Its clips are all there, whatever is left to run.
#[test]
fn a_demo_that_ends_after_its_last_clip_is_done_not_skipped() {
    let e = entries(&[
        "at\t100\tsys_record_start",
        "at\t105\tsys_record_stop",
        "at\t113\tcrosshair 1",
        "next\t113",
    ]);
    let (lines, then, _) = frame_near_the_end(&e, 110.0, 110.0);
    assert_eq!((lines, then), (vec!["crosshair 1".into()], Then::Next));
}

/// A pass's `back` is reached like a `next`: the next pass's clips are played
/// after it.
#[test]
fn a_pass_that_ends_with_the_demo_goes_back_for_the_next_one() {
    let e = entries(&[
        "at\t100\tsys_record_start",
        "at\t109.99\tsys_record_stop",
        "back\t109.99\t95",
        "at\t100\tsys_record_start",
        "at\t109.99\tsys_record_stop",
        "next\t109.99",
    ]);
    let (lines, then, left) = frame_near_the_end(&e, 109.96, 110.0);
    assert_eq!(lines, ["sys_record_stop"]);
    assert_eq!((then, left), (Then::Back(95.0), 3));
}

/// A Watch in Game records nothing: its clip ends at its `next`.
#[test]
fn a_watch_that_ends_with_its_demo_is_done_not_skipped() {
    let e = entries(&["at\t95\tsys_normal_speed", "next\t109.99"]);
    assert_eq!(frame_near_the_end(&e, 109.96, 110.0).1, Then::Next);
}

#[test]
fn a_demo_that_stops_playing_is_skipped_only_when_a_clip_is_lost() {
    // Gone between the clip's stop and the hand-over: nothing is lost.
    let all = entries(LAST_DEMO).len();
    let mut guard = batch_in_its_last_demo(&[LAST_DEMO]);
    demo_end::gone(&mut guard, Cursor { next: all - 2 });
    assert!(guard.is_none());
    assert_eq!(taken(), [COMPLETE, "the end"]);

    // Gone in the middle of the clip: skipped.
    let mut guard = batch_in_its_last_demo(&[LAST_DEMO]);
    demo_end::gone(&mut guard, Cursor { next: 3 });
    assert_eq!(taken()[0], "mirv_recordmovie_stop");
}

/// The frame at 109.96 s of 110 is the one that ends the clip: its stop runs,
/// the batch says it is complete once, and ends.
#[test]
fn a_frame_at_the_demos_end_stops_the_clip_and_ends_the_batch_once() {
    let mut guard = batch_in_its_last_demo(&[LAST_DEMO]);
    step_playing(&mut guard, Some(playing_at(109.0, 110.0)));
    assert_eq!(taken().len(), 3);
    step_playing(&mut guard, Some(playing_at(109.96, 110.0)));
    assert!(guard.is_none());
    let ran = taken();
    assert_eq!(ran[0], "sys_record_stop");
    assert_eq!(ran[2..], [COMPLETE, "the end"], "{ran:?}");
}

#[test]
fn a_frame_with_no_demo_after_its_last_clip_is_no_skip() {
    let late = &[
        "at\t100\tsys_record_start",
        "at\t105\tsys_record_stop",
        "at\t108\techo \"[dod-studio] BATCH_COMPLETE\"",
        "next\t108",
    ];
    let mut guard = batch_in_its_last_demo(&[late]);
    step_playing(&mut guard, Some(playing_at(106.0, 110.0)));
    taken();
    step_playing(&mut guard, None);
    assert!(guard.is_none());
    assert_eq!(taken(), [COMPLETE, "the end"]);
}

/// A pause of a few frames just before the end (OBS mode plays at real time)
/// can pass over the demo's last ones.
#[test]
fn a_demo_that_ends_between_two_looks_still_stops_its_clip() {
    let gone = playing_at(109.9, 110.0);
    let gone = crate::demo_seek::Clock {
        active: false,
        ..gone
    };
    let mut guard = batch_in_its_last_demo(&[LAST_DEMO]);
    step_playing(&mut guard, Some(playing_at(109.9, 110.0)));
    taken();
    std::thread::sleep(Duration::from_millis(100));
    step_playing(&mut guard, Some(gone));
    assert!(guard.is_none());
    let ran = taken();
    assert_eq!(ran[0], "sys_record_stop");
    assert_eq!(ran[2..], [COMPLETE, "the end"], "{ran:?}");

    // Gone well before its end: skipped.
    let mut guard = batch_in_its_last_demo(&[LAST_DEMO]);
    step_playing(&mut guard, Some(playing_at(104.0, 110.0)));
    taken();
    step_playing(&mut guard, Some(gone));
    assert_eq!(taken()[0], "mirv_recordmovie_stop");
}

/// With no `BATCH_COMPLETE` a game whose Studio has gone never quits.
#[test]
fn a_batch_ended_without_studio_says_it_is_complete() {
    let mut guard = batch_in_its_last_demo(&[LAST_DEMO]);
    end_without_studio(&mut guard, "Studio is gone");
    assert!(guard.is_none());
    assert_eq!(taken(), [COMPLETE, "the end"]);
}

/// A load that has ended is not a slow one: the batch goes on at once, and
/// the reason is not a cloud drive.
#[test]
fn a_batch_demo_whose_load_stops_is_skipped_at_once() {
    let now = load_now(
        crate::review_load::SETTLE_FRAMES,
        true,
        Duration::from_secs(5),
        None,
    );
    let (why, stop) = load_failed::why_skipped(now, false, Pace::Fast).expect("skipped at once");
    assert!(!stop, "no load is left to stop");
    assert!(why.contains("stopped while it was loading"), "{why}");
    assert!(!why.contains("cloud drive") && !why.contains("three minutes"));
    for going_on in [LoadNow::Waiting, LoadNow::Read] {
        assert_eq!(load_failed::why_skipped(going_on, true, Pace::Fast), None);
    }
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

/// With Pre-roll 0 the clip's start shares its wait's time: run with it, OBS
/// always started after the clip, and Studio refused every clip as late.
#[test]
fn the_lines_after_a_clips_wait_wait_for_obs_too() {
    let wait = format!("at\t4\t{WAIT_FOR_RECORDING_LINE}");
    let e = entries(&[
        "at\t4\techo AUDIO_SYNC",
        wait.as_str(),
        "at\t4\tsys_record_start",
        "at\t9\tsys_record_stop",
    ]);
    let mut cursor = Cursor { next: 0 };
    assert_eq!(
        cursor.due(&e, 4.0).0,
        ["echo AUDIO_SYNC", WAIT_FOR_RECORDING_LINE]
    );
    // After the go-ahead, on the same clock: the demo was paused.
    assert_eq!(cursor.due(&e, 4.0).0, ["sys_record_start"]);
    assert_eq!(cursor.due(&e, 9.0).0, ["sys_record_stop"]);
}

/// A hitch as long as the gap's run-up makes the hold's boundary and the next
/// clip's wait due in one frame: the clip still waits for OBS after the hold.
#[test]
fn a_clip_whose_wait_came_due_with_a_hold_waits_after_it() {
    let wait = format!("at\t95\t{WAIT_FOR_RECORDING_LINE}");
    let lines: &[&str] = &[
        "at\t60\tsys_fast_forward",
        "at\t94\tsys_normal_speed",
        wait.as_str(),
        "at\t96\tsys_record_start",
        "next\t108",
    ];
    let clock = Some(playing_at(97.0, 110.0));
    let after_the_hold = |now: f64, pipe_in_use: bool| {
        let mut guard = batch_in_its_last_demo(&[lines]);
        let mut cursor = Cursor { next: 0 };
        let (ran, then) = cursor.due(&entries(lines), now);
        assert!(holds_at(&then, &ran, true), "{ran:?}");
        go_on_from_hold(&mut guard, cursor, then, clock, pipe_in_use);
        guard.expect("the batch goes on").phase
    };
    match after_the_hold(97.0, true) {
        Phase::WaitingForRecording { cursor, then, .. } => {
            assert_eq!((cursor.next, then), (3, Then::Play));
        }
        other => panic!("{other:?}"),
    }
    // A hold on its own, and a game whose Studio can't answer.
    for (now, pipe_in_use) in [(60.0, true), (97.0, false)] {
        let phase = after_the_hold(now, pipe_in_use);
        assert!(matches!(phase, Phase::Playing { .. }), "{phase:?}");
    }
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

/// A config's `ds_demo_seek_skip_between 1` is for the seeks its user types:
/// a clip landed on that way has no names or teams for the players who
/// joined on the way there.
#[test]
fn a_batchs_own_seeks_never_skip_what_lies_between() {
    let _held = crate::demo_seek::tests::hold_queue_for_test();
    let clock = crate::demo_seek::Clock {
        active: true,
        loading: false,
        paused: false,
        now: 12.0,
        start: 0.0,
        end: 900.0,
        time_scale: 1.0,
    };
    let asked = crate::demo_seek::tests::seeks_with_skip_between_on(|| {
        for then in [Then::Seek(600.0), Then::Back(5.0)] {
            let (cursor, beat) = (Cursor { next: 0 }, Instant::now());
            let mut guard = Some(Batch {
                plan: Plan {
                    demos: vec![DemoPlan::default()],
                    end: Vec::new(),
                },
                at: 0,
                phase: Phase::Playing {
                    cursor: cursor.clone(),
                    beat,
                },
                started: beat,
                skipped: Vec::new(),
                said_complete: false,
                runs_out_at: None,
                fast_forwarding: false,
            });
            act(&mut guard, cursor, beat, then, &clock, 1);
        }
        // Played past its first clip's lines while it loaded.
        let entry = |at| Entry {
            at,
            action: Action::Run("echo clip".into()),
        };
        late_load::go_back(0, &[entry(3.0)], &clock);
    });
    assert_eq!(asked, [(600.0, false), (5.0, false), (0.0, false)]);
}
