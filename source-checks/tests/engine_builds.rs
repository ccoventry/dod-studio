//! The engine DLL builds Studio calls supported (`native/src/sys/engine_build.rs`,
//! `EngineDll::accepted`) are the ones goldsrc-hooks' build tables accept, DLL
//! by DLL. Every table that names one DLL must hold the same builds, so a
//! build added to some of them and not the rest is caught too; a table this
//! list doesn't know fails the check until it is added to [`HOOK_TABLES`].
//! Reads both as text so it runs in the fast `Source checks` CI job.

// Every `allow` says why it is there (#2034).
#![warn(clippy::allow_attributes_without_reason)]

mod source_tree;

use std::collections::BTreeMap;

use source_tree::{non_test_line_numbers, read, relative, rust_files, workspace_root};

/// Each hook table keyed on a DLL's `time_date_stamp` / `size_of_image`:
/// its file, its const and the DLL it identifies (as Studio names it).
const HOOK_TABLES: &[(&str, &str, &str)] = &[
    ("goldsrc-hooks/src/studio_panel.rs", "BUILDS", "GameUI.dll"),
    (
        "goldsrc-hooks/src/studio_panel/hook/vcr_sync.rs",
        "BUILDS",
        "GameUI.dll",
    ),
    (
        "goldsrc-hooks/src/window_layout.rs",
        "GAMEUI_BUILDS",
        "GameUI.dll",
    ),
    (
        "goldsrc-hooks/src/engine_buttons.rs",
        "GAMEUI_BUILDS",
        "GameUI.dll",
    ),
    (
        "goldsrc-hooks/src/demo_list_folders.rs",
        "GAMEUI_BUILDS",
        "GameUI.dll",
    ),
    (
        "goldsrc-hooks/src/demo_list_folders.rs",
        "FILESYSTEM_BUILDS",
        "FileSystem_Stdio.dll",
    ),
    (
        "goldsrc-hooks/src/window_layout.rs",
        "VGUI2_BUILDS",
        "vgui2.dll",
    ),
    ("goldsrc-hooks/src/window_layout.rs", "HW_BUILDS", "hw.dll"),
    ("goldsrc-hooks/src/map_light/world.rs", "BUILDS", "hw.dll"),
    ("goldsrc-hooks/src/demo_seek.rs", "BUILDS", "DemoPlayer.dll"),
];

/// Studio's `EngineDll` arm for each DLL name.
const STUDIO_ARMS: &[(&str, &str)] = &[
    ("hw.dll", "EngineDll::Hw =>"),
    ("GameUI.dll", "EngineDll::GameUi =>"),
    ("FileSystem_Stdio.dll", "EngineDll::FileSystem =>"),
    ("vgui2.dll", "EngineDll::Vgui2 =>"),
    ("DemoPlayer.dll", "EngineDll::DemoPlayer =>"),
];

type Ids = Vec<(u32, u32)>;

/// Every `time_date_stamp: 0x..` with the `size_of_image: 0x..` after it in
/// `src`, as numbers, sorted. A field's declaration (`time_date_stamp: u32`)
/// is skipped; any other value (a const, an expression) panics, since it
/// would hide a build from this check.
fn identities(src: &str) -> Ids {
    let mut out = Vec::new();
    let mut rest = src;
    while let Some(at) = rest.find("time_date_stamp:") {
        rest = &rest[at + "time_date_stamp:".len()..];
        if is_type(rest) {
            continue;
        }
        let stamp = hex_literal(rest, "time_date_stamp");
        let Some(size_at) = rest.find("size_of_image:") else {
            panic!("a time_date_stamp of {stamp:#x} with no size_of_image after it");
        };
        let size = hex_literal(&rest[size_at + "size_of_image:".len()..], "size_of_image");
        out.push((stamp, size));
    }
    out.sort();
    out.dedup();
    out
}

/// Whether the field's text after its colon is its type, as in a struct.
fn is_type(text: &str) -> bool {
    text.trim_start().starts_with("u32")
}

/// The `0x..` literal `text` starts with (after spaces), underscores allowed.
fn hex_literal(text: &str, field: &str) -> u32 {
    let start = text.trim_start();
    let shown: String = start.chars().take(30).collect();
    let digits = start
        .strip_prefix("0x")
        .unwrap_or_else(|| panic!("{field} is `{shown}`, not a hex literal this check can read"));
    let end = digits
        .find(|c: char| !(c.is_ascii_hexdigit() || c == '_'))
        .unwrap_or(digits.len());
    u32::from_str_radix(&digits[..end].replace('_', ""), 16)
        .unwrap_or_else(|e| panic!("{field} `{shown}`: {e}"))
}

/// The non-test part of a file: the lines `non_test_lines` counts.
fn non_test_text(path: &std::path::Path) -> String {
    let src = read(path);
    let lines: Vec<&str> = src.lines().collect();
    non_test_line_numbers(path, &src)
        .into_iter()
        .map(|at| lines[at])
        .collect::<Vec<_>>()
        .join("\n")
}

/// The text of `const <name>: ... = [ ... ];` in `src`.
fn const_body<'a>(src: &'a str, name: &str, file: &str) -> &'a str {
    let at = src
        .find(&format!("const {name}:"))
        .unwrap_or_else(|| panic!("{file} has no const {name} (HOOK_TABLES is out of date)"));
    let body = &src[at..];
    let end = body
        .find("\n];")
        .or_else(|| body.find("];"))
        .unwrap_or_else(|| panic!("{file}'s {name} doesn't end in `];`"));
    &body[..end]
}

/// The body of `fn accepted`'s arm for one DLL in Studio's engine_build.rs.
fn studio_arm<'a>(accepted: &'a str, arm: &str) -> &'a str {
    let at = accepted
        .find(arm)
        .unwrap_or_else(|| panic!("engine_build.rs's accepted() has no `{arm}`"));
    let body = &accepted[at + arm.len()..];
    let end = body
        .find("],")
        .unwrap_or_else(|| panic!("engine_build.rs's `{arm}` doesn't end in `],`"));
    &body[..end]
}

fn shown(ids: &[(u32, u32)]) -> String {
    ids.iter()
        .map(|(s, z)| format!("{s:#x}/{z:#x}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// One listed hook table's file, const and identities.
type Table = (&'static str, &'static str, Ids);

/// Each listed hook table's identities, by DLL.
fn hook_tables_by_dll() -> BTreeMap<&'static str, Vec<Table>> {
    let root = workspace_root();
    let mut by_dll: BTreeMap<&'static str, Vec<Table>> = BTreeMap::new();
    for &(file, name, dll) in HOOK_TABLES {
        let src = non_test_text(&root.join(file));
        let ids = identities(const_body(&src, name, file));
        assert!(!ids.is_empty(), "{file}'s {name} ({dll}) has no builds");
        by_dll.entry(dll).or_default().push((file, name, ids));
    }
    by_dll
}

#[test]
fn every_hook_table_that_names_a_build_is_listed() {
    for path in rust_files() {
        let file = relative(&path);
        if !file.starts_with("goldsrc-hooks/src/") {
            continue;
        }
        let src = non_test_text(&path);
        let in_tables: Ids = HOOK_TABLES
            .iter()
            .filter(|(f, _, _)| *f == file)
            .flat_map(|&(_, name, _)| identities(const_body(&src, name, &file)))
            .collect();
        let unlisted: Ids = identities(&src)
            .into_iter()
            .filter(|id| !in_tables.contains(id))
            .collect();
        assert!(
            unlisted.is_empty(),
            "{file} names builds [{}] outside the tables source-checks/tests/engine_builds.rs's HOOK_TABLES lists: add its table there, with its DLL",
            shown(&unlisted)
        );
    }
}

#[test]
fn every_hook_table_for_one_dll_accepts_the_same_builds() {
    for (dll, tables) in hook_tables_by_dll() {
        let (first_file, first_name, first) = &tables[0];
        for (file, name, ids) in &tables[1..] {
            assert_eq!(
                ids,
                first,
                "{dll}: {file}'s {name} accepts [{}] but {first_file}'s {first_name} accepts [{}]",
                shown(ids),
                shown(first)
            );
        }
    }
}

#[test]
fn studios_supported_builds_are_the_hooks_dll_by_dll() {
    let engine_build = non_test_text(&workspace_root().join("native/src/sys/engine_build.rs"));
    let start = engine_build
        .find("pub fn accepted(")
        .expect("engine_build.rs has `pub fn accepted(`");
    let accepted = &engine_build[start..];
    let accepted = &accepted[..accepted.find("pub fn accepts(").unwrap_or(accepted.len())];
    let hooks = hook_tables_by_dll();
    assert_eq!(hooks.len(), STUDIO_ARMS.len(), "a DLL without a Studio arm");
    for &(dll, arm) in STUDIO_ARMS {
        let studio = identities(studio_arm(accepted, arm));
        let (file, name, hook) = &hooks[dll][0];
        assert_eq!(
            &studio,
            hook,
            "{dll}: native/src/sys/engine_build.rs accepts [{}] but the hook's {file} {name} accepts [{}]",
            shown(&studio),
            shown(hook)
        );
    }
}

#[test]
fn reads_pairs_on_one_line_or_several() {
    let src = "pub time_date_stamp: u32,\n pub size_of_image: u32,\n\
               B { time_date_stamp: 0x5f3d_8dcc, size_of_image: 0x0125_9000 },\n\
               B {\n    time_date_stamp: 0x6704_99b2,\n    size_of_image: 0xdf000,\n}";
    assert_eq!(
        identities(src),
        [(0x5f3d_8dcc, 0x0125_9000), (0x6704_99b2, 0xd_f000)]
    );
}

#[test]
#[should_panic(expected = "not a hex literal")]
fn a_stamp_this_check_cannot_read_fails_loudly() {
    identities("B { time_date_stamp: PRE_STAMP, size_of_image: 0x1000 }");
}
