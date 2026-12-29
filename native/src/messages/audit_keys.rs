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
        "[audit] {file} could not be saved. Studio still knows what it read and saves it with the next check; if it is closed before that, demos are read again and {COSTS}: {err}"
    )
}

/// What couldn't be saved is in `beside`, in the same folder.
pub fn kept_beside(file: impl Display, beside: impl Display, err: impl Display) -> String {
    format!(
        "[audit] {file} could not be saved, so what Studio read is in {beside} until it can: {err}"
    )
}

/// Its loss would cost what a check found last.
pub fn unsaved_held(beside: impl Display, err: impl Display) -> String {
    format!(
        "[audit] {beside} can't be read now, and has what Studio couldn't save before. Until it can, no backup counts as compared in full: {err}"
    )
}

pub fn unsaved_damaged(beside: impl Display, err: impl Display) -> String {
    format!(
        "[audit] {beside} is damaged, and had what Studio couldn't save before, so no backup counts as compared in full until it is compared again: {err}"
    )
}

/// Why a new one isn't written over it.
pub const UNSAVED_STILL_UNREAD: &str = "it is there and can't be read";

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
