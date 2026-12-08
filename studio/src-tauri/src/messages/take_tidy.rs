// messages/take_tidy.rs
// Tidy Take Folders (`take_tidy_manager.rs`, #1527): its refusals and its
// activity-log lines. Counts, never one line per folder, except a failure.

use std::fmt::Display;

/// Refused while a capture batch may still write a block folder that holds
/// only its `dodstudio_take.json` so far.
pub const CAPTURE_RUNNING: &str = "A capture is running, and its newest take folder may hold only dodstudio_take.json so far. Tidy take folders once it ends.";

pub const NOTHING_TO_TIDY: &str = "No folders were picked to tidy.";

pub fn looking(root: impl Display) -> String {
    format!("[take-tidy] looking for take folders holding only dodstudio_take.json in {root}")
}

pub fn found(found: usize, left_alone: usize, checked: usize, ms: u128) -> String {
    format!(
        "[take-tidy] found {found} take folder(s) holding only dodstudio_take.json and left {left_alone} alone, in {checked} folder(s) looked in, {ms} ms"
    )
}

pub fn look_failed(error: impl Display) -> String {
    format!("[take-tidy] couldn't look: {error}")
}

pub fn tidying(count: usize, root: impl Display) -> String {
    format!("[take-tidy] tidying {count} take folder(s) in {root}")
}

pub fn failed(error: impl Display) -> String {
    format!("[take-tidy] {error}")
}

pub fn skipped_planned(folder: impl Display) -> String {
    format!(
        "{folder} is in a session a planned capture batch may still write into, so it was left alone"
    )
}

pub fn tidied(removed: usize, sessions: usize, records: usize, failed: usize, ms: u128) -> String {
    format!(
        "[take-tidy] removed {removed} take folder(s) and {sessions} emptied folder(s) above them; kept {records} take record(s) in app data; {failed} failed; {ms} ms"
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
            "[take-tidy] found 3 take folder(s) holding only dodstudio_take.json and left 1 alone, in 9 folder(s) looked in, 12 ms"
        );
        assert_eq!(look_failed("e"), "[take-tidy] couldn't look: e");
        assert_eq!(
            tidying(3, "G:/c"),
            "[take-tidy] tidying 3 take folder(s) in G:/c"
        );
        assert_eq!(failed("e"), "[take-tidy] e");
        assert_eq!(
            skipped_planned("f"),
            "f is in a session a planned capture batch may still write into, so it was left alone"
        );
        assert_eq!(
            tidied(3, 1, 3, 0, 40),
            "[take-tidy] removed 3 take folder(s) and 1 emptied folder(s) above them; kept 3 take record(s) in app data; 0 failed; 40 ms"
        );
    }
}
