// messages/report.rs
// Activity-log lines of Help > Report a problem (`report_cmd.rs`, #934) and
// its Send to DoD Studio (`report_send_cmd.rs`, #2147).

use std::fmt::Display;

use native::messages::problem_report::megabytes;
use native::problem_report::BundleSummary;
use native::problem_report::crash_notices::CrashPrompt;
use native::problem_report::outgoing::ReadyReport;
use native::problem_report::relay::SendOutcome;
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

const BYTES_PER_KB: u64 = 1024;

/// "725 KB", or "2.9 MB" from a megabyte up: a report with no logs is small.
fn report_size(bytes: u64) -> String {
    if bytes < BYTES_PER_KB * BYTES_PER_KB {
        format!("{} KB", bytes.div_ceil(BYTES_PER_KB))
    } else {
        megabytes(bytes)
    }
}

/// "1 file", "2 files".
fn counted_files(count: usize) -> String {
    let word = if count == 1 { "file" } else { "files" };
    format!("{count} {word}")
}

/// The line logged when a report to send starts being got ready.
pub fn readying(files: usize) -> String {
    format!(
        "[report] Getting a report ready to send, with {}",
        counted_files(files)
    )
}

/// The line logged when a report is ready for the user to look at.
pub fn ready(report: &ReadyReport, secs: f64) -> String {
    let left_out = report.left_out.as_ref().map_or_else(String::new, |d| {
        format!(
            "; {} ({}) is too large to send and was left out",
            d.name,
            megabytes(d.size_bytes)
        )
    });
    let crash = report.crash.as_ref().map_or_else(String::new, |place| {
        format!("; it crashed or froze at {place}")
    });
    format!(
        "[report] Report {} is ready in {secs:.1} s: {}, {}{crash}{left_out}. Nothing is sent yet",
        report.id.short(),
        counted_files(report.files.len()),
        report_size(report.total_bytes)
    )
}

/// The line logged when a report could not be got ready.
pub fn not_ready(err: impl Display) -> String {
    format!("[report] The report could not be got ready: {err}")
}

/// The line logged when a report that was ready could not be removed.
pub fn ready_not_removed(err: impl Display) -> String {
    format!("[report] {err}")
}

/// The line logged when a report starts to be sent.
pub fn sending(short_id: &str, bytes: u64) -> String {
    format!(
        "[report] Sending report {short_id} ({})",
        report_size(bytes)
    )
}

/// The line logged when sending a report ends.
pub fn sending_ended(short_id: &str, outcome: &SendOutcome, secs: f64) -> String {
    match outcome {
        SendOutcome::Sent => format!("[report] Sent in {secs:.1} s. Report ID {short_id}"),
        SendOutcome::NotYet { detail, .. } => {
            format!("[report] Report {short_id} was not sent after {secs:.1} s: {detail}")
        }
        SendOutcome::Refused { detail } => {
            format!("[report] Report {short_id} was refused: {detail}")
        }
        SendOutcome::NoLongerWaiting => {
            format!("[report] Report {short_id} was no longer waiting to be sent")
        }
    }
}

/// The line logged when something on this PC went wrong with a report: it
/// could not be kept, read or removed, or this build has nowhere to send it.
pub fn local_failure(err: impl Display) -> String {
    format!("[report] A report could not be handled: {err}")
}

/// The line logged when the user removes a waiting report.
pub fn waiting_deleted(short_id: &str) -> String {
    format!("[report] Report {short_id} will not be sent: removed by the user")
}

/// The line logged when a report waited too long and was removed unsent.
pub fn waiting_dropped(short_id: &str) -> String {
    format!(
        "[report] Report {short_id} was removed unsent: it waited more than {} days",
        native::problem_report::outbox::KEEP_DAYS
    )
}

/// Why a build made on this PC sends nothing.
pub fn local_build_sends_nowhere(variable: &str) -> String {
    format!(
        "This is a local build, which sends reports only to the address in {variable}, and it isn't set"
    )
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
    fn the_end_of_a_sending_names_the_report_and_why_it_failed() {
        assert_eq!(
            sending_ended("3f2a9c1e", &SendOutcome::Sent, 1.25),
            "[report] Sent in 1.2 s. Report ID 3f2a9c1e"
        );
        let refused = SendOutcome::Refused {
            detail: "the relay answered 400".into(),
        };
        assert_eq!(
            sending_ended("3f2a9c1e", &refused, 1.0),
            "[report] Report 3f2a9c1e was refused: the relay answered 400"
        );
    }

    #[test]
    fn a_small_reports_size_is_in_kilobytes() {
        assert_eq!(
            sending("3f2a9c1e", 1500),
            "[report] Sending report 3f2a9c1e (2 KB)"
        );
        assert_eq!(
            sending("3f2a9c1e", 3 * 1024 * 1024),
            "[report] Sending report 3f2a9c1e (3.0 MB)"
        );
    }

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
