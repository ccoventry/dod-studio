//! The environment variables in a crash dump: a game holds all of the ones
//! it was started with, and a program can keep a password, a sign-in token
//! or an address in one. Their values are masked, whatever the name, but for
//! the few that a debugger's reader needs and that name no one
//! ([`KEPT_VARIABLES`]).
//!
//! A variable is `NAME=value` and a NUL. Windows keeps them as one block, one
//! right after the other ([`mask_blocks`]); the game's C runtime also keeps
//! each as a string of its own ([`mask_single_variables`]). A small dump
//! takes pieces of memory around the addresses on the stacks, so a block's
//! first variable can have lost its start, name included, and its last one
//! its end.

use std::collections::BTreeSet;
use std::ops::Range;

use super::units::{Units, Width, run_end};
use super::{PROGRAM_EXTENSIONS, Ticker};

/// Variables whose value stays: Windows' own folders and version, the
/// processor, the game's Steam number and the compatibility settings a crash
/// can come from.
const KEPT_VARIABLES: [&str; 16] = [
    "__COMPAT_LAYER",
    "ComSpec",
    "NUMBER_OF_PROCESSORS",
    "OS",
    "PATHEXT",
    "PROCESSOR_ARCHITECTURE",
    "PROCESSOR_ARCHITEW6432",
    "PROCESSOR_IDENTIFIER",
    "PROCESSOR_LEVEL",
    "PROCESSOR_REVISION",
    "SteamAppId",
    "SteamGameId",
    "SteamOverlayGameId",
    "SystemDrive",
    "SystemRoot",
    "windir",
];

/// The fewest variables in a row that are a block.
const MIN_BLOCK_VARIABLES: usize = 2;

/// The shortest name that counts towards a block: code and tables hold many
/// a letter and a `=`. Windows' own shortest ones are `OS` and `=C:`.
const MIN_BLOCK_NAME_UNITS: usize = 2;

/// The longest name looked for.
const MAX_NAME_UNITS: usize = 128;

/// The longest value Windows takes.
const MAX_VALUE_UNITS: usize = 32_767;

/// The shortest name that makes a string on its own a variable. One that no
/// block held must be in capitals (`MY_API_KEY=`), one of
/// [`KNOWN_VARIABLES`] or named like a password ([`SECRET_WORDS`]):
/// `name=value` is common in other data.
const MIN_SINGLE_NAME_CHARS: usize = 3;

/// Variables that aren't in capitals and often hold something private.
const KNOWN_VARIABLES: [&str; 6] = [
    "all_proxy",
    "ftp_proxy",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "path",
];

/// What the name of a variable that holds a password has in it.
const SECRET_WORDS: [&str; 6] = ["apikey", "api_key", "passwd", "password", "secret", "token"];

/// The shortest value also masked where it stands without its name.
const MIN_REPEATED_VALUE_CHARS: usize = 12;

/// The most values looked for elsewhere: far more than any environment holds,
/// and a limit for data that only reads like one.
const MAX_REPEATED_VALUES: usize = 1_000;

/// What the passes over the blocks learned.
#[derive(Default)]
pub(super) struct Learned {
    /// The names of the variables, in capitals.
    names: BTreeSet<String>,
    /// The values that look like a password, a token or an ID: the program
    /// can have copied one elsewhere ([`looks_secret`]).
    pub(super) values: BTreeSet<String>,
}

/// One variable, by where its name, its value and the NUL after it are.
struct Variable {
    name: Range<usize>,
    value: Range<usize>,
}

/// A piece of a dump, read for variables.
struct Reader<'u, 'b> {
    units: &'u mut Units<'b>,
    /// The run of value units read last, from an even and from an odd offset:
    /// every variable that starts in it ends where it does, so none is read
    /// twice.
    last_run: [Range<usize>; 2],
}

/// Whether `unit` can be in a value: anything but a control character that
/// text doesn't hold (a value can have several lines).
fn is_value_unit(unit: u16) -> bool {
    unit >= 0x20 || [0x09, 0x0A, 0x0D, 0x1B].contains(&unit)
}

/// Whether `unit` can be in the name of a variable that starts a block.
fn is_name_unit(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|b| b.is_ascii_alphanumeric() || b"_().-:{}#".contains(&b))
}

/// Whether `unit` is a letter, a digit or a mark of Western text. Binary
/// data read as UTF-16 is full of letters of other scripts, so one before a
/// string doesn't belong to it.
fn is_western_text(unit: u16, width: Width) -> bool {
    match width {
        Width::Narrow => (0x20..0x7F).contains(&unit),
        Width::Wide => (0x20..0x7F).contains(&unit) || (0xA0..0x250).contains(&unit),
    }
}

impl<'u, 'b> Reader<'u, 'b> {
    fn new(units: &'u mut Units<'b>) -> Self {
        Self {
            units,
            last_run: [0..0, 0..0],
        }
    }

    fn step(&self) -> usize {
        self.units.width.bytes()
    }

    /// Where the value at `at` ends.
    fn value_end(&mut self, at: usize) -> usize {
        let run = &self.last_run[at % 2];
        if run.contains(&at) {
            return run.end;
        }
        let end = run_end(self.units, at, usize::MAX, is_value_unit);
        self.last_run[at % 2] = at..end;
        end
    }

    /// The variable at `at` with a name `belongs` takes. Its value runs to a
    /// NUL or to where the piece ends; anything else is no variable.
    fn variable(&mut self, at: usize, belongs: impl Fn(u16) -> bool) -> Option<Variable> {
        let equals = u16::from(b'=');
        // Windows' own `=C:=C:\Games` starts with a `=`.
        let name_from = if self.units.get(at) == Some(equals) {
            at + self.step()
        } else {
            at
        };
        let name_end = run_end(self.units, name_from, MAX_NAME_UNITS, |u| {
            u != equals && belongs(u)
        });
        if name_end == name_from || self.units.get(name_end) != Some(equals) {
            return None;
        }
        let value_from = name_end + self.step();
        let value_end = self.value_end(value_from);
        let is_whole = self.units.get(value_end).is_none_or(|u| u == 0)
            && (value_end - value_from) / self.step() <= MAX_VALUE_UNITS;
        is_whole.then_some(Variable {
            name: at..name_end,
            value: value_from..value_end,
        })
    }

    /// The string at `at` as a variable, whatever units it holds, as long as
    /// a `=` is in it: for one in a block, where nothing else can be.
    fn any_variable(&self, at: usize) -> Option<Variable> {
        let equals = u16::from(b'=');
        let name_end = run_end(self.units, at, MAX_NAME_UNITS, |u| u != 0 && u != equals);
        if name_end == at || self.units.get(name_end) != Some(equals) {
            return None;
        }
        let value_from = name_end + self.step();
        Some(Variable {
            name: at..name_end,
            value: value_from..run_end(self.units, value_from, MAX_VALUE_UNITS, |u| u != 0),
        })
    }

    /// Whether a string starts at `at`: no text right before it. A line that
    /// starts there is still the same string's.
    fn starts_a_string(&self, at: usize) -> bool {
        !self
            .units
            .before(at)
            .is_some_and(|u| is_western_text(u, self.units.width) || (u < 0x20 && is_value_unit(u)))
    }

    /// The variables in a row from `at` on, and whether they are a block and
    /// not data that only reads like one.
    fn row(&mut self, at: usize) -> (Vec<Variable>, bool) {
        let mut found = Vec::new();
        let mut counted = 0;
        let width = self.units.width;
        let mut next = self.variable(at, is_name_unit);
        while let Some(variable) = next {
            let after = variable.value.end + self.step();
            counted += usize::from(self.counts_towards_a_block(&variable));
            found.push(variable);
            // In a row even an odd name (`MY VAR`) is one, and in a block one
            // in another script.
            next = self
                .variable(after, |u| is_western_text(u, width))
                .or_else(|| {
                    (counted >= MIN_BLOCK_VARIABLES)
                        .then(|| self.any_variable(after))
                        .flatten()
                });
        }
        (found, counted >= MIN_BLOCK_VARIABLES)
    }

    /// Whether `variable`'s name is long enough to count towards a block. It
    /// is however short where the piece starts, since the rest of it can be
    /// lost.
    fn counts_towards_a_block(&self, variable: &Variable) -> bool {
        variable.name.start == 0 || variable.name.len() >= MIN_BLOCK_NAME_UNITS * self.step()
    }

    /// The text right before the block at `at`: what is left of a variable
    /// that lost its start.
    fn rest_before(&self, at: usize) -> Range<usize> {
        if self.units.before(at) != Some(0) {
            return at..at;
        }
        let end = at - self.step();
        let mut start = end;
        while (end - start) / self.step() < MAX_VALUE_UNITS
            && self.units.before(start).is_some_and(is_value_unit)
        {
            start -= self.step();
        }
        start..end
    }

    /// `range` as text, or `None` when it isn't ASCII.
    fn ascii(&self, range: &Range<usize>) -> Option<String> {
        range
            .clone()
            .step_by(self.step())
            .map(|at| {
                let unit = u8::try_from(self.units.get(at)?).ok()?;
                unit.is_ascii().then(|| char::from(unit))
            })
            .collect()
    }

    /// Whether `variable`'s value stays. A name with no NUL before it can be
    /// the end of a longer one (`MY_OS`), so it says nothing.
    fn is_kept(&self, variable: &Variable) -> bool {
        self.units.before(variable.name.start) == Some(0)
            && self.ascii(&variable.name).is_some_and(|name| {
                KEPT_VARIABLES
                    .iter()
                    .any(|kept| kept.eq_ignore_ascii_case(&name))
            })
    }

    /// Masks `range`; returns whether it held anything not masked before.
    fn mask(&mut self, range: &Range<usize>) -> bool {
        let len = range.len() / self.step();
        let is_new = !self.units.is_masked(range.start, len);
        if is_new {
            self.units.mask_run(range.start, len);
        }
        is_new
    }

    /// Masks the values of `block` and what is left of a variable before it,
    /// and adds its names and values to `learned`. Returns how many it masked.
    fn mask_block(&mut self, block: &[Variable], learned: &mut Learned) -> usize {
        let rest = self.rest_before(block[0].name.start);
        let mut masked = usize::from(self.mask(&rest));
        for variable in block {
            if self.is_kept(variable) {
                continue;
            }
            if let Some(name) = self
                .ascii(&variable.name)
                .filter(|n| n.len() >= MIN_SINGLE_NAME_CHARS)
            {
                learned.names.insert(name.to_ascii_uppercase());
            }
            if learned.values.len() < MAX_REPEATED_VALUES
                && let Some(value) = self.ascii(&variable.value).filter(|v| looks_secret(v))
            {
                learned.values.insert(value);
            }
            masked += usize::from(self.mask(&variable.value));
        }
        masked
    }

    /// Whether `variable`, a string on its own, is an environment variable: a
    /// block held its name, or the name says so ([`MIN_SINGLE_NAME_CHARS`]).
    fn is_single_variable(&self, variable: &Variable, learned: &Learned) -> bool {
        self.ascii(&variable.name).is_some_and(|name| {
            let lower = name.to_ascii_lowercase();
            learned.names.contains(&name.to_ascii_uppercase())
                || KNOWN_VARIABLES.contains(&lower.as_str())
                || SECRET_WORDS.iter().any(|word| lower.contains(word))
                || (name.len() >= MIN_SINGLE_NAME_CHARS
                    && name.contains(|c: char| c.is_ascii_uppercase())
                    && !name.contains(|c: char| c.is_ascii_lowercase()))
        })
    }
}

/// Whether `value` reads as a password, a token or an ID rather than a word,
/// a setting or a folder: letters and digits, long enough to be no one else's,
/// in one word, and no program file's name, which a debugger needs.
fn looks_secret(value: &str) -> bool {
    let is_program_file = value.rsplit_once('.').is_some_and(|(_, ending)| {
        PROGRAM_EXTENSIONS
            .iter()
            .any(|e| e.eq_ignore_ascii_case(ending))
    });
    !is_program_file
        && value.len() >= MIN_REPEATED_VALUE_CHARS
        && value.contains(|c: char| c.is_ascii_digit())
        && value.contains(|c: char| c.is_ascii_alphabetic())
        && !value.contains(|c: char| c.is_ascii_whitespace() || c.is_ascii_control())
        && !value.contains(['\\', ';'])
}

/// Masks the values in every block of environment variables in a piece of a
/// dump, and adds what they hold to `learned`. Returns how many it masked.
pub(super) fn mask_blocks(
    units: &mut Units<'_>,
    learned: &mut Learned,
    ticker: &mut Ticker<'_>,
) -> usize {
    let len = units.bytes.len();
    let mut reader = Reader::new(units);
    let mut masked = 0;
    let mut at = 0;
    while at < len {
        ticker.at(at);
        let (row, is_block) = if reader.starts_a_string(at) {
            reader.row(at)
        } else {
            (Vec::new(), false)
        };
        if is_block {
            masked += reader.mask_block(&row, learned);
        }
        // Past a row that is no block too: one that starts later in it isn't
        // one either.
        at = row.last().map_or(at, |v| v.value.end) + 1;
    }
    masked
}

/// Masks the value of every variable that stands on its own in a piece of a
/// dump ([`Reader::is_single_variable`]), and what is left of one before it
/// where the piece starts. Returns how many it masked.
pub(super) fn mask_single_variables(
    units: &mut Units<'_>,
    learned: &Learned,
    ticker: &mut Ticker<'_>,
) -> usize {
    let len = units.bytes.len();
    let mut reader = Reader::new(units);
    let mut masked = 0;
    let mut is_first = true;
    let mut at = 0;
    while at < len {
        ticker.at(at);
        let found = reader
            .starts_a_string(at)
            .then(|| reader.variable(at, is_name_unit))
            .flatten()
            .filter(|v| reader.is_single_variable(v, learned) && !reader.is_kept(v));
        if let Some(variable) = found {
            let rest = reader.rest_before(variable.name.start);
            if is_first && rest.start == 0 {
                masked += usize::from(reader.mask(&rest));
            }
            masked += usize::from(reader.mask(&variable.value));
            at = variable.value.end;
            is_first = false;
        }
        at += 1;
    }
    masked
}
