//! Email addresses in a crash dump or a log: masked whole, wherever they
//! stand.

use super::units::{Units, Width, match_literal};
use super::{Mode, PROGRAM_EXTENSIONS, Ticker};
use crate::problem_report::cut_paths::FILE_EXTENSIONS;

/// The longest part before the `@`, and the longest domain, a mail server
/// takes.
const MAX_LOCAL_UNITS: usize = 64;
const MAX_DOMAIN_UNITS: usize = 253;

/// A file's ending that is a domain's too.
const DOMAIN_LIKE_EXTENSION: &str = "com";

/// Whether `ending` makes `a@b.<ending>` a file's name (`jane@2x.png`).
fn names_a_file(ending: &str, mode: Mode) -> bool {
    let files: &[&str] = match mode {
        Mode::Dump => &PROGRAM_EXTENSIONS,
        Mode::Text => &FILE_EXTENSIONS,
    };
    ending != DOMAIN_LIKE_EXTENSION && files.contains(&ending)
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

/// Where the part before the `@` at `at` starts, or `None` when there is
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
        let is_an_ending = name.len() >= 2 && name.bytes().all(|b| b.is_ascii_alphabetic());
        if i > 0 && is_an_ending {
            best = (!names_a_file(&name.to_ascii_lowercase(), mode)).then_some(end);
        }
    }
    best
}

/// Where the domain at `at` ends, or `None` when none starts there.
fn domain_end(units: &Units<'_>, at: usize, mode: Mode) -> Option<usize> {
    let step = units.width.bytes();
    let text: String = (0..MAX_DOMAIN_UNITS)
        .map_while(|k| units.get(at + k * step))
        .map_while(|u| u8::try_from(u).ok())
        .take_while(|b| b.is_ascii_alphanumeric() || b".-".contains(b))
        .map(char::from)
        .collect();
    domain_len(&text, mode).map(|len| at + len * step)
}

/// Masks every email address, its `@` URL-encoded (`%40`) or not. Returns how
/// many.
pub(super) fn mask_emails(units: &mut Units<'_>, mode: Mode, ticker: &mut Ticker<'_>) -> usize {
    let step = units.width.bytes();
    let encoded_at = units.width.encode("%40");
    let mut masked = 0;
    let mut at = 0;
    while at < units.bytes.len() {
        ticker.at(at);
        let after = match units.bytes[at] {
            b'@' => units.get(at).filter(|&u| u == 0x40).map(|_| at + step),
            b'%' => match_literal(units, at, &encoded_at),
            _ => None,
        };
        let found = after.and_then(|after| {
            let end = domain_end(units, after, mode)?;
            Some((local_start(units, at)?, end))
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
