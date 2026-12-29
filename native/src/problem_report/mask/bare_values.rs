//! The values of variables and password settings where they stand in a dump
//! without their name: a program copies a value to use it, and its
//! `NAME=value` can be gone by then. Nothing around such a copy says what it
//! is, so it is found only by what it holds, and the values looked for come
//! from:
//! - the environment variables Studio has itself
//!   ([`Identity::variables`]): the game gets them from Studio, and one set in
//!   Windows' own settings is in both;
//! - every variable and password setting the dump holds with its name.
//!
//! What can stay: a copy of a value that none of those has, one too short to
//! tell from other text ([`is_worth_finding`]), a folder path, and one that
//! other data overwrote a part of, but for its end where the piece of memory
//! ends in it.

use std::cmp::Ordering;
use std::collections::BTreeSet;

use super::environment::is_kept_name;
use super::memory::PieceKind;
use super::units::{Units, Width, folded, is_name_unit};
use super::words::{is_module_name, module_extensions};
use super::{PROGRAM_EXTENSIONS, Ticker};
use crate::game_config::values_view::is_secret_name;
use crate::problem_report::identity::Identity;

/// The endings of the game's own files, whose names say what it was doing.
const GAME_EXTENSIONS: [&str; 10] = [
    "bmp", "bsp", "cfg", "dem", "mdl", "res", "spr", "tga", "wad", "wav",
];

/// What a name holds that names a password, a token or a sign-in, besides what
/// [`is_secret_name`] knows of the game's own settings.
const SECRET_NAME_PARTS: [&str; 5] = ["token", "apikey", "auth", "credential", "passphrase"];

/// The shortest value looked for of a variable that [`names_a_secret`].
const MIN_SECRET_CHARS: usize = 6;
/// The shortest one that [`reads_like_a_password`].
const MIN_PASSWORD_CHARS: usize = 8;
/// The shortest one of any other variable (`private words`).
const MIN_ANY_CHARS: usize = 12;

/// The fewest different characters in a value: `----------` and zeros are in
/// every dump.
const MIN_DIFFERENT_CHARS: usize = 4;

/// The most of a dump's own values looked for: far more than any holds, and a
/// limit for data that only reads like them.
const MAX_VALUES: usize = 20_000;

/// The longest value looked for: Windows' longest.
const MAX_CHARS: usize = 32_767;

/// Where a value was found with its name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    /// A program's environment: it is a variable for sure.
    Environment,
    /// Text with a `=` in it, which may as well be a part of a message.
    Text,
    /// A setting named like a password.
    PasswordSetting,
}

/// The values to look for.
#[derive(Default)]
pub(super) struct BareValues {
    texts: BTreeSet<String>,
    /// The 8-bit form of those that have one of their own, not UTF-8's.
    ansi: BTreeSet<Vec<u8>>,
    /// How many of them only the dump holds.
    held: usize,
}

impl BareValues {
    /// The values of the variables Studio has itself.
    pub(super) fn of_this_pc(identity: &Identity) -> Self {
        let mut values = Self::default();
        for variable in identity.variables.iter() {
            if is_worth_finding(&variable.name, &variable.value, Source::Environment) {
                values.texts.insert(variable.value.clone());
                values.ansi.extend(variable.ansi_value.clone());
            }
        }
        values
    }

    /// Adds `value`, which the dump holds after `name`, when it is worth
    /// looking for; `ansi` when those bytes of it are not UTF-8.
    pub(super) fn add(&mut self, name: &str, value: &str, ansi: Option<Vec<u8>>, source: Source) {
        if self.held >= MAX_VALUES || !is_worth_finding(name, value, source) {
            return;
        }
        let is_new = match ansi {
            Some(bytes) => self.ansi.insert(bytes),
            None => self.texts.insert(value.to_string()),
        };
        self.held += usize::from(is_new);
    }

    /// The values in `width`, ready to search for.
    pub(super) fn in_width(&self, width: Width) -> ValueList {
        let texts = self.texts.iter().map(|v| width.encode(v));
        let ansi = self
            .ansi
            .iter()
            .filter(|_| width == Width::Narrow)
            .map(|bytes| bytes.iter().map(|&b| u16::from(b)).collect());
        ValueList::new(texts.chain(ansi), width)
    }
}

/// Whether the name is one of a password, a token or a sign-in.
fn names_a_secret(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    is_secret_name(name) || SECRET_NAME_PARTS.iter().any(|part| lower.contains(part))
}

/// Whether `value` is one word with letters and digits.
fn reads_like_a_password(value: &str) -> bool {
    value.contains(|c: char| c.is_ascii_digit())
        && value.contains(char::is_alphabetic)
        && !value.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// Whether `value` ends like a program's or the game's own file.
fn is_file_name(value: &str) -> bool {
    value.rsplit_once('.').is_some_and(|(_, ending)| {
        PROGRAM_EXTENSIONS
            .iter()
            .chain(&GAME_EXTENSIONS)
            .any(|e| e.eq_ignore_ascii_case(ending))
    })
}

/// Whether `value`, found after `name`, is looked for elsewhere too: a dump
/// is of no use when every short or everyday word of it goes. A variable's
/// can be any text that is long enough; what only stands after a `=` has to
/// read like a password too.
fn is_worth_finding(name: &str, value: &str, source: Source) -> bool {
    let is_secret = source == Source::PasswordSetting || names_a_secret(name);
    let is_password = reads_like_a_password(value);
    let min_chars = match (source, is_secret, is_password) {
        (Source::Environment, true, _) => MIN_SECRET_CHARS,
        (Source::Environment, _, true) | (_, true, true) => MIN_PASSWORD_CHARS,
        (Source::Environment, ..) | (Source::Text, _, true) => MIN_ANY_CHARS,
        _ => return false,
    };
    let different: BTreeSet<char> = value.chars().take(MAX_CHARS).collect();
    (min_chars..=MAX_CHARS).contains(&value.chars().count())
        && different.len() >= MIN_DIFFERENT_CHARS
        && value.contains(char::is_alphanumeric)
        && !is_kept_name(name)
        && !is_file_name(value)
        // A folder path, or a list of them.
        && (is_secret || !value.contains('\\'))
}

/// Values in one width, folded, in the order of a dictionary: a search in it
/// takes no longer however many of them start alike.
pub(super) struct ValueList {
    width: Width,
    values: Vec<Vec<u32>>,
    /// For each value, the longest other one it starts with.
    inner: Vec<Option<usize>>,
    /// Whether a value starts with a unit whose low byte is this: most of a
    /// dump is passed over on that alone.
    firsts: [bool; 256],
    /// The same for the first two units, by [`pair_place`].
    pairs: Vec<bool>,
}

impl ValueList {
    fn new(values: impl Iterator<Item = Vec<u16>>, width: Width) -> Self {
        let mut values: Vec<Vec<u32>> = values
            .map(|v| v.into_iter().map(|u| folded(u, width)).collect())
            .collect();
        values.sort_unstable();
        values.dedup();
        let mut inner = Vec::with_capacity(values.len());
        let mut firsts = [false; 256];
        let mut pairs = vec![false; 1 << 16];
        // The values the last one starts with, and itself.
        let mut open: Vec<usize> = Vec::new();
        for (i, value) in values.iter().enumerate() {
            while open.last().is_some_and(|&o| !value.starts_with(&values[o])) {
                open.pop();
            }
            inner.push(open.last().copied());
            open.push(i);
            if let [first, second, ..] = value[..] {
                firsts[low_byte(first)] = true;
                pairs[pair_place(first, second)] = true;
            }
        }
        Self {
            width,
            values,
            inner,
            firsts,
            pairs,
        }
    }

    /// Whether a value can start at `at`, by its first two units.
    fn can_start_at(&self, units: &Units<'_>, at: usize) -> bool {
        units
            .folded_at(at)
            .filter(|&first| self.firsts[low_byte(first)])
            .and_then(|first| Some((first, units.folded_at(at + self.width.bytes())?)))
            .is_some_and(|(first, second)| self.pairs[pair_place(first, second)])
    }

    /// How `value` and the text at `at` follow one another in a dictionary:
    /// equal when the text starts with it.
    fn order(&self, units: &Units<'_>, at: usize, value: &[u32]) -> Ordering {
        value
            .iter()
            .enumerate()
            .map(|(i, unit)| {
                units
                    .folded_at(at + i * self.width.bytes())
                    .map_or(Ordering::Greater, |held| unit.cmp(&held))
            })
            .find(|o| o.is_ne())
            .unwrap_or(Ordering::Equal)
    }

    /// Where a copy of a value at `at` ends that `counts` takes, by its end
    /// and its length: the longest one's end, or the piece's when that comes
    /// first and enough of the value is there.
    fn end_of_copy(
        &self,
        units: &Units<'_>,
        kind: PieceKind,
        at: usize,
        counts: impl Fn(usize, usize) -> bool,
    ) -> Option<usize> {
        if !self.can_start_at(units, at) {
            return None;
        }
        let step = self.width.bytes();
        let after = self
            .values
            .partition_point(|v| self.order(units, at, v).is_le());
        let held = (units.bytes.len() - at) / step;
        if let Some(next) = self.values.get(after)
            && kind != PieceKind::Tables
            && held >= MIN_SECRET_CHARS
            && next.len() > held
            && self.order(units, at, &next[..held]).is_eq()
        {
            return Some(at + held * step);
        }
        let mut candidate = after.checked_sub(1);
        while let Some(i) = candidate {
            let value = &self.values[i];
            let end = at + value.len() * step;
            if self.order(units, at, value).is_eq() && counts(end, value.len()) {
                return Some(end);
            }
            candidate = self.inner[i];
        }
        None
    }
}

fn low_byte(folded_unit: u32) -> usize {
    (folded_unit & 0xFF) as usize
}

fn pair_place(first: u32, second: u32) -> usize {
    low_byte(first) << 8 | low_byte(second)
}

/// Masks every copy of `values` in a piece of a dump. In the program's memory
/// one is found whatever stands around it, since the byte before a string can
/// be any; in the dump's own tables, which hold the names of its modules, only
/// where it is a word of its own. A short one ([`MIN_PASSWORD_CHARS`]) has to
/// be a word everywhere. Returns how many it masked.
pub(super) fn mask_bare_values(
    units: &mut Units<'_>,
    kind: PieceKind,
    values: &ValueList,
    ticker: &mut Ticker<'_>,
) -> usize {
    if values.values.is_empty() {
        return 0;
    }
    let extensions = module_extensions(units.width);
    let mut masked = 0;
    let mut at = 0;
    while at < units.bytes.len() {
        ticker.at(at);
        let end = values.end_of_copy(units, kind, at, |end, len| {
            let is_word = !units.before(at).is_some_and(is_name_unit)
                && !units.get(end).is_some_and(is_name_unit);
            let can_stand_in_a_word = kind != PieceKind::Tables && len >= MIN_PASSWORD_CHARS;
            (is_word || can_stand_in_a_word) && !is_module_name(units, end, &extensions)
        });
        let Some(end) = end else {
            at += 1;
            continue;
        };
        units.mask_run(at, (end - at) / units.width.bytes());
        masked += 1;
        at = end;
    }
    masked
}
