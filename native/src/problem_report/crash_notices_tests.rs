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
    assert_eq!(load_state(&path), CrashNoticeState::default());
    let mut state = looked_at(100);
    take_found(&mut state, vec![notice("crash_a.dmp", 150)], 200);
    save_state(&path, &state).unwrap();
    assert_eq!(load_state(&path), state);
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
fn a_crash_block_gives_its_first_line_and_a_game_that_closed() {
    let log = hook_log(&["[02:11:45.000] [dodstudio_goldsrc_hooks] shutting down"]);
    let block = crash_block(&log, "crash_20261220_021143_42.dmp").unwrap();
    assert_eq!(
        block.detail.as_deref(),
        Some("access violation (0xc0000005) at client.dll+0x225cc (0x1)")
    );
    assert!(!block.kept_running);
}

#[test]
fn a_game_that_went_on_logging_handled_the_fault() {
    let log = hook_log(&["[02:12:30.000] [dodstudio_goldsrc_hooks] level: dod_anzio"]);
    let block = crash_block(&log, "crash_20261220_021143_42.dmp").unwrap();
    assert!(block.kept_running);
}

#[test]
fn a_new_game_session_after_the_crash_is_not_the_same_game_going_on() {
    let log = hook_log(&[
        "[02:15:00.000] [dodstudio_goldsrc_hooks] goldsrc-hooks worker thread started",
        "[02:15:10.000] [dodstudio_goldsrc_hooks] level: dod_anzio",
    ]);
    let block = crash_block(&log, "crash_20261220_021143_42.dmp").unwrap();
    assert!(!block.kept_running);
}

#[test]
fn a_log_that_names_another_dump_has_no_block_for_this_one() {
    let log = hook_log(&[]);
    assert_eq!(crash_block(&log, "crash_20261221_000000_1.dmp"), None);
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

fn sources(logs: &Path, dumps: &Path) -> ReportSources {
    ReportSources {
        logs_dir: logs.to_path_buf(),
        dump_dirs: vec![dumps.to_path_buf()],
        dump_programs: vec!["hl.exe".into(), "dod-studio.exe".into()],
    }
}

#[test]
fn new_crash_dumps_are_found_but_not_freeze_dumps_or_older_ones() {
    let logs = Scratch::new("crash_notices_logs");
    let dumps = Scratch::new("crash_notices_dumps");
    for name in [
        "crash_20261220_021143_42.dmp",
        "hang_20261220_021143_42.dmp",
        "hl.exe.900.dmp",
        "dod-studio.exe.901.dmp",
        "notes.txt",
    ] {
        std::fs::write(dumps.path().join(name), b"x").unwrap();
    }
    std::fs::write(dumps.path().join("hl.exe.100.dmp"), b"x").unwrap();
    filetime::set_file_mtime(
        dumps.path().join("hl.exe.100.dmp"),
        filetime::FileTime::from_unix_time(1000, 0),
    )
    .unwrap();
    std::fs::write(
        logs.path().join("dodstudio_goldsrc_hooks_20261220.log"),
        hook_log(&[]),
    )
    .unwrap();
    let today = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
    let mut found = find_crashes(&sources(logs.path(), dumps.path()), 2000, today);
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
