//! Errors of splitting a demo into one file per map (`demo_split.rs`).

use std::fmt::Display;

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

/// The written part read back as other than exactly its one map.
pub fn map_read_back_as_other_maps(part: usize, map: &str, maps: usize) -> String {
    format!("map {part} ({map}) read back as {maps} map(s); nothing more was written")
}
