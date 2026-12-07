//! Errors of the trimmed copy cache (`patch/trimmed_copies.rs`).

use std::fmt::Display;

/// The trimmed copy could not be saved.
pub fn could_not_be_saved(path: impl Display, err: impl Display) -> String {
    format!("it could not be saved to {path}: {err}")
}
