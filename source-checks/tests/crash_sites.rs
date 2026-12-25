//! The crash sites DoD Studio knows (`native/src/crash_maps.rs`'s
//! `KNOWN_CRASHES`) are the ones `goldsrc-hooks/tools/crash_report.py` knows; a
//! site known to one and not the other is how the two drift apart. Reads both
//! files as text so it runs in the fast `Source checks` CI job. So are the lists
//! that decide how a report's crash is grouped (`problem_report/crash_site.rs`).

mod source_tree;

use source_tree::{read, workspace_root};

#[test]
fn the_known_sites_match_crash_report_py() {
    let root = workspace_root();
    let script = read(&root.join("goldsrc-hooks/tools/crash_report.py"));
    let known = &script[script.find("KNOWN = {").unwrap()..];
    let known = &known[..known.find("\n}").unwrap()];
    let mut theirs: Vec<&str> = known
        .lines()
        .filter_map(|l| l.trim().strip_prefix('"'))
        .filter_map(|l| l.split('"').next())
        .filter(|s| s.contains(".dll+0x"))
        .collect();
    theirs.sort();

    // A site is the first string of a `KNOWN_CRASHES` entry: a line holding
    // only `"module.dll+0x..."` and a comma.
    let rust = read(&root.join("native/src/crash_maps.rs"));
    let table = &rust[rust.find("pub const KNOWN_CRASHES").unwrap()..];
    let table = &table[..table.find("\n];").unwrap()];
    let mut ours: Vec<&str> = table
        .lines()
        .filter_map(|l| l.trim().strip_prefix('"')?.strip_suffix("\","))
        .filter(|s| s.contains(".dll+0x") && !s.contains(' '))
        .collect();
    ours.sort();
    assert!(!ours.is_empty(), "found no sites in crash_maps.rs");
    assert_eq!(ours, theirs);
}

/// The quoted strings, or the `0x` numbers without their `_`, between `start`
/// and `end` in `text`, sorted.
fn listed(text: &str, start: &str, end: &str, is_number: bool) -> Vec<String> {
    let list = text
        .split_once(start)
        .and_then(|(_, rest)| rest.split_once(end))
        .map_or("", |(list, _)| list);
    let mut found: Vec<String> = if is_number {
        list.replace('_', "")
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|word| word.starts_with("0x"))
            .map(str::to_string)
            .collect()
    } else {
        list.split('"')
            .skip(1)
            .step_by(2)
            .map(str::to_string)
            .collect()
    };
    found.sort();
    assert!(!found.is_empty(), "found nothing after {start}");
    found
}

#[test]
fn a_reports_crash_is_grouped_as_crash_report_py_groups_it() {
    let root = workspace_root();
    let script = read(&root.join("goldsrc-hooks/tools/crash_report.py"));
    let rust = read(&root.join("native/src/problem_report/crash_site.rs"));
    assert_eq!(
        listed(&rust, "const SYSTEM_MODULES: [&str; 16] = [", "];", false),
        listed(&script, "SYSTEM_MODULES = {", "}", false)
    );
    assert_eq!(
        listed(&rust, "const DPRINTF_BUFFERS: [u32; 3] = [", "];", true),
        listed(&script, "DPRINTF_BUFFERS = {", "}", true)
    );
    for (ours, theirs) in [
        (
            "DPRINTF_BUFFER_BYTES: u32 = 0x2000;",
            "DPRINTF_BUFFER_BYTES = 0x2000",
        ),
        ("SMALL_ADDRESS: u64 = 0x1_0000;", "SMALL_ADDRESS = 0x10000"),
    ] {
        assert!(rust.contains(ours), "{ours}");
        assert!(script.contains(theirs), "{theirs}");
    }
}
