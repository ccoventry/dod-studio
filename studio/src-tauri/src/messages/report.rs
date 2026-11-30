// messages/report.rs
// Activity-log lines of Help > Report a problem (`report_cmd.rs`, #934).

use std::fmt::Display;

use native::messages::problem_report::megabytes;
use native::problem_report::BundleSummary;

/// The line logged when a save starts: how many files, how much to read,
/// and where it goes.
pub fn saving(files: usize, bytes: u64, dest: impl Display) -> String {
    format!(
        "[report] Saving a problem report with {files} file(s) ({} to read) to {dest}",
        megabytes(bytes)
    )
}

/// The line logged when a save ends: how long it took, what went in, and
/// the zip's size.
pub fn saved(summary: &BundleSummary, secs: f64) -> String {
    format!(
        "[report] Saved the report in {secs:.1} s: {} file(s), {} cut to their end, {} zipped",
        summary.files,
        summary.cut_logs,
        megabytes(summary.zip_bytes)
    )
}

/// The line logged when files checked a moment before were gone when the
/// save started (the error names them).
pub fn files_gone(count: usize) -> String {
    format!("[report] Not saved: {count} file(s) the report showed were gone or had changed")
}

/// The line logged when a save fails, with its error.
pub fn failed(err: impl Display) -> String {
    format!("[report] Saving the report failed: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_lines_name_counts_and_sizes() {
        assert_eq!(
            saving(2, 3 * 1024 * 1024, "D:/r.zip"),
            "[report] Saving a problem report with 2 file(s) (3.0 MB to read) to D:/r.zip"
        );
        let summary = BundleSummary {
            zip_bytes: 1024 * 1024,
            files: 2,
            cut_logs: 1,
        };
        assert_eq!(
            saved(&summary, 1.25),
            "[report] Saved the report in 1.2 s: 2 file(s), 1 cut to their end, 1.0 MB zipped"
        );
    }
}
