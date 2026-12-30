//! The activity-log lines and errors of the daily look for a newer HLAE
//! (`hlae_release.rs`, #1492).

use std::fmt::Display;

/// A look that read GitHub's answer.
pub fn newest(version: &str, tested: &str) -> String {
    format!(
        "[HLAE] The newest HLAE is {version}; DoD Studio was last tested with {tested} (asked GitHub)"
    )
}

/// A look that failed. The user is told nowhere else.
pub fn check_failed(err: impl Display) -> String {
    format!("[HLAE] The look for a newer HLAE failed: {err}")
}

/// GitHub's reply is not a release.
pub fn reply_unreadable(err: impl Display) -> String {
    format!("GitHub's reply about HLAE could not be read: {err}")
}

/// GitHub's release has a tag that is not a version number.
pub fn tag_not_a_version(tag: &str) -> String {
    format!("HLAE's newest release is tagged {tag:?}, which is not a version number")
}

/// The file that says when the last look was could not be read or written.
pub fn not_asked(path: impl Display, err: impl Display) -> String {
    format!("could not read or save {path}, so GitHub was not asked: {err}")
}

/// GitHub answered, and the file for its answer could not be written.
pub fn answer_not_kept(version: impl Display, path: impl Display, err: impl Display) -> String {
    format!("the newest is {version}, but that could not be saved in {path}: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_names_both_versions() {
        assert_eq!(
            newest("2.195.0", "2.194.0"),
            "[HLAE] The newest HLAE is 2.195.0; DoD Studio was last tested with 2.194.0 (asked GitHub)"
        );
    }

    #[test]
    fn a_failed_look_keeps_its_reason() {
        assert!(check_failed("timeout").ends_with(": timeout"));
    }
}
