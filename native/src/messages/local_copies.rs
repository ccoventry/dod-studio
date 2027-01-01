//! What goes wrong with a copy of a Google Drive demo on this PC, and the
//! activity log's lines about the copies (`local_copies.rs`, #1993).

use std::fmt::Display;

use crate::local_copies::CopyReport;
use crate::utils::duration_text::duration_text;

const BYTES_PER_MB: f64 = 1024.0 * 1024.0;
const BYTES_PER_GB: f64 = 1024.0 * BYTES_PER_MB;

fn demos(count: usize) -> String {
    let word = if count == 1 { "demo" } else { "demos" };
    format!("{count} {word}")
}

/// The original can't be read.
pub fn could_not_read(path: impl Display, err: impl Display) -> String {
    format!("{path} could not be read: {err}")
}

/// The copy can't be written.
pub fn could_not_write(path: impl Display, err: impl Display) -> String {
    format!("{path} could not be written: {err}")
}

/// The folder's drive has no room for the copy and the space it keeps free.
pub fn no_room(folder: impl Display, needed: u64, headroom: u64, free: u64) -> String {
    format!(
        "{folder} has {:.2} GB free, and the copy needs {:.2} GB with {:.0} GB to spare",
        free as f64 / BYTES_PER_GB,
        needed as f64 / BYTES_PER_GB,
        headroom as f64 / BYTES_PER_GB,
    )
}

/// The original was written to while it was copied.
pub fn changed_while_copied(path: impl Display) -> String {
    format!("{path} changed while it was being copied. Try again in a moment.")
}

/// The original isn't the demo the project scanned any more.
pub fn not_as_scanned(path: impl Display) -> String {
    format!("{path} is not the demo this project scanned any more. Scan it again first.")
}

/// A copy job starts.
pub fn copies_started(count: usize, bytes: u64, folder: impl Display) -> String {
    format!(
        "[local copies] copying {} from Google Drive to {folder} ({:.1} MB)",
        demos(count),
        bytes as f64 / BYTES_PER_MB
    )
}

/// How a copy job ended, one line whatever it came to.
pub fn copies_ended(report: &CopyReport, secs: f64) -> String {
    let made = report.copied.iter().filter(|c| c.made).count();
    let ended = if report.cancelled {
        "cancelled"
    } else {
        "done"
    };
    format!(
        "[local copies] {ended} in {}: {made} copied, {} already there, {} failed",
        duration_text(secs),
        report.copied.len() - made,
        report.failed.len()
    )
}

/// One demo that has no copy, and why.
pub fn copy_failed(why: &str) -> String {
    format!("[local copies] not copied: {why}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_copies::{CopiedDemo, FailedDemo};

    #[test]
    fn a_full_drive_says_what_is_free_and_what_is_needed() {
        let gb = 1024 * 1024 * 1024;
        assert_eq!(
            no_room("D:/dod", gb / 2, gb, gb),
            "D:/dod has 1.00 GB free, and the copy needs 0.50 GB with 1 GB to spare"
        );
    }

    #[test]
    fn the_lines_count_what_was_copied_and_what_was_there() {
        assert_eq!(
            copies_started(1, 88_080_384, "D:/dod"),
            "[local copies] copying 1 demo from Google Drive to D:/dod (84.0 MB)"
        );
        let copy = |made| CopiedDemo {
            from: "G:/a.dem".into(),
            to: "D:/dod/a.dem".into(),
            made,
        };
        let mut report = CopyReport {
            copied: vec![copy(true), copy(false), copy(true)],
            failed: vec![FailedDemo {
                path: "G:/b.dem".into(),
                why: "x".into(),
            }],
            cancelled: false,
        };
        assert_eq!(
            copies_ended(&report, 2.1),
            "[local copies] done in 2.1 s: 2 copied, 1 already there, 1 failed"
        );
        report.cancelled = true;
        assert!(copies_ended(&report, 2.1).starts_with("[local copies] cancelled in 2.1 s"));
    }
}
