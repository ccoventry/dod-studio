//! App text picks the singular or the plural word by its count ("1 take",
//! "2 takes"), never "take(s)" (#2302): `native::utils::plural` holds the
//! helper for `native` and Studio's backend, `goldsrc-hooks::plural` the
//! hook's (it builds without `native`). This reads the string literals of
//! every tracked `.rs` file of `native`, `studio/src-tauri`,
//! `hl-demo-auditor`, `goldsrc-hooks` and `analysis` and fails with
//! `file:line` for each word followed by `(s)`, `(es)` or `(ies)`. The
//! JavaScript side has `plural_brackets_js.rs` (added by #2322).
//!
//! Comments are not read: a comment may say "the demo(s) that stay" about
//! the code. Test files are read too, since a test that expects "take(s)"
//! means the text still says it. A string that has to keep a bracketed
//! plural goes in `ALLOWED` with the reason.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: its helpers sit outside a #[test], where clippy.toml's test allowance does not reach (#1179)"
)]

mod source_tree;

use source_tree::{read, relative, tracked_files};

/// `(file, reason)` pairs whose bracketed plurals are deliberate. Keep it short.
const ALLOWED: &[(&str, &str)] = &[
    (
        "native/src/hd/misses.rs",
        "its test keeps an older hook build's `miss(es)`/`texture(s)` line, which Studio still reads from logs written before an update",
    ),
    (
        "native/src/hd/preview.rs",
        "quotes the lines goldsrc-hooks/tools/hd/compare.py prints, which it parses",
    ),
];

/// The crates whose strings reach the user.
const ROOTS: &[&str] = &[
    "native/src/",
    "studio/src-tauri/src/",
    "hl-demo-auditor/src/",
    "goldsrc-hooks/src/",
    "analysis/src/",
];

fn is_scanned(rel: &str) -> bool {
    rel.ends_with(".rs") && ROOTS.iter().any(|root| rel.starts_with(root))
}

/// The `(start, end)` byte ranges of `src`'s string literal text: `".."`,
/// `b".."` and raw `r#".."#`. Comments, char literals and lifetimes are
/// skipped.
fn string_spans(src: &str) -> Vec<(usize, usize)> {
    let b = src.as_bytes();
    let mut spans = Vec::new();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut i = 0;
    while i < b.len() {
        let next = b.get(i + 1).copied();
        match (b[i], next) {
            (b'/', Some(b'/')) => {
                i = b[i..]
                    .iter()
                    .position(|&x| x == b'\n')
                    .map_or(b.len(), |p| i + p);
            }
            (b'/', Some(b'*')) => {
                let mut depth = 1;
                let mut j = i + 2;
                while j < b.len() && depth > 0 {
                    if b[j..].starts_with(b"/*") {
                        depth += 1;
                        j += 2;
                    } else if b[j..].starts_with(b"*/") {
                        depth -= 1;
                        j += 2;
                    } else {
                        j += 1;
                    }
                }
                i = j;
            }
            // A raw string, `r".."` or `r#".."#`, not an identifier ending in r.
            (b'r', Some(b'"' | b'#'))
                if i == 0
                    || !ident(b[i - 1])
                    || (b[i - 1] == b'b' && (i < 2 || !ident(b[i - 2]))) =>
            {
                let mut j = i + 1;
                let hashes = b[j..].iter().take_while(|&&c| c == b'#').count();
                j += hashes;
                if b.get(j) != Some(&b'"') {
                    i += 1;
                    continue;
                }
                let close: Vec<u8> = std::iter::once(b'"')
                    .chain(std::iter::repeat_n(b'#', hashes))
                    .collect();
                let start = j + 1;
                let end = b[start..]
                    .windows(close.len())
                    .position(|w| w == close.as_slice())
                    .map_or(b.len(), |p| start + p);
                spans.push((start, end));
                i = (end + close.len()).min(b.len());
            }
            (b'"', _) => {
                let start = i + 1;
                let mut j = start;
                while j < b.len() && b[j] != b'"' {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                let end = j.min(b.len());
                spans.push((start, end));
                i = end + 1;
            }
            // A char literal ('x', '\n', '\u{1F}', '"') or a lifetime ('a).
            (b'\'', Some(b'\\')) => {
                let j = b[i + 2..]
                    .iter()
                    .position(|&c| c == b'\'')
                    .map_or(b.len(), |p| i + 2 + p);
                i = j + 1;
            }
            (b'\'', _) => {
                // A char literal holds one char, which may be several bytes.
                let rest = &src[i + 1..];
                let width = rest.chars().next().map_or(1, char::len_utf8);
                i += if rest.as_bytes().get(width) == Some(&b'\'') {
                    width + 2
                } else {
                    1
                };
            }
            _ => i += 1,
        }
    }
    spans
}

/// Byte offsets in `text` of a letter followed by `(s)`, `(es)` or `(ies)`.
fn bracketed_plurals(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    text.match_indices('(')
        .map(|(i, _)| i)
        .filter(|&i| {
            let rest = &text[i..];
            ["(s)", "(es)", "(ies)"].iter().any(|f| rest.starts_with(f))
                && i > 0
                && bytes[i - 1].is_ascii_alphabetic()
        })
        .collect()
}

/// Line numbers (1-based) of every bracketed plural in `src`'s strings.
fn find_hits(src: &str) -> Vec<usize> {
    let mut lines: Vec<usize> = string_spans(src)
        .into_iter()
        .flat_map(|(from, to)| {
            bracketed_plurals(&src[from..to])
                .into_iter()
                .map(move |at| src[..from + at].matches('\n').count() + 1)
        })
        .collect();
    lines.dedup();
    lines
}

#[test]
fn app_crates_pick_the_word_by_the_count() {
    let mut report = Vec::new();
    let mut seen = 0;
    for path in tracked_files() {
        let rel = relative(&path);
        if !is_scanned(&rel) || ALLOWED.iter().any(|(f, _)| *f == rel) || !path.exists() {
            continue;
        }
        seen += 1;
        for line in find_hits(&read(&path)) {
            report.push(format!("{rel}:{line}"));
        }
    }
    assert!(seen > 0, "no Rust file found: ROOTS are stale");
    assert!(
        report.is_empty(),
        "app text says \"word(s)\": pick the word by the count (native::utils::plural, #2302); \
         quoted text goes in ALLOWED with its reason:\n{}",
        report.join("\n")
    );
}

#[test]
fn finds_bracketed_plurals_in_strings() {
    assert_eq!(find_hits("let a = \"removed {n} demo(s)\";"), vec![1]);
    assert_eq!(find_hits("let a = format!(\"{n} match(es)\");"), vec![1]);
    assert_eq!(
        find_hits("let a = 1;\nlet b = r#\"{n} entr(ies)\"#;"),
        vec![2]
    );
    assert_eq!(
        find_hits("let a = \"x\\\"y\";\nlet b = \"file(s)\";"),
        vec![2]
    );
}

#[test]
fn passes_code_comments_and_real_words() {
    for good in [
        "list.iter().filter(|s| keep(s));",
        "// the demo(s) that stay\nlet a = 1;",
        "/* file(s) /* nested */ */ let a = \"x\";",
        "let q = '\"'; let a = 'b'; fn f<'a>(s: &'a str) {}",
        "let a = \"1 take\"; let b = \"{n} takes\";",
        "let a = ['(', 's', ')'];",
    ] {
        assert!(find_hits(good).is_empty(), "{good}");
    }
}
