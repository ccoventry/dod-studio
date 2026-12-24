// messages/report.rs
// Activity-log lines of Help > Report a problem (`report_cmd.rs`, #934).

use std::fmt::Display;

use native::messages::problem_report::megabytes;
use native::problem_report::BundleSummary;
use native::problem_report::crash_notices::CrashPrompt;
use native::utils::plural::{counted, plural};

/// The line logged when a save starts: how many files, how much to read,
/// and where it goes.
pub fn saving(files: usize, bytes: u64, dest: impl Display) -> String {
    format!(
        "[report] Saving a problem report with {} ({} to read) to {dest}",
        counted(files, "file", "files"),
        megabytes(bytes)
    )
}

/// The line logged when a save ends: how long it took, what went in, and
/// the zip's size.
pub fn saved(summary: &BundleSummary, secs: f64) -> String {
    format!(
        "[report] Saved the report in {secs:.1} s: {}, {} cut to their end, {} zipped",
        counted(summary.files, "file", "files"),
        summary.cut_logs,
        megabytes(summary.zip_bytes)
    )
}

/// The line logged when files checked a moment before were gone when the
/// save started (the error names them).
pub fn files_gone(count: usize) -> String {
    format!(
        "[report] Not saved: {} the report showed {} gone or had changed",
        counted(count, "file", "files"),
        plural(count, "was", "were")
    )
}

/// The line logged when a save fails, with its error.
pub fn failed(err: impl Display) -> String {
    format!("[report] Saving the report failed: {err}")
}

/// The line logged when a look for crashes finds new ones to ask about.
pub fn crashes_found(new: usize, pending: usize) -> String {
    format!(
        "[report] Found {new} new {} to ask about; {pending} waiting",
        plural(new, "crash", "crashes")
    )
}

/// The line logged when the user reviews a crash notice.
pub fn crash_notice_dismissed(id: &str) -> String {
    format!("[report] Crash notice {id} reviewed")
}

/// The line logged when the user turns the crash prompt on or off.
pub fn crash_prompt_set(prompt: CrashPrompt) -> String {
    let choice = match prompt {
        CrashPrompt::Ask => "ask me to report it",
        CrashPrompt::Off => "don't ask",
    };
    format!("[report] After a crash: {choice}")
}

/// The line logged when the crash notices' file couldn't be read; Studio
/// goes on as on its first look.
pub fn crash_notices_unreadable(err: impl Display) -> String {
    format!("[report] {err}; starting the crash notices afresh")
}

/// The line logged when the crash notices' file is there but could not be
/// read; nothing is saved over it.
pub fn crash_notices_not_read(err: impl Display) -> String {
    format!("[report] {err}; left as it is, the crash prompt will look again later")
}

/// The line logged when the crash notices could not be saved.
pub fn crash_notices_failed(err: impl Display) -> String {
    format!("[report] The crash notices could not be saved: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_lines_name_counts_and_sizes() {
        assert_eq!(
            saving(2, 3 * 1024 * 1024, "D:/r.zip"),
            "[report] Saving a problem report with 2 files (3.0 MB to read) to D:/r.zip"
        );
        let summary = BundleSummary {
            zip_bytes: 1024 * 1024,
            files: 2,
            cut_logs: 1,
        };
        assert_eq!(
            saved(&summary, 1.25),
            "[report] Saved the report in 1.2 s: 2 files, 1 cut to their end, 1.0 MB zipped"
        );
    }
}
