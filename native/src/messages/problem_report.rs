// messages/problem_report.rs
// The text Help > Report a problem writes into a report and its errors
// (`problem_report/`, #934).

use std::fmt::Display;

const BYTES_PER_MB: f64 = 1024.0 * 1024.0;

fn megabytes(bytes: u64) -> String {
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

/// The engine build line of a report.
pub fn engine(game_not_set: bool, build: Option<&str>) -> String {
    if game_not_set {
        return "game not set".to_string();
    }
    super::tool_versions::engine_build(build).to_string()
}

/// HLAE's version line of a report.
pub fn hlae(hlae_not_set: bool, version: Option<&str>) -> String {
    match (hlae_not_set, version) {
        (true, _) => "not set".to_string(),
        (false, Some(v)) => v.to_string(),
        (false, None) => "version unreadable".to_string(),
    }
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
