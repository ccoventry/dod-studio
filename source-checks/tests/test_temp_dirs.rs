//! Test code that makes its scratch folders with `std::env::temp_dir()` and
//! a pid in the name leaves one folder behind per run (#253, fixed by #274's
//! `Scratch` guard, back again in #1595: 465 folders in four days). New test
//! code uses `test_support::Scratch` (or `tempfile::TempDir`), which removes
//! the folder when the test ends, failed test included.
//!
//! This is a ratchet over test code only: lines after a file's first
//! `#[cfg(test)]` (or `#[cfg(all(test, ...))]`), and whole `*_tests.rs` and
//! `tests.rs` files and `tests/` folders
//! (comments and strings blanked). Each file may have at most the
//! `temp_dir()` calls `KNOWN` lists for it, the ones from before this check
//! (most remove their folder themselves); a file whose count drops must lower
//! its entry, so the list only shrinks. Non-test code is not checked: the
//! app's own temp files are not test clutter.
//!
//! It is a ratchet, not a guarantee (#1625): it counts `temp_dir()` calls, not
//! the folders they make, so a helper `fn tmp() -> PathBuf { temp_dir()... }`
//! can gain any number of leaking tests with the count unchanged. And "test
//! code" is everything after a file's first `#[cfg(test)]`, so app code placed
//! after one (`native/src/lib.rs` has some) is counted as test code. A folder
//! made another way (`tempfile`, `std::env::temp_dir` through an alias) is not
//! seen at all.

mod source_tree;

use source_tree::{blank_comments_and_strings, read, relative, rust_files};

/// The `Scratch` guards themselves, which wrap `temp_dir()` on purpose.
const HELPERS: &[&str] = &[
    "hl-demo-auditor/src/test_support.rs",
    "native/src/test_support.rs",
    "studio/src-tauri/src/test_support.rs",
];

/// `(file, temp_dir() calls in its test code)` from before this check.
const KNOWN: &[(&str, usize)] = &[
    ("analysis/src/cache.rs", 1),
    ("dem-patch/src/write_error.rs", 1),
    ("goldsrc-hooks/src/debug.rs", 2),
    ("goldsrc-hooks/src/demo_file.rs", 5),
    ("goldsrc-hooks/src/folder_counts.rs", 1),
    ("goldsrc-hooks/src/hang.rs", 1),
    ("goldsrc-hooks/src/old_protocol.rs", 1),
    ("hl-demo-auditor/src/archive/rar.rs", 1),
    ("hl-demo-auditor/src/archive/sevenz.rs", 1),
    ("hl-demo-auditor/src/archive.rs", 1),
    ("hl-demo-auditor/src/key_cache.rs", 1),
    ("hl-demo-auditor/src/lib_tests.rs", 7),
    ("hl-demo-auditor/src/repair.rs", 1),
    ("native/src/demo_bar_res.rs", 1),
    ("native/src/demo_maps_scan.rs", 1),
    ("native/src/demo_split_status.rs", 1),
    ("native/src/demo_split_tests.rs", 3),
    ("native/src/hlcr/render_locate.rs", 1),
    ("native/src/hlcr/take_delete.rs", 1),
    ("native/src/hlcr/take_frames.rs", 1),
    ("native/src/lib.rs", 2),
    ("native/src/obs/encoder.rs", 1),
    ("native/src/obs/provision.rs", 1),
    ("native/src/patch/scanner.rs", 1),
    ("native/src/player_index.rs", 1),
    ("native/src/preview_in_place.rs", 1),
    ("native/src/shared/paths_appdata_migration_tests.rs", 1),
    ("native/src/shared/release_history.rs", 1),
    ("native/src/sys/analysis_server.rs", 2),
    ("native/src/sys/cloud_file.rs", 1),
    ("native/src/sys/disk.rs", 1),
    ("native/src/sys/folder_walk.rs", 2),
    ("native/src/sys/junction.rs", 1),
    ("native/src/sys/launcher.rs", 1),
    ("native/src/sys/recycle_bin.rs", 1),
    ("native/src/utils/demo_hasher.rs", 2),
    ("native/tests/combine_exit.rs", 1),
    ("native/tests/map_builds_exit.rs", 2),
    ("studio/src-tauri/src/audit_manager_tests.rs", 2),
    ("studio/src-tauri/src/capture_history_manager.rs", 1),
    ("studio/src-tauri/src/capture_room_manager_tests.rs", 1),
    ("studio/src-tauri/src/demo_repair_manager.rs", 1),
    ("studio/src-tauri/src/dir_browser.rs", 3),
    ("studio/src-tauri/src/file_replace.rs", 1),
    ("studio/src-tauri/src/pick_paths.rs", 1),
    ("studio/src-tauri/src/protocol47_convert_manager.rs", 2),
    ("studio/src-tauri/src/protocol48_demos.rs", 1),
    ("studio/src-tauri/src/take_cleanup_manager.rs", 1),
    // A path that is never created ("isn't there any more").
    ("studio/src-tauri/src/trimmed_demos.rs", 1),
    ("studio/src-tauri/src/updater_manager.rs", 1),
];

/// How many `temp_dir()` calls the test code of `path` (relative) has.
fn test_code_calls(rel: &str, src: &str) -> usize {
    let code = blank_comments_and_strings(src);
    // A sibling `tests.rs` (`#[cfg(test)] mod tests;` in its parent) is all
    // test code too, with no `#[cfg(test)]` line of its own.
    let whole = rel.ends_with("_tests.rs") || rel.ends_with("/tests.rs") || rel.contains("/tests/");
    let from = if whole {
        0
    } else {
        // `#[cfg(test)]`, `#[cfg(all(test, windows))]` and the like.
        match ["#[cfg(test)]", "#[cfg(all(test"]
            .iter()
            .filter_map(|marker| code.find(marker))
            .min()
        {
            Some(at) => at,
            None => return 0,
        }
    };
    code[from..].matches("temp_dir()").count()
}

#[test]
fn test_code_makes_no_new_temp_dir_scratch_folders() {
    let mut problems = Vec::new();
    let mut current = Vec::new();
    for path in rust_files() {
        let rel = relative(&path);
        if HELPERS.contains(&rel.as_str()) || rel.starts_with("source-checks/") {
            continue;
        }
        let calls = test_code_calls(&rel, &read(&path));
        if calls == 0 {
            continue;
        }
        current.push(format!("    (\"{rel}\", {calls}),"));
        let known = KNOWN
            .iter()
            .find(|(file, _)| *file == rel)
            .map_or(0, |(_, n)| *n);
        if calls > known {
            problems.push(format!(
                "{rel}: {calls} temp_dir() calls in test code, {known} allowed. Use test_support::Scratch, which removes the folder when the test ends (#1595)."
            ));
        } else if calls < known {
            problems.push(format!(
                "{rel}: {calls} temp_dir() calls in test code, KNOWN still says {known}: lower it."
            ));
        }
    }
    for (file, n) in KNOWN {
        if !current
            .iter()
            .any(|line| line.contains(&format!("\"{file}\"")))
            && *n > 0
        {
            problems.push(format!(
                "{file}: no temp_dir() calls in test code any more: remove it from KNOWN."
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "{}\n\nToday's counts, for KNOWN:\n{}",
        problems.join("\n"),
        current.join("\n")
    );
}

#[test]
fn only_test_code_is_counted() {
    let src = "fn app() { std::env::temp_dir(); }\n#[cfg(test)]\nmod tests {\n    // temp_dir() in a comment\n    fn t() { std::env::temp_dir(); }\n}\n";
    assert_eq!(test_code_calls("native/src/x.rs", src), 1);
    assert_eq!(test_code_calls("native/src/x_tests.rs", src), 2);
    assert_eq!(test_code_calls("native/tests/x.rs", src), 2);
    assert_eq!(test_code_calls("native/src/patch/builder/tests.rs", src), 2);
    let windows_only = "fn app() { std::env::temp_dir(); }\n#[cfg(all(test, windows))]\nmod tests { fn t() { std::env::temp_dir(); } }\n";
    assert_eq!(test_code_calls("native/src/z.rs", windows_only), 1);
    assert_eq!(
        test_code_calls("native/src/y.rs", "fn app() { std::env::temp_dir(); }"),
        0
    );
}
