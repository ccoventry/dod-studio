//! A `fn` in a `#[cfg(test)] mod` that nothing calls and that has no `#[test]`
//! is a test that silently stopped running. Resolving a merge conflict by
//! keeping both sides of a block whose `#[test]` line was shared context does
//! exactly that (CLAUDE.md, #743); this test fails with the list instead.
//!
//! The heuristic, per workspace `.rs` file (comments and string contents are
//! blanked first):
//!
//! 1. Test modules are `#[cfg(test)] mod name { .. }` blocks and the files of
//!    `#[cfg(test)] mod name;` (`name.rs` or `name/mod.rs` beside the file, or
//!    under `<stem>/` for a file that is not `mod.rs`/`lib.rs`/`main.rs`), or
//!    the file a `#[path = "x_tests.rs"]` on the declaration names, resolved
//!    beside the declaring file (read from the un-blanked source: string
//!    contents are blanked).
//! 2. Candidates are `fn`s whose enclosing blocks are all `mod` blocks: methods
//!    of an `impl` or `trait`, `extern` blocks, nested `fn`s and macro bodies
//!    are skipped.
//! 3. A candidate passes if an attribute marks it as a test (`#[test]`,
//!    `#[tokio::test]`, `#[rstest]`, `#[test_case(..)]`, `#[x_test]`).
//! 4. Otherwise it passes if its name appears again anywhere else in the same
//!    test module (a helper some test calls), or, for a `pub` fn, anywhere else
//!    in its file or in another workspace file (a shared helper).
//! 5. Anything left is reported as `file:line: fn name`.
//!
//! What it can miss: an un-attributed test whose name is also used elsewhere in
//! its module, or (when `pub`) anywhere in the workspace. Zero false positives
//! on today's tree is the bar; widen the heuristic only with that kept.
//!
//! A second check: every `#[ignore]` gives its reason, `#[ignore = "needs
//! ..."]` (#2159). An ignored test never runs in CI, so the reason is what
//! tells the weekly run of every ignored test (`docs/housekeeping.md` section
//! 8), and the next reader, what it needs. A bare `#[ignore]`, one that
//! `cfg_attr` adds anywhere in its list, or an empty reason fails, with the
//! place.

mod source_tree;

use source_tree::{blank_comments_and_strings, read, relative, rust_files};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq)]
struct Finding {
    line: usize,
    name: String,
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// How many times `word` appears in `text` as a whole identifier.
fn word_count(text: &str, word: &str) -> usize {
    let mut count = 0;
    let mut from = 0;
    while let Some(p) = text[from..].find(word) {
        let start = from + p;
        let end = start + word.len();
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        if !before.is_some_and(is_ident) && !after.is_some_and(is_ident) {
            count += 1;
        }
        from = end;
    }
    count
}

/// Index just past the `}` matching the `{` at `open` in `text`.
fn matching_brace(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in text[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i + 1);
                }
            }
            _ => {}
        }
    }
    None
}

fn skip_ws(text: &str, mut i: usize) -> usize {
    while text[i..].starts_with(|c: char| c.is_whitespace()) {
        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }
    i
}

/// What follows a `#[cfg(test)]` at `after`: `mod name {` gives the block's
/// span, `mod name;` gives the name for the external file and the offset of
/// its `#[path = ".."]` attribute below the cfg, if it has one.
enum TestMod {
    Inline(usize, usize),
    External(String, Option<usize>),
}

/// A `mod name;` file to read: by name, or by the `#[path]` on its declaration.
#[derive(Debug, PartialEq)]
struct ExternalMod {
    name: String,
    /// The `#[path = ".."]` value, relative to the declaring file's folder.
    path: Option<String>,
}

/// The value of the `#[path = "x.rs"]` that starts at byte `off` of the
/// blanked `text`, read from the un-blanked `raw` (same characters, strings
/// not blanked). The attribute may span lines.
fn raw_path_value(raw: &str, text: &str, off: usize) -> Option<String> {
    let char_idx = text[..off].chars().count();
    let (byte, _) = raw.char_indices().nth(char_idx)?;
    let rest = &raw[byte..];
    let open = rest.find('"')? + 1;
    let len = rest[open..].find('"')?;
    Some(rest[open..open + len].to_string())
}

/// Byte offsets of the attributes written directly above `at`, nearest first.
fn attrs_above(text: &str, at: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut end = at;
    loop {
        let head = text[..end].trim_end();
        if !head.ends_with(']') {
            return out;
        }
        let mut depth = 0usize;
        let mut open = None;
        for (i, c) in head.char_indices().rev() {
            match c {
                ']' => depth += 1,
                '[' => {
                    depth -= 1;
                    if depth == 0 {
                        open = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        match open {
            Some(i) if text[..i].ends_with('#') => {
                end = i - 1;
                out.push(end);
            }
            _ => return out,
        }
    }
}

/// Whether the attribute starting at `at` is `#[path = ..]`.
fn is_path_attr(text: &str, at: usize) -> bool {
    text[at..]
        .strip_prefix("#[path")
        .is_some_and(|r| !r.starts_with(is_ident))
}

/// The end (past the `]`) of the `#[cfg(..)]` at `at` when it makes the item
/// test-only: `cfg(test)` or `cfg(all(test, ..))` without a `not`.
fn test_cfg_end(text: &str, at: usize) -> Option<usize> {
    let close = text[at..].find(']')? + at + 1;
    let compact: String = text[at..close]
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let inner = compact.strip_prefix("#[cfg(")?.strip_suffix(")]")?;
    let test_only = inner == "test"
        || inner
            .strip_prefix("all(")
            .and_then(|r| r.strip_suffix(')'))
            .is_some_and(|list| {
                !list.contains("not(") && list.split(',').any(|item| item == "test")
            });
    test_only.then_some(close)
}

fn test_mod_after(text: &str, after: usize) -> Option<TestMod> {
    let mut i = skip_ws(text, after);
    let mut path_at = None;
    // Further attributes between the `#[cfg(..)]` and `mod`.
    while text[i..].starts_with("#[") {
        if is_path_attr(text, i) {
            path_at = Some(i);
        }
        let close = text[i..].find(']')? + i;
        i = skip_ws(text, close + 1);
    }
    for vis in ["pub(crate)", "pub(super)", "pub"] {
        if text[i..].starts_with(vis) {
            i = skip_ws(text, i + vis.len());
            break;
        }
    }
    if !text[i..].starts_with("mod ") {
        return None;
    }
    i = skip_ws(text, i + 3);
    let name_end = text[i..].find(|c: char| !is_ident(c))? + i;
    let name = text[i..name_end].to_string();
    let j = skip_ws(text, name_end);
    match text[j..].chars().next()? {
        '{' => Some(TestMod::Inline(j + 1, matching_brace(text, j)? - 1)),
        ';' => Some(TestMod::External(name, path_at)),
        _ => None,
    }
}

/// The text of every test module inside one file, with the offset it starts
/// at, plus the names of `#[cfg(test)] mod name;` files to read separately.
fn test_modules(text: &str, raw: &str) -> (Vec<(usize, usize)>, Vec<ExternalMod>) {
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut external = Vec::new();
    let mut from = 0;
    while let Some(p) = text[from..].find("#[cfg(") {
        let at = from + p;
        from = at + "#[cfg(".len();
        let Some(end) = test_cfg_end(text, at) else {
            continue;
        };
        // A `#[path]` anywhere in the attribute block above the `#[cfg]`.
        let above = attrs_above(text, at)
            .into_iter()
            .find(|&a| is_path_attr(text, a));
        match test_mod_after(text, end) {
            Some(TestMod::Inline(s, e)) => {
                if !spans.iter().any(|&(a, b)| a <= s && e <= b) {
                    spans.push((s, e));
                }
            }
            Some(TestMod::External(name, below)) => {
                let path = below.or(above).and_then(|a| raw_path_value(raw, text, a));
                external.push(ExternalMod { name, path });
            }
            None => {}
        }
    }
    (spans, external)
}

#[derive(PartialEq, Clone, Copy)]
enum Block {
    Mod,
    Other,
}

struct Candidate {
    name: String,
    offset: usize,
    is_pub: bool,
    is_test: bool,
}

fn is_test_attr(attr: &str) -> bool {
    let path = attr
        .trim()
        .split(|c: char| c == '(' || c == '=' || c.is_whitespace())
        .next()
        .unwrap_or("");
    let last = path.rsplit("::").next().unwrap_or("");
    matches!(last, "test" | "rstest" | "test_case") || last.ends_with("_test")
}

/// Splits a header (the text since the last `{`, `}` or `;`) into its
/// attributes and the item text after them.
fn split_attrs(header: &str) -> (Vec<String>, String) {
    let mut attrs = Vec::new();
    let mut rest = String::new();
    let chars: Vec<char> = header.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '#' && chars.get(i + 1) == Some(&'[') {
            let mut depth = 0;
            let start = i + 2;
            while i < chars.len() {
                match chars[i] {
                    '[' => depth += 1,
                    ']' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            attrs.push(chars[start..i.min(chars.len())].iter().collect());
            i += 1;
        } else {
            rest.push(chars[i]);
            i += 1;
        }
    }
    (attrs, rest)
}

/// Keyword and name of an item header: `pub(crate) unsafe fn foo<T>(` is
/// ("fn", Some("foo")).
fn item_kind(item: &str) -> (String, Option<String>, bool) {
    const QUALIFIERS: [&str; 11] = [
        "pub", "crate", "super", "self", "in", "unsafe", "async", "const", "extern", "default",
        "safe",
    ];
    let words: Vec<&str> = item
        .split(|c: char| !is_ident(c))
        .filter(|w| !w.is_empty())
        .collect();
    let is_pub = words.first() == Some(&"pub");
    let mut it = words.iter().filter(|w| !QUALIFIERS.contains(w));
    let keyword = it.next().map_or(String::new(), |w| w.to_string());
    let name = it.next().map(|w| w.to_string());
    (keyword, name, is_pub)
}

/// The `fn`s of one module's text (offsets relative to it) that sit directly
/// in the module or in nested `mod` blocks.
fn candidates(module: &str) -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut stack: Vec<Block> = Vec::new();
    let mut header_start = 0;
    for (i, c) in module.char_indices() {
        match c {
            '{' => {
                let header = &module[header_start..i];
                let (attrs, item) = split_attrs(header);
                let (keyword, name, is_pub) = item_kind(&item);
                let direct = stack.iter().all(|b| *b == Block::Mod);
                if keyword == "fn"
                    && direct
                    && let Some(name) = name
                {
                    out.push(Candidate {
                        name,
                        offset: header_start + header.len() - header.trim_start().len(),
                        is_pub,
                        is_test: attrs.iter().any(|a| is_test_attr(a)),
                    });
                }
                stack.push(if keyword == "mod" {
                    Block::Mod
                } else {
                    Block::Other
                });
                header_start = i + 1;
            }
            '}' => {
                stack.pop();
                header_start = i + 1;
            }
            ';' => header_start = i + 1,
            _ => {}
        }
    }
    out
}

/// Findings for one test module. `elsewhere` answers whether a name occurs in
/// another workspace file.
fn untested_fns(
    module: &str,
    line_of: impl Fn(usize) -> usize,
    elsewhere: impl Fn(&str) -> bool,
) -> Vec<Finding> {
    candidates(module)
        .into_iter()
        .filter(|c| !c.is_test)
        // The definition itself is one occurrence.
        .filter(|c| word_count(module, &c.name) <= 1)
        .filter(|c| !(c.is_pub && elsewhere(&c.name)))
        .map(|c| Finding {
            line: line_of(c.offset),
            name: c.name,
        })
        .collect()
}

/// `path` with `.` and `..` folded away, without touching the disk.
fn normalized(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir if out.file_name().is_some() => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn external_module_files(file: &Path, module: &ExternalMod) -> Vec<PathBuf> {
    let dir = file.parent().unwrap_or(Path::new("."));
    if let Some(path) = &module.path {
        return vec![normalized(&dir.join(path))];
    }
    let name = &module.name;
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let base = if matches!(stem, "mod" | "lib" | "main") {
        dir.to_path_buf()
    } else {
        dir.join(stem)
    };
    vec![
        base.join(format!("{name}.rs")),
        base.join(name).join("mod.rs"),
    ]
}

/// The 1-based lines of `raw` (a file's text) where an `#[ignore]` gives no
/// reason: a bare `#[ignore]`, `#[cfg_attr(.., ignore)]`, or `#[ignore = ""]`.
/// Attributes are read from the blanked text, so one in a comment or string
/// doesn't count.
fn ignores_without_a_reason(raw: &str) -> Vec<usize> {
    let text = blank_comments_and_strings(raw);
    let mut lines = Vec::new();
    let mut from = 0;
    while let Some(p) = text[from..].find("#[") {
        let at = from + p;
        from = at + 2;
        let Some(end) = text[at..].find(']').map(|e| at + e + 1) else {
            break;
        };
        let attr: String = text[at..end].split_whitespace().collect();
        let bare = attr == "#[ignore]" || cfg_attr_adds_a_bare_ignore(&attr);
        // Blanking empties every string, so the reason is read from `raw`.
        let empty = attr.starts_with("#[ignore=")
            && raw_span(raw, &text, at, end)
                .split('"')
                .nth(1)
                .is_some_and(|reason| reason.trim().is_empty());
        if bare || empty {
            lines.push(text[..at].matches('\n').count() + 1);
        }
    }
    lines
}

/// True when `attr` (an attribute with its whitespace removed) is a
/// `#[cfg_attr(predicate, ...)]` with a bare `ignore` anywhere in its list,
/// not only last: `#[cfg_attr(windows, ignore, should_panic)]` ignores the
/// test as surely as `#[cfg_attr(windows, ignore)]` (#2200's review).
fn cfg_attr_adds_a_bare_ignore(attr: &str) -> bool {
    let Some(list) = attr
        .strip_prefix("#[cfg_attr(")
        .and_then(|rest| rest.strip_suffix(")]"))
    else {
        return false;
    };
    let mut depth = 0usize;
    let mut args = Vec::new();
    let mut start = 0;
    for (i, c) in list.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                args.push(&list[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    args.push(&list[start..]);
    // The first argument is the predicate, never an attribute.
    args.iter().skip(1).any(|arg| *arg == "ignore")
}

/// The text of `raw` at the byte span `from..to` of its blanked copy `text`.
/// Blanking replaces characters one for one, so the spans match by
/// character, not by byte (a blanked `é` is one byte shorter).
fn raw_span<'a>(raw: &'a str, text: &str, from: usize, to: usize) -> &'a str {
    let skip = text[..from].chars().count();
    let take = text[from..to].chars().count();
    let start = raw.char_indices().nth(skip).map_or(raw.len(), |(b, _)| b);
    let end = raw[start..]
        .char_indices()
        .nth(take)
        .map_or(raw.len(), |(b, _)| start + b);
    &raw[start..end]
}

#[test]
fn every_ignore_gives_its_reason() {
    let mut findings = Vec::new();
    for file in rust_files() {
        for line in ignores_without_a_reason(&read(&file)) {
            findings.push(format!("{}:{line}", relative(&file)));
        }
    }
    assert!(
        findings.is_empty(),
        "#[ignore] with no reason: write what the test needs, #[ignore = \"needs ...\"] \
         (the demo and its variable, or why it only runs by hand), #2159:\n{}",
        findings.join("\n")
    );
}

#[test]
fn flags_a_bare_ignore_and_passes_one_with_its_reason() {
    let src = [
        "#[test]",
        "#[ignore]",
        "fn a() {}",
        "#[test]",
        "#[ignore = \"needs a demo: DOD_ANALYSIS_DEMOS\"]",
        "fn b() {}",
        "#[test]",
        "#[cfg_attr(windows, ignore)]",
        "fn c() {}",
        "#[test]",
        "#[ignore = \" \"]",
        "fn d() {}",
        "// é in a comment before the next one shifts no span",
        "// #[ignore] in a comment, and \"#[ignore]\" in a string",
        "#[cfg_attr(windows, ignore = \"needs the WMI service\")]",
        "fn e() {}",
        "#[ignore = \"\"]",
        "fn f() {}",
        "#[cfg_attr(windows, ignore, allow(dead_code))]",
        "fn g() {}",
        "#[cfg_attr(windows, ignore, should_panic)]",
        "fn h() {}",
        "#[cfg_attr(all(windows, not(miri)), should_panic, ignore = \"needs the WMI service\")]",
        "fn i() {}",
        "#[cfg_attr(windows, allow(dead_code))]",
        "fn j() {}",
    ]
    .join("\n");
    assert_eq!(ignores_without_a_reason(&src), vec![2, 8, 11, 17, 19, 21]);
}

#[test]
fn every_fn_in_a_test_module_is_a_test_or_is_used() {
    let files = rust_files();
    let raw: HashMap<PathBuf, String> = files.iter().map(|p| (p.clone(), read(p))).collect();
    let blanked: HashMap<PathBuf, String> = raw
        .iter()
        .map(|(p, t)| (p.clone(), blank_comments_and_strings(t)))
        .collect();

    let mut findings = Vec::new();
    for file in &files {
        let text = &blanked[file];
        let (spans, external) = test_modules(text, &raw[file]);
        let elsewhere = |name: &str| {
            word_count(text, name) > 1
                || blanked
                    .iter()
                    .any(|(p, t)| p != file && word_count(t, name) > 0)
        };
        for (start, end) in spans {
            let module = &text[start..end];
            let line_of = |off: usize| text[..start + off].matches('\n').count() + 1;
            for f in untested_fns(module, line_of, elsewhere) {
                findings.push(format!("{}:{}: fn {}", relative(file), f.line, f.name));
            }
        }
        for module in external {
            let Some(path) = external_module_files(file, &module)
                .into_iter()
                .find(|p| blanked.contains_key(p))
            else {
                findings.push(format!(
                    "{}: test module file not found: mod {} (looked for {})",
                    relative(file),
                    module.name,
                    external_module_files(file, &module)
                        .iter()
                        .map(|p| relative(p))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
                continue;
            };
            let module = &blanked[&path];
            let line_of = |off: usize| module[..off].matches('\n').count() + 1;
            let elsewhere = |n: &str| {
                blanked
                    .iter()
                    .any(|(p, t)| *p != path && word_count(t, n) > 0)
            };
            for f in untested_fns(module, line_of, elsewhere) {
                findings.push(format!("{}:{}: fn {}", relative(&path), f.line, f.name));
            }
        }
    }
    findings.sort();
    findings.dedup();
    assert!(
        findings.is_empty(),
        "fn(s) in a #[cfg(test)] module with no #[test] that nothing calls (a lost #[test] attribute? \
         add it, or delete the fn):\n{}",
        findings.join("\n")
    );
}

#[test]
fn flags_a_fn_that_lost_its_test_attribute() {
    let src = blank_comments_and_strings(
        r#"
        use super::*;
        fn helper() -> i32 { 1 }
        #[test]
        fn kept() { assert_eq!(helper(), 1); }
        fn lost() { assert!(true); }
        #[tokio::test]
        async fn also_kept() {}
        struct S;
        impl S { fn method(&self) {} }
        fn outer() { fn inner() {} }
        mod nested { fn lost_in_nested() {} }
        "#,
    );
    let found: Vec<String> = untested_fns(&src, |_| 0, |_| false)
        .into_iter()
        .map(|f| f.name)
        .collect();
    assert_eq!(found, vec!["lost", "outer", "lost_in_nested"]);
}

#[test]
fn finds_inline_and_external_test_modules() {
    let raw = "fn real() {}\n#[cfg(test)]\nmod tests { #[test] fn t() {} }\n#[cfg(test)]\nmod more;\n\
        #[cfg(test)]\n#[path = \"x_tests.rs\"]\nmod below;\n\
        #[path = \"y_tests.rs\"]\n#[cfg(test)]\nmod above;\n\
        #[path = \"../z_tests.rs\"]\n#[allow(dead_code)]\n#[cfg(test)]\nmod far;\n\
        #[cfg(test)]\n#[path =\n  \"w_tests.rs\"]\nmod split;\n\
        #[cfg(all(test, windows))]\nmod gated;\n#[cfg(not(test))]\nmod prod;\n";
    let (spans, external) = test_modules(&blank_comments_and_strings(raw), raw);
    assert_eq!(spans.len(), 1);
    let ext = |name: &str, path: Option<&str>| ExternalMod {
        name: name.to_string(),
        path: path.map(str::to_string),
    };
    assert_eq!(
        external,
        vec![
            ext("more", None),
            ext("below", Some("x_tests.rs")),
            ext("above", Some("y_tests.rs")),
            ext("far", Some("../z_tests.rs")),
            ext("split", Some("w_tests.rs")),
            ext("gated", None)
        ]
    );
}

#[test]
fn a_path_module_resolves_beside_the_declaring_file() {
    let module = ExternalMod {
        name: "tests".to_string(),
        path: Some("cfg_scan_tests.rs".to_string()),
    };
    assert_eq!(
        external_module_files(Path::new("native/src/game_config/cfg_scan.rs"), &module),
        vec![PathBuf::from("native/src/game_config/cfg_scan_tests.rs")]
    );
    let up = ExternalMod {
        name: "tests".to_string(),
        path: Some("../x/./t.rs".to_string()),
    };
    assert_eq!(
        external_module_files(Path::new("native/src/a/b.rs"), &up),
        vec![PathBuf::from("native/src/x/t.rs")]
    );
}

#[test]
fn ignores_braces_and_fn_words_in_strings_and_comments() {
    let src = blank_comments_and_strings(
        "#[test] fn a() { let s = \"} fn ghost() {\"; // fn ghost2() {\n }\n#[test] fn b() {}",
    );
    assert!(untested_fns(&src, |_| 0, |_| false).is_empty());
}
