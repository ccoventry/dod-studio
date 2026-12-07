//! Why a demo's header can't be read for its map (`maps/map_check.rs`).

use std::fmt::Display;

/// The file could not be opened.
pub fn could_not_open(path: impl Display, err: impl Display) -> String {
    format!("{path}: {err}")
}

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
