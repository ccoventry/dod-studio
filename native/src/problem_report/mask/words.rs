//! The PC name and the Steam sign-ins in a crash dump: masked as words of
//! their own, outside the variables that hold them. In a text file only
//! where they name the PC or the account ([`names_the_pc_or_account`]).

use super::units::{
    Units, Width, encoded_separators, first_units, is_name_unit, is_word_unit, match_literal,
    match_separators, separators_before, unit_is,
};
use super::{Mode, Ticker};

/// The shortest PC name or Steam sign-in masked as a bare word. A short or
/// everyday name (`PC`, `GAME`, `STEAM`) turns up inside module names and
/// code bytes, and masking it there would spoil the dump for nothing;
/// Windows' own names (`DESKTOP-A1B2C3D`) are longer.
pub(super) const MIN_BARE_WORD_CHARS: usize = 6;

/// What follows a module's base name in a dump's module list. A sign-in
/// that is an everyday word (`client`) is not masked there: `client.dll`
/// names the game's module, not the player, and a debugger needs it
/// (#1621).
const MODULE_EXTENSIONS: [&str; 2] = [".dll", ".exe"];

/// Where a word is masked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WordPlace {
    /// Wherever it stands as a word of its own.
    Anywhere,
    /// Only as a share's host (`\\PC\share`, `//PC/share`,
    /// `\\?\UNC\PC\share`, `%5C%5CPC`): a name too short to mask
    /// everywhere.
    ShareHost,
}

/// A word, in one width, and where it is masked.
pub(super) struct Word {
    units: Vec<u16>,
    place: WordPlace,
    /// Whether this is the PC's name, which can be a share's host: a
    /// share's host is never a module's name (`\\BOX7.exe\share`). A
    /// sign-in is never a host, so a module named like it stays even after
    /// a doubled separator (`D:\\Games [old]\\client.dll`).
    names_a_host: bool,
}

impl Word {
    /// This PC's name: anywhere when it is long enough not to turn up by
    /// chance ([`MIN_BARE_WORD_CHARS`]), else only as a share's host.
    pub(super) fn pc_name(name: &str, width: Width) -> Option<Self> {
        let place = if name.chars().count() >= MIN_BARE_WORD_CHARS {
            WordPlace::Anywhere
        } else {
            WordPlace::ShareHost
        };
        Self::new(name, width, place).map(|word| Self {
            names_a_host: true,
            ..word
        })
    }

    /// A Steam sign-in: anywhere when it is long enough, else nowhere (it
    /// is masked in its variables only).
    pub(super) fn sign_in(name: &str, width: Width) -> Option<Self> {
        (name.chars().count() >= MIN_BARE_WORD_CHARS)
            .then(|| Self::new(name, width, WordPlace::Anywhere))
            .flatten()
    }

    fn new(name: &str, width: Width, place: WordPlace) -> Option<Self> {
        let units = width.encode(name);
        (!units.is_empty()).then_some(Self {
            units,
            place,
            names_a_host: false,
        })
    }
}

/// Whether the match from `at` to `end` stands as a word of its own; a
/// URL-encoded separator before it (`%5C`) ends the word before.
fn is_whole_word(units: &Units<'_>, at: usize, end: usize, encoded: &[Vec<u16>]) -> bool {
    let starts =
        !units.before(at).is_some_and(is_name_unit) || separators_before(units, at, encoded).1 > 0;
    starts && !units.get(end).is_some_and(is_name_unit)
}

/// Whether a module's extension follows `end` ([`MODULE_EXTENSIONS`])
/// and ends there: `client.dll`, not `fraglord77.dllx` or a host's
/// `.exelon.example`.
fn is_module_name(units: &Units<'_>, end: usize, extensions: &[Vec<u16>]) -> bool {
    extensions.iter().any(|e| {
        match_literal(units, end, e)
            .is_some_and(|ext_end| !units.get(ext_end).is_some_and(is_name_unit))
    })
}

/// Whether `unit` can be inside a path right before a run of separators:
/// an ASCII letter or digit, or one of `)._-~$%` (`Files (x86)\\Steam`).
/// Anything else before two separators (a quote, a space, `@`, `]`, a raw
/// byte, a letter of another script, which binary read as UTF-16 is full
/// of) starts a share's path.
fn holds_a_path(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|b| b.is_ascii_alphanumeric() || b")._-~$%".contains(&b))
}

/// URL schemes whose host a PC answers as a share: a short PC name is not
/// masked as the host of a web address (`https://store.example.com`).
const SHARE_SCHEMES: [&str; 2] = ["file", "smb"];

/// Whether one of [`SHARE_SCHEMES`], starting a word, ends at the `:` at
/// `colon_at`.
fn follows_a_share_scheme(units: &Units<'_>, colon_at: usize) -> bool {
    let step = units.width.bytes();
    SHARE_SCHEMES.iter().any(|scheme| {
        let literal = units.width.encode(scheme);
        colon_at
            .checked_sub(literal.len() * step)
            .is_some_and(|start| {
                match_literal(units, start, &literal) == Some(colon_at)
                    && !units.before(start).is_some_and(is_name_unit)
            })
    })
}

/// Whether the `:` at `colon_at` is a drive's: one ASCII letter that
/// starts a word stands before it (`D:`), not a word (`path:`).
fn follows_a_drive_letter(units: &Units<'_>, colon_at: usize) -> bool {
    let step = units.width.bytes();
    let letter = units
        .before(colon_at)
        .is_some_and(|u| u8::try_from(u).is_ok_and(|b| b.is_ascii_alphabetic()));
    letter && !units.before(colon_at - step).is_some_and(is_name_unit)
}

/// Whether the run of separators at `run_at` starts with a backslash
/// (plain or `%5C`), as a Windows share does; forward slashes after a colon
/// are a web address's (`https://store.example.com`).
fn starts_with_backslash(units: &Units<'_>, run_at: usize, encoded_backslash: &[u16]) -> bool {
    unit_is(units, run_at, b'\\') || match_literal(units, run_at, encoded_backslash).is_some()
}

/// Whether `at` starts a share's host: after `\\?\UNC\`, or after two or
/// more separators (plain or URL-encoded) that do not follow a path's
/// character ([`holds_a_path`]) or a drive's `:`. After any other `:`
/// (`path:\\PC\share`), backslashes start a share and forward slashes only
/// after `file:` or `smb:`. Two separators deep in a path
/// (`Files (x86)\\Steam`, `D://steam`, `D:\\steam`) are not a share
/// (#1621).
fn is_share_host(units: &Units<'_>, at: usize, encoded: &[Vec<u16>], unc: &[u16]) -> bool {
    let step = units.width.bytes();
    let after_unc = at
        .checked_sub(unc.len() * step)
        .is_some_and(|start| match_literal(units, start, unc) == Some(at));
    if after_unc {
        return true;
    }
    let (run_at, count) = separators_before(units, at, encoded);
    if count < 2 {
        return false;
    }
    match units.before(run_at) {
        None => true,
        Some(u) if u == u16::from(b':') => {
            let colon_at = run_at - step;
            !follows_a_drive_letter(units, colon_at)
                && (starts_with_backslash(units, run_at, &encoded[0])
                    || follows_a_share_scheme(units, colon_at))
        }
        Some(u) => !holds_a_path(u),
    }
}

/// Labels that a PC name or sign-in follows in a text file where it names
/// the PC or the account (`Steam user fragmaster42`, `"AccountName"
/// "fragmaster42"`, `host=DESKTOP-A1B2C3D`), matched in any case.
const ACCOUNT_LABELS: [&str; 10] = [
    "user",
    "username",
    "account",
    "accountname",
    "login",
    "autologinuser",
    "computer",
    "computername",
    "host",
    "hostname",
];

/// Whether `unit` can stand between a label and its value: a blank, a
/// quote, `=` or `:`.
fn is_label_gap(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|b| b" \t\"'=:".contains(&b))
}

/// Whether one of [`ACCOUNT_LABELS`], starting a word, ends right before
/// the gap ([`is_label_gap`]) that ends at `at`.
fn follows_an_account_label(units: &Units<'_>, at: usize) -> bool {
    let step = units.width.bytes();
    let mut label_end = at;
    while units.before(label_end).is_some_and(is_label_gap) {
        label_end -= step;
    }
    label_end < at
        && ACCOUNT_LABELS.iter().any(|label| {
            let literal = units.width.encode(label);
            label_end
                .checked_sub(literal.len() * step)
                .is_some_and(|start| {
                    match_literal(units, start, &literal) == Some(label_end)
                        && !units.before(start).is_some_and(is_word_unit)
                })
        })
}

/// Whether, in a text file, the word from `at` to `end` names the PC or an
/// account rather than a demo, a map or a player that happens to share it
/// (#2156 review): a whole folder in a path (a separator before it, and a
/// separator, a quote, a line break or the end after it), after `@`, or
/// after one of [`ACCOUNT_LABELS`]. A share's host is masked apart from
/// this ([`is_share_host`]).
fn names_the_pc_or_account(units: &Units<'_>, at: usize, end: usize, encoded: &[Vec<u16>]) -> bool {
    let whole_folder = separators_before(units, at, encoded).1 > 0
        && (match_separators(units, end, encoded).is_some()
            || units
                .get(end)
                .is_none_or(|u| u8::try_from(u).is_ok_and(|b| b"\"'\r\n".contains(&b))));
    whole_folder || units.before(at) == Some(u16::from(b'@')) || follows_an_account_label(units, at)
}

/// Masks each of `words` wherever it stands as a word of its own, in the
/// place it is masked in, but not as a module's name; in a text file
/// ([`Mode::Text`]) only where it names the PC or the account. Returns how
/// many were masked.
pub(super) fn mask_words(
    units: &mut Units<'_>,
    words: &[Word],
    mode: Mode,
    ticker: &mut Ticker<'_>,
) -> usize {
    if words.is_empty() {
        return 0;
    }
    let width = units.width;
    let refs: Vec<&[u16]> = words.iter().map(|w| w.units.as_slice()).collect();
    let firsts = first_units(&refs, width);
    let encoded = encoded_separators(width);
    let unc = width.encode(r"\\?\UNC\");
    let extensions: Vec<Vec<u16>> = MODULE_EXTENSIONS.iter().map(|e| width.encode(e)).collect();
    let mut masked = 0;
    let mut at = 0;
    while at < units.bytes.len() {
        ticker.at(at);
        if !units.folded_at(at).is_some_and(|u| firsts.contains(&u)) {
            at += 1;
            continue;
        }
        let hit = words.iter().find_map(|w| {
            let end = match_literal(units, at, &w.units)?;
            // A share's host is never a module's name (`\\BOX7.exe\share`).
            let host = is_share_host(units, at, &encoded, &unc);
            let placed = match mode {
                Mode::Dump => w.place == WordPlace::Anywhere || host,
                Mode::Text => {
                    host || (w.place == WordPlace::Anywhere
                        && names_the_pc_or_account(units, at, end, &encoded))
                }
            };
            let stands_alone = is_whole_word(units, at, end, &encoded)
                && ((host && w.names_a_host) || !is_module_name(units, end, &extensions));
            (placed && stands_alone).then_some((end, w.units.len()))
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
