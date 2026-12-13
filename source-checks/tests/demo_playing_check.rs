//! `goldsrc-hooks` asks "is a demo playing" in one place,
//! `engine::playing_demo` (#1932), so a fix to that check lands at every
//! caller at once. A private copy reaches the demo API's `IsPlayingback`
//! through the engine table's `p_demo_api` or the SDK's `is_playingback`
//! slot, so outside the files that own them neither name may appear in
//! non-test code. Test code may build a fake demo API. Reads the sources as
//! text, without comments and strings, so it runs in the fast `Source
//! checks` CI job.

mod source_tree;

use source_tree::{blank_comments_and_strings, read, relative, rust_files, workspace_root};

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

/// Where test code may live, as the failure message tells an author.
const TEST_PLACES: &str = "a module under a top-level #[cfg(test)] (any visibility, inline or \
                           its own file), or a tests.rs / *_tests.rs file";

/// Whether `rel` is a test file as a whole: `tests.rs`, `*_tests.rs`, or
/// anything under a `tests/` folder.
fn is_test_file(rel: &str) -> bool {
    let file = rel.rsplit('/').next().unwrap_or(rel);
    file == "tests.rs" || file.ends_with("_tests.rs") || rel.contains("/tests/")
}

/// Whether `line` declares a module, with or without a visibility:
/// `mod x;`, `pub(crate) mod x {`.
fn declares_mod(line: &str) -> bool {
    let rest = match line.strip_prefix("pub") {
        Some(after) => match after.strip_prefix('(') {
            Some(inner) => inner.split_once(')').map_or("", |(_, r)| r),
            None => after,
        },
        None => line,
    };
    rest.trim_start().starts_with("mod ")
}

/// `code` (comments and strings already blanked) without its test modules:
/// under a top-level `#[cfg(test)]`, a `mod x;` drops only its own lines
/// and an inline `mod x {` drops through its closing `}` at column 0.
/// Everything after a test module is still kept, wherever the module sits.
fn without_test_modules(code: &str) -> String {
    let lines: Vec<&str> = code.lines().collect();
    let mut kept = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        if lines[at].trim_end() == "#[cfg(test)]" {
            // Attributes between the cfg and the item (`#[path = ...]`).
            let item = (at + 1..lines.len()).find(|&i| !lines[i].starts_with("#["));
            if let Some(item) = item.filter(|&i| declares_mod(lines[i])) {
                at = if lines[item].trim_end().ends_with(';') {
                    item + 1
                } else {
                    (item + 1..lines.len())
                        .find(|&i| lines[i].trim_end() == "}")
                        .map_or(lines.len(), |close| close + 1)
                };
                continue;
            }
        }
        kept.push(lines[at]);
        at += 1;
    }
    kept.join("\n")
}

/// The non-test code of a file: nothing for a test file, else the file
/// without its test modules, comments and strings.
fn non_test_code(rel: &str, src: &str) -> String {
    if is_test_file(rel) {
        return String::new();
    }
    without_test_modules(&blank_comments_and_strings(src))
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
fn only_engine_reaches_the_demo_api() {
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
         (a test's fake demo API goes in {TEST_PLACES})",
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

const CALL: &str =
    "fn p(e: &E) -> bool { let api = e.p_demo_api; unsafe { ((*api).is_playingback)() } != 0 }\n";
const FAKE: &str =
    "    fn fake() -> DemoApiPartial { DemoApiPartial { is_recording: r, is_playingback: p } }\n";
const X: &str = "goldsrc-hooks/src/x.rs";

#[test]
fn a_copy_that_names_the_slot_is_found() {
    assert_eq!(copies_in(X, CALL), vec![SLOT, TABLE_FIELD]);
}

#[test]
fn the_owners_and_other_crates_are_not_judged() {
    assert!(copies_in("goldsrc-hooks/src/engine.rs", CALL).is_empty());
    assert!(copies_in("native/src/x.rs", CALL).is_empty());
}

#[test]
fn a_copy_by_position_is_found() {
    let by_position = "fn p(e: &E) -> bool { let api = e.p_demo_api as *const F; unsafe { (*api.add(1))() } != 0 }\n";
    assert_eq!(copies_in(X, by_position), vec![TABLE_FIELD]);
    assert!(copies_in("goldsrc-hooks/src/demo_scope/fill.rs", by_position).is_empty());
}

#[test]
fn comments_and_strings_do_not_count() {
    let words =
        "// is_playingback and p_demo_api\nconst S: &str = \"is_playingback p_demo_api\";\n";
    assert!(copies_in(X, words).is_empty());
}

#[test]
fn a_test_modules_fake_is_let_through() {
    let src = format!("fn a() {{}}\n#[cfg(test)]\nmod tests {{\n{FAKE}}}\n");
    assert!(copies_in(X, &src).is_empty());
}

#[test]
fn a_fake_in_a_pub_crate_test_module_is_let_through() {
    let src = format!("fn a() {{}}\n#[cfg(test)]\npub(crate) mod test_support {{\n{FAKE}}}\n");
    assert!(copies_in(X, &src).is_empty());
}

#[test]
fn a_copy_before_a_test_module_is_found() {
    let src =
        format!("fn b() {{ (api.is_playingback)(); }}\n#[cfg(test)]\nmod tests {{\n{FAKE}}}\n");
    assert_eq!(copies_in(X, &src), vec![SLOT]);
}

#[test]
fn a_copy_after_a_test_module_declaration_is_found() {
    let src = "#[cfg(test)]\nmod x_tests;\nfn p() { (api.is_playingback)(); }\n";
    assert_eq!(copies_in(X, src), vec![SLOT]);
}

#[test]
fn a_copy_after_an_inline_test_module_is_found() {
    let src =
        format!("#[cfg(test)]\nmod tests {{\n{FAKE}}}\nfn p() {{ (api.is_playingback)(); }}\n");
    assert_eq!(copies_in(X, &src), vec![SLOT]);
}

#[test]
fn a_test_file_is_not_judged() {
    assert!(copies_in("goldsrc-hooks/src/x_tests.rs", CALL).is_empty());
    assert!(copies_in("goldsrc-hooks/src/tests.rs", CALL).is_empty());
}
