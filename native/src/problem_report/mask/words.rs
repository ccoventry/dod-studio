//! The PC name and the Steam sign-ins in a crash dump: masked as words of
//! their own, outside the variables that hold them.

use super::Ticker;
use super::units::{
    Units, Width, encoded_separators, first_units, is_name_unit, match_literal, separators_before,
};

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
        Self::new(name, width, place)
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
        (!units.is_empty()).then_some(Self { units, place })
    }
}

/// Whether the match from `at` to `end` stands as a word of its own; a
/// URL-encoded separator before it (`%5C`) ends the word before.
fn is_whole_word(units: &Units<'_>, at: usize, end: usize, encoded: &[Vec<u16>]) -> bool {
    let starts =
        !units.before(at).is_some_and(is_name_unit) || separators_before(units, at, encoded).1 > 0;
    starts && !units.get(end).is_some_and(is_name_unit)
}

/// Whether a module's extension follows `end` ([`MODULE_EXTENSIONS`]).
fn is_module_name(units: &Units<'_>, end: usize, extensions: &[Vec<u16>]) -> bool {
    extensions
        .iter()
        .any(|e| match_literal(units, end, e).is_some())
}

/// Whether `unit` can stand right before a path that starts with a share:
/// nothing a path holds (`"`, `=`, a space, a NUL).
fn starts_a_path(unit: u16) -> bool {
    unit < 0x20 || u8::try_from(unit).is_ok_and(|b| b" \"'=,;<>[{|(".contains(&b))
}

/// Whether the text before the `:` at `colon_at` is a URL's
/// scheme (`smb:`, `http:`): two or more ASCII letters, so not a drive.
fn follows_a_scheme(units: &Units<'_>, colon_at: usize) -> bool {
    let step = units.width.bytes();
    let mut pos = colon_at;
    let mut letters = 0;
    while let Some(u) = units.before(pos) {
        if !u8::try_from(u).is_ok_and(|b| b.is_ascii_alphabetic()) {
            break;
        }
        letters += 1;
        pos -= step;
    }
    letters >= 2 && units.before(pos).is_none_or(starts_a_path)
}

/// Whether `at` starts a share's host: after `\\?\UNC\`, or after two or
/// more separators (plain or URL-encoded) that start a path or follow a
/// URL's scheme. Two separators deep in a path (`Files (x86)\\Steam`,
/// `D://steam`) are not a share (#1621).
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
        Some(u) if u == u16::from(b':') => follows_a_scheme(units, run_at - step),
        Some(u) => starts_a_path(u),
    }
}

/// Masks each of `words` wherever it stands as a word of its own, in the
/// place it is masked in, but not as a module's name. Returns how many
/// were masked.
pub(super) fn mask_words(units: &mut Units<'_>, words: &[Word], ticker: &mut Ticker<'_>) -> usize {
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
            let placed = w.place == WordPlace::Anywhere || is_share_host(units, at, &encoded, &unc);
            let stands_alone =
                is_whole_word(units, at, end, &encoded) && !is_module_name(units, end, &extensions);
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
