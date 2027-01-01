//! Activity-log lines of renaming demos (`demo_rename_manager.rs`) (#237).

use std::fmt::Display;

use native::demo_rename::RenameOutcome;
use native::utils::duration_text::duration_text;
use native::utils::plural::counted;

/// List Demos starts.
pub fn list_started(folder: impl Display) -> String {
    format!("[rename] listing the demos in {folder} and its subfolders")
}

/// What List Demos came to, for its end line.
pub struct ListCounts {
    pub listed: usize,
    /// Demos in the folder; a cancelled list can hold fewer.
    pub found: usize,
    /// Of the found ones, those the analyzer cache had.
    pub cached: usize,
    /// Listed demos that couldn't be read.
    pub unread: usize,
}

/// List Demos ends.
pub fn list_ended(counts: &ListCounts, secs: f64, cancelled: bool) -> String {
    let how = if cancelled {
        "cancelled after"
    } else {
        "done in"
    };
    let mut line = format!(
        "[rename] list {how} {}: {} of {}, {} in the analyzer cache",
        duration_text(secs),
        counts.listed,
        counted(counts.found, "demo", "demos"),
        counts.cached
    );
    if counts.unread > 0 {
        line.push_str(&format!(", {} not read", counts.unread));
    }
    line
}

/// List Demos could not start.
pub fn list_failed(err: impl Display) -> String {
    format!("[rename] list failed: {err}")
}

/// A demo List Demos couldn't read, so it gets no new name.
pub fn list_unread(path: impl Display, err: impl Display) -> String {
    format!("[rename] {path} could not be read: {err}")
}

/// A rename of `asked` demos starts.
pub fn rename_started(asked: usize) -> String {
    format!("[rename] renaming {}", counted(asked, "demo", "demos"))
}

/// Why no demo is renamed or converted now: a batch plays the demos it started
/// with.
pub const CAPTURE_MAY_BE_RUNNING: &str = "A capture may be running (a batch in this Studio, or the game is open with HLAE), and it may still need these demos. Try again once it ends or the game is closed.";

/// A rename or an Undo did not start.
pub fn rename_refused(why: &str) -> String {
    format!("[rename] nothing renamed: {why}")
}

/// Undo Last Rename starts.
pub const UNDO_STARTED: &str = "[rename] undoing the last rename";

/// The activity log's line for a rename batch or its undo: how many were
/// asked for, how many went through, how long it took, and where the undo log
/// is.
pub fn outcome_log(what: &str, asked: usize, outcome: &RenameOutcome, secs: f64) -> String {
    let mut line = format!(
        "[rename] {what} {} of {} in {}",
        outcome.renamed.len(),
        counted(asked, "demo", "demos"),
        duration_text(secs)
    );
    if !outcome.failed.is_empty() {
        line.push_str(&format!(", {} failed", outcome.failed.len()));
    }
    if let Some(log) = &outcome.log {
        line.push_str(&format!(
            ", undo log {}",
            std::path::Path::new(log).display()
        ));
    }
    line
}

/// A demo Rename Demos or its Undo left with the name it had, and why.
pub fn demo_not_renamed(path: impl Display, why: &str) -> String {
    format!("[rename] {path} kept its name: {why}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use native::demo_rename::RenameFailure;

    #[test]
    fn the_rename_line_counts_what_went_through() {
        let outcome = RenameOutcome {
            renamed: vec![],
            failed: vec![],
            log: Some("logs/1.json".into()),
            ..Default::default()
        };
        assert_eq!(
            outcome_log("renamed", 0, &outcome, 0.2),
            "[rename] renamed 0 of 0 demos in 0.2 s, undo log logs/1.json"
        );
        let outcome = RenameOutcome {
            failed: vec![RenameFailure {
                from: "a.dem".into(),
                to: "b.dem".into(),
                error: "in use".into(),
            }],
            ..Default::default()
        };
        assert_eq!(
            outcome_log("renamed", 1, &outcome, 0.2),
            "[rename] renamed 0 of 1 demo in 0.2 s, 1 failed"
        );
        assert_eq!(rename_started(1), "[rename] renaming 1 demo");
    }

    #[test]
    fn the_list_line_says_what_was_not_listed_or_read() {
        let mut counts = ListCounts {
            listed: 8,
            found: 8,
            cached: 3,
            unread: 0,
        };
        assert_eq!(
            list_ended(&counts, 4.0, false),
            "[rename] list done in 4.0 s: 8 of 8 demos, 3 in the analyzer cache"
        );
        counts.listed = 5;
        counts.unread = 1;
        assert_eq!(
            list_ended(&counts, 4.0, true),
            "[rename] list cancelled after 4.0 s: 5 of 8 demos, 3 in the analyzer cache, 1 not read"
        );
    }
}
