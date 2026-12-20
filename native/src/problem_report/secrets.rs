//! Blanks the values of password-like settings in a problem report's logs
//! (#2156).
//!
//! A log can carry a password: the hook logs every command Studio sends it
//! (`remote: Studio ran "rcon_password \"...\""`, #1955), and a log may
//! quote a config line or a setting (`sv_password abc`, `"rcon_password":
//! "abc"`). A name the settings view hides ([`is_secret_name`]) keeps its
//! name in the log, and its value becomes [`HIDDEN_VALUE`]. Like
//! `is_secret_name`, this errs towards hiding: a prose word it matches
//! (`key`, `pass`) loses the word after it.

use std::ops::Range;

use crate::game_config::values_view::is_secret_name;

/// What a password-like setting's value is replaced with.
pub const HIDDEN_VALUE: &str = "<hidden>";

/// Whether `byte` can be part of a setting's name.
fn is_name_byte(byte: u8) -> bool {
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

/// Where the value of a setting whose name ends at `name_end` lies in
/// `text`, or `None` when no value follows on the same line. The name is
/// followed by blanks, `=` or `:` (after a JSON key's closing quote too);
/// the value is quoted (`"..."`, or `\"...\"` inside a log line that quotes
/// the whole command) or runs to a blank, a quote or a `;`. The range is
/// the value inside its quotes, never empty.
fn value_after(text: &[u8], name_end: usize) -> Option<Range<usize>> {
    let mut at = name_end;
    let key_quote = usize::from(text.get(at) == Some(&b'"'));
    let blanks = blanks_len(&text[at + key_quote..]);
    let assigns = matches!(text.get(at + key_quote + blanks), Some(b'=' | b':'));
    if key_quote == 1 && !assigns {
        return None;
    }
    at += key_quote + blanks;
    if assigns {
        at += 1;
        at += blanks_len(&text[at..]);
    } else if blanks == 0 {
        return None;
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

/// `text` with the value of every setting [`is_secret_name`] matches
/// replaced by [`HIDDEN_VALUE`] (see the module's comment). Text with no
/// such setting comes back unchanged.
pub fn hide_secret_values(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut copied_to = 0;
    let mut at = 0;
    while at < bytes.len() {
        if !is_name_byte(bytes[at]) {
            at += 1;
            continue;
        }
        let name_end = at + bytes[at..].iter().take_while(|&&b| is_name_byte(b)).count();
        // Names and the quotes and blanks around values are ASCII, so every
        // range here starts and ends on a character boundary.
        if is_secret_name(&text[at..name_end])
            && let Some(value) = value_after(bytes, name_end)
        {
            out.push_str(&text[copied_to..value.start]);
            out.push_str(HIDDEN_VALUE);
            copied_to = value.end;
            at = value.end;
            continue;
        }
        at = name_end;
    }
    out.push_str(&text[copied_to..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_the_hook_ran_for_studio_loses_its_value() {
        assert_eq!(
            hide_secret_values("[12:00:01] remote: Studio ran \"rcon_password hunter2\"\n"),
            "[12:00:01] remote: Studio ran \"rcon_password <hidden>\"\n"
        );
    }

    #[test]
    fn a_quoted_value_inside_a_quoted_command_loses_all_of_it() {
        assert_eq!(
            hide_secret_values(r#"remote: Studio ran "password \"two words\"""#),
            r#"remote: Studio ran "password \"<hidden>\"""#
        );
    }

    #[test]
    fn a_config_line_and_a_json_setting_lose_their_values() {
        assert_eq!(
            hide_secret_values("sv_password \"abc def\"; cl_pass2=xyz\n\"rcon_password\": \"q w\""),
            "sv_password \"<hidden>\"; cl_pass2=<hidden>\n\"rcon_password\": \"<hidden>\""
        );
    }

    #[test]
    fn the_next_command_after_a_semicolon_stays() {
        assert_eq!(
            hide_secret_values("password abc;echo done"),
            "password <hidden>;echo done"
        );
    }

    #[test]
    fn a_name_with_no_value_on_its_line_stays_as_it_is() {
        for text in [
            "password\nnext line",
            "password \"\"",
            "rcon_password",
            "the \"password\" field",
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
            "Café password <hidden> brûlée"
        );
    }
}
