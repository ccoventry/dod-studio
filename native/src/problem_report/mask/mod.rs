//! Masks the Windows account in a crash dump a problem report attaches
//! (#934), and the PC name and Steam sign-ins in its text files
//! ([`mask_text`], #2156).
//!
//! A dump is binary: a longer replacement would shift every offset after
//! it, so what is hidden is overwritten with as many `x`s instead and the
//! file keeps its length. Hidden, in both the 8-bit and the UTF-16 forms
//! Windows keeps text in, at any offset:
//! - the values of the environment variables that name the account, the PC
//!   or the Steam sign-in ([`variables`]);
//! - the profile folder's name (its 8.3 short name, ANSI, case and
//!   URL-encoded forms) after `Users`, after the folder a profile kept
//!   elsewhere sits in (`E:\Profiles\<name>`, or its short name), after the
//!   drive a profile kept right on it sits on, or after this PC's name
//!   (`<PC>\<name>`), with any run of `\`, `/`, `%5C` or `%2F` between, or
//!   flattened into one folder name (`c--Users-<name>-`); and before
//!   `@<PC>` ([`paths`]);
//! - this PC's name and every Steam sign-in (those this PC remembers and
//!   the one the dump's own `SteamUser=` names) as words of their own, when
//!   they are long enough not to turn up by chance; a shorter PC name only
//!   as a share's host (`\\PC\share`); never as a module's name
//!   (`client.dll`) ([`words`]).
//!
//! Like the text scrub ([`super::scrub`]), the user name is masked only in
//! a path or a variable, never as a bare word (#934's decisions). A PC name
//! or sign-in glued to an ASCII letter, digit, `-` or `_` is not a word of
//! its own and stays, and so does a short sign-in outside its variables
//! (#1621: the dialog's privacy line says so).

mod paths;
mod units;
mod variables;
mod words;

use super::identity::Identity;
use paths::{PathTargets, mask_profile_paths};
use units::{Units, Width};
use variables::mask_account_variables;
use words::{Word, mask_words};

const WIDTHS: [Width; 2] = [Width::Narrow, Width::Wide];

/// How often a pass over a dump reports how far it is.
const PROGRESS_STEP_BYTES: usize = 1024 * 1024;

/// The passes [`mask_bytes_with_progress`] makes over a dump: variables,
/// paths and words, each once per code-unit width.
const MASK_PASSES: usize = 6;

/// Reports how far a pass over a dump is, at most every
/// [`PROGRESS_STEP_BYTES`].
struct Ticker<'a> {
    progress: &'a mut dyn FnMut(f64),
    /// Which pass this is, of [`MASK_PASSES`].
    pass: usize,
    len: f64,
    next: usize,
}

impl<'a> Ticker<'a> {
    fn new(progress: &'a mut dyn FnMut(f64), pass: usize, len: usize) -> Self {
        Self {
            progress,
            pass,
            len: len.max(1) as f64,
            next: 0,
        }
    }

    fn at(&mut self, at: usize) {
        if at >= self.next {
            (self.progress)((self.pass as f64 + at as f64 / self.len) / MASK_PASSES as f64);
            self.next = at + PROGRESS_STEP_BYTES;
        }
    }
}

/// Masks `identity`'s account in a crash dump's bytes (see the module's
/// comment), keeping the file's length so nothing after a mask moves.
/// Returns how many places were masked.
pub fn mask_bytes(bytes: &mut [u8], identity: &Identity) -> usize {
    mask_bytes_with_progress(bytes, identity, &mut |_| {})
}

/// [`mask_bytes`] over a text file's UTF-8, for the logs and the report's
/// own text (#2156): a UNC path names this PC (`\\PC\share`) and a log can
/// name a Steam sign-in, so the identity list a dump is masked for covers
/// the text files too. The ANSI forms are left out, since the text is
/// UTF-8 and their bytes could match the middle of another character. A
/// variable's value cut at its longest can end mid-character, so a broken
/// character comes back as U+FFFD.
///
/// A log names demos, maps and players, any of which can be the same word
/// as the PC name or a sign-in, so in text ([`Mode::Text`]) a PC name or
/// sign-in is masked only where it names the PC or the account: a whole
/// folder or a share's host in a path, the PC in `PC\user`, after `@`, or
/// after a user, account, login, computer or host label (or `User name`,
/// `Host Name`); and a variable's value ends at a blank, `&`, `;`, `,` or a
/// quote, as in a URL or a sentence, or at its closing quote when quoted
/// (#2156 and #2193 reviews).
pub fn mask_text(text: String, identity: &Identity) -> String {
    let text_identity = Identity {
        ansi_name: None,
        home_ansi: None,
        ..identity.clone()
    };
    let mut bytes = text.into_bytes();
    mask_in_mode(&mut bytes, &text_identity, Mode::Text, &mut |_| {});
    String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// What is being masked: a crash dump's memory or a text file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    /// A crash dump: a PC name or sign-in is masked wherever it is a word
    /// of its own, and a variable's value runs to a control character.
    Dump,
    /// A log or the report's text ([`mask_text`]).
    Text,
}

/// The words the word pass masks: this PC's name and every Steam sign-in,
/// those `identity` remembers and `from_dump`, each once.
fn words_for(identity: &Identity, from_dump: &[String], width: Width) -> Vec<Word> {
    let mut sign_ins: Vec<&str> = Vec::new();
    for login in identity.steam_logins.iter().chain(from_dump) {
        if !sign_ins.iter().any(|s| s.eq_ignore_ascii_case(login)) {
            sign_ins.push(login);
        }
    }
    identity
        .computer_name
        .as_deref()
        .and_then(|pc| Word::pc_name(pc, width))
        .into_iter()
        .chain(sign_ins.into_iter().filter_map(|s| Word::sign_in(s, width)))
        .collect()
}

/// [`mask_bytes`], calling `progress` with the share done (0 to 1) every
/// [`PROGRESS_STEP_BYTES`] of each pass and at the end, so a report's
/// progress bar moves meanwhile. Measured 2026-12-04 in release builds,
/// twice, beside dev's code on the same PC: a real 44 MB game dump took
/// 1.2 s on both, then 2.4 s against dev's 2.5 s on a busier PC; 64 MiB of
/// mixed bytes took within 5% of dev, except a profile outside `Users`
/// with a short PC name (two more leads), about 35% longer. Each pass
/// skips an offset on its first unit.
///
/// The variables go first in both widths, so a sign-in the dump's own
/// `SteamUser=` holds is masked as a word in both. The paths go before the
/// words: a PC name or sign-in that is also the folder a name hangs off
/// (`Users`) would otherwise hide that folder from the path pass.
pub fn mask_bytes_with_progress(
    bytes: &mut [u8],
    identity: &Identity,
    progress: &mut dyn FnMut(f64),
) -> usize {
    mask_in_mode(bytes, identity, Mode::Dump, progress)
}

/// [`mask_bytes_with_progress`] for a dump or a text file ([`Mode`]).
fn mask_in_mode(
    bytes: &mut [u8],
    identity: &Identity,
    mode: Mode,
    progress: &mut dyn FnMut(f64),
) -> usize {
    let len = bytes.len();
    let mut masked = 0;
    let mut pass = 0usize;
    let mut from_dump: Vec<String> = Vec::new();
    for width in WIDTHS {
        let mut units = Units {
            bytes: &mut *bytes,
            width,
        };
        let found = mask_account_variables(
            &mut units,
            mode,
            &mut Ticker::new(&mut *progress, pass, len),
        );
        masked += found.count;
        for login in found.steam_logins {
            if !from_dump.iter().any(|l| l.eq_ignore_ascii_case(&login)) {
                from_dump.push(login);
            }
        }
        pass += 1;
    }
    for width in WIDTHS {
        let mut units = Units {
            bytes: &mut *bytes,
            width,
        };
        masked += mask_profile_paths(
            &mut units,
            &PathTargets::new(identity, width),
            &mut Ticker::new(&mut *progress, pass, len),
        );
        pass += 1;
        masked += mask_words(
            &mut units,
            &words_for(identity, &from_dump, width),
            mode,
            &mut Ticker::new(&mut *progress, pass, len),
        );
        pass += 1;
    }
    progress(1.0);
    masked
}

#[cfg(test)]
mod tests;
