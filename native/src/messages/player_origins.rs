//! Why a demo is no use for harvesting player positions
//! (`maps/player_origins.rs`).

use std::fmt::Display;

/// The demo does not parse.
pub fn parse_failed(err: impl Display) -> String {
    format!("parse: {err}")
}

/// A header with no checksum (an HLTV recording) can only be matched by map
/// name, and it names another map.
pub fn other_map_by_name(name: &str, wanted: &str) -> String {
    format!(
        "no map checksum in this header (an HLTV recording) and map name {name:?} does not match {wanted:?}, skipping"
    )
}

/// The header's map checksum is another map's or another build's.
pub fn other_map_by_checksum(found: u32, wanted: u32) -> String {
    format!(
        "map checksum 0x{found:08X} does not match 0x{wanted:08X} -- different map or build, skipping"
    )
}

/// One demo of a folder was passed over.
pub fn skipping_demo(path: impl Display, why: impl Display) -> String {
    format!("player_origins: skipping {path}: {why}")
}
