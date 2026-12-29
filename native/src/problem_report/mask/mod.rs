//! Masks what a crash dump a problem report attaches says about its owner
//! (#934), and the PC name, the Steam sign-ins, email addresses and tokens in
//! its text files ([`mask_text`], #2156, and [`mask_contacts`]).
//!
//! A dump is binary: a longer replacement would shift every offset after
//! it, so what is hidden is overwritten with as many `x`s instead and the
//! file keeps its length. Hidden, in both the 8-bit and the UTF-16 forms
//! Windows keeps text in, at any offset:
//! - the values of the environment variables, whatever their name and whatever
//!   stands before it, but for a few that name no one, and with them any other
//!   text after a `=` ([`environment`]); and those that name the account, the
//!   PC or the Steam sign-in anywhere ([`variables`]);
//! - the value of any other setting named like a password ([`settings`]), and
//!   email addresses ([`emails`]) and sign-in tokens ([`tokens`]) wherever
//!   they stand;
//! - copies without their name of the values of those variables and settings,
//!   and of the variables Studio has itself, when they are worth looking for
//!   ([`bare_values`]);
//! - the profile folder's name (its 8.3 short name, ANSI, case and
//!   URL-encoded forms) after `Users`, after the folder a profile kept
//!   elsewhere sits in (`E:\Profiles\<name>`, or its short name), after the
//!   drive a profile kept right on it sits on, or after this PC's name
//!   (`<PC>\<name>`), with any run of `\`, `/`, `%5C` or `%2F` between, or
//!   flattened into one folder name (`c--Users-<name>-`); and before
//!   `@<PC>`; and whatever folder stands before `\AppData` ([`paths`]);
//! - that name as a word or a part of a name anywhere else, by the logs' rules
//!   for what is the user's name ([`own_name`]);
//! - this PC's name and every Steam sign-in (those this PC remembers and
//!   the one the dump's own `SteamUser=` names) as words of their own, when
//!   they are long enough not to turn up by chance; a shorter PC name only
//!   as a share's host (`\\PC\share`); never as a module's name
//!   (`client.dll`) ([`words`]).
//!
//! A piece of memory can start or end in the middle of any of these, so
//! nothing depends on a path or a variable being whole, and each piece is read
//! by itself ([`memory`]).
//!
//! A PC name or sign-in glued to an ASCII letter, digit, `-` or `_` is not a
//! word of its own and stays, and so does a short sign-in outside its
//! variables (#1621: the dialog's privacy line says so).

mod bare_values;
mod emails;
mod environment;
mod learned;
mod memory;
mod own_name;
mod paths;
mod settings;
mod tokens;
mod units;
mod value_list;
mod variables;
mod words;

use std::ops::Range;

use super::identity::Identity;
use bare_values::BareValues;
use memory::{FilePiece, PieceKind};
use paths::{PathTargets, mask_profile_paths};
use units::{Units, Width};
use value_list::find_copies;
use variables::mask_account_variables;
use words::{Word, WordList, mask_words};

const WIDTHS: [Width; 2] = [Width::Narrow, Width::Wide];

/// The endings of a program's own files, whose names a debugger needs.
const PROGRAM_EXTENSIONS: [&str; 4] = ["dll", "exe", "pdb", "sys"];

/// How often a pass over a dump reports how far it is.
const PROGRESS_STEP_BYTES: usize = 1024 * 1024;

/// How many passes [`mask_in_mode`] makes over a dump and over a text, each
/// once per code-unit width.
const DUMP_PASSES: usize = 13 * WIDTHS.len();
const TEXT_PASSES: usize = 3 * WIDTHS.len();

/// Counts the passes over a dump and reports how far they are, at most every
/// [`PROGRESS_STEP_BYTES`].
struct Ticker<'a> {
    progress: &'a mut dyn FnMut(f64),
    /// Which pass this is, of `passes`.
    pass: usize,
    passes: usize,
    len: f64,
    /// Where the piece the pass is in starts.
    piece: usize,
    next: usize,
}

impl<'a> Ticker<'a> {
    fn new(progress: &'a mut dyn FnMut(f64), passes: usize, len: usize) -> Self {
        Self {
            progress,
            pass: 0,
            passes,
            len: len.max(1) as f64,
            piece: 0,
            next: 0,
        }
    }

    /// Reports, when it is time, that the pass is `at` bytes into its piece.
    fn at(&mut self, at: usize) {
        let at = self.piece + at;
        if at >= self.next {
            (self.progress)((self.pass as f64 + at as f64 / self.len) / self.passes as f64);
            self.next = at + PROGRESS_STEP_BYTES;
        }
    }

    /// Ends this pass; the next one starts at the file's start.
    fn end_pass(&mut self) {
        self.pass += 1;
        self.piece = 0;
        self.next = 0;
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
    text_of(bytes)
}

/// `text` (a log's) with every email address and sign-in token masked. Not
/// for what the user wrote in the report: an address there is meant to be
/// read.
pub fn mask_contacts(text: String) -> String {
    let mut bytes = text.into_bytes();
    let len = bytes.len();
    let mut no_progress = |_| {};
    let ticker = &mut Ticker::new(&mut no_progress, 1, len);
    let mut units = Units {
        bytes: &mut bytes,
        width: Width::Narrow,
    };
    emails::mask_emails(&mut units, Mode::Text, ticker);
    tokens::mask_tokens(&mut units, ticker);
    text_of(bytes)
}

/// Masked text: a mask can end in the middle of a character, which then
/// comes back as U+FFFD.
fn text_of(bytes: Vec<u8>) -> String {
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

/// The words the word pass masks: this PC's name, every Steam sign-in, those
/// `identity` remembers and `sign_ins`, each once.
fn words_for(identity: &Identity, sign_ins: &[String], width: Width) -> WordList {
    let mut names: Vec<&str> = Vec::new();
    for name in identity.steam_logins.iter().chain(sign_ins) {
        if !names.iter().any(|s| s.eq_ignore_ascii_case(name)) {
            names.push(name);
        }
    }
    let pc = identity
        .computer_name
        .as_deref()
        .and_then(|pc| Word::pc_name(pc, width));
    let others = names.into_iter().filter_map(|s| Word::sign_in(s, width));
    WordList::new(pc.into_iter().chain(others).collect(), width)
}

/// [`mask_bytes`], calling `progress` with the share done (0 to 1) every
/// [`PROGRESS_STEP_BYTES`] of each pass and at the end, so a report's
/// progress bar moves meanwhile. Measured 2026-12-29 in a release build: 46 MB
/// of program code, random bytes and text took 10 s, 3 s of it for the copies
/// without a name. Each pass skips an offset on its first unit.
///
/// The copies without a name are found first and masked last: the other passes
/// can mask a part of one, and go by what stands beside a private part, which
/// can be such a copy (`will@<PC>`). The variables go first in both widths, so
/// a sign-in one holds is masked as a word in both. The paths go before the
/// words: a PC name or sign-in that is also the folder a name hangs off
/// (`Users`) would otherwise hide that folder from the path pass.
pub fn mask_bytes_with_progress(
    bytes: &mut [u8],
    identity: &Identity,
    progress: &mut dyn FnMut(f64),
) -> usize {
    mask_in_mode(bytes, identity, Mode::Dump, progress)
}

/// A dump's or a text's bytes, in the pieces the passes go over one by one.
struct Pieces<'a> {
    bytes: &'a mut [u8],
    pieces: Vec<FilePiece>,
    ticker: Ticker<'a>,
}

impl Pieces<'_> {
    /// Runs `pass` over every piece in each width and adds up what it masked.
    fn in_each_width(
        &mut self,
        mut pass: impl FnMut(&mut Units<'_>, &mut Ticker<'_>) -> usize,
    ) -> usize {
        self.in_each_width_by_kind(|units, _, ticker| pass(units, ticker))
    }

    /// [`in_each_width`](Self::in_each_width) for a pass that goes by what
    /// the piece is.
    fn in_each_width_by_kind(
        &mut self,
        mut pass: impl FnMut(&mut Units<'_>, PieceKind, &mut Ticker<'_>) -> usize,
    ) -> usize {
        let mut masked = 0;
        for width in WIDTHS {
            for piece in &self.pieces {
                self.ticker.piece = piece.range.start;
                let mut units = Units {
                    bytes: &mut self.bytes[piece.range.clone()],
                    width,
                };
                masked += pass(&mut units, piece.kind, &mut self.ticker);
            }
            self.ticker.end_pass();
        }
        masked
    }

    /// Runs `pass`, which only reads, over every piece in each width but the
    /// dump's own tables, which hold no variable.
    fn in_the_memory(&mut self, mut pass: impl FnMut(&mut Units<'_>, PieceKind, &mut Ticker<'_>)) {
        self.in_each_width_by_kind(|units, kind, ticker| {
            if kind != PieceKind::Tables {
                pass(units, kind, ticker);
            }
            0
        });
    }
}

/// Where a copy of a value lies in the dump, and how wide its units are.
struct Copy {
    width: Width,
    range: Range<usize>,
}

/// Finds the copies that stand without their name of the values of Studio's
/// own variables and of the variables and password settings the dump holds.
/// It has to read the dump before anything in it is masked: half a copy is
/// none, and a name that is gone names no value.
fn find_bare_copies(dump: &mut Pieces<'_>, identity: &Identity) -> Vec<Copy> {
    let mut values = BareValues::of_this_pc(identity);
    dump.in_the_memory(|units, kind, ticker| {
        environment::learn_blocks(units, kind, &mut values, ticker);
    });
    dump.in_the_memory(|units, _, ticker| learned::learn_texts(units, &mut values, ticker));
    dump.in_the_memory(|units, _, ticker| {
        settings::learn_secret_settings(units, &mut values, ticker);
    });
    let lists = WIDTHS.map(|width| (width, values.in_width(width)));
    let mut copies = Vec::new();
    dump.in_each_width_by_kind(|units, kind, ticker| {
        let of_width = lists.iter().find(|(width, _)| *width == units.width);
        if let Some((width, list)) = of_width {
            let found = find_copies(units, kind, list, ticker);
            let piece = ticker.piece;
            copies.extend(found.into_iter().map(|copy| Copy {
                width: *width,
                range: piece + copy.start..piece + copy.end,
            }));
        }
        0
    });
    copies
}

/// Masks what `copies` hold that no other pass masked. Returns how many did.
fn mask_copies(bytes: &mut [u8], copies: &[Copy]) -> usize {
    let mut masked = 0;
    for copy in copies {
        let mut units = Units {
            bytes: &mut *bytes,
            width: copy.width,
        };
        let len = copy.range.len() / copy.width.bytes();
        if !units.is_masked(copy.range.start, len) {
            units.mask_run(copy.range.start, len);
            masked += 1;
        }
    }
    masked
}

/// Masks what a dump holds that no name of this PC's leads to: every
/// environment variable's value, password-like settings, email addresses and
/// tokens. Returns how many.
fn mask_secrets(dump: &mut Pieces<'_>) -> usize {
    let mut masked = dump.in_each_width_by_kind(environment::mask_blocks);
    masked += dump.in_each_width_by_kind(environment::mask_values);
    masked += dump.in_each_width(settings::mask_secret_settings);
    masked += dump.in_each_width(|units, ticker| emails::mask_emails(units, Mode::Dump, ticker));
    masked += dump.in_each_width(tokens::mask_tokens);
    masked
}

/// [`mask_bytes_with_progress`] for a dump or a text file ([`Mode`]).
fn mask_in_mode(
    bytes: &mut [u8],
    identity: &Identity,
    mode: Mode,
    progress: &mut dyn FnMut(f64),
) -> usize {
    let (passes, pieces) = match mode {
        Mode::Dump => (DUMP_PASSES, memory::pieces(bytes)),
        Mode::Text => (TEXT_PASSES, vec![memory::whole(bytes)]),
    };
    let mut text = Pieces {
        ticker: Ticker::new(&mut *progress, passes, bytes.len()),
        bytes,
        pieces,
    };
    let copies = match mode {
        Mode::Dump => find_bare_copies(&mut text, identity),
        Mode::Text => Vec::new(),
    };
    let mut sign_ins: Vec<String> = Vec::new();
    let mut masked = text.in_each_width(|units, ticker| {
        let found = mask_account_variables(units, mode, ticker);
        sign_ins.extend(found.steam_logins);
        found.count
    });
    if mode == Mode::Dump {
        masked += mask_secrets(&mut text);
    }
    masked += text.in_each_width(|units, ticker| {
        let targets = PathTargets::new(identity, units.width, mode);
        mask_profile_paths(units, &targets, ticker)
    });
    let words = WIDTHS.map(|width| (width, words_for(identity, &sign_ins, width)));
    masked += text.in_each_width(|units, ticker| {
        let of_width = words.iter().find(|(width, _)| *width == units.width);
        of_width.map_or(0, |(_, words)| mask_words(units, words, mode, ticker))
    });
    if mode == Mode::Dump {
        masked +=
            text.in_each_width(|units, ticker| own_name::mask_own_name(units, identity, ticker));
    }
    masked += mask_copies(text.bytes, &copies);
    progress(1.0);
    masked
}

#[cfg(test)]
mod bare_value_tests;
#[cfg(test)]
mod dump_tests;
#[cfg(test)]
mod test_dump;
#[cfg(test)]
mod tests;
