//! The user's own name in a crash dump as a word of its own or a part of a
//! name, outside the paths [`super::paths`] knows: a piece of memory can hold
//! the end of a path or of a variable whose start is lost (`\jane\bin;C:\`),
//! and a program can keep the name by itself. What is the user's name and what
//! is only spelled like it (a map, a setting, an everyday word) follows the
//! logs' rules ([`user_name`]).

use super::units::{Units, Width, first_units, match_literal, name_patterns};
use super::{PROGRAM_EXTENSIONS, Ticker};
use crate::problem_report::identity::Identity;
use crate::problem_report::user_name::{self, MAX_WORD_LEN, Spelling};

/// A name shorter than this turns up by chance in a dump's code and numbers,
/// so in 8-bit text it has to stand between text or the ends of a string.
const MIN_BYTES_ANYWHERE: usize = 4;

/// One way a dump can hold a spelling of the name.
struct Pattern {
    units: Vec<u16>,
    /// Which of the spellings it is one of.
    spelling: usize,
}

/// Whether `unit` is text that can belong to the name or the word it stands
/// in. Binary data read as UTF-16 is full of letters of other scripts, which
/// would hide a real name standing next to one.
fn is_text(unit: u16, width: Width) -> bool {
    (0x20..0x7F).contains(&unit) || (width == Width::Wide && (0xA0..0x250).contains(&unit))
}

/// The text before `at` and after `end`, up to where it stops being text.
fn text_around(units: &Units<'_>, at: usize, end: usize) -> (String, String) {
    let step = units.width.bytes();
    let char_at = |pos: usize| {
        let unit = units.get(pos).filter(|&u| is_text(u, units.width))?;
        char::from_u32(u32::from(unit))
    };
    let mut before: Vec<char> = (1..=MAX_WORD_LEN)
        .map_while(|k| char_at(at.checked_sub(k * step)?))
        .collect();
    before.reverse();
    let after = (0..MAX_WORD_LEN)
        .map_while(|k| char_at(end + k * step))
        .collect();
    (before.into_iter().collect(), after)
}

/// The units from `at` to `end` as text.
fn decoded(units: &Units<'_>, at: usize, end: usize) -> String {
    match units.width {
        Width::Narrow => String::from_utf8_lossy(&units.bytes[at..end]).into_owned(),
        Width::Wide => char::decode_utf16((at..end).step_by(2).map_while(|p| units.get(p)))
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect(),
    }
}

/// Whether `unit` can stand next to a short name: text, or a string's end.
fn is_text_or_end(unit: Option<u16>) -> bool {
    unit.is_none_or(|u| u == 0 || (0x20..0x7F).contains(&u))
}

/// Whether the word that `after` is the rest of is a program's file
/// (`jane.dll`, `jane-ui.pdb`), whose name a debugger needs.
fn ends_a_program_file(after: &str) -> bool {
    let is_in_name = |c: char| c.is_alphanumeric() || "_-.".contains(c);
    let rest = &after[..after.find(|c| !is_in_name(c)).unwrap_or(after.len())];
    let extension = rest.trim_end_matches('.').rsplit_once('.');
    extension.is_some_and(|(_, e)| PROGRAM_EXTENSIONS.iter().any(|p| p.eq_ignore_ascii_case(e)))
}

/// Whether the match from `at` to `end` is the user's name and not a part of
/// something else.
fn is_the_name(units: &Units<'_>, at: usize, end: usize, spelling: &Spelling) -> bool {
    let is_short = units.width == Width::Narrow && end - at < MIN_BYTES_ANYWHERE;
    if is_short && !(is_text_or_end(units.before(at)) && is_text_or_end(units.get(end))) {
        return false;
    }
    let (before, after) = text_around(units, at, end);
    if ends_a_program_file(&after) {
        return false;
    }
    let text = format!("{before}{}{after}", decoded(units, at, end));
    user_name::is_the_user_name(&text, before.len(), text.len() - after.len(), spelling)
}

/// Every form of the spellings in `width`, the ANSI one of the profile's name
/// included, in the spellings' order (the longest first).
fn patterns(identity: &Identity, spellings: &[Spelling], width: Width) -> Vec<Pattern> {
    spellings
        .iter()
        .enumerate()
        .flat_map(|(i, spelling)| {
            let ansi = identity
                .ansi_name
                .as_deref()
                .filter(|_| identity.profile_name() == Some(spelling.text.as_str()));
            name_patterns(&spelling.text, ansi, width)
                .into_iter()
                .map(move |units| Pattern { units, spelling: i })
        })
        .collect()
}

/// Masks the user's own name wherever it is that ([`is_the_name`]). Returns
/// how many.
pub(super) fn mask_own_name(
    units: &mut Units<'_>,
    identity: &Identity,
    ticker: &mut Ticker<'_>,
) -> usize {
    let width = units.width;
    let spellings = user_name::spellings(identity);
    let patterns = patterns(identity, &spellings, width);
    if patterns.is_empty() {
        return 0;
    }
    let refs: Vec<&[u16]> = patterns.iter().map(|p| p.units.as_slice()).collect();
    let firsts = first_units(&refs, width);
    let mut masked = 0;
    let mut at = 0;
    while at < units.bytes.len() {
        ticker.at(at);
        if !units.folded_at(at).is_some_and(|u| firsts.contains(&u)) {
            at += 1;
            continue;
        }
        let hit = patterns.iter().find_map(|p| {
            let end = match_literal(units, at, &p.units)?;
            is_the_name(units, at, end, &spellings[p.spelling]).then_some((end, p.units.len()))
        });
        match hit {
            Some((end, len)) => {
                units.mask_run(at, len);
                masked += 1;
                at = end;
            }
            None => at += 1,
        }
    }
    masked
}
