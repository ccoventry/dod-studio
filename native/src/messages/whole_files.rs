//! What comparing whole demos says (`whole_files.rs`).

use std::fmt::Display;

pub const CANCELLED: &str = "the comparison was cancelled";

pub fn not_saved(file: impl Display, err: impl Display) -> String {
    format!(
        "[whole demos] {file} could not be saved, so these demos are read again next time: {err}"
    )
}
