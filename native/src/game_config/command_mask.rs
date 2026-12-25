//! What the activity log may show of a console command: the command with the
//! value of any password it sets hidden (#1955). A Scheduled Command the
//! patcher could not write, or one a patched demo drops, is logged by its
//! text, and a password among them would land there with its value.
//!
//! The rule, the same as `goldsrc-hooks`' `command_mask` (both are tested on
//! `test-fixtures/secret_command_lines.txt`, and `source-checks`'
//! `command_mask_copies` fails when the code below the imports differs):
//! - a line holds one command per `;` or line break outside quotes;
//! - a command named like a password ([`is_secret_name`]: `rcon_password`,
//!   `sv_password`, `rcon`) keeps its name and loses its arguments;
//! - so does `setinfo` with a key named like one (`setinfo _pw x`);
//! - a quoted argument holding a space or `;` is a command line of its own
//!   (an `alias` or `bind` body) and is masked by the same rule.
//!
//! It errs towards hiding, like the name rule it builds on.

use super::values_view::is_secret_name;
use std::borrow::Cow;

/// What stands in for the hidden arguments.
pub const HIDDEN: &str = "<hidden>";

/// `line` with the arguments of every password command hidden; unchanged
/// (borrowed) when it sets none.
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

/// Which argument names the password, when `command` sets one: the command
/// itself, or `setinfo`'s key.
fn secret_name_at(command: &str, args: &[Arg]) -> Option<usize> {
    let name = &command[args.first()?.inner.clone()];
    if is_secret_name(name) {
        return Some(0);
    }
    let key = args.get(1)?;
    (name.eq_ignore_ascii_case("setinfo") && is_secret_name(&command[key.inner.clone()]))
        .then_some(1)
}

/// Appends `command` (one, no `;`) masked to `out`; says whether it hid
/// anything.
fn push_masked(out: &mut String, command: &str) -> bool {
    let args = args_of(command);
    if let Some(at) = secret_name_at(command, &args) {
        if args.len() <= at + 1 {
            out.push_str(command);
            return false;
        }
        out.push_str(&command[..args[at].end]);
        out.push(' ');
        out.push_str(HIDDEN);
        return true;
    }
    let mut changed = false;
    let mut copied = 0;
    for arg in args.iter().filter(|a| a.quoted) {
        let inner = &command[arg.inner.clone()];
        if !inner.contains(|c: char| c.is_whitespace() || c == ';') {
            continue;
        }
        if let Cow::Owned(hidden) = masked(inner) {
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
            checked += 1;
        }
        assert!(checked > 10, "{checked}");
    }

    #[test]
    fn a_line_with_no_password_is_borrowed_unchanged() {
        assert!(matches!(masked("ds_hud 0; echo hi"), Cow::Borrowed(_)));
    }
}
