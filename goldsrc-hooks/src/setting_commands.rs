//! Settings written as console commands: one `name value` line each, for a
//! config or Studio's Initial Commands.

/// A setting and its value, as text.
pub(crate) type SettingValue = (String, String);

/// `settings` as commands, one to a line, with Windows line ends so that they
/// paste into any editor.
pub(crate) fn as_commands(settings: &[SettingValue]) -> String {
    settings
        .iter()
        .map(|(name, value)| format!("{name} {value}\r\n"))
        .collect()
}

/// Whether `value` can stand in a command as it is: a number, or one plain
/// word (an HD style, #899), so that a copied line never runs anything else.
pub(crate) fn is_plain_value(value: &str) -> bool {
    let word = !value.is_empty()
        && value.len() <= 32
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    word || value.parse::<f64>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_setting_is_a_line_of_its_own() {
        let settings = [("hud_draw", "0"), ("ds_hd_style", "ultrasharp")]
            .map(|(n, v)| (n.to_string(), v.to_string()));
        assert_eq!(
            as_commands(&settings),
            "hud_draw 0\r\nds_hd_style ultrasharp\r\n"
        );
        assert_eq!(as_commands(&[]), "");
    }

    #[test]
    fn only_a_number_or_one_plain_word_is_a_plain_value() {
        for plain in ["1", "0.5", "-1", "90.000000", "ultrasharp", "x4-plus_2"] {
            assert!(is_plain_value(plain), "{plain}");
        }
        for not in ["", "1;quit", "1 2", "\"1\"", "a\nb", &"a".repeat(33)] {
            assert!(!is_plain_value(not), "{not:?}");
        }
    }
}
