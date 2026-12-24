//! Every console program Studio starts runs with no window of its own
//! (#2229). Studio has no console, so Windows opens a new one for each
//! console program it starts (`cmd`, `taskkill`, `reg`, PowerShell, FFmpeg,
//! Python) unless the spawn sets `CREATE_NO_WINDOW`, and the user sees a
//! console window flash: #2148 found one at the game's end (`taskkill`),
//! #2229 one at a batch's launch (`cmd /C mklink /J`).
//!
//! A heuristic: in the non-test code of `native/src/` and
//! `studio/src-tauri/src/`, the lines from each `Command::new(` up to the next
//! one, at most [`WINDOW_LINES`] of them, must set `creation_flags(` or call
//! `no_window(` (`hd::python::no_window`). A windowed program (HLAE, OBS,
//! Explorer) needs neither and is counted per file in [`WINDOWED`], with the
//! reason. Strings are blanked before the scan, so the check can't read which
//! program a spawn starts; a new spawn in a listed file raises its count and
//! fails until it sets the flag or the list says why it needn't.

mod source_tree;

use source_tree::{TEST_PLACES, non_test_code, read, relative, rust_files};

/// The folders whose code ships in Studio.
const JUDGED: [&str; 2] = ["native/src/", "studio/src-tauri/src/"];

/// Files that are test code as a whole without a test file's name: `lib.rs`
/// declares them under `#[cfg(test)]`.
const TEST_ONLY_FILES: [&str; 1] = ["native/src/test_support.rs"];

/// How far past `Command::new(` the flag may be set: the longest spawn in
/// the tree sets it 17 lines on (`hd::build`'s Python run).
const WINDOW_LINES: usize = 20;

/// The calls that keep a console program's window from opening.
const NO_WINDOW_CALLS: [&str; 2] = ["creation_flags(", "no_window("];

/// Files that start windowed programs, which open no console: the file, how
/// many such spawns it has, and what they start.
const WINDOWED: &[(&str, usize, &str)] = &[
    (
        "native/src/patch/types.rs",
        1,
        "HLAE.exe, a windowed program; sys::launcher sets the launch's own flags",
    ),
    ("studio/src-tauri/src/obs_manager.rs", 1, "OBS"),
    (
        "studio/src-tauri/src/game_process_manager.rs",
        1,
        "explorer.exe",
    ),
    (
        "studio/src-tauri/src/audit_manager.rs",
        3,
        "explorer, and open / xdg-open off Windows",
    ),
    ("studio/src-tauri/src/audit_cmd.rs", 1, "explorer"),
];

/// The lines (1-based, in the non-test code) of `rel`'s spawns that set no
/// flag. Only files under [`JUDGED`] are read.
fn unflagged_spawns(rel: &str, src: &str) -> Vec<usize> {
    if !JUDGED.iter().any(|dir| rel.starts_with(dir)) || TEST_ONLY_FILES.contains(&rel) {
        return Vec::new();
    }
    let code = non_test_code(rel, src);
    let lines: Vec<&str> = code.lines().collect();
    let spawns: Vec<usize> = (0..lines.len())
        .filter(|&at| lines[at].contains("Command::new("))
        .collect();
    spawns
        .iter()
        .enumerate()
        .filter(|&(n, &at)| {
            let next = spawns.get(n + 1).copied().unwrap_or(lines.len());
            let end = next.min(at + WINDOW_LINES + 1).min(lines.len());
            !lines[at..end]
                .iter()
                .any(|line| NO_WINDOW_CALLS.iter().any(|call| line.contains(call)))
        })
        .map(|(_, &at)| at + 1)
        .collect()
}

#[test]
fn console_programs_start_with_no_window() {
    let offenders: Vec<String> = rust_files()
        .iter()
        .filter_map(|path| {
            let rel = relative(path);
            let found = unflagged_spawns(&rel, &read(path)).len();
            let allowed = WINDOWED
                .iter()
                .find(|(file, _, _)| *file == rel)
                .map_or(0, |(_, count, _)| *count);
            (found != allowed).then(|| format!("{rel} ({found} without a flag, {allowed} listed)"))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "start a console program with creation_flags(sys::CREATE_NO_WINDOW) (or \
         hd::python::no_window) within {WINDOW_LINES} lines of its Command::new, or Windows \
         flashes a console window over the game (#2229); a windowed program goes in \
         console_windows.rs's WINDOWED list with its count and the reason, and a count there \
         that no longer matches is lowered: {}\n(test code is left out: {TEST_PLACES})",
        offenders.join("; ")
    );
}

const X: &str = "native/src/x.rs";

#[test]
fn a_spawn_with_no_flag_is_found() {
    let src = "fn a() {\n    let out = Command::new(\"cmd\").args([\"/C\"]).output();\n}\n";
    assert_eq!(unflagged_spawns(X, src), vec![2]);
}

#[test]
fn a_spawn_that_sets_the_flag_is_let_through() {
    let src = "fn a() {\n    let mut cmd = Command::new(\"cmd\");\n    cmd.args([\"/C\"]);\n    \
               #[cfg(windows)]\n    cmd.creation_flags(super::CREATE_NO_WINDOW);\n}\n";
    assert!(unflagged_spawns(X, src).is_empty());
    let python = "fn a() {\n    let mut cmd = Command::new(exe);\n    no_window(&mut cmd);\n}\n";
    assert!(unflagged_spawns(X, python).is_empty());
}

#[test]
fn a_flag_on_the_next_spawn_does_not_count_for_this_one() {
    let src = "fn a() {\n    Command::new(\"cmd\").output();\n    let mut b = \
               Command::new(\"reg\");\n    b.creation_flags(0x0800_0000);\n}\n";
    assert_eq!(unflagged_spawns(X, src), vec![2]);
}

#[test]
fn a_flag_too_far_past_the_spawn_does_not_count() {
    let gap = "    work();\n".repeat(WINDOW_LINES);
    let src = format!(
        "fn a() {{\n    let mut cmd = Command::new(\"cmd\");\n{gap}    cmd.creation_flags(0);\n}}\n"
    );
    assert_eq!(unflagged_spawns(X, &src), vec![2]);
}

#[test]
fn test_code_comments_and_other_folders_do_not_count() {
    let in_tests = "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn t() { \
                    Command::new(\"cmd\").output(); }\n}\n";
    assert!(unflagged_spawns(X, in_tests).is_empty());
    let call = "fn t() { Command::new(\"cmd\").output(); }\n";
    assert!(unflagged_spawns("native/src/x_tests.rs", call).is_empty());
    assert!(unflagged_spawns("native/examples/probe.rs", call).is_empty());
    assert!(unflagged_spawns(X, "// Command::new(\"cmd\")\nfn a() {}\n").is_empty());
}

#[test]
fn the_app_backend_is_judged_too() {
    let call = "fn a() { Command::new(\"reg\").output(); }\n";
    assert_eq!(unflagged_spawns("studio/src-tauri/src/x.rs", call), vec![1]);
}
