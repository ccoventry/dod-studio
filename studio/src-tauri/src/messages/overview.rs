// messages/overview.rs
// Activity-log lines of the Overviews page (`overview_manager.rs`) (#237).

use native::overview::files::Saved;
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

/// The activity log's line for an exported overview.
pub fn exported(map: &str, saved: &Saved) -> String {
    let mut line = format!(
        "[overview] exported {map}: {}",
        native::utils::plural::counted(saved.written.len(), "file", "files")
    );
    if !saved.backed_up.is_empty() {
        line.push_str(&format!(
            ", {} of your own backed up",
            saved.backed_up.len()
        ));
    }
    if !saved.removed.is_empty() {
        line.push_str(&format!(
            ", {} older {} removed",
            saved.removed.len(),
            native::utils::plural::plural(saved.removed.len(), "one", "ones")
        ));
    }
    line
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
    }

    #[test]
    fn the_export_line_counts_files_backups_and_removals() {
        let saved = Saved {
            written: vec!["a.tga".into(), "a.txt".into()],
            backed_up: vec!["old.tga".into()],
            removed: vec![],
        };
        assert_eq!(
            exported("dod_anzio", &saved),
            "[overview] exported dod_anzio: 2 files, 1 of your own backed up"
        );
        let saved = Saved {
            written: vec!["a.tga".into()],
            backed_up: vec![],
            removed: vec!["old.tga".into(), "old.txt".into()],
        };
        assert_eq!(
            exported("m", &saved),
            "[overview] exported m: 1 file, 2 older ones removed"
        );
    }
}
