//! Why a game folder name is refused (`shared/paths.rs`,
//! `validate_game_folder`).

use std::fmt::Display;

/// The name is blank.
pub fn empty() -> String {
    "The game folder is empty: it is the folder beside hl.exe, such as dod".to_string()
}

/// The name has a space at either end.
pub fn edge_space(name: &str) -> String {
    format!("The game folder \"{name}\" starts or ends with a space; the engine would not find it")
}

/// The name climbs out of the game's folder.
pub fn has_dots(name: &str) -> String {
    format!("The game folder \"{name}\" contains \"..\": give the name of a folder beside hl.exe")
}

/// The name holds a character no folder name can.
pub fn bad_character(name: &str, c: char) -> String {
    format!(
        "The game folder \"{name}\" contains \"{c}\": give just the name of a folder beside hl.exe, such as dod"
    )
}

/// The name would be read as a launch option.
pub fn looks_like_option(name: &str, first: impl Display) -> String {
    format!(
        "The game folder \"{name}\" starts with \"{first}\", which the engine reads as another launch option"
    )
}
