//! Every feature logs what it does to the activity log from its first PR
//! (#873, CLAUDE.md). A Rust file of `#[tauri::command]`s that never calls
//! `log_markdown` is where that rule quietly slips (#1999: the Split tab and
//! Make a movie copy shipped with no log line, found a week later). This check
//! fails with the file name for every such file that is not on `NO_LOG_NEEDED`
//! (#2142).
//!
//! The check is **per file, not per command**: one command that logs covers
//! the file's others, so a file with a logging command and a silent one still
//! passes. Review catches that case; this catches the file that has no log
//! call at all. What counts as a call:
//! - the text `log_markdown(` in the code before the file's first top-level
//!   `#[cfg(test)]` (a call inside the file's test module, a comment, a string
//!   or a bare `use ...::log_markdown;` does not count);
//! - nothing else: a helper that logs for the file is a `log_markdown(` call in
//!   the file, or the file is on the list with the file that does the logging.
//!
//! `NO_LOG_NEEDED` is a short list of quick lookups, reveals and thin wrappers.
//! Each entry has a reason in one line. An entry whose reason says the work
//! logs elsewhere names that file (the callee), and the check reads it: a
//! callee that is gone or no longer logs (`log_markdown(` in a `.rs` file,
//! `logFrontendEvent` used in a `.js` one) fails, so the reason stays true. An
//! entry for a file that now logs, or has no commands, or is gone fails too.
//!
//! Not covered: the JS side (a module that `invoke`s a long-running command
//! without `logFrontendEvent`), which has too many legitimate forms to read.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: its helpers sit outside a #[test], where clippy.toml's test allowance does not reach (#1179)"
)]

mod source_tree;

use source_tree::{blank_comments_and_strings, read, relative, rust_files, workspace_root};

/// One file of commands that needs no `log_markdown` call.
struct NoLog {
    file: &'static str,
    reason: &'static str,
    /// The files where the work logs, when the reason says it logs elsewhere.
    callees: &'static [&'static str],
}

const fn lookup(file: &'static str, reason: &'static str) -> NoLog {
    NoLog {
        file,
        reason,
        callees: &[],
    }
}

const fn logs_in(
    file: &'static str,
    reason: &'static str,
    callees: &'static [&'static str],
) -> NoLog {
    NoLog {
        file,
        reason,
        callees,
    }
}

/// Files of `#[tauri::command]`s that call no `log_markdown`, each with why.
const NO_LOG_NEEDED: &[NoLog] = &[
    logs_in(
        "studio/src-tauri/src/audit_cmd.rs",
        "thin wrappers; the audit scan and its deletes log in audit_manager.rs",
        &["studio/src-tauri/src/audit_manager.rs"],
    ),
    lookup(
        "studio/src-tauri/src/clipboard_text.rs",
        "reads the clipboard's text for one paste; the box's page shows and logs a failure",
    ),
    lookup(
        "studio/src-tauri/src/config_checks_cmd.rs",
        "read-only report of the game's configs and the roll floors; changes nothing",
    ),
    lookup(
        "studio/src-tauri/src/crash_maps_manager.rs",
        "read-only lookup of the crashes remembered on the picked demos' maps",
    ),
    lookup(
        "studio/src-tauri/src/dir_browser.rs",
        "read-only folder listings and demo header reads for the file picker",
    ),
    lookup(
        "studio/src-tauri/src/drop_paths.rs",
        "sorts dropped paths in memory",
    ),
    lookup(
        "studio/src-tauri/src/export_space_cmd.rs",
        "read-only free-space and path checks",
    ),
    lookup(
        "studio/src-tauri/src/hook_dll_list.rs",
        "lists the hook DLL files on disk",
    ),
    logs_in(
        "studio/src-tauri/src/map_wads_manager.rs",
        "the WAD download logs in native maps::wad_fetch",
        &["native/src/maps/wad_fetch.rs"],
    ),
    logs_in(
        "studio/src-tauri/src/match_group_cmd.rs",
        "the grouping logs in native match_groups",
        &["native/src/match_groups.rs"],
    ),
    lookup(
        "studio/src-tauri/src/packet_limit_manager.rs",
        "reads one number out of hw.dll",
    ),
    lookup(
        "studio/src-tauri/src/pick_paths.rs",
        "path-state lookups for the pickers",
    ),
    logs_in(
        "studio/src-tauri/src/project_session_cmd.rs",
        "saves and loads one small session file (project_session.js logs both); the missing and changed demo searches log in project_demos.js, and the relocated demos' cache entries in native moved_demos (#1973)",
        &[
            "studio/src/project_session.js",
            "studio/src/project_demos.js",
            "native/src/moved_demos.rs",
        ],
    ),
    logs_in(
        "studio/src-tauri/src/review_library.rs",
        "reads and writes one small JSON file; review_library.js logs it",
        &["studio/src/review_library.js"],
    ),
    logs_in(
        "studio/src-tauri/src/take_checks_manager.rs",
        "the take checks log in native hlcr::take_checks",
        &["native/src/hlcr/take_checks.rs"],
    ),
    logs_in(
        "studio/src-tauri/src/take_preview_manager.rs",
        "the frames FFmpeg makes for a take log in native hlcr::take_frames",
        &["native/src/hlcr/take_frames.rs"],
    ),
];

/// The code before the file's first top-level `#[cfg(test)]`, with comments
/// and strings blanked.
fn code_before_tests(src: &str) -> String {
    let code = blank_comments_and_strings(src);
    let mut at = 0usize;
    for line in code.split_inclusive('\n') {
        if line.trim_end() == "#[cfg(test)]" {
            return code[..at].to_string();
        }
        at += line.len();
    }
    code
}

/// (has commands, has a `log_markdown(` call) for one file's text.
fn scan(src: &str) -> (bool, bool) {
    let code = code_before_tests(src);
    (
        code.contains("#[tauri::command"),
        code.contains("log_markdown("),
    )
}

/// Whether a callee file's text logs.
fn callee_logs(name: &str, text: &str) -> bool {
    if name.ends_with(".js") {
        text.matches("logFrontendEvent").count() >= 2
    } else {
        code_before_tests(text).contains("log_markdown(")
    }
}

/// Every problem with `files` (name, text) against `list`; `callee_text` reads
/// a callee by its workspace path.
fn problems(
    files: &[(String, String)],
    list: &[NoLog],
    callee_text: &dyn Fn(&str) -> Option<String>,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for (name, text) in files {
        let (commands, logs) = scan(text);
        if !commands {
            continue;
        }
        if list.iter().any(|e| e.file == name) {
            seen.push(name.clone());
            if logs {
                out.push(format!("{name}: now logs, remove it from NO_LOG_NEEDED"));
            }
        } else if !logs {
            out.push(format!(
                "{name}: has #[tauri::command]s and no log_markdown( call before its tests"
            ));
        }
    }
    for entry in list {
        if !seen.iter().any(|s| s == entry.file) {
            out.push(format!(
                "{}: on NO_LOG_NEEDED but has no commands or is gone",
                entry.file
            ));
        }
        if entry.reason.len() <= 10 {
            out.push(format!("{}: needs a real reason", entry.file));
        }
        for callee in entry.callees {
            match callee_text(callee) {
                None => out.push(format!("{}: callee {callee} is gone", entry.file)),
                Some(text) if !callee_logs(callee, &text) => out.push(format!(
                    "{}: callee {callee} no longer logs, so the reason is untrue",
                    entry.file
                )),
                Some(_) => {}
            }
        }
    }
    out
}

fn tauri_files() -> Vec<(String, String)> {
    rust_files()
        .into_iter()
        .map(|p| (relative(&p), p))
        .filter(|(name, _)| !name.contains("/tests/") && !name.ends_with("_tests.rs"))
        .map(|(name, p)| (name, read(&p)))
        .collect()
}

#[test]
fn a_file_of_tauri_commands_logs_or_says_why_it_need_not() {
    let found = problems(&tauri_files(), NO_LOG_NEEDED, &|callee| {
        std::fs::read_to_string(workspace_root().join(callee)).ok()
    });
    assert!(
        found.is_empty(),
        "every file of #[tauri::command]s calls log_markdown( (start, end with time, every \
         failure) or is on NO_LOG_NEEDED with its reason (#873, #2142):\n{}",
        found.join("\n")
    );
}

const LOGGING: &str = "#[tauri::command]\nfn a() { native::log_markdown(&x); }\n";

fn one(name: &str, text: &str) -> Vec<(String, String)> {
    vec![(name.to_string(), text.to_string())]
}

fn no_callees(_: &str) -> Option<String> {
    None
}

#[test]
fn a_file_with_a_call_passes() {
    assert!(problems(&one("a.rs", LOGGING), &[], &no_callees).is_empty());
}

#[test]
fn removing_the_call_fails() {
    let found = problems(
        &one("a.rs", "#[tauri::command]\nfn a() {}\n"),
        &[],
        &no_callees,
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("a.rs:"), "{found:?}");
}

#[test]
fn an_import_alone_does_not_count() {
    let text = "use native::log_markdown;\n#[tauri::command]\nfn a() {}\n";
    assert_eq!(scan(text), (true, false));
}

#[test]
fn a_call_only_in_the_test_module_does_not_count() {
    let text = "#[tauri::command]\nfn a() {}\n#[cfg(test)]\nmod tests {\n    fn t() { native::log_markdown(\"x\"); }\n}\n";
    assert_eq!(scan(text), (true, false));
}

#[test]
fn a_comment_or_string_does_not_count() {
    let text = "// log_markdown( here\n#[tauri::command]\nfn a() { let s = \"log_markdown(\"; }\n";
    assert_eq!(scan(text), (true, false));
}

#[test]
fn a_listed_file_that_now_logs_or_vanished_fails() {
    let list = [lookup("a.rs", "a lookup of something")];
    let found = problems(&one("a.rs", LOGGING), &list, &no_callees);
    assert!(found[0].contains("now logs"), "{found:?}");
    let found = problems(&[], &list, &no_callees);
    assert!(found[0].contains("no commands or is gone"), "{found:?}");
}

#[test]
fn a_callee_that_is_gone_or_does_not_log_fails() {
    let list = [logs_in("a.rs", "logs in callee file", &["c.rs", "d.js"])];
    let silent = one("a.rs", "#[tauri::command]\nfn a() {}\n");
    let found = problems(&silent, &list, &no_callees);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().all(|f| f.contains("is gone")), "{found:?}");

    let read = |name: &str| match name {
        "c.rs" => Some("fn c() {}\n".to_string()),
        _ => Some("import { logFrontendEvent } from 'x';\n".to_string()),
    };
    let found = problems(&silent, &list, &read);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found.iter().all(|f| f.contains("no longer logs")),
        "{found:?}"
    );

    let read = |name: &str| match name {
        "c.rs" => Some("fn c() { log_markdown(&x); }\n".to_string()),
        _ => Some("import { logFrontendEvent } from 'x';\nlogFrontendEvent(y);\n".to_string()),
    };
    assert!(problems(&silent, &list, &read).is_empty());
}
