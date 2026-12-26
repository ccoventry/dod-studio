// messages/problem_report.rs
// The text Help > Report a problem writes into a report and its errors
// (`problem_report/`, #934).

use std::fmt::Display;

const BYTES_PER_MB: f64 = 1024.0 * 1024.0;

/// A byte count as "3.0 MB", for the report's notes and its log lines.
pub fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / BYTES_PER_MB)
}

/// [`megabytes`], or whole KB for less than one.
fn size_text(bytes: u64) -> String {
    if bytes < 1024 * 1024 {
        format!("{} KB", bytes.div_ceil(1024))
    } else {
        megabytes(bytes)
    }
}

/// The first line of a log that went into a report cut to its end.
pub fn log_cut_note(left_out_bytes: u64, kept_bytes: u64) -> String {
    format!(
        "[DoD Studio report: the first {} of this log were left out to keep the report small; this is its last {}.]\n\n",
        megabytes(left_out_bytes),
        megabytes(kept_bytes)
    )
}

/// A picked file that could not be read.
pub fn cant_read(path: impl Display, err: impl Display) -> String {
    format!("Couldn't read {path} for the report: {err}")
}

/// The report's zip that could not be written.
pub fn cant_write(path: impl Display, err: impl Display) -> String {
    format!("Couldn't write the report to {path}: {err}")
}

/// Why a game's lines in the console log can't be told from another game's
/// ([`console_log_not_offered`]).
pub const CONSOLE_LOG_OTHER_GAME: &str = "another game ran from the same folder";
pub const CONSOLE_LOG_GAME_UNREAD: &str = "Windows didn't say who started the game that ran";
pub const CONSOLE_LOG_NO_GAME: &str = "no game started";

/// The game has closed and its part of the console log is noted; `None` when
/// the log couldn't be read.
pub fn console_log_noted(bytes: Option<u64>) -> String {
    match bytes {
        Some(0) => {
            "[report] The game closed and left nothing in its console log (it wrote nothing, or the log was cleared)".to_string()
        },
        Some(bytes) => format!(
            "[report] The game closed; it wrote {} to its console log, which a problem report can include",
            size_text(bytes)
        ),
        None => console_log_not_offered("the log couldn't be read when the game closed"),
    }
}

/// A launch whose console log no report will offer, and why.
pub fn console_log_not_offered(why: impl Display) -> String {
    format!("[report] A problem report won't offer the game's console log for this launch: {why}")
}

/// The note on the last game's console log that couldn't be removed.
pub fn cant_forget_console_log(path: impl Display, err: impl Display) -> String {
    format!(
        "⚠️ **A problem report may offer an older game's console log.** Couldn't remove {path}: {err}"
    )
}

/// The heading of the file list in a report's text (`TEXT_FILES` in
/// studio/src/strings/report.js, with its colon).
const ATTACHED_FILES_HEADING: &str = "Attached files:";

/// A report's text for a crash dump that was too large to send: its line goes
/// from the file list at the end, and one says that it stayed.
pub fn with_dump_left_out(report_text: &str, name: &str, bytes: u64) -> String {
    let mut lines: Vec<&str> = report_text.lines().collect();
    let in_list = format!("- {name} (");
    if let Some(at) = lines.iter().rposition(|l| l.starts_with(&in_list)) {
        lines.remove(at);
        // It was the only file: a heading with nothing under it goes too.
        let is_list = |at: usize| lines.get(at).is_some_and(|l| l.starts_with("- "));
        if at > 0 && !is_list(at) && lines[at - 1] == ATTACHED_FILES_HEADING {
            lines.remove(at - 1);
        }
    }
    format!(
        "{}\nNot attached: {name} ({}), too large to send. It is still on the PC the report came from.\n",
        lines.join("\n"),
        megabytes(bytes)
    )
}

/// A report over the size that can be sent, with no crash dump in it.
pub fn too_large_to_send(bytes: u64, limit: u64) -> String {
    format!(
        "The report is {}, and at most {} can be sent. Untick a log and try again, or save the report instead",
        megabytes(bytes),
        megabytes(limit)
    )
}

/// The report that was to be got ready in `path` could not be written there.
pub fn cant_ready_report(path: impl Display, err: impl Display) -> String {
    format!("Couldn't get the report ready in {path}: {err}")
}

/// The copy of a report that was ready, in `path`, could not be removed.
pub fn cant_remove_ready(path: impl Display, err: impl Display) -> String {
    format!("Couldn't remove the report's ready copy in {path}: {err}")
}

/// A report to be sent whose ready copy is gone.
pub fn report_not_ready(short_id: &str) -> String {
    format!(
        "Report {short_id} is no longer ready. Press Don't send, then Send to DoD Studio… again"
    )
}

/// A report that could not be kept for sending.
pub fn cant_keep_report(path: impl Display, err: impl Display) -> String {
    format!("Couldn't keep the report at {path}: {err}")
}

/// A report waiting to be sent that could not be read.
pub fn cant_read_waiting(path: impl Display, err: impl Display) -> String {
    format!("Couldn't read the waiting report {path}: {err}")
}

/// A report that was sent or given up on, but could not be removed.
pub fn cant_remove_waiting(path: impl Display, err: impl Display) -> String {
    format!("Couldn't remove the report {path}: {err}")
}

/// A waiting report can't be deleted while one is being sent.
pub const WAITING_ARE_BEING_SENT: &str =
    "Studio is sending a waiting report right now. Try again in a moment";

/// A name that is not a report's ID.
pub fn not_a_report_id(text: &str) -> String {
    format!("\"{text}\" is not a report ID")
}

/// The most of an answer that goes in the log.
const MAX_ANSWER_CHARS: usize = 200;

/// What the report relay answered, on one line, for the activity log.
pub fn relay_answered(status: u16, answer: &str) -> String {
    let answer: String = answer
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_ANSWER_CHARS)
        .collect();
    if answer.is_empty() {
        format!("the relay answered {status}")
    } else {
        format!("the relay answered {status}: {answer}")
    }
}

/// What a password-like setting's value is replaced with in a report's
/// logs (`problem_report::secrets`, #2156).
pub const HIDDEN_VALUE: &str = "<hidden>";

/// The engine build line of a report when the game's path isn't set.
pub const ENGINE_GAME_NOT_SET: &str = "game not set";

/// HLAE's line of a report when its path isn't set.
pub const HLAE_NOT_SET: &str = "not set";

/// The engine build line of a report, from the build read off the game's
/// DLLs (`None` when unreadable).
pub fn engine(build: Option<&str>) -> String {
    super::tool_versions::engine_build(build).to_string()
}

/// HLAE's version line of a report (`None` when unreadable).
pub fn hlae(version: Option<&str>) -> String {
    version.map_or_else(|| "version unreadable".to_string(), str::to_string)
}

/// The names of the files a report showed that were gone when it was saved.
pub fn files_gone(names: &str) -> String {
    format!(
        "These files were gone or had changed when the report was saved: {names}. Close the report and open it again."
    )
}

/// Windows' line of a report: its name and its build number.
pub fn windows_version(name: Option<&str>, build: Option<&str>) -> String {
    match (name, build) {
        (Some(n), Some(b)) => format!("{n} (build {b})"),
        (Some(n), None) => n.to_string(),
        (None, Some(b)) => format!("Windows (build {b})"),
        (None, None) => "Windows (version unreadable)".to_string(),
    }
}

/// What marks Studio's own panic line in the activity log, after its time:
/// `studio/src-tauri`'s `messages::studio_panicked` starts with it, and
/// `crash_notices` finds the line by it.
pub const STUDIO_PANIC_MARK: &str = "💥 **Studio** — PANIC: ";

/// The crash notices' state file that could not be written.
pub fn cant_save_crash_notices(path: impl Display, err: impl Display) -> String {
    format!("Couldn't save the crash notices to {path}: {err}")
}

/// The crash notices' state file that could not be read.
pub fn cant_read_crash_notices(path: impl Display, err: impl Display) -> String {
    format!("Couldn't read the crash notices from {path}: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cut_note_names_both_sizes() {
        assert_eq!(
            log_cut_note(3 * 1024 * 1024, 8 * 1024 * 1024),
            "[DoD Studio report: the first 3.0 MB of this log were left out to keep the report small; this is its last 8.0 MB.]\n\n"
        );
    }

    #[test]
    fn a_relays_answer_is_one_short_line() {
        assert_eq!(relay_answered(502, ""), "the relay answered 502");
        assert_eq!(
            relay_answered(200, "<html>\n  Sign in\n</html>"),
            "the relay answered 200: <html> Sign in </html>"
        );
        assert!(relay_answered(500, &"x".repeat(5000)).len() < 300);
    }

    #[test]
    fn windows_reads_as_name_and_build() {
        assert_eq!(
            windows_version(Some("Windows 11 Home"), Some("26300")),
            "Windows 11 Home (build 26300)"
        );
        assert_eq!(windows_version(None, None), "Windows (version unreadable)");
    }
}
