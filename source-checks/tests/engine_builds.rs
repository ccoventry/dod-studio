//! The engine DLL builds Studio calls supported (`native/src/sys/engine_build.rs`,
//! `EngineDll::accepted`) are the ones goldsrc-hooks' `BUILDS` tables accept:
//! every `time_date_stamp` / `size_of_image` pair in the hook's non-test
//! source. A build added to the hook and not to Studio would be warned about
//! as unsupported; one in Studio and not the hook would lose its warning.
//! Reads both as text so it runs in the fast `Source checks` CI job.

mod source_tree;

use source_tree::{non_test_lines, read, relative, rust_files, workspace_root};

/// Every `time_date_stamp: 0x..` with the `size_of_image: 0x..` after it in
/// `src`, as numbers. A field's declaration (`time_date_stamp: u32`) is no
/// pair.
fn identities(src: &str) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut rest = src;
    while let Some(at) = rest.find("time_date_stamp:") {
        rest = &rest[at + "time_date_stamp:".len()..];
        let Some(stamp) = hex_literal(rest) else {
            continue;
        };
        let Some(size_at) = rest.find("size_of_image:") else {
            break;
        };
        let after = &rest[size_at + "size_of_image:".len()..];
        let size = hex_literal(after).unwrap_or_else(|| {
            panic!("a time_date_stamp of {stamp:#x} with no hex size_of_image after it")
        });
        out.push((stamp, size));
    }
    out
}

/// The `0x..` literal `text` starts with (after spaces), underscores allowed.
fn hex_literal(text: &str) -> Option<u32> {
    let digits = text.trim_start().strip_prefix("0x")?;
    let end = digits
        .find(|c: char| !(c.is_ascii_hexdigit() || c == '_'))
        .unwrap_or(digits.len());
    u32::from_str_radix(&digits[..end].replace('_', ""), 16).ok()
}

/// The non-test part of a file: `non_test_lines`' count of its lines.
fn non_test_text(path: &std::path::Path) -> String {
    let src = read(path);
    let lines = non_test_lines(path, &src);
    src.lines().take(lines).collect::<Vec<_>>().join("\n")
}

fn sorted(mut ids: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
    ids.sort();
    ids.dedup();
    ids
}

#[test]
fn studios_supported_builds_are_the_hooks() {
    let hooks = sorted(
        rust_files()
            .iter()
            .filter(|p| relative(p).starts_with("goldsrc-hooks/src/"))
            .flat_map(|p| identities(&non_test_text(p)))
            .collect(),
    );
    let studio = sorted(identities(&non_test_text(
        &workspace_root().join("native/src/sys/engine_build.rs"),
    )));
    // Five DLLs on two builds at the least.
    assert!(hooks.len() >= 10, "found only {hooks:x?} in goldsrc-hooks");
    let fmt = |ids: &[(u32, u32)]| {
        ids.iter()
            .map(|(s, z)| format!("{s:#x}/{z:#x}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let missing: Vec<_> = hooks
        .iter()
        .copied()
        .filter(|id| !studio.contains(id))
        .collect();
    let extra: Vec<_> = studio
        .iter()
        .copied()
        .filter(|id| !hooks.contains(id))
        .collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "native/src/sys/engine_build.rs's EngineDll::accepted must list exactly the builds the hook accepts. \
         In the hook, not Studio: [{}]. In Studio, not the hook: [{}].",
        fmt(&missing),
        fmt(&extra)
    );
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
