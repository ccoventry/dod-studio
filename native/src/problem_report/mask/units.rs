//! A crash dump read as text: code units of one width from any byte
//! offset, and the matching the masking passes share.

use std::ops::Range;

use crate::problem_report::code_page::decoded;
use crate::problem_report::identity::ENCODED_SEPARATORS;

/// What a masked unit becomes.
const MASK: u8 = b'x';

/// How wide a code unit is in the text being searched.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Width {
    /// One byte: UTF-8 or the ANSI code page.
    Narrow,
    /// Two bytes, little-endian: UTF-16.
    Wide,
}

impl Width {
    pub(super) fn bytes(self) -> usize {
        match self {
            Self::Narrow => 1,
            Self::Wide => 2,
        }
    }

    pub(super) fn encode(self, text: &str) -> Vec<u16> {
        match self {
            Self::Narrow => text.bytes().map(u16::from).collect(),
            Self::Wide => text.encode_utf16().collect(),
        }
    }
}

/// A dump read as code units of one width, from any byte offset (a UTF-16
/// string need not start at an even one).
pub(super) struct Units<'a> {
    pub(super) bytes: &'a mut [u8],
    pub(super) width: Width,
}

impl Units<'_> {
    pub(super) fn get(&self, at: usize) -> Option<u16> {
        match self.width {
            Width::Narrow => self.bytes.get(at).map(|&b| u16::from(b)),
            Width::Wide => Some(u16::from_le_bytes([
                *self.bytes.get(at)?,
                *self.bytes.get(at + 1)?,
            ])),
        }
    }

    /// The unit before `at`, or `None` at the start.
    pub(super) fn before(&self, at: usize) -> Option<u16> {
        at.checked_sub(self.width.bytes()).and_then(|b| self.get(b))
    }

    /// The unit at `at`, folded ([`folded`]).
    pub(super) fn folded_at(&self, at: usize) -> Option<u32> {
        self.get(at).map(|u| folded(u, self.width))
    }

    /// Overwrites `len_units` units from `at` with [`MASK`].
    pub(super) fn mask_run(&mut self, at: usize, len_units: usize) {
        for k in 0..len_units {
            let pos = at + k * self.width.bytes();
            self.bytes[pos] = MASK;
            if self.width == Width::Wide {
                self.bytes[pos + 1] = 0;
            }
        }
    }

    /// Whether the `len_units` units from `at` are [`MASK`] already.
    pub(super) fn is_masked(&self, at: usize, len_units: usize) -> bool {
        (0..len_units).all(|k| self.get(at + k * self.width.bytes()) == Some(u16::from(MASK)))
    }
}

/// `unit` in lower case: any letter for UTF-16, ASCII letters for 8-bit
/// (whose other bytes mean different letters in different code pages).
pub(super) fn folded(unit: u16, width: Width) -> u32 {
    // ASCII first: most of a dump's units, and Unicode case folding on
    // each of them made a 25 MB dump's UTF-16 passes take over a second.
    if width == Width::Wide
        && unit >= 0x80
        && let Some(c) = char::from_u32(u32::from(unit))
    {
        return c.to_lowercase().next().map_or(u32::from(unit), u32::from);
    }
    if (u16::from(b'A')..=u16::from(b'Z')).contains(&unit) {
        u32::from(unit + 32)
    } else {
        u32::from(unit)
    }
}

/// Whether `unit` is a letter, a digit or a mark of a European alphabet.
/// Binary data read as UTF-16 is full of letters of the other scripts, and
/// 8-bit data of bytes that are a letter in some code page, so those say
/// nothing.
pub(super) fn is_text_unit(unit: u16, width: Width) -> bool {
    (0x20..0x7F).contains(&unit) || (width == Width::Wide && (0xA0..0x590).contains(&unit))
}

/// The text in `range`, or `None` when it is none.
pub(super) fn text_of(units: &Units<'_>, range: &Range<usize>) -> Option<String> {
    match units.width {
        Width::Narrow => decoded(&units.bytes[range.clone()]),
        Width::Wide => {
            let held = range
                .clone()
                .step_by(units.width.bytes())
                .map_while(|at| units.get(at));
            char::decode_utf16(held).collect::<Result<_, _>>().ok()
        }
    }
}

/// The folded first units of `patterns`, each once: a pass skips any
/// offset whose unit is none of them on that unit alone.
pub(super) fn first_units(patterns: &[&[u16]], width: Width) -> Vec<u32> {
    let mut out: Vec<u32> = patterns
        .iter()
        .filter_map(|p| p.first().map(|&u| folded(u, width)))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The offset just past `literal` at `at`, in any case, or `None`.
pub(super) fn match_literal(units: &Units<'_>, at: usize, literal: &[u16]) -> Option<usize> {
    let step = units.width.bytes();
    let mut pos = at;
    for &want in literal {
        let got = units.get(pos)?;
        if folded(got, units.width) != folded(want, units.width) {
            return None;
        }
        pos += step;
    }
    Some(pos)
}

/// The offset past the units from `at` on that `belongs` takes, at most
/// `max` of them.
pub(super) fn run_end(
    units: &Units<'_>,
    at: usize,
    max: usize,
    belongs: impl Fn(u16) -> bool,
) -> usize {
    let mut end = at;
    let mut count = 0;
    while count < max && units.get(end).is_some_and(&belongs) {
        end += units.width.bytes();
        count += 1;
    }
    end
}

/// Whether a URL-encoded character (`%3D`) ends right before `at`: its last
/// unit reads as a letter or a digit, but what comes after starts a word.
pub(super) fn follows_an_encoded_character(units: &Units<'_>, at: usize) -> bool {
    let step = units.width.bytes();
    let is_hex = |pos| {
        units
            .get(pos)
            .and_then(|u| u8::try_from(u).ok())
            .is_some_and(|b| b.is_ascii_hexdigit())
    };
    at.checked_sub(3 * step).is_some_and(|start| {
        unit_is(units, start, b'%') && is_hex(start + step) && is_hex(start + 2 * step)
    })
}

/// Whether the unit at `at` is `ch`.
pub(super) fn unit_is(units: &Units<'_>, at: usize, ch: u8) -> bool {
    units.get(at) == Some(u16::from(ch))
}

/// Whether `unit` is `\` or `/`.
pub(super) fn is_separator(unit: u16) -> bool {
    unit == u16::from(b'\\') || unit == u16::from(b'/')
}

/// [`ENCODED_SEPARATORS`] in `width`.
pub(super) fn encoded_separators(width: Width) -> Vec<Vec<u16>> {
    ENCODED_SEPARATORS.iter().map(|e| width.encode(e)).collect()
}

/// The offset past one `\`, `/`, `%5C` or `%2F` at `at`, or `None`.
fn match_separator(units: &Units<'_>, at: usize, encoded: &[Vec<u16>]) -> Option<usize> {
    if units.get(at).is_some_and(is_separator) {
        return Some(at + units.width.bytes());
    }
    encoded.iter().find_map(|e| match_literal(units, at, e))
}

/// The offset past a run of one or more separators at `at`, or `None`.
pub(super) fn match_separators(
    units: &Units<'_>,
    at: usize,
    encoded: &[Vec<u16>],
) -> Option<usize> {
    let mut pos = at;
    while let Some(next) = match_separator(units, pos, encoded) {
        pos = next;
    }
    (pos > at).then_some(pos)
}

/// The offset where the run of separators that ends at `end` starts, and
/// how many separators it holds (plain or encoded).
pub(super) fn separators_before(
    units: &Units<'_>,
    end: usize,
    encoded: &[Vec<u16>],
) -> (usize, usize) {
    let step = units.width.bytes();
    let mut pos = end;
    let mut count = 0;
    loop {
        if units.before(pos).is_some_and(is_separator) {
            pos -= step;
        } else if let Some(start) = encoded.iter().find_map(|e| {
            let start = pos.checked_sub(e.len() * step)?;
            (match_literal(units, start, e) == Some(pos)).then_some(start)
        }) {
            pos = start;
        } else {
            return (pos, count);
        }
        count += 1;
    }
}

/// Whether `unit` can be inside a word of a name: an ASCII letter or digit
/// or `_`. Only ASCII counts: binary read as UTF-16 is full of letters
/// from other scripts, which would hide a real name standing next to one.
pub(super) fn is_word_unit(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Whether `unit` can be part of a PC name or a sign-in: a word unit or
/// `-` (Windows keeps PC names to these).
pub(super) fn is_name_unit(unit: u16) -> bool {
    is_word_unit(unit) || unit == u16::from(b'-')
}

/// The patterns a name is searched for in one width: as given, in lower
/// and in upper case (8-bit case folding is ASCII only), plus its ANSI
/// bytes for the narrow width.
pub(super) fn name_patterns(name: &str, ansi: Option<&[u8]>, width: Width) -> Vec<Vec<u16>> {
    let mut out: Vec<Vec<u16>> = [name.to_string(), name.to_lowercase(), name.to_uppercase()]
        .iter()
        .map(|n| width.encode(n))
        .collect();
    if width == Width::Narrow
        && let Some(ansi) = ansi
    {
        out.push(ansi.iter().map(|&b| u16::from(b)).collect());
    }
    out.sort();
    out.dedup();
    out.retain(|p| !p.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_of_plain_and_encoded_separators_is_counted_backwards() {
        let mut bytes = br"x\%5C/%2fBOX".to_vec();
        let units = Units {
            bytes: &mut bytes,
            width: Width::Narrow,
        };
        let encoded = encoded_separators(Width::Narrow);
        assert_eq!(separators_before(&units, 9, &encoded), (1, 4));
        assert_eq!(separators_before(&units, 1, &encoded), (1, 0));
    }

    #[test]
    fn first_units_are_folded_and_listed_once() {
        let users = Width::Narrow.encode("Users");
        let upper = Width::Narrow.encode("USERS");
        let pc = Width::Narrow.encode("box7");
        assert_eq!(
            first_units(&[&users, &upper, &pc], Width::Narrow),
            [u32::from(b'b'), u32::from(b'u')]
        );
    }
}
