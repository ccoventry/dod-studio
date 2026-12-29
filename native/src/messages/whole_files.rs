//! What comparing whole demos says (`whole_files.rs`).

use std::fmt::Display;

use crate::utils::plural::counted;
use crate::whole_files::Reads;

pub const CANCELLED: &str = "the comparison was cancelled";

pub fn read_whole(reads: &Reads) -> String {
    format!(
        "[whole demos] read {} whole ({} MB in {} ms) to tell copies of one size, start and end apart",
        counted(reads.files, "demo", "demos"),
        reads.bytes / 1_000_000,
        reads.time.as_millis()
    )
}

pub fn not_saved(file: impl Display, err: impl Display) -> String {
    format!(
        "[whole demos] {file} could not be saved, so these demos are read again next time: {err}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_read_is_counted() {
        let reads = Reads {
            files: 2,
            bytes: 161_000_000,
            time: std::time::Duration::from_millis(412),
        };
        assert_eq!(
            read_whole(&reads),
            "[whole demos] read 2 demos whole (161 MB in 412 ms) to tell copies of one size, start and end apart"
        );
    }
}
