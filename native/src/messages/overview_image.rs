//! Why an overview image can't be written as a TGA (`overview/image.rs`).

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
