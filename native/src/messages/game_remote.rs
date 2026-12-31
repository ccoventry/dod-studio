//! Why a console command can't reach the game's pipe (`sys/game_remote.rs`).

use std::fmt::Display;

use crate::utils::plural::counted;

/// The command is blank.
pub fn empty_command() -> String {
    "empty console command".to_string()
}

/// The command is longer than the game reads.
pub fn command_too_long(len: usize) -> String {
    format!("console command is {len} bytes, over the 1024 the game accepts")
}

/// A line break or other control character would split the command.
pub fn command_has_control_character(command: &str) -> String {
    let command = crate::game_config::command_mask::masked(command);
    format!("console command {command:?} contains a line break or control character")
}

/// The game's pipe could not be opened.
pub fn could_not_open_pipe(name: impl Display, err: impl Display) -> String {
    format!("could not open {name}: {err}")
}

/// The game's cvar answer could not be read (#478).
pub fn could_not_read_pipe(name: impl Display, err: impl Display) -> String {
    format!("could not read {name}: {err}")
}

/// The game's cvar answer did not start with the hook's hello line.
pub fn unexpected_cvar_answer(name: impl Display, first: &str) -> String {
    format!("{name} answered {first:?}, not a cvar list")
}

/// The game's cvar answer stopped before its `end` line.
pub fn cvar_answer_cut_short(name: impl Display, got: usize) -> String {
    format!(
        "{name} stopped after {}, before its end line",
        counted(got, "cvar", "cvars")
    )
}

/// The game took longer than Studio waits to send its cvars.
pub fn cvar_answer_timed_out(name: impl Display, seconds: u64) -> String {
    format!("{name} sent no cvar list within {seconds} s")
}

/// The game closed its cvars pipe before answering: it is closing.
pub fn cvar_pipe_closed(name: impl Display) -> String {
    format!("{name} closed before it answered (is the game closing?)")
}

/// The game's cvar answer ran past the most Studio reads.
pub fn cvar_answer_too_long(name: impl Display, most: usize) -> String {
    format!("{name} sent more than {most} bytes, more than a cvar list holds")
}

/// The game's cvar answer counted a different number of cvars than it sent.
pub fn cvar_answer_wrong_count(name: impl Display, said: &str, got: usize) -> String {
    format!(
        "{name} sent {} but its end line says {said:?}",
        counted(got, "cvar", "cvars")
    )
}

/// A line of the game's cvar answer is not `name<TAB>flags<TAB>value`.
pub fn cvar_answer_bad_line(name: impl Display, line: usize) -> String {
    format!("{name} sent a line Studio can't read (line {line})")
}

/// The pipe is served by a process other than the game asked.
pub fn cvar_pipe_wrong_server(name: impl Display, pid: u32, server: u32) -> String {
    format!("{name} is served by process {server}, not the game ({pid}); not read")
}

/// Windows didn't say which process serves the pipe, so it isn't read.
pub fn cvar_pipe_unknown_server(name: impl Display) -> String {
    format!("Windows didn't say which process serves {name}; not read")
}

/// A game's pipe is served by a process other than the game, so Studio let
/// go of it before writing or reading anything (#1959).
pub fn pipe_wrong_server(name: impl Display, pid: u32, server: u32) -> String {
    format!("{name} is served by process {server}, not the game ({pid}); let go of it unused")
}

/// Windows didn't say which process serves a game's pipe, so Studio let go
/// of it before writing or reading anything (#1959).
pub fn pipe_unknown_server(name: impl Display) -> String {
    format!("Windows didn't say which process serves {name}; let go of it unused")
}

/// The command could not be written to the game's pipe.
pub fn could_not_write_to_pipe(name: impl Display, err: impl Display) -> String {
    format!("could not write to {name}: {err}")
}
