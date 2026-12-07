//! Why an overview image or its map can't be used (`overview/`: `image.rs`, `level.rs`, `reach.rs`).

/// The HD overview must cut into 8x6 square tiles.
pub fn not_tileable(width: u32, height: u32) -> String {
    format!("{width}x{height} doesn't cut into 8x6 square tiles of 128 to 2048 pixels")
}

/// The pixel buffer does not hold `width * height` RGBA pixels.
pub fn pixel_data_wrong_size() -> String {
    "the pixel data is not the image's size".to_string()
}

/// The game's overview textures are multiples of 128 on each side.
pub fn not_a_multiple_of_128(width: u32, height: u32) -> String {
    format!("{width}x{height}: the game needs both sides a multiple of 128")
}

/// The image is bigger than the game's 1024x768 texture limit.
pub fn bigger_than_the_game_allows(width: u32, height: u32) -> String {
    format!("{width}x{height} is more than the game's 1024x768")
}

/// The texture lump's count is more than its bytes can hold.
pub fn texture_count_too_big(count: usize, bytes: usize) -> String {
    format!("texture lump claims {count} textures but holds only {bytes} bytes")
}

/// The map file's version is not GoldSrc's.
pub fn not_goldsrc_30(version: i32) -> String {
    format!("BSP version {version} is not GoldSrc's 30")
}

/// A face names an edge that is not in the edge list.
pub fn face_edge_past_the_end() -> String {
    "a face names an edge past the end".to_string()
}

/// An edge names a vertex that is not in the vertex list.
pub fn edge_vertex_past_the_end() -> String {
    "an edge names a vertex past the end".to_string()
}

/// No point of the map can be reached from the spawn points.
pub fn nothing_reachable_from_spawns() -> String {
    "nothing is reachable from the spawns".to_string()
}

/// The map has no walkable floor to measure reach on.
pub fn map_has_no_floors() -> String {
    "the map has no floors".to_string()
}
