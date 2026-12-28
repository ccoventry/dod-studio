//! Email addresses in a crash dump or a log: masked whole, wherever they
//! stand.

use super::units::{Units, Width, match_literal, run_end};
use super::{Mode, PROGRAM_EXTENSIONS, Ticker};
use crate::problem_report::cut_paths::FILE_EXTENSIONS;

/// The longest part before the `@`, and the longest domain, a mail server
/// takes.
const MAX_LOCAL_UNITS: usize = 64;
const MAX_DOMAIN_UNITS: usize = 253;

/// The files' endings that are domains' too.
const DOMAIN_LIKE_EXTENSIONS: [&str; 5] = ["com", "md", "mov", "py", "zip"];

/// How an address's `@` is written in a URL and in JSON.
const ENCODED_AT: [&str; 2] = ["%40", "\\u0040"];

/// How a domain's last name starts when it is in another script.
const ENCODED_NAME_START: &str = "xn--";

/// Whether `ending` makes `a@b.<ending>` a file's name (`jane@2x.png`).
fn names_a_file(ending: &str, mode: Mode) -> bool {
    let files: &[&str] = match mode {
        Mode::Dump => &PROGRAM_EXTENSIONS,
        Mode::Text => &FILE_EXTENSIONS,
    };
    !DOMAIN_LIKE_EXTENSIONS.contains(&ending) && files.contains(&ending)
}

/// Whether the unit at `at` can be in the part before the `@`: a letter, a
/// digit or a mark an address holds. Of the letters that aren't ASCII only the
/// Western ones, and in 8-bit text only where they can't be the byte Windows
/// keeps right before a string.
fn is_local_unit(units: &Units<'_>, at: usize) -> bool {
    let Some(unit) = units.get(at) else {
        return false;
    };
    if let Ok(b) = u8::try_from(unit)
        && b.is_ascii()
    {
        return b.is_ascii_alphanumeric() || b"._%+-'".contains(&b);
    }
    match units.width {
        Width::Wide => (0xC0..0x250).contains(&unit),
        Width::Narrow => {
            unit >= 0xC0
                || units
                    .before(at)
                    .is_some_and(|lead| (0xC3..0xCA).contains(&lead))
        }
    }
}

/// Where the part before the `@` at `at` in a dump starts, or `None` when there is
/// none. It starts with a letter or a digit: a mark before that is the
/// text's (`'jane@mail.example'`).
fn local_start(units: &Units<'_>, at: usize) -> Option<usize> {
    let step = units.width.bytes();
    let mut start = None;
    let mut before = at;
    for _ in 0..MAX_LOCAL_UNITS {
        match before.checked_sub(step) {
            Some(pos) if is_local_unit(units, pos) => before = pos,
            _ => break,
        }
        if units
            .get(before)
            .is_some_and(|u| u > 0x7F || is_alphanumeric(u))
        {
            start = Some(before);
        }
    }
    start
}

fn is_alphanumeric(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|b| b.is_ascii_alphanumeric())
}

/// The length of the domain at the start of `text`: two names or more with a
/// full stop between, the last of letters only and no file's ending. A
/// longer run can go on past it (`mail.example.` at the end of a sentence).
fn domain_len(text: &str, mode: Mode) -> Option<usize> {
    let mut end = 0;
    let mut best = None;
    for (i, name) in text.split('.').enumerate() {
        if name.is_empty() || name.starts_with('-') || name.ends_with('-') {
            break;
        }
        end += name.len() + usize::from(i > 0);
        let is_an_ending = name.starts_with(ENCODED_NAME_START)
            || (name.len() >= 2 && name.chars().all(char::is_alphabetic));
        if i > 0 && is_an_ending {
            best = (!names_a_file(&name.to_ascii_lowercase(), mode)).then_some(end);
        }
    }
    best
}

/// Where the domain at `at` ends in a dump, or `None` when none starts there.
/// One that runs to the end of its piece of memory counts without an ending:
/// the rest is lost.
fn domain_end(units: &Units<'_>, at: usize) -> Option<usize> {
    let step = units.width.bytes();
    let end = run_end(units, at, MAX_DOMAIN_UNITS, |u| {
        is_alphanumeric(u) || u == u16::from(b'.') || u == u16::from(b'-')
    });
    let text: String = (at..end)
        .step_by(step)
        .filter_map(|k| units.get(k).and_then(|u| u8::try_from(u).ok()))
        .map(char::from)
        .collect();
    let len = if units.get(end).is_none() {
        Some(text.trim_end_matches('.').len()).filter(|&len| len > 0)
    } else {
        domain_len(&text, Mode::Dump)
    };
    len.map(|len| at + len * step)
}

/// Where the address in a text with its `@` from `at` to `after` starts and
/// ends: like [`local_start`] and [`domain_end`], but a text is known to be
/// one, so the letters of every script count.
fn address_in_text(text: &[u8], at: usize, after: usize) -> Option<(usize, usize)> {
    const MAX_CHAR_BYTES: usize = 4;
    let is_boundary = |&k: &usize| text.get(k).is_none_or(|b| b & 0xC0 != 0x80);
    let from = (at.saturating_sub(MAX_LOCAL_UNITS * MAX_CHAR_BYTES)..=at).find(is_boundary)?;
    let local = std::str::from_utf8(&text[from..at]).ok()?;
    let start = local
        .char_indices()
        .rev()
        .take(MAX_LOCAL_UNITS)
        .take_while(|(_, c)| c.is_alphanumeric() || "._%+-'".contains(*c))
        .filter(|(_, c)| c.is_alphanumeric())
        .last()
        .map(|(k, _)| from + k)?;
    let to = (after..=text.len().min(after + MAX_DOMAIN_UNITS)).rfind(is_boundary)?;
    let domain = std::str::from_utf8(&text[after..to]).ok()?;
    let is_in_domain = |c: char| c.is_alphanumeric() || c == '.' || c == '-';
    let domain = &domain[..domain.find(|c| !is_in_domain(c)).unwrap_or(domain.len())];
    domain_len(domain, Mode::Text).map(|len| (start, after + len))
}

/// Masks every email address, its `@` encoded ([`ENCODED_AT`]) or not.
/// Returns how many.
pub(super) fn mask_emails(units: &mut Units<'_>, mode: Mode, ticker: &mut Ticker<'_>) -> usize {
    let step = units.width.bytes();
    let encoded = ENCODED_AT.map(|e| units.width.encode(e));
    let mut masked = 0;
    let mut at = 0;
    while at < units.bytes.len() {
        ticker.at(at);
        let after = match units.bytes[at] {
            b'@' => units.get(at).filter(|&u| u == 0x40).map(|_| at + step),
            b'%' | b'\\' => encoded.iter().find_map(|e| match_literal(units, at, e)),
            _ => None,
        };
        let found = after.and_then(|after| match mode {
            Mode::Text => address_in_text(units.bytes, at, after),
            Mode::Dump => Some((local_start(units, at)?, domain_end(units, after)?)),
        });
        match found {
            Some((start, end)) => {
                units.mask_run(start, (end - start) / step);
                masked += 1;
                at = end;
            }
            None => at += 1,
        }
    }
    masked
}
