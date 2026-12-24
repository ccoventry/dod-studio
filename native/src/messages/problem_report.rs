// messages/problem_report.rs
// The text Help > Report a problem writes into a report and its errors
// (`problem_report/`, #934).

use std::fmt::Display;

const BYTES_PER_MB: f64 = 1024.0 * 1024.0;

/// A byte count as "3.0 MB", for the report's notes and its log lines.
pub fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / BYTES_PER_MB)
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
    fn windows_reads_as_name_and_build() {
        assert_eq!(
            windows_version(Some("Windows 11 Home"), Some("26300")),
            "Windows 11 Home (build 26300)"
        );
        assert_eq!(windows_version(None, None), "Windows (version unreadable)");
    }
}
