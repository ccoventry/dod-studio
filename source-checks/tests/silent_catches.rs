//! An empty catch handler swallows an error without a word: the user sees
//! nothing and the activity log keeps nothing. #1807 found one that lost a
//! user's Overview edits that way, then gave each swallow it kept a one-line
//! reason (the callee already toasts and logs, a best-effort cancel, a promise
//! chain kept alive). This check stops a new one going in without a reason
//! (#1836, `docs/coding_standards.md` section 5): it fails with `file:line` for
//! every empty catch handler in a tracked script that has no reason comment.
//!
//! What counts as empty:
//! - a `.catch(...)` (or `?.catch(...)`) whose handler is an arrow function or
//!   a `function`, `async` or not, with any parameters, whose body is `{}`,
//!   `{ return; }`, `undefined` or `void 0`;
//! - a `try { ... } catch (e) {}` block that holds nothing or only `return;`
//!   (an early exit that tells nobody is still a swallow).
//!
//! A handler that returns a fallback (`.catch(() => null)`) is not silent: its
//! caller sees the `null` and decides. The reason is a comment with some text
//! in it, either inside the handler or after it on the line the handler ends
//! on (before any other catch on that line). Text inside comments, strings,
//! template literals and regex literals is never read as code. Not covered
//! (#1873): `.catch(noop)`, `.then(ok, () => {})` and inline scripts in
//! `.html` files.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: its helpers sit outside a #[test], where clippy.toml's test allowance does not reach (#1179)"
)]

mod source_tree;

use source_tree::{relative, tracked_files};

/// Script extensions the check reads.
const SCRIPTS: &[&str] = &["js", "mjs", "cjs", "ts"];

/// A comment's byte range in the source, and whether it holds any text.
struct Comment {
    start: usize,
    end: usize,
    has_text: bool,
}

/// The source with every comment, string, template literal and regex literal
/// blanked to spaces (line breaks kept, so offsets and line numbers still
/// match), and the comments found. Works on bytes: every delimiter is ASCII,
/// and the bytes of a multi-byte UTF-8 character never are.
struct Masked {
    code: Vec<u8>,
    comments: Vec<Comment>,
}

fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$'
}

/// Whether a `/` at this point starts a regex literal rather than a division:
/// it does after an operator, an opening bracket, a comma or the start of the
/// file, and after the words that take an expression.
fn slash_starts_regex(code: &[u8]) -> bool {
    let end = code.iter().rposition(|b| !b.is_ascii_whitespace());
    let Some(last) = end else {
        return true;
    };
    if is_ident_byte(code[last]) {
        let word_start = code[..=last]
            .iter()
            .rposition(|b| !is_ident_byte(*b))
            .map_or(0, |p| p + 1);
        let word = &code[word_start..=last];
        return [
            &b"return"[..],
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
        .contains(&word);
    }
    !matches!(code[last], b')' | b']' | b'}' | b'"' | b'\'' | b'`')
}

fn mask(src: &str) -> Masked {
    let bytes = src.as_bytes();
    let mut code = bytes.to_vec();
    let mut comments = Vec::new();
    let blank = |code: &mut Vec<u8>, from: usize, to: usize| {
        for byte in &mut code[from..to] {
            if *byte != b'\n' {
                *byte = b' ';
            }
        }
    };
    let mut at = 0;
    while at < bytes.len() {
        let next = bytes.get(at + 1).copied();
        let end = match (bytes[at], next) {
            (b'/', Some(b'/')) => {
                let end = bytes[at..]
                    .iter()
                    .position(|&b| b == b'\n')
                    .map_or(bytes.len(), |p| at + p);
                let text = &src[at + 2..end];
                comments.push(Comment {
                    start: at,
                    end,
                    has_text: !text.trim().is_empty(),
                });
                end
            }
            (b'/', Some(b'*')) => {
                let end = src[at + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |p| at + 2 + p + 2);
                let text = src[at + 2..end.saturating_sub(2).max(at + 2)]
                    .trim_matches(|c: char| c == '*' || c.is_whitespace());
                comments.push(Comment {
                    start: at,
                    end,
                    has_text: !text.is_empty(),
                });
                end
            }
            (quote @ (b'\'' | b'"' | b'`'), _) => {
                let mut end = at + 1;
                while end < bytes.len()
                    && bytes[end] != quote
                    && (quote == b'`' || bytes[end] != b'\n')
                {
                    end += if bytes[end] == b'\\' { 2 } else { 1 };
                }
                (end + 1).min(bytes.len())
            }
            (b'/', _) if slash_starts_regex(&code[..at]) => {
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
                (end + 1).min(bytes.len())
            }
            _ => {
                at += 1;
                continue;
            }
        };
        let end = end.min(bytes.len());
        blank(&mut code, at, end);
        // Keep a string's quotes, so `slash_starts_regex` still sees a value.
        if matches!(bytes[at], b'\'' | b'"' | b'`') {
            code[at] = bytes[at];
        }
        at = end;
    }
    Masked { code, comments }
}

/// The position just past the whitespace (line breaks too) at `at`.
fn skip_space(code: &[u8], mut at: usize) -> usize {
    while code.get(at).is_some_and(u8::is_ascii_whitespace) {
        at += 1;
    }
    at
}

/// The position just past `word` at `at`, if it is there as a whole word.
fn eat_word(code: &[u8], at: usize, word: &str) -> Option<usize> {
    let end = at + word.len();
    (code.get(at..end) == Some(word.as_bytes())
        && !code.get(end).copied().is_some_and(is_ident_byte))
    .then_some(end)
}

/// The position just past one identifier at `at`, if one starts there.
fn eat_ident(code: &[u8], at: usize) -> Option<usize> {
    let len = code[at.min(code.len())..]
        .iter()
        .take_while(|b| is_ident_byte(**b))
        .count();
    (len > 0).then_some(at + len)
}

/// The position just past the bracket that closes the one at `open`.
fn close_of(code: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, byte) in code.get(open..)?.iter().enumerate() {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(open + offset + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether the masked text between two braces does nothing.
fn is_empty_block(inner: &[u8]) -> bool {
    let text = String::from_utf8_lossy(inner);
    let words: String = text.split_whitespace().collect();
    words.is_empty() || words == "return" || words == "return;"
}

/// Where the handler of the `.catch(` call whose `(` is at `open` ends (just
/// past the call's `)`), when the handler does nothing.
fn empty_call_handler(code: &[u8], open: usize) -> Option<usize> {
    let call_end = close_of(code, open)?;
    let mut at = skip_space(code, open + 1);
    if let Some(end) = eat_word(code, at, "async") {
        at = skip_space(code, end);
    }
    let body = if let Some(end) = eat_word(code, at, "function") {
        let mut at = skip_space(code, end);
        if let Some(end) = eat_ident(code, at) {
            at = skip_space(code, end);
        }
        (code.get(at) == Some(&b'(')).then_some(())?;
        skip_space(code, close_of(code, at)?)
    } else {
        let params_end = if code.get(at) == Some(&b'(') {
            close_of(code, at)?
        } else {
            eat_ident(code, at)?
        };
        let arrow = skip_space(code, params_end);
        (code.get(arrow..arrow + 2) == Some(b"=>")).then_some(())?;
        skip_space(code, arrow + 2)
    };
    let tail_from = if code.get(body) == Some(&b'{') {
        let block_end = close_of(code, body)?;
        is_empty_block(&code[body + 1..block_end - 1]).then_some(())?;
        block_end
    } else {
        (body < call_end).then_some(())?;
        let expr = String::from_utf8_lossy(&code[body..call_end - 1]);
        let expr: Vec<&str> = expr
            .trim()
            .trim_end_matches(',')
            .split_whitespace()
            .collect();
        (expr == ["undefined"] || expr == ["void", "0"]).then_some(())?;
        return Some(call_end);
    };
    let rest = skip_space(code, tail_from);
    let rest = if code.get(rest) == Some(&b',') {
        skip_space(code, rest + 1)
    } else {
        rest
    };
    (rest + 1 == call_end).then_some(call_end)
}

/// Where the `catch` block of a `try` statement ends (just past its `}`), when
/// the block is empty; `at` is just past the word `catch`.
fn empty_catch_block(code: &[u8], at: usize) -> Option<usize> {
    let mut at = skip_space(code, at);
    if code.get(at) == Some(&b'(') {
        at = skip_space(code, close_of(code, at)?);
    }
    (code.get(at) == Some(&b'{')).then_some(())?;
    let end = close_of(code, at)?;
    is_empty_block(&code[at + 1..end - 1]).then_some(end)
}

/// Line numbers (1-based) of empty catch handlers in `src` that give no reason.
fn silent_catches(src: &str) -> Vec<usize> {
    let Masked { code, comments } = mask(src);
    let catches: Vec<usize> = (0..code.len())
        .filter(|&at| {
            eat_word(&code, at, "catch").is_some() && (at == 0 || !is_ident_byte(code[at - 1]))
        })
        .collect();
    let line_of = |at: usize| code[..at].iter().filter(|&&b| b == b'\n').count() + 1;
    let mut hits = Vec::new();
    for (index, &at) in catches.iter().enumerate() {
        let after_word = at + "catch".len();
        let before = code[..at]
            .iter()
            .rposition(|b| !b.is_ascii_whitespace())
            .map(|p| code[p]);
        let end = match before {
            Some(b'.') => {
                let open = skip_space(&code, after_word);
                if code.get(open) != Some(&b'(') {
                    continue;
                }
                empty_call_handler(&code, open)
            }
            Some(b'}') => empty_catch_block(&code, after_word),
            _ => None,
        };
        let Some(end) = end else {
            continue;
        };
        let line_end = code[end..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(code.len(), |p| end + p);
        let next_catch = catches.get(index + 1).copied().unwrap_or(usize::MAX);
        let reason = comments.iter().any(|c| {
            c.has_text && c.start >= at && c.start < line_end.min(next_catch).max(end) && c.end > at
        });
        if !reason {
            hits.push(line_of(at));
        }
    }
    hits
}

#[test]
fn every_empty_catch_handler_says_why() {
    let mut report = Vec::new();
    for path in tracked_files() {
        if !path
            .extension()
            .is_some_and(|e| SCRIPTS.iter().any(|s| e == *s))
        {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue; // deleted in the working tree
        };
        let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
        for line in silent_catches(&text) {
            report.push(format!("{}:{line}", relative(&path)));
        }
    }
    assert!(
        report.is_empty(),
        "an empty catch handler swallows the error with no reason given (#1836): handle the error \
         (toast or log it), or say why nothing needs doing in a comment after the handler on the \
         same line, or inside it:\n{}",
        report.join("\n")
    );
}

#[test]
fn an_empty_handler_with_no_reason_is_found() {
    for bare in [
        "p.catch(() => {});",
        "p.catch((e) => {});",
        "p.catch(err=>{});",
        "p?.catch(() => {});",
        "p.catch (() => {});",
        "p.catch(async () => {});",
        "p.catch(async e => {});",
        "p.catch(({ message }) => {});",
        "p.catch((e = null, f) => {},);",
        "p.catch((e: unknown) => {});",
        "p.catch(function () {});",
        "p.catch(async function onErr(e) { });",
        "p.catch(() => { return; });",
        "p.catch(() => undefined);",
        "p.catch(() => void 0);",
        "try { go(); } catch (e) {}",
        "try { go(); } catch {}",
        "try { go(); } catch {\n  return;\n}",
    ] {
        assert_eq!(silent_catches(bare), vec![1], "{bare}");
    }
    assert_eq!(
        silent_catches("p\n  .catch(() => {\n  })\n  .then(go);"),
        vec![2]
    );
}

#[test]
fn a_comment_that_is_not_a_reason_does_not_count() {
    for bare in [
        "fetch('https://x').catch(() => {});",
        "p.catch(() => {}); //",
        "p.catch(() => {}); log('// not a comment');",
        "p.catch(() => {}); q.catch(() => {}); // reason for q only",
        "p.catch(() => {}); /* */",
    ] {
        assert_eq!(silent_catches(bare), vec![1], "{bare}");
    }
    assert_eq!(silent_catches("// TODO\np.catch(() => {});"), vec![2]);
}

#[test]
fn an_empty_handler_with_a_reason_passes() {
    for fine in [
        "p.catch(() => {}); // the callee already toasts",
        "p.catch(() => { /* best-effort */ });",
        "p.catch(() => {\n  // keeps the chain alive\n});",
        "p\n  .catch(() => {\n  }) // keeps the chain alive\n  .then(go);",
        "try { go(); } catch { /* optional feature */ }",
        "try { go(); } catch (e) {} // probe only",
    ] {
        assert!(silent_catches(fine).is_empty(), "{fine}");
    }
}

#[test]
fn a_handler_that_does_something_passes() {
    for fine in [
        "p.catch(() => null);",
        "p.catch(() => false);",
        "p.catch((e) => { log(e); });",
        "p.catch(showError);",
        "try { go(); } catch (e) { report(e); }",
    ] {
        assert!(silent_catches(fine).is_empty(), "{fine}");
    }
}

#[test]
fn catch_text_outside_code_is_not_read() {
    for fine in [
        "// a bare .catch(() => {}) is refused",
        "/** Never write `.catch(() => {})`. */",
        "const s = 'p.catch(() => {})';",
        "const t = `p.catch(() => {})`;",
        "const r = /\\.catch\\(\\(\\) => \\{\\}\\)/;",
        "const d = a / b; p.catch(() => null);",
    ] {
        assert!(silent_catches(fine).is_empty(), "{fine}");
    }
}
