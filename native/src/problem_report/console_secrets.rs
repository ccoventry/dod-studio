//! Hides passwords in the game's console log (#2147), before
//! [`super::secrets`] goes over it like any other log.
//!
//! Studio's own logs hide a password where they write a command
//! ([`crate::game_config::command_mask`]); the engine doesn't. Its console
//! log holds:
//!
//! - what the user typed, after a `]` (`] rcon_password hunter2`). The
//!   command goes through the same `command_mask`;
//! - what the engine answers: `"rcon_password" is "hunter2"`, `setinfo`'s and
//!   `cvarlist`'s columns, a userinfo string (`\_pw\hunter2\name\Jane`);
//! - chat, where a player may write a server's password, or a link that joins
//!   the server with it (`steam://connect/1.2.3.4:27015/hunter2`).
//!
//! So everything on a line after a password's name goes, whatever stands
//! between them. That hides some harmless words too, which costs a report
//! nothing.

use crate::game_config::command_mask::masked;
use crate::messages::problem_report::HIDDEN_VALUE;

use super::secrets::{NAMES_OF_NO_SECRET, is_name_byte, names_a_password};

/// Words a password follows in chat, or in what the engine prints of a bind
/// or a remote command (`"f5" = "rcon hunter2 status"`), though they are too
/// common to be taken for one in Studio's own logs.
const CONSOLE_PASSWORD_WORDS: [&str; 4] = ["pw", "pwd", "pass", "rcon"];

/// A link that joins a server; a `/` and the server's password can follow the
/// address.
const JOIN_LINK: &str = "steam://connect/";

/// What the console puts before a line the user typed.
const PROMPT: char = ']';

/// `text` with every password a console log shows hidden (see the module's
/// comment). Line ends stay as they are.
pub fn hide_console_passwords(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        out.push_str(&hidden_in_line(body));
        out.push_str(&line[body.len()..]);
    }
    out
}

fn hidden_in_line(line: &str) -> String {
    let typed = line.trim_start().strip_prefix(PROMPT);
    let shown = match typed {
        Some(command) => {
            let before = line.len() - command.len();
            format!("{}{}", &line[..before], masked(command))
        }
        None => line.to_string(),
    };
    let shown = without_link_passwords(shown);
    match password_name_end(&shown) {
        Some(end) => cut_after(&shown, end),
        None => shown,
    }
}

/// `line` with what follows the address of every [`JOIN_LINK`] hidden.
fn without_link_passwords(mut line: String) -> String {
    let mut from = 0;
    // ASCII lower case keeps every byte's place, so the ranges hold.
    while let Some(at) = line.to_ascii_lowercase()[from..].find(JOIN_LINK) {
        let address = from + at + JOIN_LINK.len();
        let ends_link = |c: char| c.is_whitespace() || c == '"';
        let end = line[address..]
            .find(ends_link)
            .map_or(line.len(), |n| address + n);
        from = end;
        if let Some(slash) = line[address..end].find('/') {
            let password = address + slash + 1;
            if password < end {
                line.replace_range(password..end, HIDDEN_VALUE);
                from = password + HIDDEN_VALUE.len();
            }
        }
    }
    line
}

/// Where the first name of a password in `line` ends.
fn password_name_end(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if !is_name_byte(bytes[at]) {
            at += 1;
            continue;
        }
        let end = at + bytes[at..].iter().take_while(|&&b| is_name_byte(b)).count();
        let name = &line[at..end];
        let is_password = names_a_password(name)
            || CONSOLE_PASSWORD_WORDS
                .iter()
                .any(|word| name.eq_ignore_ascii_case(word));
        if is_password && !NAMES_OF_NO_SECRET.contains(&name) {
            return Some(end);
        }
        at = end;
    }
    None
}

/// `line` up to `end`, with [`HIDDEN_VALUE`] for the rest when that holds
/// more than marks (`Invalid server password.` stays whole).
fn cut_after(line: &str, end: usize) -> String {
    if line[end..].contains(|c: char| c.is_alphanumeric()) {
        format!("{} {HIDDEN_VALUE}", &line[..end])
    } else {
        line.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: &str = HIDDEN_VALUE;

    #[test]
    fn a_typed_password_command_loses_its_value() {
        for (typed, want) in [
            ("] rcon_password hunter2", format!("] rcon_password {H}")),
            (
                "]rcon_password \"two words\"",
                format!("]rcon_password {H}"),
            ),
            ("] rcon hunter2 status", format!("] rcon {H}")),
            (
                "] connect 1.2.3.4:27015; password hunter2",
                format!("] connect 1.2.3.4:27015; password {H}"),
            ),
            (
                "] connect 1.2.3.4:27015 password hunter2",
                format!("] connect 1.2.3.4:27015 {H}"),
            ),
            ("] setinfo _pw hunter2", format!("] setinfo _pw {H}")),
            (
                "] bind f5 \"rcon_password hunter2\"",
                format!("] bind f5 \"rcon_password {H}"),
            ),
        ] {
            assert_eq!(hide_console_passwords(typed), want, "{typed}");
        }
    }

    #[test]
    fn a_password_the_engine_prints_is_hidden() {
        for (printed, want) in [
            (
                r#""rcon_password" is "hunter2""#,
                format!(r#""rcon_password {H}"#),
            ),
            (
                "rcon_password                : hunter2",
                format!("rcon_password {H}"),
            ),
            ("_pw                 hunter2", format!("_pw {H}")),
            (
                r"\name\Jane\password\hunter2\rate\25000",
                format!(r"\name\Jane\password {H}"),
            ),
            (
                r#""f5" = "rcon hunter2 status""#,
                format!(r#""f5" = "rcon {H}"#),
            ),
            (r"\_pw\hunter2\model\axis-inf", format!(r"\_pw {H}")),
        ] {
            assert_eq!(hide_console_passwords(printed), want, "{printed}");
        }
    }

    #[test]
    fn a_password_in_chat_is_hidden() {
        for (chat, want) in [
            ("Jane :  pass is ktp", format!("Jane :  pass {H}")),
            (
                "Jane :  Steam://connect/1.2.3.4:27015/ktp or steam://connect/1.2.3.4",
                format!("Jane :  Steam://connect/1.2.3.4:27015/{H} or steam://connect/1.2.3.4"),
            ),
            ("Jane :  password is ktp", format!("Jane :  password {H}")),
            ("Jane :  the PW: ktp 123", format!("Jane :  the PW {H}")),
            (
                "(ALLIES) Jane :  pwd=ktp",
                format!("(ALLIES) Jane :  pwd {H}"),
            ),
        ] {
            assert_eq!(hide_console_passwords(chat), want, "{chat}");
        }
    }

    #[test]
    fn other_lines_and_line_ends_stay() {
        let text = "Jane killed Bob with garand\r\n] viewdemo match1\r\n\
                    Invalid server password.\n\"volume\" is \"0.8\"\n\
                    [dod-studio] STOP_RECORD - take_key=a/b\r\nrun over to the pass\n] \n";
        assert_eq!(hide_console_passwords(text), text);
    }

    #[test]
    fn a_line_end_after_a_hidden_password_stays() {
        assert_eq!(
            hide_console_passwords("] password a b\r\nCafé\r\n"),
            format!("] password {H}\r\nCafé\r\n")
        );
    }
}
