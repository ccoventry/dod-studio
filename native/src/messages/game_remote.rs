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

/// The command could not be written to the game's pipe.
pub fn could_not_write_to_pipe(name: impl Display, err: impl Display) -> String {
    format!("could not write to {name}: {err}")
}
