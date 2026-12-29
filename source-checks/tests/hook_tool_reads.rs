//! CI runs no Rust or 32-bit hook job for a change to only the hook's Python
//! tools, because no Rust outside this crate reads them
//! (`RUST_EXCLUDE` and `HOOKS_EXCLUDE` in `.github/scripts/ci_changes.py`,
//! #1798). A Rust test that starts to read one would not run on the pull
//! request that breaks it. This crate's tests run on every pull request, so a
//! check that reads a tool belongs here, as `crash_sites.rs` does.
//!
//! This fails on a string that ends in a tool's file name, however the path is
//! put together (`include_str!`, `concat!`, `.join(`), in any Rust file outside
//! this crate. Text for people names a tool mid-sentence and doesn't match. The
//! scripts in `goldsrc-hooks/tools/hd/` run the Rust jobs but not Hooks 32-bit,
//! so for those only the crates that job tests are held to it.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: its helpers sit outside a #[test], where clippy.toml's test allowance does not reach (#1179)"
)]

mod source_tree;

use source_tree::{read, relative, rust_files, workspace_root};

/// The crates Hooks 32-bit builds: `HOOKS` in `ci_changes.py`.
const HOOK_JOB_CRATES: &[&str] = &[
    "goldsrc-hooks/",
    "analysis/",
    "dod/",
    "dem-patch/",
    "lock-recover/",
];

/// The Python files directly in `folder`.
fn scripts_in(folder: &str) -> Vec<String> {
    let names: Vec<String> = std::fs::read_dir(workspace_root().join(folder))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".py"))
        .collect();
    assert!(!names.is_empty(), "no Python files in {folder}");
    names
}

/// The lines of `src` (1-based), comments aside, with a string that is the path
/// of one of `scripts` or ends it. A string with a space before the name is text
/// for people, not a path.
fn reads_of(src: &str, scripts: &[String]) -> Vec<usize> {
    let names_one = |line: &str| {
        scripts.iter().any(|script| {
            line.match_indices(&format!("{script}\"")).any(|(at, _)| {
                let string = line[..at].rsplit('"').next().unwrap_or_default();
                !string.contains(' ') && line[..at].ends_with(['"', '/', '\\'])
            })
        })
    };
    src.lines()
        .enumerate()
        .map(|(at, line)| (at, line.split(" // ").next().unwrap_or_default()))
        .filter(|(_, line)| line.contains(".py\"") && !line.trim_start().starts_with("//"))
        .filter(|(_, line)| names_one(line))
        .map(|(at, _)| at + 1)
        .collect()
}

#[test]
fn no_rust_outside_this_crate_reads_a_hook_tool() {
    let tools = scripts_in("goldsrc-hooks/tools");
    let hd_scripts = scripts_in("goldsrc-hooks/tools/hd");
    let mut problems = Vec::new();
    for path in rust_files() {
        let rel = relative(&path);
        if rel.starts_with("source-checks/") {
            continue;
        }
        let src = read(&path);
        let mut lines = reads_of(&src, &tools);
        if HOOK_JOB_CRATES.iter().any(|dir| rel.starts_with(dir)) {
            lines.extend(reads_of(&src, &hd_scripts));
        }
        problems.extend(lines.into_iter().map(|line| format!("{rel}:{line}")));
    }
    assert!(
        problems.is_empty(),
        "these read one of the hook's Python tools, but a change to that tool alone skips a CI job that builds or tests them. Put the check in source-checks/tests/, which runs on every pull request (#1798):\n{}",
        problems.join("\n")
    );
}

#[test]
fn every_way_of_naming_the_file_is_found() {
    let scripts = ["crash_report.py".to_string()];
    for src in [
        r#"include_str!("../tools/crash_report.py")"#,
        r#"include_bytes!("../tools/crash_report.py")"#,
        r#"include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tools/crash_report.py"))"#,
        r#"root.join("goldsrc-hooks/tools/crash_report.py")"#,
        r#"tools.join("crash_report.py")"#,
        r#"root.join(r"goldsrc-hooks\tools\crash_report.py")"#,
    ] {
        assert_eq!(reads_of(src, &scripts), vec![1], "{src}");
    }
}

#[test]
fn a_comment_a_message_and_a_longer_name_pass() {
    let scripts = ["crash_report.py".to_string()];
    let src = "// include_str!(\"../tools/crash_report.py\")\n\
               \"goldsrc-hooks/tools/crash_report.py shows what led up to it.\"\n\
               assert!(ok, \"run goldsrc-hooks/tools/crash_report.py\");\n\
               let a = 1; // \"tools/crash_report.py\"\n\
               \"test_crash_report.py\"\n";
    assert!(reads_of(src, &scripts).is_empty());
}
