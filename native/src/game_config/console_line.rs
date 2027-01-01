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
    "bind",
    "unbind",
    "bindtoggle",
    "alias",
];

/// Whether a command name is one of [`NOT_SETTINGS`].
fn is_command(name: &str) -> bool {
    NOT_SETTINGS.iter().any(|c| c.eq_ignore_ascii_case(name))
}

/// The characters that are always a word of their own outside quotes, in both
/// engine builds (`COM_Parse`; `docs/goldsrc_dod_quirks.md`, "Console words").
const BREAKS: &[char] = &['{', '}', '(', ')', '\'', ':', ','];

/// Whether the engine skips `c` between words: a space or a control
/// character. Nothing outside ASCII separates words.
fn separates(c: char) -> bool {
    c <= ' '
}

/// One word of a command.
struct Word {
    text: String,
    /// Nothing separates it from the word before: `m00:cat` is three words.
    joined: bool,
}

/// A command's words as the engine's `COM_Parse` splits them: a word that
/// starts with a quote runs to the next quote (both dropped); `//` where a
/// word would start ends the command; each of [`BREAKS`] is a word of its own;
/// any other word runs to a space or one of [`BREAKS`], and a quote inside it
/// is part of it.
fn split(command: &str) -> Vec<Word> {
    read(command).0
}

/// [`split`]'s words, and the byte offset in `command` where reading stopped:
/// the `//` that starts a comment, or the end of `command`.
fn read(command: &str) -> (Vec<Word>, usize) {
    let mut words = Vec::new();
    let mut rest = command;
    loop {
        let start = rest.trim_start_matches(separates);
        let joined = !words.is_empty() && start.len() == rest.len();
        let stopped_at = command.len() - start.len();
        let Some(first) = start.chars().next() else {
            return (words, stopped_at);
        };
        if start.starts_with("//") {
            return (words, stopped_at);
        }
        let (text, after) = if first == '"' {
            let inside = &start[1..];
            inside.split_once('"').unwrap_or((inside, ""))
        } else if BREAKS.contains(&first) {
            start.split_at(1)
        } else {
            let end = start
                .find(|c| separates(c) || BREAKS.contains(&c))
                .unwrap_or(start.len());
            start.split_at(end)
        };
        words.push(Word {
            text: text.to_string(),
            joined,
        });
        rest = after;
    }
}

/// `command` without its comment: cut at a `//` where a word would start,
/// which `COM_Parse` reads as the end of the command ([`split`]). A `//`
/// inside a word or a quoted one is kept, so `name a//b` stays whole (#1960).
pub(crate) fn without_comment(command: &str) -> &str {
    &command[..read(command).1]
}

/// A setting's value as a number, read the way the engine's `atof` reads a
/// cvar's text: the longest number it starts with, so `105//wide` is 105. The
/// config scan keeps a `//` glued to a value as part of its text (#1960), and
/// the game still reads the number in front of it. `None` when the text starts
/// with no number: the engine reads that as 0, but the pipeline treats a word
/// as no value stated.
pub(crate) fn leading_number(value: &str) -> Option<f64> {
    let value = value.trim();
    if let Ok(whole) = value.parse::<f64>() {
        return Some(whole);
    }
    let numeric = |c: char| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E');
    let candidate = value
        .find(|c: char| !numeric(c))
        .map_or(value, |end| &value[..end]);
    // Every byte of `candidate` is ASCII, so each prefix ends on a char boundary.
    (1..=candidate.len())
        .rev()
        .find_map(|end| candidate[..end].parse::<f64>().ok())
}

/// A command's words the way the console splits them ([`split`]). So
/// `con_color "255 155 50"` is two words, as the engine reads it (#478).
pub(crate) fn console_words(command: &str) -> Vec<String> {
    split(command).into_iter().map(|w| w.text).collect()
}

/// A command's name and the value it would set, when it is a name and one
/// argument. `Cvar_Command` sets a cvar to the second word and ignores any
/// after it, so `name m00:cat` sets `m00`. A further argument after a space
/// is left alone: `mirv_fov handleZoom enabled 1` is a command's, and only
/// the game can tell that from `fps_max 100 200`.
pub(crate) fn name_and_value(command: &str) -> Option<(String, String)> {
    let mut words = split(command).into_iter();
    let (head, value) = (words.next()?, words.next()?);
    words
        .all(|w| w.joined)
        .then(|| (head.text, value.text.trim().to_string()))
}

/// The `(name, value)` a command assigns, by the console's words: a
/// cvar-shaped name that is not a known command, and its one argument.
pub(crate) fn assignment(command: &str) -> Option<(String, String)> {
    name_and_value(command).filter(|(name, _)| is_cvar_name(name) && !is_command(name))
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

    /// Each character the engine breaks a bare word at, and what
    /// `Cvar_Command` then sets: the second word.
    #[test]
    fn a_bare_word_breaks_where_the_engine_breaks_it() {
        for c in ['{', '}', '(', ')', '\'', ':', ','] {
            let c = c.to_string();
            assert_eq!(
                console_words(&format!("name a{c}b")),
                ["name", "a", &c, "b"],
                "{c}"
            );
            let sets = |value: &str| Some(("name".to_string(), value.to_string()));
            assert_eq!(assignment(&format!("name a{c}b")), sets("a"), "{c}");
            assert_eq!(assignment(&format!("name {c}b")), sets(&c), "{c}");
            // Quoted, it is part of the value.
            assert_eq!(
                assignment(&format!("name \"a{c}b\"")),
                sets(&format!("a{c}b")),
                "{c}"
            );
        }
        // Not one of them: the value is whole.
        assert!(assignment("name a;b-c[d]").is_some_and(|(_, v)| v == "a;b-c[d]"));
        // An argument after a space is still another argument.
        assert_eq!(assignment("name a:b c"), None);
    }

    /// Only a quote that starts a word opens a quoted one.
    #[test]
    fn a_quote_inside_a_word_is_part_of_it() {
        assert_eq!(console_words(r#"fps_max"100""#), [r#"fps_max"100""#]);
        assert_eq!(assignment(r#"fps_max"100""#), None);
        assert_eq!(console_words(r#""fps_max""100""#), ["fps_max", "100"]);
        assert_eq!(console_words(r#"name "open end"#), ["name", "open end"]);
        assert_eq!(console_words(r#"name """#), ["name", ""]);
    }

    #[test]
    fn a_comment_ends_the_words_only_where_a_word_would_start() {
        assert_eq!(console_words("fps_max 100 // high"), ["fps_max", "100"]);
        assert_eq!(console_words("name a//b"), ["name", "a//b"]);
        assert_eq!(console_words(r#"name "//b""#), ["name", "//b"]);
    }

    #[test]
    fn without_comment_cuts_only_where_a_word_would_start() {
        assert_eq!(without_comment("fps_max 100 // high"), "fps_max 100 ");
        assert_eq!(without_comment("// note"), "");
        assert_eq!(without_comment("  //note"), "  ");
        assert_eq!(without_comment("name a//b"), "name a//b");
        assert_eq!(without_comment(r#"name "a // b""#), r#"name "a // b""#);
        assert_eq!(without_comment(r#"name "a"//b"#), r#"name "a""#);
        assert_eq!(without_comment("fps_max 100"), "fps_max 100");
    }

    #[test]
    fn a_value_with_a_comment_glued_on_reads_as_the_number_in_front() {
        assert_eq!(leading_number("105//wide"), Some(105.0));
        assert_eq!(leading_number("128//old"), Some(128.0));
        assert_eq!(leading_number(" 300.5 "), Some(300.5));
        assert_eq!(leading_number("-1"), Some(-1.0));
        assert_eq!(leading_number("1.5e2x"), Some(150.0));
        assert_eq!(leading_number("1e"), Some(1.0));
    }

    #[test]
    fn a_value_that_starts_with_no_number_reads_as_none() {
        assert_eq!(leading_number("wide"), None);
        assert_eq!(leading_number("off1"), None);
        assert_eq!(leading_number("-"), None);
        assert_eq!(leading_number(""), None);
    }

    /// Only ASCII spaces and control characters separate words.
    #[test]
    fn a_wide_space_is_part_of_a_word() {
        assert_eq!(console_words("name a\u{a0}b\tc"), ["name", "a\u{a0}b", "c"]);
    }

    /// A quoted command name is the same command.
    #[test]
    fn a_quoted_alias_or_bind_assigns_nothing() {
        for command in ["alias", "bind", "unbind", "bindtoggle"] {
            let line = format!(r#""{command}" "password hunter2""#);
            assert_eq!(assignment(&line), None, "{line}");
        }
    }
}
