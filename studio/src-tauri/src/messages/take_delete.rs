// messages/take_delete.rs
// Activity-log lines of deleting takes (`take_delete_manager.rs`) (#237).

use std::fmt::Display;

pub fn moved_to_recycle_bin(folder: impl Display, bytes: u64) -> String {
    format!("[take-delete] moved {folder} ({bytes} bytes) to the Recycle Bin")
}

pub fn delete_failed(error: impl Display) -> String {
    format!("[take-delete] {error}")
}

/// How many block folders went whole and how many records were kept (#1527).
pub fn folders_tidied(folders: usize, sessions: usize, records: usize) -> String {
    format!(
        "[take-delete] removed {folders} take folder(s) whole and {sessions} emptied session folder(s); kept {records} take record(s) in app data"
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
        assert_eq!(delete_failed("no"), "[take-delete] no");
        assert_eq!(
            folders_tidied(2, 1, 1),
            "[take-delete] removed 2 take folder(s) whole and 1 emptied session folder(s); kept 1 take record(s) in app data"
        );
    }
}
