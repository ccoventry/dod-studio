//! Why the release history can't be read or kept (`shared/release_history.rs`).

use std::fmt::Display;

/// GitHub's reply is not a release list.
pub fn list_unreadable(err: impl Display) -> String {
    format!("GitHub's release list could not be read: {err}")
}

/// The cache file could not be written.
pub fn could_not_save(path: impl Display, err: impl Display) -> String {
    format!("Could not save {path}: {err}")
}
