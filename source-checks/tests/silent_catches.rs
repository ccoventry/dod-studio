//! An empty catch handler swallows an error without a word: the user sees
//! nothing and the activity log keeps nothing. #1807 found one that lost a
//! user's Overview edits that way, then gave each swallow it kept a one-line
//! reason (the callee already toasts and logs, a best-effort cancel, a promise
//! chain kept alive). This check stops a new one going in without a reason
//! (#1836, `docs/coding_standards.md` section 5): it fails with `file:line` for
//! every empty catch handler in a tracked script, or in an inline `<script>`
//! of a tracked `.html` file, that has no reason comment.
//!
//! What counts as empty:
//! - a `.catch(...)` (also `?.catch(...)` and `.catch?.(...)`) whose handler is
//!   an arrow function or a `function`, `async` or not, with its parameters in
//!   brackets or one bare name, whose body is `{}`, `{;}`, `{ return; }`,
//!   `undefined` or `void 0`;
//! - such a handler as the second argument of `.then(...)`, the rejection
//!   handler (#1873);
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
//! fails a file whose blanked text has unpaired brackets or ends inside one of
//! those, the signs that this reader lost its place.
//!
//! An `.html` file is read as its inline scripts: a `<script>` with no `type`,
//! `type="module"` or a JavaScript type, with the rest of the file blanked so
//! line numbers stay the file's.
//!
//! Left out (#1873; none of these was in the tree when it was written):
//! - a named no-op, `.catch(noop)`: telling it from `.catch(showError)` needs
//!   the named function's body, often in another module, which this reader
//!   does not follow, and a list of no-op names would only catch the names on
//!   it;
//! - forms this reader would need a real parser for: `p['catch'](...)`, a
//!   handler wrapped in extra brackets (`p.catch((() => {}))`), a TypeScript
//!   return type that is not one word, `catch { break label; }`, and rarer
//!   spellings (`function* () {}`, `=> void(0)`, a parameter named `async`).
//!   A regex right after `)` or `}`, or a division after a variable named
//!   `in` or `of`, is misread as the other; when that hides a handler it
//!   usually also unpairs the brackets or leaves the file ending inside a
//!   string, template, regex or comment, either of which fails the tree scan
//!   loudly rather than passing silently;
//! - stricter than it needs to be: a reason between `catch` and its block
//!   (`catch /* why */ {}`) is not seen, and a reason after a handler that is
//!   followed on its line by a new `{` is refused; the failure says where to
//!   put it instead. One trailing comment counts for every empty handler
//!   before it in the same statement.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: its helpers sit outside a #[test], where clippy.toml's test allowance does not reach (#1179)"
)]
// Every `allow` says why it is there (#2034).
#![warn(clippy::allow_attributes_without_reason)]

mod source_tree;

use source_tree::{relative, tracked_files};

/// Script extensions the check reads.
const SCRIPTS: &[&str] = &["js", "mjs", "cjs", "ts"];

/// Page extensions whose inline scripts the check reads (#1873).
const PAGES: &[&str] = &["html", "htm"];

/// `<script>` types that hold code: none given, a module, or one of the HTML
/// spec's JavaScript MIME types. Any other (`application/json`, a template)
/// holds data the reader would misread.
const CODE_SCRIPT_TYPES: &[&str] = &[
    "",
    "module",
    "application/ecmascript",
    "application/javascript",
    "application/x-ecmascript",
    "application/x-javascript",
    "text/ecmascript",
    "text/javascript",
    "text/javascript1.0",
    "text/javascript1.1",
    "text/javascript1.2",
    "text/javascript1.3",
    "text/javascript1.4",
    "text/javascript1.5",
    "text/jscript",
    "text/livescript",
    "text/x-ecmascript",
    "text/x-javascript",
];

/// Whether a lowercased `<script ...>` opening tag holds code. The type is
/// compared by its essence, the part before any `;` parameter, as browsers do.
fn is_code_script(tag: &str) -> bool {
    let attributes = tag.trim_start_matches("<script").trim_end_matches('>');
    // `type = "module"` is `type="module"` to a browser.
    let attributes = attributes
        .split('=')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("=");
    let value = attributes
        .match_indices("type=")
        .find(|&(at, _)| at == 0 || attributes.as_bytes()[at - 1].is_ascii_whitespace())
        .map_or("", |(at, _)| {
            let rest = &attributes[at + "type=".len()..];
            match rest.chars().next() {
                Some(quote @ ('"' | '\'')) => rest[1..].split(quote).next().unwrap_or(""),
                _ => rest.split_whitespace().next().unwrap_or(""),
            }
        });
    let essence = value.split(';').next().unwrap_or("").trim();
    CODE_SCRIPT_TYPES.contains(&essence)
}

/// An HTML page's inline scripts: the page with everything outside the code
/// `<script>` blocks blanked to spaces, line breaks kept, so a hit's line is
/// the page's line.
fn inline_scripts(page: &str) -> String {
    let lower = page.to_ascii_lowercase();
    let mut out: Vec<u8> = page
        .bytes()
        .map(|b| if b == b'\n' { b'\n' } else { b' ' })
        .collect();
    let mut from = 0;
    while let Some(open) = lower[from..].find("<script").map(|p| from + p) {
        // A `<script>` inside an HTML comment is not one: skip the comment.
        if let Some(comment) = lower[from..open].find("<!--").map(|p| from + p) {
            from = lower[comment + "<!--".len()..]
                .find("-->")
                .map_or(page.len(), |p| comment + "<!--".len() + p + "-->".len());
            continue;
        }
        let after_name = open + "<script".len();
        // `<scripts>` or `<script-x>` is another element.
        if !lower[after_name..].starts_with(|c: char| c == '>' || c.is_ascii_whitespace()) {
            from = after_name;
            continue;
        }
        let Some(tag_end) = lower[open..].find('>').map(|p| open + p + 1) else {
            break;
        };
        let close = lower[tag_end..]
            .find("</script")
            .map_or(page.len(), |p| tag_end + p);
        if is_code_script(&lower[open..tag_end]) {
            out[tag_end..close].copy_from_slice(&page.as_bytes()[tag_end..close]);
        }
        from = close;
    }
    // Only whole runs between ASCII `>` and `<` are copied, so every
    // character stays whole.
    String::from_utf8_lossy(&out).into_owned()
}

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
    /// The text ends inside a comment, string, template or regex: a sign the
    /// reader lost its place that unpaired brackets can miss (#1873).
    ends_inside: bool,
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
/// whether that is inside a new `${...}` (true) or after the closing backtick,
/// or `None` when the text runs to the end unclosed.
fn template_text(bytes: &[u8], code: &mut [u8], from: usize) -> Option<(usize, bool)> {
    let mut at = from;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'`' => {
                blank(code, from, at);
                return Some((at + 1, false));
            }
            b'$' if bytes.get(at + 1) == Some(&b'{') => {
                blank(code, from, at);
                return Some((at + 2, true));
            }
            _ => at += 1,
        }
    }
    blank(code, from, bytes.len());
    None
}

fn mask(src: &str) -> Masked {
    let bytes = src.as_bytes();
    let mut code = bytes.to_vec();
    let mut comments = Vec::new();
    // The brace depth at each open `${`: a `}` at that depth closes it and
    // the template's text goes on, so templates nest to any level.
    let mut templates: Vec<usize> = Vec::new();
    let mut depth = 0usize;
    let mut ends_inside = false;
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
                let Some((resume, in_expr)) = template_text(bytes, &mut code, at + 1) else {
                    ends_inside = true;
                    break;
                };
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
                let Some((resume, in_expr)) = template_text(bytes, &mut code, at + 1) else {
                    ends_inside = true;
                    break;
                };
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
                let closed = src[at + 2..].find("*/");
                ends_inside |= closed.is_none();
                let (text_end, end) =
                    closed.map_or((bytes.len(), bytes.len()), |p| (at + 2 + p, at + 2 + p + 2));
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
                ends_inside |= end >= bytes.len();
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
                ends_inside |= end >= bytes.len();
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
    Masked {
        code,
        comments,
        ends_inside: ends_inside || !templates.is_empty(),
    }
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

/// The handler that starts at `start`, the call's last argument, of the call
/// whose `(` is at `open`, when it does nothing; `end` is just past the
/// call's `)`.
fn empty_call_handler(code: &[u8], open: usize, start: usize) -> Option<Handler> {
    let call_end = close_of(code, open)?;
    let mut at = skip_space(code, start);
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

/// The `(` of a method call whose name ends at `after_word`, if one follows
/// (`p.catch?.(...)` too).
fn method_call_open(code: &[u8], after_word: usize) -> Option<usize> {
    let mut open = skip_space(code, after_word);
    if code.get(open..open + 2) == Some(b"?.") {
        open = skip_space(code, open + 2);
    }
    (code.get(open) == Some(&b'(')).then_some(open)
}

/// Where the second argument of the call whose `(` is at `open` starts, if
/// it has one.
fn second_argument(code: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, &byte) in code.get(open + 1..)?.iter().enumerate() {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            // The call's own `)` ends it with no second argument.
            b')' | b']' | b'}' => depth = depth.checked_sub(1)?,
            b',' if depth == 0 => return Some(open + 1 + offset + 1),
            _ => {}
        }
    }
    None
}

/// The empty handler of the `catch` at `at` (the method or the keyword), if
/// that is what it is.
fn empty_handler_at(code: &[u8], at: usize) -> Option<Handler> {
    let after_word = at + "catch".len();
    let before = code[..at].iter().rposition(|b| !b.is_ascii_whitespace())?;
    match code[before] {
        b'.' => {
            let open = method_call_open(code, after_word)?;
            empty_call_handler(code, open, open + 1)
        }
        b'}' => empty_catch_block(code, before, after_word),
        _ => None,
    }
}

/// The empty rejection handler, the second argument, of the `.then(` call
/// whose method name is at `at`, if it does nothing (#1873).
fn empty_rejection_handler_at(code: &[u8], at: usize) -> Option<Handler> {
    let before = code[..at].iter().rposition(|b| !b.is_ascii_whitespace())?;
    (code[before] == b'.').then_some(())?;
    let open = method_call_open(code, at + "then".len())?;
    empty_call_handler(code, open, second_argument(code, open)?)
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
    let Masked { code, comments, .. } = mask(src);
    let starts_word = |at: usize, word: &str| {
        eat_word(&code, at, word).is_some() && (at == 0 || !is_ident_byte(code[at - 1]))
    };
    let line_of = |at: usize| code[..at].iter().filter(|&&b| b == b'\n').count() + 1;
    let mut hits = Vec::new();
    for at in 0..code.len() {
        let handler = if starts_word(at, "catch") {
            empty_handler_at(&code, at)
        } else if starts_word(at, "then") {
            empty_rejection_handler_at(&code, at)
        } else {
            None
        };
        let Some(handler) = handler else {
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

/// Whether this reader lost its place in `text`: the blanked brackets do not
/// pair up, or the text ends inside a comment, string, template or regex.
fn reader_lost_its_place(text: &str) -> bool {
    let masked = mask(text);
    masked.ends_inside || !brackets_pair_up(&masked.code)
}

#[test]
fn every_empty_catch_handler_says_why() {
    let mut report = Vec::new();
    for path in tracked_files() {
        let has_extension_in = |list: &[&str]| {
            path.extension()
                .is_some_and(|e| list.iter().any(|s| e == *s))
        };
        let is_page = has_extension_in(PAGES);
        if !has_extension_in(SCRIPTS) && !is_page {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue; // deleted in the working tree
        };
        let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
        let text = if is_page { inline_scripts(&text) } else { text };
        if reader_lost_its_place(&text) {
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

#[test]
fn an_unterminated_template_at_the_end_of_a_file_fails_the_tree_guard() {
    // The `/` after `)` reads as a division, so the backtick opens a template
    // that runs to the end and hides both handlers with the brackets still
    // paired (#1873).
    let lost = "if (x) /`/.test(y);\np.catch(() => {});\nq.catch(() => {});";
    assert!(silent_catches(lost).is_empty());
    assert!(brackets_pair_up(&mask(lost).code));
    assert!(reader_lost_its_place(lost));
    for unclosed in ["let s = 'open", "let r = x = /open", "/* open"] {
        assert!(reader_lost_its_place(unclosed), "{unclosed}");
    }
    let read = "const t = `a ${b} c`;\np.catch(() => {});";
    assert!(!reader_lost_its_place(read));
}

#[test]
fn an_empty_rejection_handler_given_to_then_is_found() {
    for bare in [
        "p.then(ok, () => {});",
        "p.then((x) => go(x, 1), (e) => {});",
        "p?.then(ok, function () {});",
        "p.then?.(ok, async e => {});",
        "p.then(ok, () => undefined);",
        "p.then(ok, () => {},);",
        "p.then(\n  ok,\n  () => {},\n);",
    ] {
        assert_eq!(silent_catches(bare), vec![1], "{bare}");
    }
}

#[test]
fn a_then_whose_rejection_handler_does_something_or_says_why_passes() {
    for fine in [
        "p.then(ok);",
        "p.then(() => {});",
        "p.then(f(a, b));",
        "p.then(() => { go(1, 2); });",
        "p.then(ok, showError);",
        "p.then(ok, () => null);",
        "p.then(ok, (e) => { log(e); });",
        "p.then(ok, () => {}); // the callee already toasts",
        "p.then(ok, () => { /* best-effort */ });",
        "class Q { then(a, b) {} }",
    ] {
        assert!(silent_catches(fine).is_empty(), "{fine}");
    }
}

#[test]
fn an_inline_script_in_a_page_is_read_and_found_on_the_pages_line() {
    let page = "<!doctype html>\n<body>\n  <script type=\"module\">\n    go().catch(() => {});\n  </script>\n</body>";
    assert_eq!(silent_catches(&inline_scripts(page)), vec![4]);
    let classic = "<SCRIPT>\np.catch(() => {});\n</SCRIPT>";
    assert_eq!(silent_catches(&inline_scripts(classic)), vec![2]);
    // A type is compared by its essence, and every JavaScript MIME type counts.
    for tag in [
        "<script type=\"text/javascript; charset=utf-8\">",
        "<script type='application/x-javascript'>",
        "<script type=text/ecmascript>",
    ] {
        let page = format!("{tag}\np.catch(() => {{}});\n</script>");
        assert_eq!(silent_catches(&inline_scripts(&page)), vec![2], "{tag}");
    }
}

#[test]
fn a_pages_text_and_data_scripts_are_not_read() {
    for fine in [
        "<p>Never write p.catch(() => {}) here.</p>",
        "<script type=\"application/json\">{\"x\": \"p.catch(() => {})\"}</script>",
        "<script type=\"text/template\"><b>p.catch(() => {})</b></script>",
        "<script type = \"text/template\"><b>p.catch(() => {})</b></script>",
        "<scripts>p.catch(() => {})</scripts>",
        "<script src=\"/x.js\"></script>\n<p>p.catch(() => {})</p>",
        // A `<script>` inside an HTML comment starts no code (#1873).
        "<!-- <script> -->\n<p>p.catch(() => {})</p>",
        "<!--\n<script>\np.catch(() => {});\n</script>\n-->\n<p>text</p>",
    ] {
        let scripts = inline_scripts(fine);
        assert!(silent_catches(&scripts).is_empty(), "{fine}");
        assert_eq!(scripts.lines().count(), fine.lines().count(), "{fine}");
    }
}
