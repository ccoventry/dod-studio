// messages/take_delete.rs
// Activity-log lines of deleting takes (`take_delete_manager.rs`) (#237).

use native::utils::plural::plural;
use std::fmt::Display;

pub fn moved_to_recycle_bin(folder: impl Display, bytes: u64) -> String {
    format!("[take-delete] moved {folder} ({bytes} bytes) to the Recycle Bin")
}

/// A take its drive's Recycle Bin wouldn't keep (#2273).
pub fn deleted_for_good(folder: impl Display, bytes: u64) -> String {
    format!("[take-delete] deleted {folder} ({bytes} bytes) for good")
}

/// Delete Take stopped the Render tab's `passes` reading a take before moving
/// it (#2013).
pub fn stopped_readers(folder: impl Display, passes: &str) -> String {
    format!("[take-delete] stopped the Render tab's {passes} of {folder} so it can be moved")
}

/// Some of those passes still read the take when the wait ran out.
pub fn readers_still_reading(folder: impl Display, passes: &str, secs: u64) -> String {
    format!(
        "[take-delete] the Render tab's {passes} of {folder} still read it after {secs} s; moving anyway"
    )
}

pub fn delete_failed(error: impl Display) -> String {
    format!("[take-delete] {error}")
}

/// How many block folders went whole and how many records were kept (#1527).
pub fn folders_tidied(folders: usize, sessions: usize, records: usize) -> String {
    format!(
        "[take-delete] removed {folders} take {} whole and {sessions} emptied session {}; kept {records} take {} in app data",
        plural(folders, "folder", "folders"),
        plural(sessions, "folder", "folders"),
        plural(records, "record", "records")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_delete_lines_keep_their_wording() {
        assert_eq!(
            moved_to_recycle_bin("D:/t", 10),
            "[take-delete] moved D:/t (10 bytes) to the Recycle Bin"
        );
        assert_eq!(
            deleted_for_good("D:/t", 10),
            "[take-delete] deleted D:/t (10 bytes) for good"
        );
        assert_eq!(delete_failed("no"), "[take-delete] no");
        assert_eq!(
            folders_tidied(2, 1, 1),
            "[take-delete] removed 2 take folders whole and 1 emptied session folder; kept 1 take record in app data"
        );
    }
}
