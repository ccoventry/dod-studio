use super::*;
use crate::test_support::Scratch;

const DAY: i64 = 24 * 60 * 60;

fn notice(id: &str, at: i64) -> CrashNotice {
    CrashNotice {
        id: id.into(),
        source: CrashSource::Game,
        at_unix_secs: at,
        detail: None,
        dump: None,
    }
}

fn looked_at(since: i64) -> CrashNoticeState {
    CrashNoticeState {
        last_scan_unix_secs: Some(since),
        ..Default::default()
    }
}

#[test]
fn the_first_look_only_notes_the_time() {
    let mut state = CrashNoticeState::default();
    take_found(&mut state, vec![notice("crash_a.dmp", 50)], 100);
    assert!(state.pending.is_empty());
    assert_eq!(state.last_scan_unix_secs, Some(100));
}

#[test]
fn a_crash_after_the_last_look_is_pending_once() {
    let mut state = looked_at(100);
    take_found(&mut state, vec![notice("crash_a.dmp", 150)], 200);
    take_found(&mut state, vec![notice("crash_a.dmp", 150)], 300);
    assert_eq!(state.pending.len(), 1);
    assert_eq!(state.last_scan_unix_secs, Some(300));
}

#[test]
fn a_crash_from_before_the_last_look_is_not_new() {
    let mut state = looked_at(100);
    take_found(&mut state, vec![notice("crash_old.dmp", 90)], 200);
    assert!(state.pending.is_empty());
}

#[test]
fn an_unanswered_notice_drops_off_after_the_kept_days() {
    let mut state = looked_at(100);
    take_found(&mut state, vec![notice("crash_a.dmp", 150)], 200);
    take_found(&mut state, Vec::new(), 150 + KEEP_DAYS * DAY + 1);
    assert!(state.pending.is_empty());
}

#[test]
fn with_the_prompt_off_nothing_is_kept() {
    let mut state = looked_at(100);
    set_prompt(&mut state, CrashPrompt::Off);
    take_found(&mut state, vec![notice("crash_a.dmp", 150)], 200);
    assert!(state.pending.is_empty());
    assert_eq!(state.last_scan_unix_secs, Some(200));
}

#[test]
fn turning_the_prompt_off_drops_what_is_pending() {
    let mut state = looked_at(100);
    take_found(&mut state, vec![notice("crash_a.dmp", 150)], 200);
    set_prompt(&mut state, CrashPrompt::Off);
    assert!(state.pending.is_empty());
}

#[test]
fn dismissing_removes_only_that_notice() {
    let mut state = looked_at(100);
    take_found(
        &mut state,
        vec![notice("crash_a.dmp", 150), notice("crash_b.dmp", 160)],
        200,
    );
    assert!(dismiss(&mut state, "crash_a.dmp"));
    assert!(!dismiss(&mut state, "crash_a.dmp"));
    assert_eq!(state.pending, vec![notice("crash_b.dmp", 160)]);
}

#[test]
fn the_state_reads_back_as_saved_and_a_missing_file_as_a_first_look() {
    let dir = Scratch::new("crash_notices_state");
    let path = dir.path().join("reports").join(STATE_FILE_NAME);
    assert_eq!(load_state(&path).unwrap(), CrashNoticeState::default());
    let mut state = looked_at(100);
    take_found(&mut state, vec![notice("crash_a.dmp", 150)], 200);
    save_state(&path, &state).unwrap();
    assert_eq!(load_state(&path).unwrap(), state);
    assert!(!path.with_extension("json.part").exists());
}

#[test]
fn a_state_file_that_isnt_one_is_an_error_not_a_silent_reset() {
    let dir = Scratch::new("crash_notices_corrupt");
    let path = dir.path().join(STATE_FILE_NAME);
    std::fs::write(&path, "{\"prompt\": \"of").unwrap();
    assert!(matches!(
        load_state(&path),
        Err(CrashNoticeError::Parse { .. })
    ));
}

#[test]
fn only_a_file_that_isnt_a_state_file_starts_afresh() {
    let dir = Scratch::new("crash_notices_afresh");
    let path = dir.path().join(STATE_FILE_NAME);
    std::fs::write(&path, "{\"prompt\": \"of").unwrap();
    let (state, error) = load_or_start_afresh(&path).unwrap();
    assert_eq!(state, CrashNoticeState::default());
    assert!(matches!(error, Some(CrashNoticeError::Parse { .. })));
    // A path that can't be read as a file, as a locked one can't.
    let unreadable = dir.path().join("held");
    std::fs::create_dir(&unreadable).unwrap();
    assert!(matches!(
        load_or_start_afresh(&unreadable),
        Err(CrashNoticeError::Read { .. })
    ));
}

const H: &str = "[02:11:43.132] [demo     4.912] [dodstudio_goldsrc_hooks] ";

fn hook_log(after: &[&str]) -> String {
    let mut lines = vec![
        format!("{H}CRASH: access violation (0xc0000005) at client.dll+0x225cc (0x1)"),
        format!("{H}CRASH:   eip=0x1"),
        "[02:11:44.000] [dodstudio_goldsrc_hooks] CRASH:   dump D:\\logs\\dumps\\crash_20261220_021143_42.dmp (31.4 MB)".to_string(),
    ];
    lines.extend(after.iter().map(|l| l.to_string()));
    lines.join("\n")
}

#[test]
fn a_crash_dump_gets_its_blocks_first_line() {
    let detail = crash_detail(&hook_log(&[]), "crash_20261220_021143_42.dmp");
    assert_eq!(
        detail.as_deref(),
        Some("access violation (0xc0000005) at client.dll+0x225cc (0x1)")
    );
}

#[test]
fn a_bracket_in_a_demo_name_doesnt_cut_the_crash_line_short() {
    let log = format!(
        "[02:11:40.000] [demo     4.000] [dodstudio_goldsrc_hooks] playing [clan] x.dem\n{}",
        hook_log(&[])
    )
    .replace(
        "CRASH: access violation (0xc0000005) at client.dll+0x225cc (0x1)",
        "CRASH: access violation at client.dll+0x225cc -- reading [x] 0x1",
    );
    let detail = crash_detail(&log, "crash_20261220_021143_42.dmp");
    assert_eq!(
        detail.as_deref(),
        Some("access violation at client.dll+0x225cc -- reading [x] 0x1")
    );
}

#[test]
fn a_dump_of_the_blocks_fault_gets_the_blocks_first_line() {
    let log = hook_log(&[]).replace(
        "(31.4 MB)",
        "(31.4 MB); fault (0xc0000005) at client.dll+0x225cc (0x1)",
    );
    assert_eq!(
        crash_detail(&log, "crash_20261220_021143_42.dmp").as_deref(),
        Some("access violation (0xc0000005) at client.dll+0x225cc (0x1)")
    );
}

#[test]
fn a_dump_of_another_fault_than_the_block_above_names_its_own() {
    let log = hook_log(&[]).replace(
        "(31.4 MB)",
        "(31.4 MB); fault (0xe06d7363) at KERNELBASE.dll+0x12a (0x2)",
    );
    assert_eq!(
        crash_detail(&log, "crash_20261220_021143_42.dmp").as_deref(),
        Some("exception 0xe06d7363 at KERNELBASE.dll+0x12a (0x2)")
    );
}

#[test]
fn a_log_that_names_another_dump_has_no_line_for_this_one() {
    assert_eq!(
        crash_detail(&hook_log(&[]), "crash_20261221_000000_1.dmp"),
        None
    );
}

#[test]
fn panics_are_looked_for_on_every_day_since_the_last_look_up_to_the_kept_days() {
    let today = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
    let three_days_ago = Local
        .from_local_datetime(
            &NaiveDate::from_ymd_opt(2026, 12, 17)
                .unwrap()
                .and_hms_opt(12, 0, 0)
                .unwrap(),
        )
        .earliest()
        .unwrap()
        .timestamp();
    let days = days_since(three_days_ago, today);
    assert_eq!(days.first(), NaiveDate::from_ymd_opt(2026, 12, 17).as_ref());
    assert_eq!(days.last(), Some(&today));
    assert_eq!(days.len(), 4);
    assert_eq!(days_since(0, today).len(), KEEP_DAYS as usize);
}

#[test]
fn studio_panic_lines_become_studio_notices_at_their_local_time() {
    let mark = crate::messages::problem_report::STUDIO_PANIC_MARK;
    let log = format!(
        "* [09:00:00] ▶️ **Scan** — started\n* [09:42:07] {mark}index 7 out of range at src/x.rs:1:2 (thread main)\n"
    );
    let date = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
    let found = studio_panics(&log, date);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "panic-20261220-094207");
    assert_eq!(found[0].source, CrashSource::Studio);
    assert_eq!(
        found[0].detail.as_deref(),
        Some("index 7 out of range at src/x.rs:1:2 (thread main)")
    );
    let expected = Local
        .from_local_datetime(&date.and_hms_opt(9, 42, 7).unwrap())
        .earliest()
        .unwrap()
        .timestamp();
    assert_eq!(found[0].at_unix_secs, expected);
}

/// The logs folder, its `dumps\` folder (the hook's) and `windows`, a
/// stand-in for Windows' `CrashDumps`.
fn sources(logs: &Path, windows: &Path) -> ReportSources {
    ReportSources {
        logs_dir: logs.to_path_buf(),
        dump_dirs: vec![windows.to_path_buf(), logs.join("dumps")],
        dump_programs: vec!["hl.exe".into(), "dod-studio.exe".into()],
        console_log: None,
    }
}

#[test]
fn windows_copy_of_a_crash_the_hook_dumped_is_not_a_second_notice() {
    let logs = Scratch::new("crash_notices_copy_logs");
    let windows = Scratch::new("crash_notices_copy_windows");
    let hook_dumps = logs.path().join("dumps");
    std::fs::create_dir_all(&hook_dumps).unwrap();
    let ours = hook_dumps.join("crash_20261222_110400_42.dmp");
    let copy = windows.path().join("hl.exe.42.dmp");
    std::fs::write(&ours, b"x").unwrap();
    std::fs::write(&copy, b"x").unwrap();
    let now = std::time::SystemTime::now();
    let at = |secs_ago: u64| {
        filetime::FileTime::from_system_time(now - std::time::Duration::from_secs(secs_ago))
    };
    filetime::set_file_mtime(&ours, at(10)).unwrap();
    filetime::set_file_mtime(&copy, at(8)).unwrap();
    let today = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
    let found = find_crashes(&sources(logs.path(), windows.path()), 2000, today);
    let ids: Vec<&str> = found.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, ["crash_20261222_110400_42.dmp"]);
}

#[test]
fn windows_copy_is_no_notice_when_the_hooks_dump_was_seen_at_the_last_look() {
    let logs = Scratch::new("crash_notices_copy_late_logs");
    let windows = Scratch::new("crash_notices_copy_late_windows");
    let hook_dumps = logs.path().join("dumps");
    std::fs::create_dir_all(&hook_dumps).unwrap();
    let ours = hook_dumps.join("crash_20261222_110400_42.dmp");
    let copy = windows.path().join("hl.exe.42.dmp");
    std::fs::write(&ours, b"x").unwrap();
    std::fs::write(&copy, b"x").unwrap();
    let since = 1_766_400_000;
    filetime::set_file_mtime(&ours, filetime::FileTime::from_unix_time(since - 1, 0)).unwrap();
    filetime::set_file_mtime(&copy, filetime::FileTime::from_unix_time(since + 2, 0)).unwrap();
    let today = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
    assert!(find_crashes(&sources(logs.path(), windows.path()), since, today).is_empty());
}

#[test]
fn new_crash_dumps_are_found_but_not_freeze_dumps_unfinished_ones_others_or_older_ones() {
    let logs = Scratch::new("crash_notices_logs");
    let windows = Scratch::new("crash_notices_windows");
    let hook_dumps = logs.path().join("dumps");
    std::fs::create_dir_all(&hook_dumps).unwrap();
    for name in [
        "crash_20261220_021143_42.dmp",
        "hang_20261220_021143_42.dmp",
        "crash_20261220_021143_42.dmp.part",
    ] {
        std::fs::write(hook_dumps.join(name), b"x").unwrap();
    }
    for name in [
        "hl.exe.900.dmp",
        "dod-studio.exe.901.dmp",
        "crash_another_program.dmp",
        "notes.txt",
    ] {
        std::fs::write(windows.path().join(name), b"x").unwrap();
    }
    std::fs::write(windows.path().join("hl.exe.100.dmp"), b"x").unwrap();
    filetime::set_file_mtime(
        windows.path().join("hl.exe.100.dmp"),
        filetime::FileTime::from_unix_time(1000, 0),
    )
    .unwrap();
    std::fs::write(
        logs.path().join("dodstudio_goldsrc_hooks_20261220.log"),
        hook_log(&[]),
    )
    .unwrap();
    let today = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
    let mut found = find_crashes(&sources(logs.path(), windows.path()), 2000, today);
    found.sort_by(|a, b| a.id.cmp(&b.id));
    let ids: Vec<(&str, CrashSource)> = found.iter().map(|n| (n.id.as_str(), n.source)).collect();
    assert_eq!(
        ids,
        [
            ("crash_20261220_021143_42.dmp", CrashSource::Game),
            ("dod-studio.exe.901.dmp", CrashSource::Studio),
            ("hl.exe.900.dmp", CrashSource::Game),
        ]
    );
    assert_eq!(
        found[0].detail.as_deref(),
        Some("access violation (0xc0000005) at client.dll+0x225cc (0x1)")
    );
}

/// A choice a newer Studio wrote, or none at all, asks as a first look does,
/// and keeps the crashes waiting.
#[test]
fn a_choice_it_does_not_know_leaves_the_crashes_waiting() {
    let dir = Scratch::new("crash_notices_newer_choice");
    let path = dir.path().join(STATE_FILE_NAME);
    for prompt in [r#""prompt":"weekly","#, ""] {
        std::fs::write(
            &path,
            format!(
                r#"{{{prompt}"last_scan_unix_secs":100,"pending":[
                {{"id":"a.dmp","source":"relay","at_unix_secs":50,"detail":null,"dump":null}},
                {{"id":"b.dmp","source":"game","at_unix_secs":60,"detail":null,"dump":null}}]}}"#
            ),
        )
        .unwrap();
        let (state, _) = load_or_start_afresh(&path).unwrap();
        assert_eq!(state.prompt, CrashPrompt::Ask);
        assert_eq!(state.last_scan_unix_secs, Some(100));
        assert_eq!(state.pending, [notice("b.dmp", 60)]);
    }
}

/// A notice a newer Studio wrote, with a value this one doesn't know, costs
/// that notice alone, not the user's "Don't ask again".
#[test]
fn one_notice_it_does_not_know_leaves_the_choice_and_the_others() {
    let dir = Scratch::new("crash_notices_newer");
    let path = dir.path().join(STATE_FILE_NAME);
    std::fs::write(
        &path,
        r#"{"prompt":"off","last_scan_unix_secs":100,"pending":[
            {"id":"a.dmp","source":"relay","at_unix_secs":50,"detail":null,"dump":null},
            {"id":"b.dmp","source":"game","at_unix_secs":60,"detail":null,"dump":null}]}"#,
    )
    .unwrap();
    let (state, error) = load_or_start_afresh(&path).unwrap();
    assert!(error.is_some(), "it is still logged");
    assert_eq!(state.prompt, CrashPrompt::Off);
    assert_eq!(state.last_scan_unix_secs, Some(100));
    assert_eq!(state.pending, [notice("b.dmp", 60)]);
}
