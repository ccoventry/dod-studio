//! App text picks the singular or the plural word by its count ("1 take",
//! "2 takes"), never "take(s)" (#2302): `studio/src/plural.js` holds the
//! helper (`plural`, `counted`). This reads the string literals and template
//! text of every tracked script under `studio/src/` and `web-analyzer/www/`
//! (unit tests and test fixtures left out: they quote the text they check)
//! and fails with `file:line` for each word followed by `(s)`, `(es)` or
//! `(ies)`.
//!
//! Comments are not read: a comment may say "the demo(s) that stay" about the
//! code. A string that has to keep a bracketed plural (quoted text from
//! another program) goes in `ALLOWED` with the reason.
//!
//! The reader knows `'` and `"` strings, templates (nested, with `${...}` read
//! as code), comments and regex literals, the same rules as
//! `silent_catches.rs`; a file it ends inside a string or comment of fails
//! too, the sign it lost its place.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: its helpers sit outside a #[test], where clippy.toml's test allowance does not reach (#1179)"
)]
// Every `allow` says why it is there (#2034).
#![warn(clippy::allow_attributes_without_reason)]

mod source_tree;

use source_tree::{read, relative, tracked_files};

/// `(file, reason)` pairs whose bracketed plurals are deliberate. Keep it short.
const ALLOWED: &[(&str, &str)] = &[];

/// Whether `rel` is a script whose strings can reach the user.
fn is_scanned(rel: &str) -> bool {
    rel.ends_with(".js")
        && !rel.ends_with(".test.js")
        && !rel.starts_with("studio/src/test_fixtures/")
        && (rel.starts_with("studio/src/") || rel.starts_with("web-analyzer/www/"))
}

/// A byte of an identifier; any non-ASCII byte counts, as in JS.
fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || byte >= 0x80
}

/// Whether a `/` after `code` (the code read so far, strings left as their
/// quotes) starts a regex literal rather than a division.
fn slash_starts_regex(code: &[u8]) -> bool {
    let Some(last) = code.iter().rposition(|b| !b.is_ascii_whitespace()) else {
        return true;
    };
    if last > 0 && matches!(&code[last - 1..=last], b"++" | b"--") {
        return false;
    }
    if is_ident_byte(code[last]) {
        let start = code[..=last]
            .iter()
            .rposition(|b| !is_ident_byte(*b))
            .map_or(0, |p| p + 1);
        let is_property = code[..start]
            .iter()
            .rposition(|b| !b.is_ascii_whitespace())
            .is_some_and(|p| code[p] == b'.');
        return !is_property
            && [
                &b"return"[..],
                b"throw",
                b"typeof",
                b"case",
                b"do",
                b"else",
                b"in",
                b"of",
                b"void",
                b"yield",
                b"await",
            ]
            .contains(&&code[start..=last]);
    }
    !matches!(code[last], b')' | b']' | b'}' | b'"' | b'\'' | b'`')
}

/// The text of a script's strings and templates, as `(start, end)` byte
/// ranges, and whether the file ended inside one of them or a comment.
struct Strings {
    spans: Vec<(usize, usize)>,
    ends_inside: bool,
}

/// Reads template text from `from` (past a backtick or a `${...}`'s `}`).
/// Returns the text's end, where code resumes, and whether that is inside a
/// new `${...}`; `None` when the text runs to the end of the file.
fn template_text(bytes: &[u8], from: usize) -> Option<(usize, usize, bool)> {
    let mut at = from;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'`' => return Some((at, at + 1, false)),
            b'$' if bytes.get(at + 1) == Some(&b'{') => return Some((at, at + 2, true)),
            _ => at += 1,
        }
    }
    None
}

/// What `strings` read before the file ended inside a string or comment.
fn lost(spans: Vec<(usize, usize)>) -> Strings {
    Strings {
        spans,
        ends_inside: true,
    }
}

/// Reads `src`'s strings and template text.
fn strings(src: &str) -> Strings {
    let bytes = src.as_bytes();
    // The code read so far, with comments, regexes and string text left out,
    // for `slash_starts_regex`.
    let mut code: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut spans = Vec::new();
    // The brace depth at each open `${`: a `}` at that depth closes it.
    let mut templates: Vec<usize> = Vec::new();
    let mut depth = 0usize;
    let mut at = 0;
    while at < bytes.len() {
        let next = bytes.get(at + 1).copied();
        match (bytes[at], next) {
            // A backtick opens template text, and so does the `}` that closes
            // a `${...}`.
            (b'`', _) | (b'}', _) if bytes[at] == b'`' || templates.last() == Some(&depth) => {
                if bytes[at] == b'}' {
                    templates.pop();
                }
                let Some((end, resume, in_expr)) = template_text(bytes, at + 1) else {
                    return lost(spans);
                };
                spans.push((at + 1, end));
                code.push(b'`');
                if in_expr {
                    templates.push(depth);
                }
                at = resume;
            }
            (b'/', Some(b'/')) => {
                at = bytes[at..]
                    .iter()
                    .position(|&b| b == b'\n')
                    .map_or(bytes.len(), |p| at + p);
            }
            (b'/', Some(b'*')) => {
                let Some(p) = src[at + 2..].find("*/") else {
                    return lost(spans);
                };
                at += 2 + p + 2;
            }
            (quote @ (b'\'' | b'"'), _) => {
                let mut end = at + 1;
                while end < bytes.len() && bytes[end] != quote && bytes[end] != b'\n' {
                    end += if bytes[end] == b'\\' { 2 } else { 1 };
                }
                if end >= bytes.len() {
                    return lost(spans);
                }
                spans.push((at + 1, end));
                code.push(quote);
                at = end + 1;
            }
            (b'/', _) if slash_starts_regex(&code) => {
                let mut end = at + 1;
                let mut in_class = false;
                while end < bytes.len() && bytes[end] != b'\n' && (in_class || bytes[end] != b'/') {
                    match bytes[end] {
                        b'\\' => end += 1,
                        b'[' => in_class = true,
                        b']' => in_class = false,
                        _ => {}
                    }
                    end += 1;
                }
                code.push(b'/');
                at = (end + 1).min(bytes.len());
            }
            (byte, _) => {
                match byte {
                    b'{' => depth += 1,
                    b'}' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                code.push(byte);
                at += 1;
            }
        }
    }
    Strings {
        spans,
        ends_inside: !templates.is_empty(),
    }
}

/// Byte offsets in `text` (one string, or one stretch of template text) of
/// `(s)`, `(es)` or `(ies)`, in any case, after a letter or at the text's
/// start: there the word is in the code before it (`${kind}(s)`,
/// `'demo' + '(s)'`).
fn bracketed_plurals(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    for (i, _) in text.match_indices('(') {
        let rest = &text[i..];
        let bracketed = ["(s)", "(es)", "(ies)"].iter().any(|f| {
            rest.get(..f.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(f))
        });
        if bracketed && (i == 0 || bytes[i - 1].is_ascii_alphabetic()) {
            out.push(i);
        }
    }
    out
}

/// Line numbers (1-based) of every bracketed plural in `src`'s strings.
fn find_hits(src: &str) -> Vec<usize> {
    let mut lines: Vec<usize> = strings(src)
        .spans
        .iter()
        .flat_map(|&(from, to)| {
            bracketed_plurals(&src[from..to])
                .into_iter()
                .map(move |at| src[..from + at].matches('\n').count() + 1)
        })
        .collect();
    lines.dedup();
    lines
}

#[test]
fn app_scripts_pick_the_word_by_the_count() {
    let mut report = Vec::new();
    let mut lost = Vec::new();
    let mut seen = 0;
    for path in tracked_files() {
        let rel = relative(&path);
        if !is_scanned(&rel) || ALLOWED.iter().any(|(f, _)| *f == rel) || !path.exists() {
            continue;
        }
        let src = read(&path);
        seen += 1;
        if strings(&src).ends_inside {
            lost.push(rel.clone());
        }
        for line in find_hits(&src) {
            report.push(format!("{rel}:{line}"));
        }
    }
    assert!(seen > 0, "no script found: is_scanned's paths are stale");
    assert!(
        lost.is_empty(),
        "the reader ended inside a string or comment, so it lost its place in:\n{}",
        lost.join("\n")
    );
    assert!(
        report.is_empty(),
        "app text says \"word(s)\": pick the word by the count with plural() or counted() \
         from studio/src/plural.js (#2302); quoted text goes in ALLOWED with its reason:\n{}",
        report.join("\n")
    );
}

#[test]
fn finds_bracketed_plurals_in_strings_and_templates() {
    assert_eq!(find_hits("const a = 'Removed 2 demo(s).';"), vec![1]);
    assert_eq!(find_hits("const a = \"a match(es)\";"), vec![1]);
    assert_eq!(find_hits("const a = `\n${n} entr(ies)`;"), vec![2]);
    assert_eq!(find_hits("const a = `${f(`${n} take(s)`)}`;"), vec![1]);
    assert_eq!(find_hits("const a = `${n} ${kind}(s)`;"), vec![1]);
    assert_eq!(find_hits("const a = 'demo' + '(s)';"), vec![1]);
    assert_eq!(find_hits("const a = 'Take(S)';"), vec![1]);
    assert_eq!(find_hits("const a = 'MATCH(ES)';"), vec![1]);
}

#[test]
fn passes_code_comments_and_real_words() {
    for good in [
        "list.filter((s) => isRepeat(s));",
        "escapeHtml(s)",
        "// the demo(s) that stay\nconst a = 1;",
        "/* file(s) */ const a = 'x';",
        "const a = '1 take', b = `${n} takes (${size})`;",
        "const r = /demo(s)?/;",
        "const a = `${list.map((s) => f(s)).join(', ')} shown`;",
    ] {
        assert!(find_hits(good).is_empty(), "{good}");
    }
}

#[test]
fn a_string_left_open_is_noticed() {
    assert!(strings("const a = `never closed").ends_inside);
    assert!(strings("const a = 'x'; /* never closed").ends_inside);
    assert!(!strings("const a = `${b ? `c` : 'd'}`;").ends_inside);
}
