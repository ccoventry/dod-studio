//! Finds the copies of many values in a dump at once.

use std::cmp::Ordering;

use super::bare_values::{MIN_PASSWORD_CHARS, MIN_SECRET_CHARS};
use super::memory::PieceKind;
use super::units::{Units, Width, folded, is_name_unit, is_separator, match_literal};
use super::{PROGRAM_EXTENSIONS, Ticker};

/// Values in one width, folded, in the order of a dictionary: the one a text
/// starts with is found by a binary search, however many start alike.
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
    /// What follows the name of a program's file.
    endings: Vec<Vec<u16>>,
}

impl ValueList {
    pub(super) fn new(values: impl Iterator<Item = Vec<u16>>, width: Width) -> Self {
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
        let endings = PROGRAM_EXTENSIONS
            .iter()
            .map(|e| width.encode(&format!(".{e}")))
            .collect();
        Self {
            width,
            values,
            inner,
            firsts,
            pairs,
            endings,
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

    /// How many units of `value` the text at `at` starts with.
    fn shared_units(&self, units: &Units<'_>, at: usize, value: &[u32]) -> usize {
        let step = self.width.bytes();
        (0..value.len())
            .take_while(|i| units.folded_at(at + i * step) == Some(value[*i]))
            .count()
    }

    /// How `value` and the text at `at` follow one another in a dictionary:
    /// equal when the text starts with it.
    fn order(&self, units: &Units<'_>, at: usize, value: &[u32]) -> Ordering {
        let shared = self.shared_units(units, at, value);
        match value.get(shared) {
            None => Ordering::Equal,
            Some(unit) => units
                .folded_at(at + shared * self.width.bytes())
                .map_or(Ordering::Greater, |held| unit.cmp(&held)),
        }
    }

    /// Where the copy of a value at `at` ends: the longest one's end that
    /// [`counts`](Self::counts), or the piece's when that comes first and
    /// enough of the value is there.
    fn end_of_copy(&self, units: &Units<'_>, kind: PieceKind, at: usize) -> Option<usize> {
        if !self.can_start_at(units, at) {
            return None;
        }
        let step = self.width.bytes();
        let after = self
            .values
            .partition_point(|v| self.order(units, at, v).is_le());
        let held = (units.bytes.len() - at) / step;
        if kind != PieceKind::Tables
            && held >= MIN_SECRET_CHARS
            && let Some(next) = self.values.get(after)
            && self.shared_units(units, at, next) == held
        {
            return Some(at + held * step);
        }
        let last = after.checked_sub(1)?;
        let shared = self.shared_units(units, at, &self.values[last]);
        std::iter::successors(Some(last), |&i| self.inner[i])
            .map(|i| self.values[i].len())
            .filter(|&len| len <= shared)
            .map(|len| at..at + len * step)
            .find(|copy| self.counts(units, kind, copy.start, copy.end))
            .map(|copy| copy.end)
    }

    /// Whether what stands from `at` to `end` is a copy of the value it reads
    /// as. In the program's memory it is whatever stands around it, since the
    /// byte before a string can be any, but a short one
    /// ([`MIN_PASSWORD_CHARS`]) has to be a word of its own. In the dump's own
    /// tables, which hold the paths of its modules, each has to be, and no
    /// folder in a path. A program file's name never is.
    fn counts(&self, units: &Units<'_>, kind: PieceKind, at: usize, end: usize) -> bool {
        let beside = [units.before(at), units.get(end)];
        let is_beside =
            |belongs: fn(u16) -> bool| beside.iter().any(|unit| unit.is_some_and(belongs));
        let is_long = (end - at) / self.width.bytes() >= MIN_PASSWORD_CHARS;
        let is_placed = match kind {
            PieceKind::Tables => !is_beside(is_name_unit) && !is_beside(is_separator),
            PieceKind::Memory | PieceKind::Unknown => is_long || !is_beside(is_name_unit),
        };
        let names_a_program_file = self.endings.iter().any(|ending| {
            match_literal(units, end, ending)
                .is_some_and(|after| !units.get(after).is_some_and(is_name_unit))
        });
        is_placed && !names_a_program_file
    }
}

fn low_byte(folded_unit: u32) -> usize {
    (folded_unit & 0xFF) as usize
}

fn pair_place(first: u32, second: u32) -> usize {
    low_byte(first) << 8 | low_byte(second)
}

/// Masks every copy of `values` in a piece of a dump; of two that overlap,
/// both. Returns how many places it masked.
pub(super) fn mask_bare_values(
    units: &mut Units<'_>,
    kind: PieceKind,
    values: &ValueList,
    ticker: &mut Ticker<'_>,
) -> usize {
    if values.values.is_empty() {
        return 0;
    }
    let step = units.width.bytes();
    let mut masked = 0;
    let mut at = 0;
    while at < units.bytes.len() {
        ticker.at(at);
        let Some(mut end) = values.end_of_copy(units, kind, at) else {
            at += 1;
            continue;
        };
        let mut inside = at + step;
        while inside < end {
            end = end.max(values.end_of_copy(units, kind, inside).unwrap_or(end));
            inside += step;
        }
        units.mask_run(at, (end - at) / step);
        masked += 1;
        at = end;
    }
    masked
}
