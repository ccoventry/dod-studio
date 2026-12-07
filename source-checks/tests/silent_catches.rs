//! An empty catch handler swallows an error without a word: the user sees
//! nothing and the activity log keeps nothing. #1807 found one that lost a
//! user's Overview edits that way, then gave each swallow it kept a one-line
//! reason (the callee already toasts and logs, a best-effort cancel, a promise
//! chain kept alive). This check stops a new one going in without a reason
//! (#1836, `docs/coding_standards.md` section 5): it fails with `file:line` for
//! every empty catch handler in a tracked script that has no reason comment.
//!
//! What counts as empty:
//! - a `.catch(...)` (also `?.catch(...)` and `.catch?.(...)`) whose handler is
//!   an arrow function or a `function`, `async` or not, with its parameters in
//!   brackets or one bare name, whose body is `{}`, `{;}`, `{ return; }`,
//!   `undefined` or `void 0`;
//! - a `try { ... } catch (e) {}` block that holds nothing or only `return;`,
//!   `continue;` or `break;` (an early exit that tells nobody is still a
//!   swallow).
//!
//! A handler that returns a fallback (`.catch(() => null)`) is not silent: its
//! caller sees the `null` and decides. The reason is a comment with some text
//! in it, either in the handler's body or after the handler on the line it
//! ends on, in the same statement (not after a `;` and more code, or a new
//! `{`). Comments, strings, template text (templates nest; `${...}` is read
//! as code) and regex literals are blanked before matching, and the tree scan
//! fails a file whose blanked text has unpaired brackets, the sign that this
//! reader lost its place. Not covered (#1873): `.catch(noop)`,
//! `.then(ok, () => {})`, `p['catch'](...)`, a handler wrapped in extra
//! brackets, a regex right after `)` or `}`, a division after a variable named
//! `in` or `of`, and inline scripts in `.html` files.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: its helpers sit outside a #[test], where clippy.toml's test allowance does not reach (#1179)"
)]

mod source_tree;

use source_tree::{relative, tracked_files};

/// Script extensions the check reads.
const SCRIPTS: &[&str] = &["js", "mjs", "cjs", "ts"];

/// Where a comment starts in the source, and whether it holds any text.
struct Comment {
    start: usize,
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

/// A byte of an identifier; any non-ASCII byte counts, since JS allows
/// Unicode letters in names.
fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || byte >= 0x80
}

/// Whether a `/` at this point starts a regex literal rather than a division:
/// it does after an operator, an opening bracket, a comma or the start of the
/// file, and after the words that take an expression.
fn slash_starts_regex(code: &[u8]) -> bool {
    let end = code.iter().rposition(|b| !b.is_ascii_whitespace());
    let Some(last) = end else {
        return true;
    };
    // `a++ / b`: a value ends at a postfix `++` or `--`.
    if last > 0 && matches!(&code[last - 1..=last], b"++" | b"--") {
        return false;
    }
    if is_ident_byte(code[last]) {
        let word_start = code[..=last]
            .iter()
            .rposition(|b| !is_ident_byte(*b))
            .map_or(0, |p| p + 1);
        let word = &code[word_start..=last];
        // `o.in / 2`: a property is a value whatever its name.
        let is_property = code[..word_start]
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
            .contains(&word);
    }
    !matches!(code[last], b')' | b']' | b'}' | b'"' | b'\'' | b'`')
}

/// Blanks `code[from..to]` to spaces, keeping line breaks.
fn blank(code: &mut [u8], from: usize, to: usize) {
    for byte in &mut code[from..to] {
        if *byte != b'\n' {
            *byte = b' ';
        }
    }
}

/// Reads a template literal's text from `from` (just past a backtick, or past
/// the `}` that closes a `${...}`), blanking it. Returns where code resumes and
/// whether that is inside a new `${...}` (true) or after the closing backtick.
fn template_text(bytes: &[u8], code: &mut [u8], from: usize) -> (usize, bool) {
    let mut at = from;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'`' => {
                blank(code, from, at);
                return (at + 1, false);
            }
            b'$' if bytes.get(at + 1) == Some(&b'{') => {
                blank(code, from, at);
                return (at + 2, true);
            }
            _ => at += 1,
        }
    }
    blank(code, from, bytes.len());
    (bytes.len(), false)
}

fn mask(src: &str) -> Masked {
    let bytes = src.as_bytes();
    let mut code = bytes.to_vec();
    let mut comments = Vec::new();
    // The brace depth at each open `${`: a `}` at that depth closes it and
    // the template's text goes on, so templates nest to any level.
    let mut templates: Vec<usize> = Vec::new();
    let mut depth = 0usize;
    let mut at = 0;
    while at < bytes.len() {
        let next = bytes.get(at + 1).copied();
        let end = match (bytes[at], next) {
            (b'{', _) => {
                depth += 1;
                at += 1;
                continue;
            }
            (b'}', _) if templates.last() == Some(&depth) => {
                templates.pop();
                let (resume, in_expr) = template_text(bytes, &mut code, at + 1);
                if in_expr {
                    templates.push(depth);
                }
                at = resume;
                continue;
            }
            (b'}', _) => {
                depth = depth.saturating_sub(1);
                at += 1;
                continue;
            }
            (b'`', _) => {
                let (resume, in_expr) = template_text(bytes, &mut code, at + 1);
                if in_expr {
                    templates.push(depth);
                }
                at = resume;
                continue;
            }
            (b'/', Some(b'/')) => {
                let end = bytes[at..]
                    .iter()
                    .position(|&b| b == b'\n')
                    .map_or(bytes.len(), |p| at + p);
                let text = &src[at + 2..end];
                comments.push(Comment {
                    start: at,
                    has_text: !text.trim().is_empty(),
                });
                end
            }
            (b'/', Some(b'*')) => {
                let (text_end, end) = src[at + 2..]
                    .find("*/")
                    .map_or((bytes.len(), bytes.len()), |p| (at + 2 + p, at + 2 + p + 2));
                let text =
                    src[at + 2..text_end].trim_matches(|c: char| c == '*' || c.is_whitespace());
                comments.push(Comment {
                    start: at,
                    has_text: !text.is_empty(),
                });
                end
            }
            (quote @ (b'\'' | b'"'), _) => {
                let mut end = at + 1;
                while end < bytes.len() && bytes[end] != quote && bytes[end] != b'\n' {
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
        if matches!(bytes[at], b'\'' | b'"') {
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

/// Whether the masked text between two braces does nothing: empty, stray
/// semicolons, or a bare `return`, `continue` or `break` (an early exit that
/// tells nobody is still a swallow).
fn is_empty_block(inner: &[u8]) -> bool {
    let text = String::from_utf8_lossy(inner);
    let words: String = text.split_whitespace().collect();
    let words = words.trim_matches(';');
    ["", "return", "returnundefined", "continue", "break"].contains(&words)
}

/// Whether a handler's expression body (`=> undefined`) gives back nothing.
fn is_empty_expression(expr: &[u8]) -> bool {
    let text = String::from_utf8_lossy(expr);
    let words: String = text.split_whitespace().collect();
    let words = words.trim_end_matches(',');
    let words = words.trim_start_matches('(').trim_end_matches(')');
    words == "undefined" || words == "void0"
}

/// An empty handler found: the position after which a reason comment counts as
/// inside it (its `=>` or `)`, or a catch block's `{`) and where it ends.
struct Handler {
    body: usize,
    end: usize,
}

/// The handler of the `.catch(` call whose `(` is at `open`, when it does
/// nothing; `end` is just past the call's `)`.
fn empty_call_handler(code: &[u8], open: usize) -> Option<Handler> {
    let call_end = close_of(code, open)?;
    let mut at = skip_space(code, open + 1);
    if let Some(end) = eat_word(code, at, "async") {
        at = skip_space(code, end);
    }
    // `reason_from`: the last byte before the body, so a comment after `=>`
    // (`() => /* why */ undefined`) counts while one in the parameters does not.
    let (reason_from, body) = if let Some(end) = eat_word(code, at, "function") {
        let mut at = skip_space(code, end);
        if let Some(end) = eat_ident(code, at) {
            at = skip_space(code, end);
        }
        (code.get(at) == Some(&b'(')).then_some(())?;
        let params_end = close_of(code, at)?;
        (params_end - 1, skip_space(code, params_end))
    } else {
        let params_end = if code.get(at) == Some(&b'(') {
            close_of(code, at)?
        } else {
            eat_ident(code, at)?
        };
        let mut arrow = skip_space(code, params_end);
        // A TypeScript return type: `(e): void => {}`.
        if code.get(arrow) == Some(&b':') {
            arrow = skip_space(code, eat_ident(code, skip_space(code, arrow + 1))?);
        }
        (code.get(arrow..arrow + 2) == Some(b"=>")).then_some(())?;
        (arrow + 1, skip_space(code, arrow + 2))
    };
    if code.get(body) != Some(&b'{') {
        (body < call_end && is_empty_expression(&code[body..call_end - 1])).then_some(())?;
        return Some(Handler {
            body: reason_from,
            end: call_end,
        });
    }
    let block_end = close_of(code, body)?;
    is_empty_block(&code[body + 1..block_end - 1]).then_some(())?;
    let rest = skip_space(code, block_end);
    let rest = if code.get(rest) == Some(&b',') {
        skip_space(code, rest + 1)
    } else {
        rest
    };
    (rest + 1 == call_end).then_some(Handler {
        body: reason_from,
        end: call_end,
    })
}

/// The position of the bracket that opens the one closing at `close`.
fn open_of(code: &[u8], close: usize) -> Option<usize> {
    let mut depth = 0usize;
    for at in (0..=close).rev() {
        match code[at] {
            b')' | b']' | b'}' => depth += 1,
            b'(' | b'[' | b'{' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

/// The `catch` block of a `try` statement, when it is empty; `brace` is the
/// `}` before the word `catch` and `at` is just past that word. A `}` that
/// does not close a `try` block (a class method named `catch`) is no match.
fn empty_catch_block(code: &[u8], brace: usize, at: usize) -> Option<Handler> {
    let try_open = open_of(code, brace)?;
    let word_end = code[..try_open]
        .iter()
        .rposition(|b| !b.is_ascii_whitespace())?
        + 1;
    (word_end >= 3 && &code[word_end - 3..word_end] == b"try").then_some(())?;
    (word_end == 3 || !is_ident_byte(code[word_end - 4])).then_some(())?;
    let mut at = skip_space(code, at);
    if code.get(at) == Some(&b'(') {
        at = skip_space(code, close_of(code, at)?);
    }
    (code.get(at) == Some(&b'{')).then_some(())?;
    let end = close_of(code, at)?;
    is_empty_block(&code[at + 1..end - 1]).then_some(Handler { body: at, end })
}

/// The empty handler of the `catch` at `at` (the method or the keyword), if
/// that is what it is.
fn empty_handler_at(code: &[u8], at: usize) -> Option<Handler> {
    let after_word = at + "catch".len();
    let before = code[..at].iter().rposition(|b| !b.is_ascii_whitespace())?;
    match code[before] {
        b'.' => {
            let mut open = skip_space(code, after_word);
            // `p.catch?.(...)`
            if code.get(open..open + 2) == Some(b"?.") {
                open = skip_space(code, open + 2);
            }
            (code.get(open) == Some(&b'(')).then_some(())?;
            empty_call_handler(code, open)
        }
        b'}' => empty_catch_block(code, before, after_word),
        _ => None,
    }
}

/// Whether the code between a handler's end and a comment stays on one line
/// and in the handler's statement: no line break, no new block, and after the
/// statement's `;` only closing brackets and separators.
fn same_statement(gap: &[u8]) -> bool {
    let closing = |b: &u8| matches!(b, b' ' | b'\t' | b';' | b',' | b')' | b']' | b'}');
    let after_end = gap
        .iter()
        .position(|&b| b == b';')
        .map_or(&gap[gap.len()..], |p| &gap[p..]);
    !gap.contains(&b'\n') && !gap.contains(&b'{') && after_end.iter().all(closing)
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
    for &at in &catches {
        let Some(handler) = empty_handler_at(&code, at) else {
            continue;
        };
        // A reason sits in the handler's body, or after the handler on the
        // line it ends on, within the same statement: a comment after the next
        // statement or block is about that one.
        let reason = comments.iter().any(|comment| {
            let in_body = comment.start > handler.body && comment.start < handler.end;
            let trailing =
                comment.start >= handler.end && same_statement(&code[handler.end..comment.start]);
            comment.has_text && (in_body || trailing)
        });
        if !reason {
            hits.push(line_of(at));
        }
    }
    hits
}

/// Whether the masked text's brackets pair up. A masker that loses its place
/// (a string or template read as code, or code blanked as one) almost always
/// leaves them unpaired, so the tree scan checks this before trusting a file.
fn brackets_pair_up(code: &[u8]) -> bool {
    let mut stack = Vec::new();
    for &byte in code {
        match byte {
            b'(' | b'[' | b'{' => stack.push(byte),
            b')' | b']' | b'}' => {
                let open = match byte {
                    b')' => b'(',
                    b']' => b'[',
                    _ => b'{',
                };
                if stack.pop() != Some(open) {
                    return false;
                }
            }
            _ => {}
        }
    }
    stack.is_empty()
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
        if !brackets_pair_up(&mask(&text).code) {
            report.push(format!(
                "{}: this check lost its place reading the file (a string, template or regex it \
                 misread); fix the masker in silent_catches.rs",
                relative(&path)
            ));
        }
        for line in silent_catches(&text) {
            report.push(format!("{}:{line}", relative(&path)));
        }
    }
    assert!(
        report.is_empty(),
        "an empty catch handler swallows the error with no reason given (#1836): handle the error \
         (toast or log it), or say why nothing needs doing in a comment inside the handler or \
         straight after it on its line, before the next statement or block:\n{}",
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
        "p.catch?.(() => {});",
        "p.catch (() => {});",
        "p.catch(async () => {});",
        "p.catch(async e => {});",
        "p.catch(({ message }) => {});",
        "p.catch((e = null, f) => {},);",
        "p.catch((e: unknown) => {});",
        "p.catch((e): void => {});",
        "p.catch(fehler => {});",
        "p.catch(function () {});",
        "p.catch(async function onErr(e) { });",
        "p.catch(() => { return; });",
        "p.catch(() => {;});",
        "p.catch(() => undefined);",
        "p.catch(() => (undefined));",
        "p.catch(() => void 0);",
        "try { go(); } catch (e) {}",
        "try { go(); } catch {}",
        "try { go(); } catch { return undefined; }",
        "for (const x of xs) { try { go(x); } catch { continue; } }",
        "while (true) { try { go(); } catch { break; } }",
        // A property named like a keyword is a value, and a regex after
        // `throw` is a regex: either misread would hide the handler.
        "f(o.in / 2); p.catch(() => {});",
        "if (bad) throw /a'/; p.catch(() => {});",
    ] {
        assert_eq!(silent_catches(bare), vec![1], "{bare}");
    }
}

#[test]
fn a_handler_split_over_lines_is_found_on_its_catch_line() {
    assert_eq!(
        silent_catches("p\n  .catch(() => {\n  })\n  .then(go);"),
        vec![2]
    );
    assert_eq!(
        silent_catches("try {\n  go();\n} catch {\n  return;\n}"),
        vec![3]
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
        "p.catch((/* e */) => {});",
        "p.catch(() => {}); go(); // about go",
        "try { go(); } catch (/* e */ e) {}",
        "try { go(); } catch {} finally { done(); } // about done",
    ] {
        assert_eq!(silent_catches(bare), vec![1], "{bare}");
    }
    assert_eq!(silent_catches("// TODO\np.catch(() => {});"), vec![2]);
    assert_eq!(
        silent_catches("p.catch(() => {});\n// about the next line"),
        vec![1]
    );
}

#[test]
fn an_empty_handler_with_a_reason_passes() {
    for fine in [
        "p.catch(() => {}); // the callee already toasts",
        "p.catch(() => /* best-effort */ undefined);",
        "p.catch(() => { /* best-effort */ });",
        "p.catch(() => {\n  // keeps the chain alive\n});",
        "p\n  .catch(() => {\n  }) // keeps the chain alive\n  .then(go);",
        "try { go(); } catch { /* optional feature */ }",
        "try { go(); } catch (e) {} // probe only",
        "try { go(); } catch {\n  return; // go already toasts\n}",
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
        "class Q { then() {} catch(e) {} }",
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
        "const e = i++ / 2; p.catch(() => null); // x/",
        "/* unclosed comment ending in a multi-byte character \u{20ac}",
    ] {
        assert!(silent_catches(fine).is_empty(), "{fine}");
    }
}

#[test]
fn templates_nest_and_their_expressions_are_code() {
    // Text in a template inside a template's `${...}` is not code: the `</b>`
    // must not start a regex that hides the rest of the file.
    let nested = "const h = `<td>${n ? `<b>${n}</b>` : ''}</td>`;\np.catch(() => {});";
    assert_eq!(silent_catches(nested), vec![2]);
    assert!(brackets_pair_up(&mask(nested).code));
    // Code inside `${...}` is read.
    assert_eq!(
        silent_catches("const t = `${await p.catch(() => {})}`;"),
        vec![1]
    );
    // A `//` or a brace in a template's text is not code either.
    let text = "const u = `see http://x { and ${a + `}`} too`;\np.catch(() => {});";
    assert_eq!(silent_catches(text), vec![2]);
    assert!(brackets_pair_up(&mask(text).code));
}
