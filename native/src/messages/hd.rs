//! Why a map's HD texture keys can't be read (`hd/map_textures.rs`).

use std::fmt::Display;

/// The file has no BSP header.
pub fn not_a_bsp(path: impl Display) -> String {
    format!("{path}: not a BSP")
}

/// No map file of that name is in the game's folders.
pub fn bsp_not_found(map: &str) -> String {
    format!("{map}.bsp: not found")
}
