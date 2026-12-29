//! Stores an Uncompressed RGB render's rows bottom to top (#2068).
//!
//! FFmpeg writes raw RGB into an AVI with the top row first and a negative
//! height in the header to say so. VEGAS takes that for a "1920x-1080x24"
//! clip and shows it black. AVI's usual way is the bottom row first with a
//! positive height, which VEGAS and every other program read. FFmpeg has no
//! option for it: [`FLIP`] turns the rows over as they are written, and
//! [`mark_bottom_up`] corrects the height once the file is whole.

use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

use crate::hlcr::config::RenderCodec;
use crate::hlcr::scanner::avi_stored_height;

/// The filter that turns the rows over.
const FLIP: &str = "vflip";

/// Whether a render is written this way: the main picture as raw RGB. Packed
/// 4:2:2 has a FourCC, and FFmpeg writes its height positive.
pub(super) fn applies_to(is_hud: bool, codec: RenderCodec) -> bool {
    !is_hud && codec == RenderCodec::UncompressedRgb
}

/// The filter such a render's picture goes through, `None` for any other.
pub(super) fn filter_for(is_hud: bool, codec: RenderCodec) -> Option<&'static str> {
    applies_to(is_hud, codec).then_some(FLIP)
}

/// Makes the height in `avi`'s video header positive, so the rows that
/// [`FLIP`] turned over read the right way up. A file whose height is
/// positive already is left alone. Fails when the header can't be read or written.
pub(crate) fn mark_bottom_up(avi: &Path) -> std::io::Result<()> {
    let (at, height) = avi_stored_height(avi).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            crate::messages::render::NO_AVI_HEIGHT,
        )
    })?;
    if height >= 0 {
        return Ok(());
    }
    let mut file = std::fs::OpenOptions::new().write(true).open(avi)?;
    file.seek(SeekFrom::Start(at))?;
    file.write_all(&height.unsigned_abs().to_le_bytes())
}

#[cfg(test)]
#[path = "bottom_up_rows_tests.rs"]
mod tests;
