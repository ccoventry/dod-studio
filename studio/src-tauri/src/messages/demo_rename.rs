//! Activity-log lines of renaming demos (`demo_rename_manager.rs`) (#237).

use std::fmt::Display;

use native::demo_rename::RenameOutcome;

/// The activity log's line for a rename batch or its undo: how many were
/// asked for, how many went through, and where the undo log is.
pub fn outcome_log(what: &str, asked: usize, outcome: &RenameOutcome) -> String {
    let mut line = format!(
        "[rename] {what} {} of {asked} {}",
        outcome.renamed.len(),
        native::utils::plural::plural(asked, "demo", "demos")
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
            outcome_log("renamed", 0, &outcome),
            "[rename] renamed 0 of 0 demos, undo log logs/1.json"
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
            outcome_log("renamed", 1, &outcome),
            "[rename] renamed 0 of 1 demo, 1 failed"
        );
    }
}
