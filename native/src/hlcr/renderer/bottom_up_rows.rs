//! Stores an Uncompressed RGB render's rows bottom to top (#2068).
//!
//! FFmpeg writes raw RGB into an AVI with the top row first and a negative
//! height in the header to say so. VEGAS takes that for a "1920x-1080x24"
//! clip and shows it black. AVI's usual way is the bottom row first with a
//! positive height, which VEGAS and every other program read: [`FLIP`] turns
//! the rows over, and [`STORED`] has FFmpeg write the height that says so.

use crate::hlcr::config::RenderCodec;

/// The filter that turns the rows over.
const FLIP: &str = "vflip";

/// The AVI writer's option for rows that come bottom one first.
pub(super) const STORED: [&str; 2] = ["-flipped_raw_rgb", "1"];

/// The filter such a render's picture goes through: the main picture as raw
/// RGB, `None` for any other. Packed 4:2:2 has a FourCC, and FFmpeg writes its
/// height positive.
pub(super) fn filter_for(is_hud: bool, codec: RenderCodec) -> Option<&'static str> {
    (!is_hud && codec == RenderCodec::UncompressedRgb).then_some(FLIP)
}

#[cfg(test)]
#[path = "bottom_up_rows_tests.rs"]
mod tests;
