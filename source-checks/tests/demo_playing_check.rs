//! `goldsrc-hooks` asks "is a demo playing" in one place,
//! `engine::playing_demo` (#1932), so a fix to that check lands at every
//! caller at once. A private copy reaches the demo API's `IsPlayingback`
//! through the engine table's `p_demo_api` or the SDK's `is_playingback`
//! slot, so outside the files that own them neither name may appear in
//! non-test code. Test code may build a fake demo API. Reads the sources as
//! text, without comments and strings, so it runs in the fast `Source
//! checks` CI job.

mod source_tree;

use source_tree::{
    blank_comments_and_strings, non_test_lines, read, relative, rust_files, workspace_root,
};

/// The SDK table that declares the slot, and the one function that calls it.
const SLOT_OWNERS: &[&str] = &[
    "goldsrc-hooks/src/engine.rs",
    "goldsrc-hooks/src/engine/sdk.rs",
];

/// The slot owners, plus `demo_scope/fill.rs`, which compares the table's
/// demo API pointer with the one the client's scope code reads (a code
/// pattern check, not a playback check).
const TABLE_READERS: &[&str] = &[
    "goldsrc-hooks/src/engine.rs",
    "goldsrc-hooks/src/engine/sdk.rs",
    "goldsrc-hooks/src/demo_scope/fill.rs",
];

const SLOT: &str = "is_playingback";
const TABLE_FIELD: &str = "p_demo_api";

/// The non-test code of a file under the workspace root: its lines before
/// the first test module, without comments and strings.
fn non_test_code(rel: &str, src: &str) -> String {
    let code = blank_comments_and_strings(src);
    let keep = non_test_lines(&workspace_root().join(rel), src);
    code.lines().take(keep).collect::<Vec<_>>().join("\n")
}

/// The demo API names `rel` uses where it may not: a private copy of the
/// playback check. Only files under `goldsrc-hooks/src/` are judged.
fn copies_in(rel: &str, src: &str) -> Vec<&'static str> {
    if !rel.starts_with("goldsrc-hooks/src/") {
        return Vec::new();
    }
    let code = non_test_code(rel, src);
    let mut found = Vec::new();
    if !SLOT_OWNERS.contains(&rel) && code.contains(SLOT) {
        found.push(SLOT);
    }
    if !TABLE_READERS.contains(&rel) && code.contains(TABLE_FIELD) {
        found.push(TABLE_FIELD);
    }
    found
}

#[test]
fn only_engine_playing_demo_calls_is_playingback() {
    let offenders: Vec<String> = rust_files()
        .iter()
        .filter_map(|path| {
            let rel = relative(path);
            let found = copies_in(&rel, &read(path));
            (!found.is_empty()).then(|| format!("{rel} ({})", found.join(", ")))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "call crate::engine::playing_demo() instead of reaching the demo API in: {}\n\
         (a test's fake demo API belongs inside a #[cfg(test)] module)",
        offenders.join("; ")
    );
}

/// A rename of the slot or the table field, or a move of the files that own
/// them, would leave the scan above finding nothing and passing: the owners
/// must still name what the scan looks for.
#[test]
fn the_owners_still_name_what_the_scan_looks_for() {
    let root = workspace_root();
    for rel in SLOT_OWNERS {
        let code = non_test_code(rel, &read(&root.join(rel)));
        assert!(
            code.contains(SLOT),
            "{rel} no longer names {SLOT}: update this check"
        );
        assert!(
            code.contains(TABLE_FIELD),
            "{rel} no longer names {TABLE_FIELD}: update this check"
        );
    }
    let fill = "goldsrc-hooks/src/demo_scope/fill.rs";
    assert!(
        non_test_code(fill, &read(&root.join(fill))).contains(TABLE_FIELD),
        "{fill} no longer reads {TABLE_FIELD}: take it off TABLE_READERS"
    );
}

#[test]
fn a_copy_outside_engine_is_found() {
    let call = "fn p(e: &E) -> bool { let api = e.p_demo_api; unsafe { ((*api).is_playingback)() } != 0 }\n";
    assert_eq!(
        copies_in("goldsrc-hooks/src/x.rs", call),
        vec![SLOT, TABLE_FIELD]
    );
    assert!(copies_in("goldsrc-hooks/src/engine.rs", call).is_empty());
    // Outside the hook crate nothing is judged.
    assert!(copies_in("native/src/x.rs", call).is_empty());

    // The slot by position, never naming it.
    let by_position = "fn p(e: &E) -> bool { let api = e.p_demo_api as *const F; unsafe { (*api.add(1))() } != 0 }\n";
    assert_eq!(
        copies_in("goldsrc-hooks/src/x.rs", by_position),
        vec![TABLE_FIELD]
    );
    assert!(copies_in("goldsrc-hooks/src/demo_scope/fill.rs", by_position).is_empty());

    // Only in a comment or a string.
    let words =
        "// is_playingback and p_demo_api\nconst S: &str = \"is_playingback p_demo_api\";\n";
    assert!(copies_in("goldsrc-hooks/src/x.rs", words).is_empty());

    // A test's fake demo API after the code is let through; a call before
    // the test module is not, and a whole test file is let through.
    let fake = "#[cfg(test)]\nmod tests {\n    fn fake() -> DemoApiPartial { DemoApiPartial { is_recording: r, is_playingback: p } }\n}\n";
    assert!(copies_in("goldsrc-hooks/src/x.rs", &format!("fn a() {{}}\n{fake}")).is_empty());
    assert_eq!(
        copies_in(
            "goldsrc-hooks/src/x.rs",
            &format!("fn b() {{ (api.is_playingback)(); }}\n{fake}")
        ),
        vec![SLOT]
    );
    assert!(copies_in("goldsrc-hooks/src/x_tests.rs", call).is_empty());
}
