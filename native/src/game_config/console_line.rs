//! How the console reads one command line (#478): its words, and whether it
//! assigns a setting. The config scan (`cfg_scan`) and the setting values
//! view read lines through it, so a quoted value with spaces is one value
//! and a command such as `echo` or `connect` is never taken for a setting.

/// Console commands that take one argument and set nothing, so `echo hello`
/// or `connect 1.2.3.4` is never read as a setting and its value (#478).
/// Only the game can tell every command from a setting; these are the ones
/// configs and command lists use.
const NOT_SETTINGS: &[&str] = &[
    "echo",
    "say",
    "say_team",
    "connect",
    "map",
    "changelevel",
    "mp3",
    "cd",
    "play",
    "playvol",
    "spk",
    "speak",
    "wait",
    "playdemo",
    "viewdemo",
    "timedemo",
    "record",
    "stop",
    "exec",
    "kill",
    "quit",
    "exit",
    "cmd",
    "toggleconsole",
    "developer_echo",
];

/// Whether a command name is one of [`NOT_SETTINGS`].
fn is_command(name: &str) -> bool {
    NOT_SETTINGS.iter().any(|c| c.eq_ignore_ascii_case(name))
}

/// A command's words the way the console splits them: a quoted string is one
/// word (its quotes dropped), everything else splits on whitespace. So
/// `con_color "255 155 50"` is two words, as the engine reads it (#478).
pub(crate) fn console_words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut chars = command.trim().chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let mut word = String::new();
        if c == '"' {
            chars.next();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                word.push(c);
            }
        } else {
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() || c == '"' {
                    break;
                }
                word.push(c);
                chars.next();
            }
        }
        words.push(word);
    }
    words
}

/// The `(name, value)` a command assigns, by the console's words: exactly a
/// cvar-shaped name and one argument, and not a known command.
pub(crate) fn assignment(command: &str) -> Option<(String, String)> {
    let words = console_words(command);
    let [head, value] = words.as_slice() else {
        return None;
    };
    (is_cvar_name(head) && !is_command(head)).then(|| (head.clone(), value.trim().to_string()))
}

/// Whether a token reads as a cvar name rather than a console verb.
///
/// `+mlook` and `-attack` are commands with a sign prefix, never assignments.
fn is_cvar_name(token: &str) -> bool {
    let mut chars = token.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && token.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A quoted value is one word, as the console reads it (#478).
    #[test]
    fn a_quoted_value_with_spaces_is_one_assignment() {
        assert_eq!(
            console_words(r#"con_color "255 155 50""#),
            ["con_color", "255 155 50"]
        );
        assert_eq!(
            assignment(r#"con_color "255 155 50""#),
            Some(("con_color".to_string(), "255 155 50".to_string()))
        );
        assert_eq!(
            assignment("fps_max 100"),
            Some(("fps_max".to_string(), "100".to_string()))
        );
        // A bind still sets nothing, quoted or not.
        assert_eq!(assignment(r#"bind "F7" "r_decals 4000""#), None);
        // Three words is not one setting.
        assert_eq!(assignment("fps_max 100 200"), None);
    }

    /// Commands that take one argument are not settings (#478).
    #[test]
    fn a_command_with_one_argument_is_not_a_setting() {
        for command in [
            r#"echo "movie on""#,
            "echo hello",
            "say hello",
            "connect 1.2.3.4",
            "mp3 stop",
            "exec movie.cfg",
            "map dod_anzio",
        ] {
            assert_eq!(assignment(command), None, "{command}");
        }
        assert!(assignment("mirv_fov 90").is_some());
    }
}
