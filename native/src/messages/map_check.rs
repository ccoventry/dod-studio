//! Why a demo's header can't be read for its map (`maps/map_check.rs`).

use std::fmt::Display;

/// The file ends before the header does.
pub fn shorter_than_header(path: impl Display) -> String {
    format!("{path}: shorter than a demo header")
}

/// The file does not start with the demo magic.
pub fn not_a_hldemo(path: impl Display) -> String {
    format!("{path}: not a HLDEMO file")
}

/// The header names no map, or one that is no safe file name.
pub fn no_usable_map_name(path: impl Display) -> String {
    format!("{path}: header carries no usable map name")
}

/// A demo's own map can't be used, so its highlights get no wall tags (#621).
/// `why` is `MapStatus::summary` or what reading the file said.
pub fn no_wallshot_tags(why: impl Display) -> String {
    format!("Demos of this map get no Wallshot or Corner shot tags: {why}")
}

/// A scan found kills through something solid, and no game is set.
pub const NO_GAME_FOR_WALLSHOTS: &str = "No Wallshot or Corner shot tags in this scan: they need the game's maps, and no Half-Life Executable is set.";
