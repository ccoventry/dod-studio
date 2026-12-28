//! A console command as Studio writes it down: in the activity log, and in the
//! settings a take was captured with (`dodstudio_take.json`, the project), which
//! a player may share with the take's folder.
//!
//! [`command_mask`](super::command_mask) hides the value of a password that a
//! command sets. A password can also stand where the game wouldn't take it for
//! one: in a comment, or after `echo`. [`recorded`] hides those too, by the rule
//! that covers the game's console log
//! ([`console_secrets`](crate::problem_report::console_secrets)).

use super::command_mask::masked;
use crate::problem_report::console_secrets::hide_console_passwords;

/// `line` with every password in it hidden. Each command on the line is looked at
/// by itself, so one after a password stays readable: a take's record is read back
/// for the ones that change its speed (`hlcr::kill_times`).
pub fn recorded(line: &str) -> String {
    let line = masked(line);
    let mut out = String::with_capacity(line.len());
    let mut start = 0;
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            // The rest of the line is a comment, `;` and all.
            '/' if !quoted && line[i..].starts_with("//") => break,
            ';' if !quoted => {
                out.push_str(&hide_console_passwords(&line[start..i]));
                out.push(c);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push_str(&hide_console_passwords(&line[start..]));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_is_hidden_wherever_it_stands() {
        for (line, want) in [
            ("rcon_password hunter2", "rcon_password <hidden>"),
            ("echo rcon_password hunter2", "echo rcon_password <hidden>"),
            (
                "cl_showfps 1 // rcon_password hunter2; hunter2",
                "cl_showfps 1 // rcon_password <hidden>",
            ),
        ] {
            assert_eq!(recorded(line), want);
        }
    }

    #[test]
    fn a_command_beside_a_password_stays() {
        for (line, want) in [
            ("mirv_fov 90", "mirv_fov 90"),
            ("bind k \"kill; say x\"", "bind k \"kill; say x\""),
            (
                "rcon_password hunter2; host_framerate 0.1",
                "rcon_password <hidden>; host_framerate 0.1",
            ),
            (
                "echo password hunter2; host_framerate 0.1",
                "echo password <hidden>; host_framerate 0.1",
            ),
        ] {
            assert_eq!(recorded(line), want);
        }
    }
}
