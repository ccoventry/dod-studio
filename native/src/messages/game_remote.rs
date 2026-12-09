//! Why a console command can't reach the game's pipe (`sys/game_remote.rs`).

use std::fmt::Display;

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
    format!("{name} stopped after {got} cvar(s), before its end line")
}

/// The game took longer than Studio waits to send its cvars.
pub fn cvar_answer_timed_out(name: impl Display, seconds: u64) -> String {
    format!("{name} sent no cvar list within {seconds} s")
}

/// The command could not be written to the game's pipe.
pub fn could_not_write_to_pipe(name: impl Display, err: impl Display) -> String {
    format!("could not write to {name}: {err}")
}
