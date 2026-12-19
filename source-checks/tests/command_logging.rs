//! Every feature logs what it does to the activity log from its first PR
//! (#873, CLAUDE.md). A Rust file of `#[tauri::command]`s that never calls
//! `log_markdown` is where that rule quietly slips (#1999: the Split tab and
//! Make a movie copy shipped with no log line, found a week later). This check
//! fails with the file name for every such file that is not on `NO_LOG_NEEDED`,
//! a short list of quick lookups, reveals and thin wrappers, each with its
//! reason. A new action that takes more than a moment calls `log_markdown`
//! (a start line, an end line with its time, every failure); a new quick lookup
//! is added to the list with one line saying why it needs none (#2142).
//!
//! The file must call `log_markdown` itself, in code (a comment or a string
//! naming it does not count). A command whose work logs further down says so in
//! its entry. A list entry that no longer matches a file with commands and no
//! `log_markdown` fails too, so the list never holds a stale name.
//!
//! Not covered: the JS side (a module that `invoke`s a long-running command
//! without `logFrontendEvent`), which has too many legitimate forms to read.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: its helpers sit outside a #[test], where clippy.toml's test allowance does not reach (#1179)"
)]

mod source_tree;

use source_tree::{blank_comments_and_strings, read, relative, rust_files};

/// Files of `#[tauri::command]`s that call no `log_markdown`, each with why.
const NO_LOG_NEEDED: &[(&str, &str)] = &[
    (
        "studio/src-tauri/src/audit_cmd.rs",
        "thin wrappers; the audit and its deletes log in audit_manager.rs",
    ),
    (
        "studio/src-tauri/src/config_checks_cmd.rs",
        "read-only scan of the game's configs; the warnings log in native game_config::cfg_warn",
    ),
    (
        "studio/src-tauri/src/crash_maps_manager.rs",
        "quick lookup of known crash maps, and forgetting one",
    ),
    (
        "studio/src-tauri/src/dir_browser.rs",
        "read-only folder listings and demo header reads for the file picker",
    ),
    (
        "studio/src-tauri/src/drop_paths.rs",
        "sorts dropped paths in memory",
    ),
    (
        "studio/src-tauri/src/export_space_cmd.rs",
        "read-only free-space and path checks",
    ),
    (
        "studio/src-tauri/src/hook_dll_list.rs",
        "lists the hook DLL files on disk",
    ),
    (
        "studio/src-tauri/src/map_wads_manager.rs",
        "the WAD download logs in native maps::wad_fetch",
    ),
    (
        "studio/src-tauri/src/match_group_cmd.rs",
        "the grouping logs in native match_groups",
    ),
    (
        "studio/src-tauri/src/obs_test_manager.rs",
        "the OBS test clip logs in native obs and capture_engine::obs_capture",
    ),
    (
        "studio/src-tauri/src/packet_limit_manager.rs",
        "reads one number out of hw.dll",
    ),
    (
        "studio/src-tauri/src/pick_paths.rs",
        "path-state lookups for the pickers",
    ),
    (
        "studio/src-tauri/src/project_session_cmd.rs",
        "saves and loads one small session file; project_session.js logs both",
    ),
    (
        "studio/src-tauri/src/review_library.rs",
        "reads and writes one small JSON file; review_library.js logs it",
    ),
    (
        "studio/src-tauri/src/take_checks_manager.rs",
        "the take checks log in native hlcr::take_checks",
    ),
    (
        "studio/src-tauri/src/take_preview_manager.rs",
        "read-only preview thumbnails and sheets of one take; a failure reaches the toast",
    ),
];

/// Whether the file holds a `#[tauri::command` attribute and, apart from
/// comments and strings, a `log_markdown` call; the pair is
/// (has commands, calls log_markdown).
fn scan(code: &str) -> (bool, bool) {
    (
        code.contains("#[tauri::command"),
        code.contains("log_markdown"),
    )
}

#[test]
fn a_file_of_tauri_commands_logs_or_says_why_it_need_not() {
    let mut unlogged = Vec::new();
    let mut seen = Vec::new();
    for path in rust_files() {
        let name = relative(&path);
        if name.contains("/tests/") || name.ends_with("_tests.rs") {
            continue;
        }
        let (commands, logs) = scan(&blank_comments_and_strings(&read(&path)));
        if !commands {
            continue;
        }
        if NO_LOG_NEEDED.iter().any(|(listed, _)| *listed == name) {
            seen.push(name.clone());
            if logs {
                unlogged.push(format!("{name}: now logs, remove it from NO_LOG_NEEDED"));
            }
        } else if !logs {
            unlogged.push(format!(
                "{name}: has #[tauri::command]s and no log_markdown call"
            ));
        }
    }
    for (listed, _) in NO_LOG_NEEDED {
        if !seen.iter().any(|s| s == listed) {
            unlogged.push(format!(
                "{listed}: on NO_LOG_NEEDED but has no commands or is gone"
            ));
        }
    }
    assert!(
        unlogged.is_empty(),
        "every file of #[tauri::command]s calls log_markdown (start, end with time, every failure) \
         or is on NO_LOG_NEEDED with its reason (#873, #2142):\n{}",
        unlogged.join("\n")
    );
}

#[test]
fn the_reasons_are_written_out() {
    for (name, why) in NO_LOG_NEEDED {
        assert!(why.len() > 10, "{name} needs a real reason");
    }
}

#[test]
fn scan_reads_code_not_comments() {
    let masked = blank_comments_and_strings(
        "// log_markdown here\n#[tauri::command]\nfn a() { let s = \"log_markdown\"; }",
    );
    assert_eq!(scan(&masked), (true, false));
    let masked = blank_comments_and_strings(
        "#[tauri::command(async)]\nfn a() { native::log_markdown(&x); }",
    );
    assert_eq!(scan(&masked), (true, true));
}
