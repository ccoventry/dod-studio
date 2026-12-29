// messages/take_tidy.rs
// Tidy Take Folders (`take_tidy_manager.rs`, #1527): its refusals and its
// activity-log lines. Counts, never one line per folder, except a failure.

use native::utils::plural::{counted, plural};
use std::fmt::Display;

/// Refused while a capture batch of this Studio runs or a game with HLAE in
/// it is open: a batch writes into its session folders, and an open game may
/// be a batch from before a restart.
pub const CAPTURE_MAY_BE_RUNNING: &str = "A capture may be running (a batch in this Studio, or the game is open with HLAE). Tidy take folders once it ends or the game is closed.";

pub const NOTHING_TO_TIDY: &str = "No folders were picked to tidy.";

pub fn looking(root: impl Display) -> String {
    format!("[take-tidy] looking for take folders holding only dodstudio_take.json in {root}")
}

pub fn found(found: usize, left_alone: usize, checked: usize, ms: u128) -> String {
    format!(
        "[take-tidy] found {found} take {} holding only dodstudio_take.json and left {left_alone} alone, in {} looked in, {ms} ms",
        plural(found, "folder", "folders"),
        counted(checked, "folder", "folders")
    )
}

pub fn look_failed(error: impl Display) -> String {
    format!("[take-tidy] couldn't look: {error}")
}

pub fn tidying(count: usize, root: impl Display) -> String {
    format!(
        "[take-tidy] tidying {count} take {} in {root}",
        plural(count, "folder", "folders")
    )
}

pub fn failed(error: impl Display) -> String {
    format!("[take-tidy] {error}")
}

pub fn skipped_planned(folder: impl Display) -> String {
    format!(
        "{folder} is in a session a planned capture batch may still write into, so it was left alone"
    )
}

pub fn look_cancelled(checked: usize, ms: u128) -> String {
    format!(
        "[take-tidy] the look was cancelled after {}, {ms} ms",
        counted(checked, "folder", "folders")
    )
}

/// What one tidy did, for its end line.
pub struct TidiedCounts {
    pub removed: usize,
    pub sessions: usize,
    pub records: usize,
    pub failed: usize,
    pub left_alone: usize,
}

pub fn tidied(counts: &TidiedCounts, records_folder: impl Display, ms: u128) -> String {
    let TidiedCounts {
        removed,
        sessions,
        records,
        failed,
        left_alone,
    } = counts;
    format!(
        "[take-tidy] removed {removed} take {} and {sessions} emptied {} above them; kept {records} take {} in {records_folder}; {left_alone} left alone; {failed} failed; {ms} ms",
        plural(removed, "folder", "folders"),
        plural(sessions, "folder", "folders"),
        plural(records, "record", "records")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_tidy_lines_keep_their_wording() {
        assert_eq!(
            looking("G:/c"),
            "[take-tidy] looking for take folders holding only dodstudio_take.json in G:/c"
        );
        assert_eq!(
            found(3, 1, 9, 12),
            "[take-tidy] found 3 take folders holding only dodstudio_take.json and left 1 alone, in 9 folders looked in, 12 ms"
        );
        assert_eq!(look_failed("e"), "[take-tidy] couldn't look: e");
        assert_eq!(
            tidying(3, "G:/c"),
            "[take-tidy] tidying 3 take folders in G:/c"
        );
        assert_eq!(failed("e"), "[take-tidy] e");
        assert_eq!(
            skipped_planned("f"),
            "f is in a session a planned capture batch may still write into, so it was left alone"
        );
        assert_eq!(
            tidied(
                &TidiedCounts {
                    removed: 3,
                    sessions: 1,
                    records: 3,
                    failed: 0,
                    left_alone: 1,
                },
                "C:/a/take_records",
                40
            ),
            "[take-tidy] removed 3 take folders and 1 emptied folder above them; kept 3 take records in C:/a/take_records; 1 left alone; 0 failed; 40 ms"
        );
        assert_eq!(
            look_cancelled(7, 3),
            "[take-tidy] the look was cancelled after 7 folders, 3 ms"
        );
        assert_eq!(
            CAPTURE_MAY_BE_RUNNING,
            "A capture may be running (a batch in this Studio, or the game is open with HLAE). Tidy take folders once it ends or the game is closed."
        );
    }
}
