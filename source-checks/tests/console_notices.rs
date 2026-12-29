//! Every console line `goldsrc-hooks` prints on its own starts with
//! `[DoD Studio]`, and a reply to a command the player typed doesn't (the
//! owner's rule, `goldsrc-hooks/README.md`, "Console lines"). The tag is added
//! in one place, `commands::console_notice`, so it can't be forgotten in a
//! line, only in a call: in the files below every console line is a notice,
//! so their shipped code may print only through `console_notice`, or
//! `notice::warn`, which calls it and lists the line on the Problems tab too
//! (#1602). Files that print both notices and replies (`batch.rs`, `review.rs`, a setting's
//! "not applied" next to its usage) keep a named helper for each and are left
//! to review: telling which a line is needs a reader. Every print goes
//! through `commands.rs` either way, which alone calls the engine's
//! `pfn_console_print`. Reads the sources as text, without comments and
//! strings, so it runs in the fast `Source checks` CI job.

mod source_tree;

use source_tree::{non_test_code, read, relative, rust_files, workspace_root};

/// Files whose every console line is a notice the hook gives on its own.
const NOTICE_ONLY: &[&str] = &[
    "goldsrc-hooks/src/connect_guard.rs",
    "goldsrc-hooks/src/demo_damage.rs",
    "goldsrc-hooks/src/demo_list_folders.rs",
    "goldsrc-hooks/src/deathmsg/replace.rs",
    "goldsrc-hooks/src/fast_load.rs",
    "goldsrc-hooks/src/forcehltv_now.rs",
    "goldsrc-hooks/src/old_protocol.rs",
    "goldsrc-hooks/src/pov_map_keys.rs",
    "goldsrc-hooks/src/restart_guard.rs",
    "goldsrc-hooks/src/review_lock.rs",
    "goldsrc-hooks/src/review_lock/console.rs",
    "goldsrc-hooks/src/spec_mode_guard.rs",
    "goldsrc-hooks/src/spectator_bars.rs",
    "goldsrc-hooks/src/studio_panel/panel_toggles.rs",
    "goldsrc-hooks/src/studio_panel/unavailable.rs",
    "goldsrc-hooks/src/voice_menus.rs",
];

/// The file that owns the console: `console_print`, `console_notice` and the
/// one call to the engine's print.
const OWNER: &str = "goldsrc-hooks/src/commands.rs";

const RAW: &str = "console_print(";
/// The two ways to print a notice.
const NOTICES: [&str; 2] = ["console_notice(", "notice::warn("];
const ENGINE_PRINT: &str = "pfn_console_print";

/// What `rel`'s shipped code does that it may not: an untagged print in a
/// notice-only file, or the engine's print called outside [`OWNER`].
fn untagged_in(rel: &str, src: &str) -> Vec<&'static str> {
    if !rel.starts_with("goldsrc-hooks/src/") {
        return Vec::new();
    }
    let code = non_test_code(rel, src);
    let mut found = Vec::new();
    if NOTICE_ONLY.contains(&rel) && code.contains(RAW) {
        found.push(RAW);
    }
    // `engine/sdk.rs` declares the slot; only the owner calls it.
    let calls_engine = code.contains(&format!("{ENGINE_PRINT})("));
    if rel != OWNER && calls_engine {
        found.push(ENGINE_PRINT);
    }
    found
}

#[test]
fn own_notices_go_through_console_notice() {
    let offenders: Vec<String> = rust_files()
        .iter()
        .filter_map(|path| {
            let rel = relative(path);
            let found = untagged_in(&rel, &read(path));
            (!found.is_empty()).then(|| format!("{rel} ({})", found.join(", ")))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "print a notice with crate::commands::console_notice, which tags it [DoD Studio], \
         or a problem with crate::notice::warn, in: {}\n\
         (a reply to a command the player typed goes through console_print; a file with \
         both comes off NOTICE_ONLY)",
        offenders.join("; ")
    );
}

/// A renamed helper or a moved file would leave the scan finding nothing and
/// passing: every listed file still prints a notice, and the owner still
/// holds both helpers and the engine's print.
#[test]
fn the_listed_files_still_print_notices() {
    let root = workspace_root();
    for rel in NOTICE_ONLY {
        let code = non_test_code(rel, &read(&root.join(rel)));
        assert!(
            NOTICES.iter().any(|notice| code.contains(notice)),
            "{rel} no longer calls any of {NOTICES:?}: take it off NOTICE_ONLY"
        );
    }
    let warn = "goldsrc-hooks/src/notice.rs";
    assert!(
        non_test_code(warn, &read(&root.join(warn))).contains("commands::console_notice("),
        "{warn}'s warn no longer prints through console_notice"
    );
    let owner = non_test_code(OWNER, &read(&root.join(OWNER)));
    for name in ["fn console_print(", "fn console_notice(", ENGINE_PRINT] {
        assert!(
            owner.contains(name),
            "{OWNER} no longer holds {name}: update this check"
        );
    }
}

const X: &str = "goldsrc-hooks/src/connect_guard.rs";

#[test]
fn a_raw_print_in_a_notice_only_file_is_found() {
    let src = "fn f() { crate::commands::console_print(&line); }\n";
    assert_eq!(untagged_in(X, src), vec![RAW]);
    let tagged = "fn f() { crate::commands::console_notice(&line); }\n";
    assert!(untagged_in(X, tagged).is_empty());
}

#[test]
fn a_raw_print_elsewhere_is_left_to_review() {
    let src = "fn f() { crate::commands::console_print(&usage()); }\n";
    assert!(untagged_in("goldsrc-hooks/src/decals.rs", src).is_empty());
    assert!(untagged_in("native/src/x.rs", src).is_empty());
}

#[test]
fn the_engine_print_outside_commands_is_found() {
    let src = "fn f(e: &E) { unsafe { (e.pfn_console_print)(text.as_ptr()) }; }\n";
    assert_eq!(
        untagged_in("goldsrc-hooks/src/decals.rs", src),
        vec![ENGINE_PRINT]
    );
    assert!(untagged_in(OWNER, src).is_empty());
    // The SDK's declaration of the slot is no call.
    let field = "pub struct T { pub pfn_console_print: ConsolePrintFn }\n";
    assert!(untagged_in("goldsrc-hooks/src/engine/sdk.rs", field).is_empty());
}

#[test]
fn comments_strings_and_tests_do_not_count() {
    let words = "// console_print(x)\nconst S: &str = \"console_print(\";\n";
    assert!(untagged_in(X, words).is_empty());
    let test = "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn t() { console_print(\"x\"); }\n}\n";
    assert!(untagged_in(X, test).is_empty());
}
