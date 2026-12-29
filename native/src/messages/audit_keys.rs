//! The activity log's lines about the Demo Auditor's memory of the demos it
//! read (`shared/audit_keys.rs`).

use std::fmt::Display;

/// What a loss of it means.
const COSTS: &str = "backups that are only in the cloud may show as size matches";

pub fn not_read(file: impl Display, err: impl Display) -> String {
    format!("[audit] {file} could not be read, so every demo is read again and {COSTS}: {err}")
}

pub fn set_aside(file: impl Display, aside: impl Display) -> String {
    format!("[audit] {file} was damaged; it is kept as {aside}, and a new one was started")
}

pub fn not_saved(file: impl Display, err: impl Display) -> String {
    format!(
        "[audit] {file} could not be saved, so the next scan reads more demos again and {COSTS}: {err}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loss_says_what_it_costs() {
        for line in [not_read("x", "why"), not_saved("x", "why")] {
            assert!(line.contains("size matches: why"), "{line}");
        }
        assert!(set_aside("x", "y").contains("kept as y"));
    }
}
