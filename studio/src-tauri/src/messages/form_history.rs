// messages/form_history.rs
// Activity-log lines of the window's form history (`form_history.rs`,
// #2459). Each function returns the line only; the caller still writes it to
// the log.

use std::fmt::Display;

pub const CLEARED: &str = "[form history] Cleared what earlier versions of DoD Studio's window had saved of typed text, once; nothing new is saved";

/// Why the history couldn't be cleared, when the app has no window yet.
pub const NO_WINDOW: &str = "DoD Studio's window isn't there";

pub fn not_cleared(why: impl Display) -> String {
    format!(
        "[form history] Could not clear what earlier versions of DoD Studio's window had saved of typed text: {why}. Studio tries again the next time it starts"
    )
}

pub fn marker_not_written(marker: &std::path::Path, e: impl Display) -> String {
    format!(
        "[form history] Could not write {}: {e}. Studio clears the history again the next time it starts",
        marker.display()
    )
}
