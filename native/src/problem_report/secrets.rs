//! Blanks the values of password-like settings in a problem report's logs
//! (#2156).
//!
//! Studio writes no password of its own to a log, OBS's included. One gets in
//! with a command the user wrote: an Initial or Scheduled Command that a
//! warning quotes, or one the game runs from a menu or a button and the hook
//! logs (#1955). This is the net under
//! that, for any way a log may quote a setting (`sv_password abc`, `setinfo
//! "_pw" "abc"`, `"rcon_password": "abc"`). A name the settings view hides
//! ([`is_secret_name`]) keeps its name in the log, and its value becomes
//! [`HIDDEN_VALUE`]. A log's prose uses some of those names as plain words
//! (`HD key: ...`, `the next pass`, `dod_secret 3 kills`), so only a
//! [`names_a_password`] name takes a value after a blank; the others take
//! one only after `=` right behind them or as a quoted name (#2156 review).

use std::ops::Range;

use crate::game_config::values_view::is_secret_name;
use crate::messages::problem_report::HIDDEN_VALUE;

/// The `_`-joined words that make a name a password's (`_pw`,
/// `cl_pass2`, `hpk_pass`) even when a blank comes before its value.
const JOINED_PASSWORD_WORDS: [&str; 5] = ["pw", "pwd", "pass", "key", "token"];

/// The names Studio's own lines use that read as a password's and hold none:
/// a finished take's session and clip (`[render-take-finished]`).
pub(super) const NAMES_OF_NO_SECRET: [&str; 1] = ["take_key"];

/// How a value that may be missing starts when Studio writes it for a
/// developer (`{:?}`: `Some("abc")`): the value is inside it.
const DEBUG_VALUE_START: &[u8] = b"Some(";

/// Whether `byte` can be part of a setting's name.
pub(super) fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Whether `byte` ends a value written without quotes.
fn ends_a_bare_value(byte: u8) -> bool {
    byte.is_ascii_whitespace()
        || matches!(
            byte,
            b'"' | b'\'' | b';' | b',' | b'|' | b'`' | b')' | b']' | b'}'
        )
}

/// The byte length of the spaces and tabs at the start of `text`.
fn blanks_len(text: &[u8]) -> usize {
    text.iter()
        .take_while(|&&b| b == b' ' || b == b'\t')
        .count()
}

/// Whether `name` is a password's in plain text, so a value after a blank
/// is blanked (`rcon_password abc`, `setinfo _pw abc`): it holds
/// `password` or `passwd`, or one of [`JOINED_PASSWORD_WORDS`] joined to
/// another word by `_`. A bare `key`, `pass`, `token`, `pw` or a word
/// holding `rcon` or `secret` is a log's prose or a map's name as often
/// (#2156 review).
pub(super) fn names_a_password(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("password")
        || name.contains("passwd")
        || (name.contains('_')
            && name.split('_').any(|word| {
                JOINED_PASSWORD_WORDS.contains(&word.trim_end_matches(|c: char| c.is_ascii_digit()))
            }))
}

/// The quote that closes a setting's name at `at`: `"`, `\"` (inside a
/// log line that quotes the whole command), or none.
fn closing_quote(text: &[u8], at: usize) -> &'static [u8] {
    if text[at..].starts_with(b"\\\"") {
        b"\\\""
    } else if text.get(at) == Some(&b'"') {
        b"\""
    } else {
        b""
    }
}

/// Where the value of a setting whose name ends at `name_end` lies in
/// `text`, or `None` when no value follows on the same line. A quoted name
/// is followed by blanks, `=` or `:` and any value, or by blanks and a
/// value in the same quotes (the console's `"_pw" "abc"`). A name without
/// quotes is followed by `=`; or, when `blank_assigns` ([`names_a_password`]),
/// by blanks, `=` or `:`. The value is quoted (`"..."`, or `\"...\"`) or
/// runs to a blank, a quote or a `;`. The range is the value inside its
/// quotes, never empty.
fn value_after(text: &[u8], name_end: usize, blank_assigns: bool) -> Option<Range<usize>> {
    let quote = closing_quote(text, name_end);
    let mut at = name_end + quote.len();
    let blanks = blanks_len(&text[at..]);
    let assigns = matches!(text.get(at + blanks), Some(b'=' | b':'));
    let equals_right_after = blanks == 0 && text.get(at) == Some(&b'=');
    if assigns && (blank_assigns || !quote.is_empty() || equals_right_after) {
        at += blanks + 1;
        at += blanks_len(&text[at..]);
    } else if assigns || blanks == 0 {
        return None;
    } else {
        at += blanks;
        let value_quoted_alike = !quote.is_empty() && text[at..].starts_with(quote);
        if !(value_quoted_alike || (quote.is_empty() && blank_assigns)) {
            return None;
        }
    }
    if text[at..].starts_with(DEBUG_VALUE_START) {
        at += DEBUG_VALUE_START.len();
    }
    let line_end = text[at..]
        .iter()
        .position(|&b| b == b'\n' || b == b'\r')
        .map_or(text.len(), |p| at + p);
    let (start, end) = if text[at..].starts_with(b"\\\"") {
        let start = at + 2;
        let end = text[start..line_end]
            .windows(2)
            .position(|w| w == b"\\\"")
            .map_or(line_end, |p| start + p);
        (start, end)
    } else if text.get(at) == Some(&b'"') {
        let start = at + 1;
        let end = (start..line_end)
            .find(|&i| text[i] == b'"' && text[i - 1] != b'\\')
            .unwrap_or(line_end);
        (start, end)
    } else {
        let end = (at..line_end)
            .find(|&i| ends_a_bare_value(text[i]))
            .unwrap_or(line_end);
        (at, end)
    };
    (end > start).then_some(start..end)
}

/// Where the value of every setting [`is_secret_name`] matches lies in
/// `text` (see the module's comment), in order. Names and the quotes and
/// blanks around values are ASCII, so every range starts and ends on a
/// character boundary.
pub(super) fn secret_values(text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if !is_name_byte(bytes[at]) {
            at += 1;
            continue;
        }
        let name_end = at + bytes[at..].iter().take_while(|&&b| is_name_byte(b)).count();
        let name = &text[at..name_end];
        let value = (is_secret_name(name) && !NAMES_OF_NO_SECRET.contains(&name))
            .then(|| value_after(bytes, name_end, names_a_password(name)))
            .flatten();
        at = value.as_ref().map_or(name_end, |v| v.end);
        found.extend(value);
    }
    found
}

/// `text` with the value of every setting [`is_secret_name`] matches
/// replaced by [`HIDDEN_VALUE`] (see the module's comment). Text with no
/// such setting comes back unchanged.
pub fn hide_secret_values(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut copied_to = 0;
    for value in secret_values(text) {
        out.push_str(&text[copied_to..value.start]);
        out.push_str(HIDDEN_VALUE);
        copied_to = value.end;
    }
    out.push_str(&text[copied_to..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: &str = HIDDEN_VALUE;

    #[test]
    fn a_password_the_hook_ran_for_studio_loses_its_value() {
        assert_eq!(
            hide_secret_values("[12:00:01] remote: Studio ran \"rcon_password hunter2\"\n"),
            format!("[12:00:01] remote: Studio ran \"rcon_password {H}\"\n")
        );
    }

    #[test]
    fn a_quoted_value_inside_a_quoted_command_loses_all_of_it() {
        assert_eq!(
            hide_secret_values(r#"remote: Studio ran "password \"two words\"""#),
            format!(r#"remote: Studio ran "password \"{H}\"""#)
        );
    }

    #[test]
    fn a_config_line_and_a_json_setting_lose_their_values() {
        assert_eq!(
            hide_secret_values("sv_password \"abc def\"; cl_pass2=xyz\n\"rcon_password\": \"q w\""),
            format!("sv_password \"{H}\"; cl_pass2={H}\n\"rcon_password\": \"{H}\"")
        );
    }

    #[test]
    fn a_value_written_for_a_developer_loses_all_of_it() {
        assert_eq!(
            hide_secret_values(r#"password: Some("hunter2"), obs_pw=Some(abc), key=None"#),
            format!(r#"password: Some("{H}"), obs_pw=Some({H}), key={H}"#)
        );
    }

    #[test]
    fn a_finished_takes_key_stays() {
        let line = r#"[render-take-finished] job 7 take_key=Some("session_1/take_2") codec=x"#;
        assert_eq!(hide_secret_values(line), line);
    }

    #[test]
    fn a_quoted_name_loses_its_value() {
        // The console's own `"name" "value"` form, and the hook's echo of it
        // with its quotes escaped (#2156 review).
        for (text, want) in [
            (
                r#""rcon_password" "abc""#,
                format!(r#""rcon_password" "{H}""#),
            ),
            (r#"setinfo "_pw" "abc""#, format!(r#"setinfo "_pw" "{H}""#)),
            (
                r#"remote: Studio ran "setinfo \"_pw\" \"abc\"""#,
                format!(r#"remote: Studio ran "setinfo \"_pw\" \"{H}\"""#),
            ),
            (r#""key" "abc""#, format!(r#""key" "{H}""#)),
        ] {
            assert_eq!(hide_secret_values(text), want, "{text}");
        }
    }

    #[test]
    fn a_log_line_using_a_secret_word_as_prose_stays() {
        // Lines the hook and FFmpeg write (#2156 review): a bare short word,
        // or a word holding `secret` or `rcon`, takes a value only after `=`
        // right behind it or as a quoted name.
        for text in [
            "  HD key: xconcrete_c54_y_1a2b3c4d (HD file xconcrete_c54_y_1a2b3c4d.png)",
            "review: key: Next",
            "batch: seek to the start for the next pass (seek_to)",
            "batch: its pass at 130.0",
            "the console key opens the console",
            "with the key up on the menu",
            "incompatible client key (21)",
            r"Renamed C:\demos\pass 2\m00cat.dem",
            "dod_secret 3 kills",
            "rcon status",
            "token 5 of 9",
        ] {
            assert_eq!(hide_secret_values(text), text);
        }
    }

    #[test]
    fn a_short_secret_word_right_before_equals_or_joined_by_underscore_loses_its_value() {
        assert_eq!(
            hide_secret_values("key=abc token=xyz pass = kept setinfo _pw abc hpk_pass q"),
            format!("key={H} token={H} pass = kept setinfo _pw {H} hpk_pass {H}")
        );
    }

    #[test]
    fn the_next_command_after_a_semicolon_stays() {
        assert_eq!(
            hide_secret_values("password abc;echo done"),
            format!("password {H};echo done")
        );
    }

    #[test]
    fn a_name_with_no_value_on_its_line_stays_as_it_is() {
        for text in [
            "password\nnext line",
            "password \"\"",
            "rcon_password",
            "the \"password\" field",
            "\"_pw\"\n\"abc\"",
        ] {
            assert_eq!(hide_secret_values(text), text);
        }
    }

    #[test]
    fn words_that_only_contain_a_secret_word_stay() {
        let text = "keyboard passes the hotkey 5; a monkey_wrench 7";
        assert_eq!(hide_secret_values(text), text);
    }

    #[test]
    fn text_around_non_ascii_letters_is_kept_whole() {
        assert_eq!(
            hide_secret_values("Café password crème brûlée"),
            format!("Café password {H} brûlée")
        );
    }
}
