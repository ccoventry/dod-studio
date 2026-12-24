//! Errors of splitting a demo into one file per map (`demo_split.rs`,
//! `demo_split_run.rs`).

use std::fmt::Display;

/// The demo path has no parent folder to write the parts into.
pub fn demo_has_no_folder() -> String {
    "the demo has no folder".to_string()
}

/// The demo's directory lists no entries (a zero-filled directory, #2148), so
/// none of its maps can be found to split.
pub fn demo_directory_is_empty() -> String {
    "the demo's directory is empty, so its maps can't be found".to_string()
}

/// The split was asked for the map at `part` (1-based) and the demo has none.
pub fn demo_has_no_map(part: usize) -> String {
    format!("the demo has no map {part}")
}

/// The map's frames could not be cut out of the demo.
pub fn map_could_not_be_cut_out(part: usize, map: &str) -> String {
    format!("map {part} ({map}) could not be cut out")
}

/// The written part did not parse when read back.
pub fn map_did_not_read_back(part: usize, map: &str, err: impl Display) -> String {
    format!("map {part} ({map}) did not read back: {err}")
}

/// The written part read back as other than exactly its one map, so it is not
/// saved.
pub fn map_read_back_as_other_maps(part: usize, map: &str, maps: usize) -> String {
    format!("map {part} ({map}) read back as {maps} map(s); it was not saved")
}

/// Added to a split's error when some maps failed and others were written:
/// `files` are the names of those, which sit next to the demo.
pub fn still_written(files: &[String]) -> String {
    format!(" (still written: {})", files.join(", "))
}
