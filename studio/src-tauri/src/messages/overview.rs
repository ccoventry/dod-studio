// messages/overview.rs
// Activity-log lines of the Overviews page (`overview_manager.rs`) (#237).

use std::fmt::Display;

/// The page's edits for `map` were saved.
/// The high-quality image upload carried no `x-overview` header.
pub fn hd_image_without_details() -> String {
    "the high-quality image arrived without its details".to_string()
}

pub fn edits_saved(map: impl Display) -> String {
    format!("[overview] saved edits for {map}")
}

/// The page's edits for `map` were reset.
pub fn edits_reset(map: impl Display) -> String {
    format!("[overview] reset edits for {map}")
}

/// The high-quality copy of `map` was written to `path`.
pub fn hd_saved(map: impl Display, width: u32, height: u32, path: impl Display) -> String {
    format!("[overview] saved the high-quality {map} ({width}x{height}): {path}")
}

/// Before writing the high-quality copy of `map`, files that weren't DoD
/// Studio's last write were copied to `kept` (each in its own folder's
/// `dodstudio_backup`).
pub fn hd_kept_first(map: impl Display, kept: &[String]) -> String {
    let count = kept.len();
    let files = if count == 1 { "file" } else { "files" };
    format!(
        "[overview] kept {count} {files} for the high-quality {map} in dodstudio_backup first: {}",
        kept.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_lines_keep_their_wording() {
        assert_eq!(
            hd_image_without_details(),
            "the high-quality image arrived without its details"
        );
        assert_eq!(edits_saved("m"), "[overview] saved edits for m");
        assert_eq!(edits_reset("m"), "[overview] reset edits for m");
        assert_eq!(
            hd_saved("m", 4096, 3072, "D:/m_hd.tga"),
            "[overview] saved the high-quality m (4096x3072): D:/m_hd.tga"
        );
        assert_eq!(
            hd_kept_first(
                "m",
                &["D:/dod_addon/overviews/dodstudio_backup/m_hd.tga".into()]
            ),
            "[overview] kept 1 file for the high-quality m in dodstudio_backup first: \
             D:/dod_addon/overviews/dodstudio_backup/m_hd.tga"
        );
        assert_eq!(
            hd_kept_first(
                "m",
                &[
                    "D:/dod_addon/overviews/dodstudio_backup/m_hd (2).tga".into(),
                    "D:/dod/overviews/dodstudio_backup/m_hd.tga".into()
                ]
            ),
            "[overview] kept 2 files for the high-quality m in dodstudio_backup first: \
             D:/dod_addon/overviews/dodstudio_backup/m_hd (2).tga, \
             D:/dod/overviews/dodstudio_backup/m_hd.tga"
        );
    }
}
