//! The environment variables in a crash dump: a game holds all of the ones
//! it was started with, and a program can keep a password, a sign-in token
//! or an address in one. Their values are masked, whatever the name, but for
//! the few that a debugger's reader needs and that name no one
//! ([`KEPT_VARIABLES`]).
//!
//! A variable is `NAME=value` and a NUL. Windows keeps them as one block, one
//! right after the other ([`mask_blocks`]); the game's C runtime also keeps
//! each as a string of its own, in memory whose other bytes can read as text:
//! the one right before a name is often the memory manager's, and any value.
//! So a variable on its own is found by its `=`, not by where its name seems
//! to start ([`mask_values`]), and text that only reads like one loses what
//! follows the `=` too: rather that than a password left in. A small dump
//! takes pieces of memory around the addresses on the stacks, so a piece can
//! start or end anywhere in a variable.
//!
//! What can stay of a value:
//! - what comes after a NUL that other data wrote into it;
//! - all of it where other data overwrote the `=` too, or, where the piece
//!   starts in the value, up to seven letters, unless [`bare_values`] knows the
//!   value from elsewhere;
//!
//! and, where fewer than three letters (A to Z), digits or marks of a name
//! stand right before the `=`:
//! - up to six letters, when the end is overwritten too, and up to three when
//!   it isn't (`AB=1`);
//! - what follows two control characters in a row, one that the piece starts
//!   with, or one next to a letter that isn't European text (in 8-bit text,
//!   one outside ASCII; in UTF-16 also a typographic mark);
//! - text in which such letters leave no eight others in a row.
//!
//! None of these can be told from code and numbers.
//!
//! [`bare_values`]: super::bare_values

use std::ops::Range;

use super::bare_values::{BareValues, Source};
use super::memory::PieceKind;
use super::units::{Units, Width, match_literal, run_end};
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

/// Whether the value of a variable named `name` stays.
pub(super) fn is_kept_name(name: &str) -> bool {
    KEPT_VARIABLES
        .iter()
        .any(|kept| kept.eq_ignore_ascii_case(name))
}

/// The fewest variables in a row that are a block.
const MIN_BLOCK_VARIABLES: usize = 2;

/// The shortest name that counts towards a block: code and tables hold many
/// a letter and a `=`. Windows' own shortest ones are `OS` and `=C:`.
const MIN_BLOCK_NAME_UNITS: usize = 2;

/// The longest name looked for.
const MAX_NAME_UNITS: usize = 128;

/// The longest value Windows takes.
const MAX_VALUE_UNITS: usize = 32_767;

/// The fewest letters, digits or marks of a name ([`is_name_unit`]) right
/// before a `=` that are a name by themselves, or what is left of one
/// (`IER=`): what follows goes up to a NUL, whatever it holds, since other
/// data can have overwritten a part of it.
const MIN_SURE_NAME_UNITS: usize = 3;

/// The fewest units that are a variable on its own, name, `=` and value
/// together, when a NUL or the piece's end follows (`AB=12`). Code and numbers
/// hold the odd shorter one.
const MIN_ENDED_UNITS: usize = 5;

/// The fewest units of text in a row that are a variable, or what is left of
/// one, when nothing else says so: other data overwrote its end or its name,
/// or the piece starts in its value.
const MIN_TEXT_UNITS: usize = 8;

/// [`MIN_TEXT_UNITS`] outside the program's memory, where Windows keeps no
/// variables: a program file's ID there is 16 or 20 bytes of any value, and a
/// debugger finds no names without it.
const MIN_TABLE_TEXT_UNITS: usize = 24;

/// One variable, by where its name, its value and the NUL after it are.
struct Variable {
    name: Range<usize>,
    value: Range<usize>,
}

/// A run of units that a value can be: every value that starts in it ends
/// where it does.
#[derive(Clone, Default)]
struct Run {
    units: Range<usize>,
    /// The last text in it with at least [`Reader::min_text`] units.
    text: Range<usize>,
}

/// A piece of a dump, read for variables.
struct Reader<'u, 'b> {
    units: &'u mut Units<'b>,
    kind: PieceKind,
    /// The run read last, from an even and from an odd offset, so that none
    /// is read twice.
    last_run: [Run; 2],
}

/// Whether `unit` can be in a value: anything but a control character that
/// text doesn't hold (a value can have several lines).
fn is_value_unit(unit: u16) -> bool {
    unit >= 0x20 || is_text_control(unit)
}

/// Whether `unit` is a tab, a line break or an escape.
fn is_text_control(unit: u16) -> bool {
    [0x09, 0x0A, 0x0D, 0x1B].contains(&unit)
}

/// Whether `unit` can be in the name of a variable that starts a block.
fn is_name_unit(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|b| b.is_ascii_alphanumeric() || b"_().-:{}#".contains(&b))
}

/// Whether `unit` is a letter, a digit or a mark of a European alphabet.
/// Binary data read as UTF-16 is full of letters of the other scripts, and
/// 8-bit data of bytes that are a letter in some code page, so those say
/// nothing.
fn is_text_unit(unit: u16, width: Width) -> bool {
    (0x20..0x7F).contains(&unit) || (width == Width::Wide && (0xA0..0x590).contains(&unit))
}

impl<'u, 'b> Reader<'u, 'b> {
    fn new(units: &'u mut Units<'b>, kind: PieceKind) -> Self {
        Self {
            units,
            kind,
            last_run: Default::default(),
        }
    }

    fn step(&self) -> usize {
        self.units.width.bytes()
    }

    /// The fewest units of text in a row that say what they are by
    /// themselves.
    fn min_text(&self) -> usize {
        match self.kind {
            PieceKind::Tables => MIN_TABLE_TEXT_UNITS,
            PieceKind::Memory | PieceKind::Unknown => MIN_TEXT_UNITS,
        }
    }

    /// Whether `unit`, at `at`, is a control character between two units of
    /// text or line breaks.
    fn is_inside_text(&self, unit: u16, at: usize) -> bool {
        let is_text = |unit: Option<u16>| {
            unit.is_some_and(|u| is_text_unit(u, self.units.width) || is_text_control(u))
        };
        unit != 0
            && unit < 0x20
            && is_text(self.units.before(at))
            && is_text(self.units.get(at + self.step()))
    }

    /// The run of value units from `at` on. A control character in the middle
    /// of text doesn't end it.
    fn read_run(&self, at: usize) -> Run {
        let step = self.step();
        let mut text = at..at;
        let mut text_from = at;
        let mut end = at;
        while let Some(unit) = self.units.get(end) {
            let is_in_text = is_text_unit(unit, self.units.width)
                || is_text_control(unit)
                || self.is_inside_text(unit, end);
            if !is_in_text && !is_value_unit(unit) {
                break;
            }
            end += step;
            if !is_in_text {
                text_from = end;
            } else if (end - text_from) / step >= self.min_text() {
                text = text_from..end;
            }
        }
        Run {
            units: at..end,
            text,
        }
    }

    /// The run of value units that `at` is in, from `at` or earlier on.
    fn run_at(&mut self, at: usize) -> &Run {
        let last = at % 2;
        if !self.last_run[last].units.contains(&at) {
            self.last_run[last] = self.read_run(at);
        }
        &self.last_run[last]
    }

    /// Where the value at `at` ends.
    fn value_end(&mut self, at: usize) -> usize {
        self.run_at(at).units.end
    }

    /// Whether the value at `at` holds text enough to say what it is
    /// ([`min_text`](Self::min_text)).
    fn holds_text(&mut self, at: usize) -> bool {
        let text = self.run_at(at).text.clone();
        text.end.saturating_sub(text.start.max(at)) / self.step() >= self.min_text()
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

    /// Whether a name can start at `at`: whatever stands before it, unless
    /// that belongs to the name.
    fn starts_a_name(&self, at: usize) -> bool {
        !self.units.before(at).is_some_and(is_name_unit)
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
                .variable(after, |u| is_text_unit(u, width))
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

    /// `range` as text. What is none becomes U+FFFD.
    fn text(&self, range: &Range<usize>) -> String {
        match self.units.width {
            Width::Narrow => String::from_utf8_lossy(&self.units.bytes[range.clone()]).into_owned(),
            Width::Wide => {
                let units = range
                    .clone()
                    .step_by(self.step())
                    .map_while(|at| self.units.get(at));
                char::decode_utf16(units)
                    .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect()
            }
        }
    }

    /// Adds the value of `variable`, which is not masked yet, to those looked
    /// for without their name. The dump's own tables hold no variable.
    fn learn(&self, variable: &Variable, source: Source, values: &mut BareValues) {
        if self.kind == PieceKind::Tables {
            return;
        }
        let value = match source {
            // One that other data overwrote the end of is looked for up to
            // there.
            Source::Text => {
                let end = run_end(self.units, variable.value.start, MAX_VALUE_UNITS, |u| {
                    (0x20..0x7F).contains(&u)
                });
                variable.value.start..end.min(variable.value.end)
            }
            Source::Environment | Source::PasswordSetting => variable.value.clone(),
        };
        let bytes = &self.units.bytes[value.clone()];
        let ansi = (self.units.width == Width::Narrow && std::str::from_utf8(bytes).is_err())
            .then(|| bytes.to_vec());
        values.add(&self.text(&variable.name), &self.text(&value), ansi, source);
    }

    /// Whether `variable`'s value stays. A name with no NUL before it can be
    /// the end of a longer one (`MY_OS`), so it says nothing. None of these
    /// values holds a `=` or a control character: with one, the NUL after it
    /// is lost and something else follows.
    fn is_kept(&self, variable: &Variable) -> bool {
        let value = &variable.value;
        let plain_end = run_end(self.units, value.start, value.len(), |u| {
            u >= 0x20 && u != u16::from(b'=')
        });
        self.units.before(variable.name.start) == Some(0)
            && plain_end == value.end
            && self.is_ended(value)
            && is_kept_name(&self.text(&variable.name))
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
    /// and adds them to `values`. Returns how many it masked.
    fn mask_block(&mut self, block: &[Variable], values: &mut BareValues) -> usize {
        let rest = self.rest_before(block[0].name.start);
        let mut masked = usize::from(self.mask(&rest));
        for variable in block {
            if self.is_kept(variable) {
                continue;
            }
            self.learn(variable, Source::Environment, values);
            masked += usize::from(self.mask(&variable.value));
        }
        masked
    }

    /// The variable whose name ends at the `=` at `equals`, by the longest
    /// word of text that stands there (blanks after it aside), or `None` when
    /// nothing follows the `=`.
    fn variable_around(&mut self, equals: usize) -> Option<Variable> {
        let value_from = equals + self.step();
        let blank = u16::from(b' ');
        let is_in_a_word = {
            let width = self.units.width;
            move |u| u != blank && u != u16::from(b'=') && is_text_unit(u, width)
        };
        let blanks = self.run_before(equals, |u| u == blank);
        let value_end = if self.has_a_sure_name(blanks.start) {
            run_end(self.units, value_from, usize::MAX, |u| u != 0)
        } else {
            self.value_end(value_from)
        };
        if value_end == value_from {
            return None;
        }
        Some(Variable {
            name: self.run_before(blanks.start, is_in_a_word),
            value: value_from..value_end,
        })
    }

    /// Whether a name ends at `at` that is one by itself
    /// ([`MIN_SURE_NAME_UNITS`]). The dump's own tables hold none.
    fn has_a_sure_name(&self, at: usize) -> bool {
        self.kind != PieceKind::Tables
            && (1..=MIN_SURE_NAME_UNITS).all(|back| {
                at.checked_sub(back * self.step())
                    .and_then(|unit_at| self.units.get(unit_at))
                    .is_some_and(is_name_unit)
            })
    }

    /// The units right before `at` that `belongs` takes, at most
    /// [`MAX_NAME_UNITS`] of them.
    fn run_before(&self, at: usize, belongs: impl Fn(u16) -> bool) -> Range<usize> {
        let mut start = at;
        while (at - start) / self.step() < MAX_NAME_UNITS
            && self.units.before(start).is_some_and(&belongs)
        {
            start -= self.step();
        }
        start..at
    }

    /// How many units of text stand right after the `=` before `value`, and
    /// that `=`, up to [`min_text`](Self::min_text).
    fn first_text_units(&self, value: &Range<usize>) -> usize {
        let from = value.start - self.step();
        let width = self.units.width;
        let end = run_end(self.units, from, self.min_text(), |u| {
            is_text_unit(u, width) || is_text_control(u)
        });
        (end - from) / self.step()
    }

    /// Whether a NUL or the piece's end follows `range`.
    fn is_ended(&self, range: &Range<usize>) -> bool {
        self.units.get(range.end).is_none_or(|u| u == 0)
    }

    /// Whether `variable`, found by its `=`, is text and not code or numbers
    /// that hold a `=`.
    fn is_text(&mut self, variable: &Variable) -> bool {
        let name = variable.name.len() / self.step();
        let value = &variable.value;
        let text = name + self.first_text_units(value);
        if self.kind == PieceKind::Tables {
            // A program file in a folder with a `=` in its name.
            return (text >= self.min_text() || self.holds_text(value.start))
                && !self.ends_as_a_program_file(value);
        }
        let units = name + 1 + value.len() / self.step();
        let is_named = (name >= MIN_BLOCK_NAME_UNITS && units >= MIN_ENDED_UNITS)
            || (name > 0 && units >= MIN_TEXT_UNITS);
        text >= self.min_text()
            || self.holds_text(value.start)
            || ((is_named || text >= MIN_ENDED_UNITS) && self.is_ended(value))
    }

    /// Whether `value` ends with the ending of a program's own file.
    fn ends_as_a_program_file(&self, value: &Range<usize>) -> bool {
        PROGRAM_EXTENSIONS.iter().any(|ending| {
            let ending = self.units.width.encode(&format!(".{ending}"));
            value
                .end
                .checked_sub(ending.len() * self.step())
                .is_some_and(|at| match_literal(self.units, at, &ending) == Some(value.end))
        })
    }

    /// Masks the text the piece starts with: it can be the end of a
    /// variable's value. Returns how many it masked.
    fn mask_first_text(&mut self) -> usize {
        let mut masked = 0;
        for at in 0..self.step() {
            if self.holds_text(at) {
                let text = at..self.value_end(at);
                masked += usize::from(self.mask(&text));
            }
        }
        masked
    }
}

/// Masks the values in every block of environment variables in a piece of a
/// dump, and adds them to `values`: the program can have copied one elsewhere.
/// Returns how many it masked.
pub(super) fn mask_blocks(
    units: &mut Units<'_>,
    kind: PieceKind,
    values: &mut BareValues,
    ticker: &mut Ticker<'_>,
) -> usize {
    let len = units.bytes.len();
    let mut reader = Reader::new(units, kind);
    let mut masked = 0;
    let mut at = 0;
    while at < len {
        ticker.at(at);
        let (row, is_block) = if reader.starts_a_name(at) {
            reader.row(at)
        } else {
            (Vec::new(), false)
        };
        if is_block {
            masked += reader.mask_block(&row, values);
        }
        // Past a row that is no block too: one that starts later in it isn't
        // one either (in UTF-16, at the same byte of a unit; at the other one
        // `mask_values` still finds each variable).
        at = row.last().map_or(at, |v| v.value.end) + 1;
    }
    masked
}

impl Reader<'_, '_> {
    /// Masks the value of every variable found by its `=` that `counts` takes,
    /// but for those that stay ([`KEPT_VARIABLES`]), and what is left of one
    /// before the first of them where the piece starts, and adds them to
    /// `values`. Returns how many.
    fn mask_each_value(
        &mut self,
        values: &mut BareValues,
        ticker: &mut Ticker<'_>,
        counts: impl Fn(&mut Self, &Variable) -> bool,
    ) -> usize {
        let mut masked = 0;
        let mut is_first = true;
        let mut at = 0;
        while at < self.units.bytes.len() {
            ticker.at(at);
            let found = (self.units.get(at) == Some(u16::from(b'=')))
                .then(|| self.variable_around(at))
                .flatten()
                .filter(|v| counts(self, v));
            let Some(variable) = found else {
                at += 1;
                continue;
            };
            let rest = self.rest_before(variable.name.start);
            if is_first && rest.start < self.step() {
                masked += usize::from(self.mask(&rest));
            }
            if !self.is_kept(&variable) {
                self.learn(&variable, Source::Text, values);
                masked += usize::from(self.mask(&variable.value));
            }
            at = variable.value.end;
            is_first = false;
        }
        masked
    }
}

/// Masks what follows every `=` in a piece of a dump, whatever stands before
/// the name, but for the variables that stay ([`KEPT_VARIABLES`]) and what
/// isn't text ([`Reader::is_text`]); and, in a piece of memory, the end of a
/// value it starts with. Adds those that read like a password to `values`.
/// Returns how many it masked.
pub(super) fn mask_values(
    units: &mut Units<'_>,
    kind: PieceKind,
    values: &mut BareValues,
    ticker: &mut Ticker<'_>,
) -> usize {
    let mut reader = Reader::new(units, kind);
    // Those with a sure name first: another `=` before one (`AB=1`, a line
    // break, `IER=`) would take it for a part of its own, shorter value.
    let mut masked = reader.mask_each_value(values, ticker, |r, v| r.has_a_sure_name(v.name.end));
    masked += reader.mask_each_value(values, ticker, Reader::is_text);
    if kind == PieceKind::Memory {
        masked += reader.mask_first_text();
    }
    masked
}
