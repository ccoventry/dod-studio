//! The take check's clips whose take is missing because their capture drive
//! can't be read now (unplugged, #2014): named in the activity log, so it
//! says why the take is missing, not only `captured=false`.

use crate::capture_manager::VerifiedBlock;
use native::log_markdown;
use std::path::Path;

/// Names each clip the batch reached but didn't capture whose capture drive
/// can't be read now (unplugged), so the activity log says why its take is
/// missing, not only `captured=false` (#2014).
pub(crate) fn log_takes_on_missing_drives(blocks: &[VerifiedBlock]) {
    for block in takes_on_missing_drives(blocks) {
        log_markdown(&crate::messages::capture::take_verify_drive_gone(
            &block.take_key,
            &block.take_folder,
        ));
    }
}

/// The clips the batch reached but didn't capture whose capture drive isn't
/// there now (`disk::drive_is_there`). Reads each such drive.
fn takes_on_missing_drives(blocks: &[VerifiedBlock]) -> Vec<&VerifiedBlock> {
    blocks
        .iter()
        .filter(|b| !b.captured && !b.not_reached)
        .filter(|b| !native::sys::disk::drive_is_there(Path::new(&b.take_folder)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    /// Clip `index`'s verdict with its take at `folder`.
    fn block(index: usize, folder: String, captured: bool, not_reached: bool) -> VerifiedBlock {
        VerifiedBlock {
            take_key: format!("s/a_b{index}"),
            take_folder: folder,
            demo_name: "a".into(),
            block_index: index,
            source_streak_indices: vec![],
            captured,
            renderable: captured,
            rendered: false,
            bytes: 0,
            cut_short: false,
            cut_by: None,
            short_take: None,
            started_late_ms: None,
            clip_verdict: None,
            ramped_gaps: 0,
            not_reached,
            skipped_by_game: None,
            no_video: false,
            obs_salvaged: false,
            obs_not_recorded: false,
            freeze_secs: Vec::new(),
        }
    }

    /// #2014: only a clip the batch reached and didn't capture, on a drive
    /// that isn't there, is named as on a missing drive; a missing take on a
    /// drive that is there is an ordinary miss.
    #[cfg(windows)]
    #[test]
    fn only_a_missing_take_on_a_missing_drive_is_named_so() {
        let missing = (b'D'..=b'Z')
            .map(|letter| format!("{}:", letter as char))
            .find(|drive| !Path::new(&format!("{drive}/")).exists())
            .expect("a drive letter nothing is mounted at");
        let scratch = Scratch::new("takes_on_missing_drives");
        let here = scratch.join("s").join("b");
        let gone = format!("{missing}/caps/s/b");
        let blocks = vec![
            block(0, gone.clone(), false, false),
            block(1, gone.clone(), true, false),
            block(2, gone.clone(), false, true),
            block(3, here.to_string_lossy().into_owned(), false, false),
        ];
        let named: Vec<usize> = takes_on_missing_drives(&blocks)
            .iter()
            .map(|b| b.block_index)
            .collect();
        assert_eq!(named, vec![0]);
    }
}
