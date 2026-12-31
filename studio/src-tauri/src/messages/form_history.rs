// messages/form_history.rs
// Activity-log lines of the window's form history (`form_history.rs`,
// #2459). Each function returns the line only; the caller still writes it to
// the log.

use std::fmt::Display;
use std::path::Path;
use std::time::Duration;

pub const CLEARING: &str = "[form history] Clearing what older versions of DoD Studio's window saved of typed text; this version saves none";

/// Why the history couldn't be cleared, when the app has no window yet.
pub const NO_WINDOW: &str = "DoD Studio's window isn't there";

pub const OLD_REMOVED: &str =
    "[form history] Removed what DoD Tools Studio, the app's old name, had saved of typed text";

pub fn cleared(took: Duration) -> String {
    format!("[form history] Cleared in {} ms", took.as_millis())
}

pub fn not_cleared(why: impl Display) -> String {
    format!(
        "[form history] Could not clear what older versions of DoD Studio's window saved of typed text: {why}. Studio tries again the next time it starts"
    )
}

pub fn old_not_looked_for(why: impl Display) -> String {
    format!(
        "[form history] Could not look for what DoD Tools Studio, the app's old name, had saved of typed text: {why}"
    )
}

pub fn old_not_removed(file: &Path, why: impl Display) -> String {
    format!(
        "[form history] Could not remove {}, typed text that DoD Tools Studio, the app's old name, had saved: {why}. Studio tries again the next time it starts",
        file.display()
    )
}
