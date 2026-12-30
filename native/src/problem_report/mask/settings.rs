//! The values of password-like settings in a crash dump, wherever its text
//! holds one (`rcon_password abc` in the console's lines, `?token=abc` in an
//! address, `"api_key":"abc"`): the same ones that are hidden in the logs
//! ([`secrets`](crate::problem_report::secrets)).

use std::ops::Range;

use super::Ticker;
use super::bare_values::{BareValues, Source};
use super::units::{Units, text_of};
use crate::problem_report::secrets::secret_values;

/// The shortest text that can hold a setting and its value (`pw=a`).
const MIN_TEXT_UNITS: usize = 4;

/// Stands in a line for each unit that isn't ASCII, so a value keeps going
/// past one (`zoé2word`) and one character of the line is one unit.
const NOT_ASCII: char = '\x7F';

/// `unit` as a character of a line of text, or `None` when it ends one.
fn line_char(unit: u16) -> Option<char> {
    match u8::try_from(unit) {
        Ok(b) if (0x20..0x7F).contains(&b) || b == b'\t' => Some(char::from(b)),
        Ok(b) if b.is_ascii() => None,
        _ => Some(NOT_ASCII),
    }
}

/// How many units in a row read as [`is_text_one_byte_off`] says: a letter or
/// two of another script can have such a code by itself (`一` is 0x4E00).
const ONE_BYTE_OFF_UNITS: usize = 4;

/// Whether the units at `at` are ASCII text in UTF-16 read one byte off (`r`
/// as 0x7200): the text starts at the next byte, so a line that goes
/// on over it would hide it from the search.
fn is_text_one_byte_off(units: &Units<'_>, at: usize) -> bool {
    (0..ONE_BYTE_OFF_UNITS).all(|k| {
        units
            .get(at + k * units.width.bytes())
            .is_some_and(|u| u & 0xFF == 0 && (0x20..0x7F).contains(&(u >> 8)))
    })
}

/// Calls `visit` with where every password-like setting's value lies.
fn each_secret_setting(
    units: &mut Units<'_>,
    ticker: &mut Ticker<'_>,
    mut visit: impl FnMut(&mut Units<'_>, Range<usize>),
) {
    let step = units.width.bytes();
    let mut line = String::new();
    let mut at = 0;
    while at < units.bytes.len() {
        ticker.at(at);
        line.clear();
        let mut end = at;
        // A setting's name is ASCII, so nothing before the first such unit
        // matters.
        while let Some(c) = units
            .get(end)
            .and_then(line_char)
            .filter(|&c| c != NOT_ASCII || !(line.is_empty() || is_text_one_byte_off(units, end)))
        {
            line.push(c);
            end += step;
        }
        if line.len() >= MIN_TEXT_UNITS {
            for value in secret_values(&line) {
                visit(units, at + value.start * step..at + value.end * step);
            }
        }
        // One byte on when there is no text: see [`Units`].
        at = end.max(at + 1);
    }
}

/// Adds the value of every password-like setting to `values`.
pub(super) fn learn_secret_settings(
    units: &mut Units<'_>,
    values: &mut BareValues,
    ticker: &mut Ticker<'_>,
) {
    each_secret_setting(units, ticker, |units, value| {
        if let Some(text) = text_of(units, &value) {
            values.add("", &text, Source::PasswordSetting);
        }
    });
}

/// Masks the value of every password-like setting. Returns how many.
pub(super) fn mask_secret_settings(units: &mut Units<'_>, ticker: &mut Ticker<'_>) -> usize {
    let step = units.width.bytes();
    let mut masked = 0;
    each_secret_setting(units, ticker, |units, value| {
        let len = value.len() / step;
        if !units.is_masked(value.start, len) {
            units.mask_run(value.start, len);
            masked += 1;
        }
    });
    masked
}
