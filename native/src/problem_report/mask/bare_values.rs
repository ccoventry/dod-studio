//! Which values are also looked for where they stand in a dump without their
//! name: a program copies a value to use it, and its `NAME=value` can be gone
//! by then. Nothing around such a copy says what it is, so it is found only by
//! what it holds ([`value_list`]), and the values looked for come from:
//! - the environment variables Studio has itself
//!   ([`Identity::variables`]): the game gets them from Studio, and one set in
//!   Windows' own settings is in both;
//! - every environment block, `NAME=value` and password setting the dump
//!   holds ([`learned`]).
//!
//! What can stay of such copies:
//! - one of a value that none of those has;
//! - one of a value not worth looking for ([`is_worth_finding`]): a short or
//!   very long one, a folder path, a file's name, and, when no environment
//!   block has it, plain words, text of several lines and a long value that
//!   is a part of another and holds a `=` itself;
//! - a password of six or seven characters right next to a letter, a digit,
//!   `-` or `_`;
//! - a part that the program copied by itself, but for the password in a web
//!   address, and one that other data overwrote a part of, but for its start
//!   where the piece of memory ends in it;
//! - one right before `.dll` or another ending of a program's file, and, in the
//!   dump's own tables, one that is a part of a name or a folder in a path.
//!
//! [`value_list`]: super::value_list
//! [`learned`]: super::learned

use std::collections::BTreeSet;

use super::PROGRAM_EXTENSIONS;
use super::environment::is_kept_name;
use super::units::Width;
use super::value_list::ValueList;
use crate::game_config::values_view::is_secret_name;
use crate::problem_report::code_page::ansi_form;
use crate::problem_report::identity::Identity;

/// The endings of the game's own files, whose names say what it was doing.
const GAME_EXTENSIONS: [&str; 10] = [
    "bmp", "bsp", "cfg", "dem", "mdl", "res", "spr", "tga", "wad", "wav",
];

/// What a name holds that names a password, a token or a sign-in, besides what
/// [`is_secret_name`] knows of the game's own settings.
const SECRET_NAME_PARTS: [&str; 5] = ["token", "apikey", "authoriz", "credential", "passphrase"];
/// The same for the end of one of a name's words (`BASIC_AUTH`, `OAUTH`), but
/// not its start (`AUTHOR`).
const SECRET_WORD_END: &str = "auth";

/// The shortest value looked for of a variable that [`names_a_secret`].
pub(super) const MIN_SECRET_CHARS: usize = 6;
/// The shortest one that [`reads_like_a_password`].
pub(super) const MIN_PASSWORD_CHARS: usize = 8;
/// The shortest one of any other variable (`private words`).
const MIN_ANY_CHARS: usize = 12;
/// The longest one: far more than any password or token holds.
pub(super) const MAX_CHARS: usize = 4_096;

/// The fewest different characters in a value: zeros and lines of dashes are
/// in every dump.
const MIN_DIFFERENT_CHARS: usize = 4;

/// The most values looked for that a dump holds only as text with a `=`, and
/// the most others of a dump: far more than any holds, and a limit for data
/// that only reads like them. Two, so that the first leaves room for passwords.
const MAX_TEXTS: usize = 20_000;
const MAX_SECRETS: usize = 100_000;

/// Where a value was found with its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// Those of this PC, of environment blocks and of passwords.
    secrets: BTreeSet<String>,
    /// Those that only read like a password.
    texts: BTreeSet<String>,
}

impl BareValues {
    /// The values of the variables Studio has itself.
    pub(super) fn of_this_pc(identity: &Identity) -> Self {
        let mut values = Self::default();
        for (name, value) in identity.variables.iter() {
            values.add(name, value, Source::Environment);
        }
        values
    }

    /// Adds `value`, found after `name`, when it is worth looking for, and the
    /// password in it when it is a web address with one.
    pub(super) fn add(&mut self, name: &str, value: &str, source: Source) {
        self.add_password_in_address(value);
        self.add_one(name, value, source);
    }

    /// Adds the password in `value` when it is a web address with one.
    pub(super) fn add_password_in_address(&mut self, value: &str) {
        if let Some(password) = password_in_address(value) {
            self.add_one("", password, Source::PasswordSetting);
        }
    }

    fn add_one(&mut self, name: &str, value: &str, source: Source) {
        if !is_worth_finding(name, value, source) {
            return;
        }
        let (values, max) = if source == Source::Text && !names_a_secret(name) {
            (&mut self.texts, MAX_TEXTS)
        } else {
            (&mut self.secrets, MAX_SECRETS)
        };
        if values.len() < max {
            values.insert(value.to_string());
        }
    }

    /// The values in `width`, ready to search for: in 8 bits both as UTF-8 and
    /// in the ANSI code page.
    pub(super) fn in_width(&self, width: Width) -> ValueList {
        let texts = || self.secrets.iter().chain(&self.texts);
        let ansi = texts()
            .filter(|v| width == Width::Narrow && !v.is_ascii())
            .filter_map(|v| ansi_form(v))
            .map(|bytes| bytes.into_iter().map(u16::from).collect());
        ValueList::new(texts().map(|v| width.encode(v)).chain(ansi), width)
    }
}

/// The password in `scheme://user:password@host`.
fn password_in_address(value: &str) -> Option<&str> {
    let (_, rest) = value.split_once("://")?;
    let (sign_in, _) = rest.split(['/', '?', '#']).next()?.rsplit_once('@')?;
    sign_in.split_once(':').map(|(_, password)| password)
}

/// Whether the name is one of a password, a token or a sign-in.
pub(super) fn names_a_secret(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    is_secret_name(name)
        || SECRET_NAME_PARTS.iter().any(|part| lower.contains(part))
        || lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| word.ends_with(SECRET_WORD_END))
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

/// Whether `value` is a folder's path or a list of them (`Path`).
fn is_folder_path(value: &str) -> bool {
    let is_path = |part: &str| {
        let after_drive = part
            .strip_prefix(|c: char| c.is_ascii_alphabetic())
            .and_then(|rest| rest.strip_prefix(':'));
        let is_on_a_share = part
            .strip_prefix(r"\\")
            .is_some_and(|share| share.contains('\\'));
        after_drive.is_some_and(|rest| rest.is_empty() || rest.starts_with(['\\', '/']))
            || is_on_a_share
            || (part.starts_with('\\') && !part.starts_with(r"\\"))
            || (part.starts_with('%') && part.contains(r"%\"))
    };
    let mut parts = value
        .split(';')
        .map(|part| part.trim_matches(['"', ' ']))
        .filter(|part| !part.is_empty())
        .peekable();
    parts.peek().is_some() && parts.all(is_path)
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
    let chars = value.chars().take(MAX_CHARS + 1);
    (min_chars..=MAX_CHARS).contains(&chars.clone().count())
        && chars.collect::<BTreeSet<char>>().len() >= MIN_DIFFERENT_CHARS
        && value.contains(char::is_alphanumeric)
        && !is_kept_name(name)
        && !is_file_name(value)
        && (is_secret || !is_folder_path(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_worth_finding_from_the_length_its_name_and_text_call_for() {
        use Source::{Environment, PasswordSetting, Text};
        let long = "ab1-".repeat(MAX_CHARS / 4);
        let too_long = format!("{long}a");
        for (name, value, source, want) in [
            // A secret's name, in the environment.
            ("DB_PASS", "hunte", Environment, false),
            ("DB_PASS", "hunter", Environment, true),
            ("DB_PASS", r"C:\hunter", Environment, true),
            ("AUTH_TOKEN", "abcdef", Environment, true),
            ("MYAPIKEY", "abcdef", Environment, true),
            ("AUTHORIZATION", "abcdef", Environment, true),
            ("CREDENTIALS", "abcdef", Environment, true),
            ("PASSPHRASE", "abcdef", Environment, true),
            ("BASIC_AUTH", "abcdef", Environment, true),
            ("MY-OAUTH", "abcdef", Environment, true),
            ("GIT_AUTHOR_NAME", "abcdef", Environment, false),
            // Any other.
            ("LABEL", "abcdef7", Environment, false),
            ("LABEL", "abcdefg8", Environment, true),
            ("LABEL", "abcdefghijk", Environment, false),
            ("LABEL", "abcdefghijkl", Environment, true),
            ("LABEL", "private word", Environment, true),
            ("LABEL", "-=-=+_+_-=-=", Environment, false),
            ("LABEL", "aaaaaaaabbbbbbbb1", Environment, false),
            ("LABEL", &long, Environment, true),
            ("LABEL", &too_long, Environment, false),
            ("os", "abcdefghijkl9", Environment, false),
            // Text with a `=`.
            ("reason", "abcdefghij1", Text, false),
            ("reason", "abcdefghijk1", Text, true),
            ("reason", "disconnected by", Text, false),
            ("token", "abcdef1", Text, false),
            ("token", "abcdefg1", Text, true),
            ("token", "disconnected", Text, false),
            // A password setting.
            ("", "hunter2", PasswordSetting, false),
            ("", "hunter22", PasswordSetting, true),
            ("", "huntertwo", PasswordSetting, false),
            // Files and folders.
            ("LABEL", "dod_avalanche_2.BSP", Environment, false),
            ("LABEL", "physics_api64.dll", Environment, false),
            ("LABEL", r"C:\Tools\Compilers", Environment, false),
            ("LABEL", r"C:/Tools/Compilers", Environment, false),
            ("LABEL", r#""C:\My Tools";D:\Bin;;"#, Environment, false),
            ("LABEL", r"\Folder\Name One", Environment, false),
            ("LABEL", r"\\SERVER\share one", Environment, false),
            ("LABEL", r"%ROOT%\system32", Environment, false),
            ("LABEL", r"C:\Tools;private words", Environment, true),
            ("LABEL", r"\\DC-SERVER01", Environment, true),
            ("LABEL", r"CORP\jane.doe", Environment, true),
            ("LABEL", ";;;;abcdefgh;ij", Environment, true),
        ] {
            assert_eq!(
                is_worth_finding(name, value, source),
                want,
                "{name} {value:.40} {source:?}"
            );
        }
    }

    #[test]
    fn the_password_in_an_address_is_its_own_value() {
        for (address, want) in [
            ("http://jo:words@proxy.example:80", Some("words")),
            ("postgres://jo:w@rds:2@db.example/a@b", Some("w@rds:2")),
            ("http://proxy.example:80/a:b@c", None),
            ("http://jo@proxy.example", None),
            ("jo:words@proxy.example", None),
        ] {
            assert_eq!(password_in_address(address), want, "{address}");
        }
    }

    #[test]
    fn text_that_reads_like_a_value_leaves_room_for_passwords() {
        // More than a dump of a program with a web view holds.
        const { assert!(MAX_TEXTS >= 10_000 && MAX_SECRETS >= MAX_TEXTS) }
        let mut values = BareValues::default();
        for i in 0..MAX_TEXTS + 5 {
            values.add("id", &format!("q7Rt{i:012}"), Source::Text);
        }
        assert_eq!(values.texts.len(), MAX_TEXTS);
        values.add("", "wordsword99", Source::PasswordSetting);
        values.add("CHAT_TOKEN", "wordsword98", Source::Text);
        assert_eq!(values.secrets.len(), 2);
    }
}
