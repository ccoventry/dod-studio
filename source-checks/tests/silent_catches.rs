//! A bare `.catch(() => {})` swallows an error without a word: the user sees
//! nothing and the activity log keeps nothing. #1807 found one that lost a
//! user's Overview edits that way, then gave each of the 46 swallows it kept a
//! one-line reason (the callee already toasts and logs, a best-effort cancel,
//! a promise chain kept alive). This check stops a new one going in without a
//! reason (#1836): it fails with `file:line` for every empty catch handler in a
//! tracked script that has no comment on its own line or the line above it.
//!
//! What counts as empty: `.catch(() => {})`, `.catch((e) => {})`,
//! `.catch(_ => {})` and `.catch(function () {})`, spaces and line breaks
//! anywhere. A handler that returns a fallback (`.catch(() => null)`) is not
//! silent: its caller sees the `null` and decides. Fix a hit by handling the
//! error (toast it, log it) or by saying why nothing needs doing, as a `//`
//! comment after the call or on the line above it.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: its helpers sit outside a #[test], where clippy.toml's test allowance does not reach (#1179)"
)]

mod source_tree;

use source_tree::{read, workspace_root};
use std::process::Command;

/// Script extensions the check reads.
const SCRIPTS: &[&str] = &[".js", ".mjs", ".cjs", ".ts"];

/// Tracked script files, relative to the workspace root with forward slashes.
fn tracked_scripts() -> Vec<String> {
    let out = Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(workspace_root())
        .output()
        .expect("running git ls-files");
    assert!(out.status.success(), "git ls-files failed");
    String::from_utf8_lossy(&out.stdout)
        .split('\0')
        .filter(|p| !p.starts_with("local/"))
        .filter(|p| SCRIPTS.iter().any(|ext| p.ends_with(ext)))
        .map(str::to_owned)
        .collect()
}

/// The position just past the whitespace (line breaks too) at `i`.
fn skip_space(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    i
}

/// The position just past `word` at `i`, if it is there.
fn eat(b: &[u8], i: usize, word: &str) -> Option<usize> {
    b.get(i..i + word.len())
        .filter(|s| *s == word.as_bytes())
        .map(|_| i + word.len())
}

/// The position just past one identifier at `i`, if one starts there.
fn eat_ident(b: &[u8], i: usize) -> Option<usize> {
    let ident = |c: &u8| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'$';
    let len = b[i..].iter().take_while(|c| ident(c)).count();
    (len > 0).then_some(i + len)
}

/// The position just past an empty handler's closing `)` when the `.catch(`
/// ending at `i` holds one: `() => {}`, `(e) => {}`, `e => {}`, `function () {}`.
fn empty_handler_end(b: &[u8], i: usize) -> Option<usize> {
    let i = skip_space(b, i);
    let body_at = if let Some(j) = eat(b, i, "function") {
        let j = skip_space(b, j);
        let j = eat_ident(b, j).map_or(j, |k| skip_space(b, k));
        let j = skip_space(b, eat(b, j, "(")?);
        let j = eat_ident(b, j).map_or(j, |k| skip_space(b, k));
        skip_space(b, eat(b, j, ")")?)
    } else {
        let j = if let Some(j) = eat(b, i, "(") {
            let j = skip_space(b, j);
            let j = eat_ident(b, j).map_or(j, |k| skip_space(b, k));
            eat(b, j, ")")?
        } else {
            eat_ident(b, i)?
        };
        let j = skip_space(b, j);
        skip_space(b, eat(b, j, "=>")?)
    };
    let j = skip_space(b, eat(b, body_at, "{")?);
    let j = skip_space(b, eat(b, j, "}")?);
    eat(b, j, ")")
}

/// Line numbers (1-based) of empty catch handlers in `src` with no reason
/// comment on the line the handler ends on or the line above the `.catch`.
fn silent_catches(src: &str) -> Vec<usize> {
    let b = src.as_bytes();
    let lines: Vec<&str> = src.lines().collect();
    let line_of = |at: usize| src[..at].matches('\n').count();
    let mut hits = Vec::new();
    let mut from = 0;
    while let Some(found) = src[from..].find(".catch(") {
        let at = from + found;
        from = at + ".catch(".len();
        let Some(end) = empty_handler_end(b, from) else {
            continue;
        };
        let line = line_of(at);
        let start_of_line = src[..at].rfind('\n').map_or(0, |p| p + 1);
        if src[start_of_line..at].contains("//") {
            continue; // the text sits in a comment
        }
        let end_line = line_of(end);
        let after = lines.get(end_line).map_or("", |l| {
            let col = end - src[..end].rfind('\n').map_or(0, |p| p + 1);
            l.get(col..).unwrap_or("")
        });
        let above = line
            .checked_sub(1)
            .and_then(|l| lines.get(l))
            .map_or("", |l| l.trim_start());
        let reason = after.contains("//") || after.contains("/*") || above.starts_with("//");
        if !reason {
            hits.push(line + 1);
        }
    }
    hits
}

#[test]
fn every_empty_catch_handler_says_why() {
    let mut report = Vec::new();
    for rel in tracked_scripts() {
        let path = workspace_root().join(&rel);
        if !path.exists() {
            continue; // deleted in the working tree
        }
        for line in silent_catches(&read(&path)) {
            report.push(format!("{rel}:{line}"));
        }
    }
    assert!(
        report.is_empty(),
        "an empty .catch handler swallows the error with no reason given (#1836): handle the error \
         (toast or log it), or say why nothing needs doing in a // comment after the call or on \
         the line above it:\n{}",
        report.join("\n")
    );
}

#[test]
fn finds_bare_catches_and_passes_reasoned_ones() {
    for bare in [
        "p.catch(() => {});",
        "p.catch((e) => {});",
        "p.catch(err=>{});",
        "p.catch(function () {});",
        "p.catch(function onErr(e) { });",
        "p\n  .catch(() => {\n  })\n  .then(go);",
    ] {
        assert_eq!(
            silent_catches(bare),
            vec![if bare.starts_with("p\n") { 2 } else { 1 }],
            "{bare}"
        );
    }
    for fine in [
        "p.catch(() => {}); // the callee already toasts",
        "p.catch(() => { /* best-effort */ });",
        "// a lost log line is not worth a message\np.catch(() => {});",
        "p.catch(() => null);",
        "p.catch((e) => { log(e); });",
        "p.catch(showError);",
        "// a bare .catch(() => {}) is refused",
        "p\n  .catch(() => {\n  }) // keeps the chain alive\n  .then(go);",
    ] {
        assert!(silent_catches(fine).is_empty(), "{fine}");
    }
}
