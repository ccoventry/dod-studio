//! What the activity log may show, and a take's record may keep, of a console
//! command: the command with the value of any password it sets hidden (#1955,
//! #2450). A Scheduled Command the patcher could not write, or one a patched
//! demo drops, is logged by its text, and every take records the commands it
//! was captured with (`hlcr::take_settings`), so a password among them would
//! land in a file people share.
//!
//! The rule, the same as `goldsrc-hooks`' `command_mask` (both are tested on
//! `test-fixtures/secret_command_lines.txt`, and `source-checks`'
//! `command_mask_copies` fails when the code below the imports differs):
//! - a line holds one command per `;` or line break outside quotes;
//! - a command named like a password ([`is_secret_name`]: `rcon_password`,
//!   `sv_password`, `rcon`) keeps its name and loses its arguments;
//! - so does `setinfo` with a key named like one (`setinfo _pw x`, or a
//!   quoted key whose first word is one);
//! - `connect` and `listen` keep their address and lose the rest
//!   (`connect 1.2.3.4:27015 password x`), as the connect guard shows them;
//!   a quoted address keeps its first word (`connect "1.2.3.4 password x"`);
//! - a quoted argument holding a space or `;` is a command line of its own
//!   (an `alias` or `bind` body, or a quoted name such as
//!   `"rcon_password x"`) and is masked by the same rule;
//! - so is an unquoted `alias` or `bind` body (from the third argument on,
//!   which the engine joins into one, quotes removed), the line `cmd`
//!   forwards and the text `echo` prints (from the second), which is read
//!   as a comment when it is no password command itself;
//! - a `//` comment loses what follows the first name in it that is like a
//!   password (`// rcon_password x`, `// password: x`), and is otherwise
//!   masked as a command (`// connect 1.2.3.4 x`): a line switched off still
//!   holds its value. All its text goes when the command before it had
//!   something hidden (`alias go rcon_password x // was y`).
//!
//! It errs towards hiding, like the name rule it builds on.

use super::values_view::is_secret_name;
use std::borrow::Cow;

/// What stands in for the hidden arguments.
pub const HIDDEN: &str = "<hidden>";

/// `line` with the arguments of every password command hidden; borrowed when
/// it sets none, and the same text when they are hidden already.
pub fn masked(line: &str) -> Cow<'_, str> {
    let mut out = String::new();
    let mut changed = false;
    let mut start = 0;
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' | '\n' if !quoted => {
                changed |= push_masked(&mut out, &line[start..i]);
                out.push(c);
                start = i + 1;
            }
            _ => {}
        }
    }
    changed |= push_masked(&mut out, &line[start..]);
    if changed {
        Cow::Owned(out)
    } else {
        Cow::Borrowed(line)
    }
}

/// One argument of a command: where it sits in it, and its text without
/// quotes.
struct Arg {
    end: usize,
    inner: std::ops::Range<usize>,
    quoted: bool,
}

/// Splits one command into arguments the way the engine does: a quoted
/// string (to the next quote, or the end) or a run of non-space characters.
fn args_of(command: &str) -> Vec<Arg> {
    let bytes = command.as_bytes();
    let mut args = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if bytes[i] == b'"' {
            let inner_start = i + 1;
            let inner_end = command[inner_start..]
                .find('"')
                .map_or(bytes.len(), |n| inner_start + n);
            let end = (inner_end + 1).min(bytes.len());
            args.push(Arg {
                end,
                inner: inner_start..inner_end,
                quoted: true,
            });
            i = end;
        } else {
            let start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'"' {
                i += 1;
            }
            args.push(Arg {
                end: i,
                inner: start..i,
                quoted: false,
            });
        }
    }
    args
}

/// The last argument a log shows of `command` when it may carry a password:
/// the command itself or `setinfo`'s key when they name one, or `connect`'s
/// and `listen`'s address.
fn secret_name_at(command: &str, args: &[Arg]) -> Option<usize> {
    let name = &command[args.first()?.inner.clone()];
    if is_secret_name(name) {
        return Some(0);
    }
    if name.eq_ignore_ascii_case("connect") || name.eq_ignore_ascii_case("listen") {
        return Some(1);
    }
    // A quoted key is judged by its first word (`setinfo "_pw abc" x`).
    let key = command[args.get(1)?.inner.clone()]
        .split_whitespace()
        .next()?;
    (name.eq_ignore_ascii_case("setinfo") && is_secret_name(key)).then_some(1)
}

/// The argument the command line inside `command` starts at, for a command
/// whose arguments the engine joins into one: an `alias` or `bind` body
/// (from the third argument), the line `cmd` forwards or what `echo` prints
/// (from the second), which can be a command typed after it (#2273). None when
/// there is none, or when it is one quoted argument, which [`masked_quoted`]
/// reads.
fn joined_line_from(command: &str, args: &[Arg]) -> Option<usize> {
    let name = &command[args.first()?.inner.clone()];
    let first = if name.eq_ignore_ascii_case("alias") || name.eq_ignore_ascii_case("bind") {
        2
    } else if name.eq_ignore_ascii_case("cmd") || name.eq_ignore_ascii_case("echo") {
        1
    } else {
        return None;
    };
    let rest = args.get(first..)?;
    match rest {
        [] | [Arg { quoted: true, .. }] => None,
        _ => Some(first),
    }
}

/// A quoted argument's text masked as a command line of its own, when it
/// holds a space or `;` and sets a password.
fn masked_quoted(command: &str, arg: &Arg) -> Option<String> {
    let inner = &command[arg.inner.clone()];
    if !arg.quoted || !inner.contains(|c: char| c.is_whitespace() || c == ';') {
        return None;
    }
    match masked(inner) {
        Cow::Owned(hidden) => Some(hidden),
        Cow::Borrowed(_) => None,
    }
}

/// The text a log shows inside `connect`'s or `listen`'s quoted address when
/// more follows its first word there (`connect "1.2.3.4 password x"`): that
/// word, then [`HIDDEN`].
fn masked_address(command: &str, args: &[Arg]) -> Option<String> {
    let name = &command[args.first()?.inner.clone()];
    let address = args.get(1).filter(|arg| arg.quoted)?;
    if !name.eq_ignore_ascii_case("connect") && !name.eq_ignore_ascii_case("listen") {
        return None;
    }
    let inner = &command[address.inner.clone()];
    let word = inner.len() - inner.trim_start().len();
    let word_end = inner[word..].find(char::is_whitespace).map(|n| word + n)?;
    (!inner[word_end..].trim().is_empty()).then(|| format!("{} {HIDDEN}", &inner[..word_end]))
}

/// The argument `command`'s `//` comment starts at: the first unquoted one
/// that opens with it.
fn comment_at(command: &str, args: &[Arg]) -> Option<usize> {
    args.iter()
        .position(|arg| !arg.quoted && command[arg.inner.clone()].starts_with("//"))
}

/// A comment's text with what follows the first password name in it hidden;
/// None when it names none, or nothing follows. A name is any run of letters,
/// digits and `_`, since a comment can be prose or a note
/// (`// password=x`). A closing quote among what is hidden stays, so the
/// commands after the comment's `;` still read as before.
fn masked_comment(comment: &str) -> Option<String> {
    let is_name_char = |c: char| c.is_alphanumeric() || c == '_';
    let mut end = 0;
    for run in comment.split_inclusive(|c| !is_name_char(c)) {
        let name = run.trim_end_matches(|c| !is_name_char(c));
        if is_secret_name(name) {
            let (shown, rest) = comment.split_at(end + name.len());
            let follows = !rest
                .trim_matches(|c: char| c.is_whitespace() || c == '"')
                .is_empty();
            let quote = if rest.matches('"').count() % 2 == 1 {
                "\""
            } else {
                ""
            };
            return follows.then(|| format!("{shown} {HIDDEN}{quote}"));
        }
        end += run.len();
    }
    None
}

/// An `echo` whose text names a password further in (`echo my password x`),
/// read as a comment's: `echo` itself, then the text with the rest hidden.
/// None when that changes nothing, or a real comment follows, which is read
/// as one already.
fn masked_echo(command: &str) -> Option<String> {
    let args = args_of(command);
    let name = args.first()?;
    if !command[name.inner.clone()].eq_ignore_ascii_case("echo")
        || comment_at(command, &args).is_some()
    {
        return None;
    }
    let (shown, text) = command.split_at(name.end);
    let hidden = masked_comment(text)?;
    (hidden != text).then(|| format!("{shown}{hidden}"))
}

/// Appends `command` (one, no `;`) masked to `out`; says whether it hid
/// anything.
fn push_masked(out: &mut String, command: &str) -> bool {
    let from = out.len();
    let changed = push_masked_command(out, command);
    let Some(hidden) = masked_echo(&out[from..]) else {
        return changed;
    };
    out.truncate(from);
    out.push_str(&hidden);
    true
}

/// Appends `command`, whose `//` comment starts at `start`, masked to `out`:
/// the command before it as if it stood alone, then the comment, all of it
/// hidden when that command set a password. Says whether it hid anything.
fn push_masked_comment(out: &mut String, command: &str, start: usize) -> bool {
    let before = command[..start].trim_end();
    let changed = push_masked(out, before);
    out.push_str(&command[before.len()..start]);
    if changed {
        // A note beside a password may hold another one (`// was x`).
        out.push_str("// ");
        out.push_str(HIDDEN);
        return true;
    }
    let comment = &command[start..];
    if let Some(hidden) = masked_comment(comment) {
        out.push_str(&hidden);
        return true;
    }
    let text = comment.trim_start_matches(|c: char| c == '/' || c.is_whitespace());
    out.push_str(&comment[..comment.len() - text.len()]);
    push_masked(out, text)
}

/// [`push_masked`] but for what an `echo` names further in.
fn push_masked_command(out: &mut String, command: &str) -> bool {
    let args = args_of(command);
    let comment = comment_at(command, &args);
    // `//password=x` is a comment, not a command with a password-like name.
    if let Some(at) = secret_name_at(command, &args).filter(|_| comment != Some(0)) {
        let Some(last) = args.get(at) else {
            out.push_str(command);
            return false;
        };
        let hidden = masked_address(command, &args).or_else(|| masked_quoted(command, last));
        let more = args.len() > at + 1;
        // A line masked before stays as it is, its spaces too.
        let masked_before = command[last.end..].trim() == HIDDEN;
        if hidden.is_none() && (!more || masked_before) {
            out.push_str(command);
            return masked_before;
        }
        match hidden {
            Some(hidden) => {
                out.push_str(&command[..last.inner.start]);
                out.push_str(&hidden);
                out.push_str(&command[last.inner.end..last.end]);
            }
            None => out.push_str(&command[..last.end]),
        }
        if more {
            out.push(' ');
            out.push_str(HIDDEN);
        } else {
            out.push_str(&command[last.end..]);
        }
        return true;
    }
    if let Some(at) = comment {
        return push_masked_comment(out, command, args[at].inner.start);
    }
    if let Some(first) = joined_line_from(command, &args) {
        // Masked as the engine joins it, quotes removed (`alias go "echo hi;"
        // rcon_password q` sets the password), else as typed.
        let start = args[first - 1].end;
        let body: Vec<Cow<str>> = args[first..]
            .iter()
            .map(|arg| {
                masked_quoted(command, arg)
                    .map_or(Cow::Borrowed(&command[arg.inner.clone()]), Cow::Owned)
            })
            .collect();
        if let Cow::Owned(joined) = masked(&body.join(" ")) {
            let typed: Vec<&str> = args[first..]
                .iter()
                .map(|arg| &command[arg.inner.clone()])
                .collect();
            if joined == typed.join(" ") {
                out.push_str(command);
                return true;
            }
            out.push_str(&command[..start]);
            out.push(' ');
            out.push_str(&joined);
            return true;
        }
        // Without a quote that is the same line again. Reading it once more
        // would double the work at each of a run of `echo`s.
        if args[first..].iter().any(|arg| arg.quoted)
            && let Cow::Owned(rest) = masked(&command[start..])
        {
            out.push_str(&command[..start]);
            out.push_str(&rest);
            return true;
        }
    }
    let mut changed = false;
    let mut copied = 0;
    for arg in &args {
        if let Some(hidden) = masked_quoted(command, arg) {
            out.push_str(&command[copied..arg.inner.start]);
            out.push_str(&hidden);
            copied = arg.inner.end;
            changed = true;
        }
    }
    out.push_str(&command[copied..]);
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The other crate's copy of the rule is tested on the same list.
    #[test]
    fn the_shared_command_lines_mask_as_listed() {
        let list = include_str!("../../../test-fixtures/secret_command_lines.txt");
        let mut checked = 0;
        for line in list
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
        {
            let (command, want) = line
                .split_once('\t')
                .expect("a command, a tab, the log text");
            assert_eq!(masked(command), want, "{command}");
            assert_eq!(masked(want), want, "{command}, masked twice");
            checked += 1;
        }
        assert!(checked > 10, "{checked}");
    }

    #[test]
    fn a_long_run_of_slashes_is_left_as_it_is() {
        let line = "/".repeat(100_000);
        assert_eq!(masked(&line), line);
    }

    #[test]
    fn a_long_run_of_echoes_is_left_as_it_is() {
        let line = "echo ".repeat(200) + "hi";
        assert_eq!(masked(&line), line);
    }

    #[test]
    fn a_line_with_no_password_is_borrowed_unchanged() {
        assert!(matches!(masked("ds_hud 0; echo hi"), Cow::Borrowed(_)));
    }
}
