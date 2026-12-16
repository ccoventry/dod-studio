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
pub(crate) fn takes_on_missing_drives(blocks: &[VerifiedBlock]) -> Vec<&VerifiedBlock> {
    blocks
        .iter()
        .filter(|b| !b.captured && !b.not_reached)
        .filter(|b| !native::sys::disk::drive_is_there(Path::new(&b.take_folder)))
        .collect()
}
