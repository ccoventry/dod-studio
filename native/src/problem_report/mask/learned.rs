//! Reads a dump, before anything in it is masked, for the values that are
//! also looked for where they stand without their name ([`bare_values`]).
//!
//! [`bare_values`]: super::bare_values

use std::ops::Range;

use super::Ticker;
use super::bare_values::{BareValues, MAX_CHARS, Source, names_a_secret};
use super::units::{Units, Width, is_name_unit, is_text_unit, run_end, text_of, unit_is};

/// The longest name read.
const MAX_NAME_UNITS: usize = 128;

/// What ends a password in a longer text (`password=abc; user=jo`,
/// `?token=abc&map=dod_anzio`), besides a blank.
const WORD_ENDS: &[u8] = b"\"'`&;,|<>()[]{}";

/// The most units read of a value that is a part of another one read before it
/// (`a=1&b=2`) and holds a `=` itself, but for a secret's: text can have one in
/// every other unit.
const MAX_INNER_UNITS: usize = 256;

/// Where runs of units end, by what belongs to one. Each is read once, however
/// many values start in it.
struct RunEnds<'u, 'b> {
    units: &'u Units<'b>,
    belongs: fn(u16, Width) -> bool,
    /// The run read last, from an even and from an odd offset.
    last: [Range<usize>; 2],
}

impl<'u, 'b> RunEnds<'u, 'b> {
    fn new(units: &'u Units<'b>, belongs: fn(u16, Width) -> bool) -> Self {
        Self {
            units,
            belongs,
            last: [0..0, 0..0],
        }
    }

    /// The run from `at` on.
    fn run(&mut self, at: usize) -> Range<usize> {
        let last = &mut self.last[at % 2];
        if !last.contains(&at) {
            let (width, belongs) = (self.units.width, self.belongs);
            *last = at..run_end(self.units, at, usize::MAX, |u| belongs(u, width));
        }
        at..last.end
    }
}

/// Adds what follows every `=` in a piece of memory to `values`: up to where
/// its text ends, and up to its first letter that isn't ASCII, since what
/// follows can be other data; after a secret's name also its first word.
pub(super) fn learn_texts(units: &Units<'_>, values: &mut BareValues, ticker: &mut Ticker<'_>) {
    let step = units.width.bytes();
    let mut learn = |name: &str, value: Range<usize>, max_units: usize| {
        let cut = first_units_of(units, &value, max_units);
        let Some(text) = text_of(units, &cut) else {
            return;
        };
        if cut == value {
            values.add(name, &text, Source::Text);
        } else {
            values.add_password_in_address(&text);
        }
    };
    let mut texts = RunEnds::new(units, can_be_in_text);
    let mut ascii_texts = RunEnds::new(units, |unit, _| (0x20..0x7F).contains(&unit));
    let mut up_to_equals = RunEnds::new(units, |unit, width| {
        can_be_in_text(unit, width) && unit != u16::from(b'=')
    });
    let mut words = RunEnds::new(units, |unit, width| {
        can_be_in_text(unit, width) && !ends_a_word(unit)
    });
    let mut read_to = 0;
    for at in 0..units.bytes.len() {
        ticker.at(at);
        if !unit_is(units, at, b'=') {
            continue;
        }
        let name = text_of(units, &name_before(units, at)).unwrap_or_default();
        let from = at + step;
        let (whole, ascii) = (texts.run(from), ascii_texts.run(from));
        // But for the `=`s that end a value in Base64.
        let holds_another = whole.end - up_to_equals.run(from).end > 2 * step;
        let max_units = if from < read_to && holds_another {
            MAX_INNER_UNITS
        } else {
            MAX_CHARS
        };
        read_to = whole.end;
        if ascii != whole {
            learn(&name, ascii, max_units);
        }
        if !is_binary(units, &first_units_of(units, &whole, max_units)) {
            learn(&name, whole, max_units);
        }
        if names_a_secret(&name) {
            let is_quoted = unit_is(units, from, b'"') || unit_is(units, from, b'\'');
            let from = if is_quoted { from + step } else { from };
            let word = words.run(from);
            if word.len() / step <= MAX_CHARS {
                learn(&name, word, MAX_CHARS);
            }
        }
    }
}

/// The first `max_units` of `range`, or up to three fewer so that no UTF-8
/// character is cut.
fn first_units_of(units: &Units<'_>, range: &Range<usize>, max_units: usize) -> Range<usize> {
    let end = range.start + max_units * units.width.bytes();
    if range.end <= end {
        return range.clone();
    }
    let is_inside = |at: usize| units.width == Width::Narrow && units.bytes[at] & 0xC0 == 0x80;
    let back = (0..3).take_while(|k| is_inside(end - k)).count();
    range.start..end - back
}

/// Whether `unit` can be in a line of text: in 8 bits any but a control
/// character, since every other byte is a letter in some code page.
fn can_be_in_text(unit: u16, width: Width) -> bool {
    is_text_unit(unit, width) || (width == Width::Narrow && unit >= 0x80)
}

/// The least share of ASCII bytes in a text that isn't UTF-8. Code and random
/// bytes hold fewer, and a word in a European alphabet's code page more.
const ASCII_SHARE: (usize, usize) = (3, 4);

/// Whether the units in `range` are other data than text: 8-bit ones that are
/// no UTF-8, and few of them ASCII.
fn is_binary(units: &Units<'_>, range: &Range<usize>) -> bool {
    let bytes = &units.bytes[range.clone()];
    let ascii = bytes.iter().filter(|b| b.is_ascii()).count();
    units.width == Width::Narrow
        && std::str::from_utf8(bytes).is_err()
        && ascii * ASCII_SHARE.1 < bytes.len() * ASCII_SHARE.0
}

fn ends_a_word(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|b| b == b' ' || WORD_ENDS.contains(&b))
}

/// The name right before the `=` at `equals`, blanks between them aside.
fn name_before(units: &Units<'_>, equals: usize) -> Range<usize> {
    let step = units.width.bytes();
    let run_start = |end: usize, belongs: &dyn Fn(u16) -> bool| {
        let mut start = end;
        while (end - start) / step < MAX_NAME_UNITS && units.before(start).is_some_and(belongs) {
            start -= step;
        }
        start
    };
    let end = run_start(equals, &|u| u == u16::from(b' '));
    run_start(end, &is_name_unit)..end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_in_a_code_page_is_three_quarters_ascii() {
        for (mut bytes, want) in [
            (b"abcdef12\xE9".to_vec(), false),
            (b"abcdef12\xE9\xE8".to_vec(), false),
            (b"abcdef123\xE9\xE8\xE0".to_vec(), false),
            (b"abcdef12\xE9\xE8\xE0".to_vec(), true),
            ("слово 12".as_bytes().to_vec(), false),
        ] {
            let range = 0..bytes.len();
            let units = Units {
                bytes: &mut bytes,
                width: Width::Narrow,
            };
            assert_eq!(is_binary(&units, &range), want, "{:?}", units.bytes);
        }
    }
}
