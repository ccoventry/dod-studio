//! Test Capture's scratch takes (#2113): a 1 s capture of a highlight's
//! first kill, recorded as a batch of its own whose session folder is named
//! `test_capture_<stamp>` beside the user's sessions. They are a look check,
//! not a take: the Render tab's scan skips them, and a new Test Capture
//! removes the earlier ones, so they never pile up.

use std::path::{Path, PathBuf};

/// Every Test Capture's session id, and so its folder's name, starts with
/// this.
pub const SESSION_PREFIX: &str = "test_capture_";

/// Whether a folder named `name` is a Test Capture's session folder.
pub fn is_test_capture_folder(name: &std::ffi::OsStr) -> bool {
    name.to_str().is_some_and(is_test_capture_session)
}

/// Whether `session_id` is a Test Capture's: the prefix and a stamp of
/// digits and underscores, as the page makes it (`watch_in_game_logic.js`),
/// so a folder of the user's that merely starts with the words never counts.
pub fn is_test_capture_session(session_id: &str) -> bool {
    session_id
        .strip_prefix(SESSION_PREFIX)
        .is_some_and(|stamp| {
            !stamp.is_empty() && stamp.bytes().all(|b| b.is_ascii_digit() || b == b'_')
        })
}

/// The Test Capture folders in capture folder `dir` other than `keep`'s
/// (the session about to record): what a new Test Capture removes.
pub fn earlier_test_captures(dir: &Path, keep: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| is_test_capture_folder(&e.file_name()) && e.file_name() != keep)
        .map(|e| e.path())
        .collect();
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    /// The page names a Test Capture's session with the same prefix and
    /// stamp this module takes as one (`watch_in_game_logic.js`), or its
    /// takes would go out as a real batch's.
    #[test]
    fn the_pages_test_capture_session_is_one_this_module_knows() {
        let js = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../studio/src/watch_in_game_logic.js"),
        )
        .unwrap();
        let line = js
            .lines()
            .find(|l| l.starts_with("const TEST_SESSION_PREFIX = "))
            .expect("TEST_SESSION_PREFIX in watch_in_game_logic.js");
        assert_eq!(
            line,
            format!("const TEST_SESSION_PREFIX = '{SESSION_PREFIX}';")
        );
        // The stamp testSessionId writes (YYYYMMDD_HHMMSS).
        assert!(is_test_capture_session(&format!(
            "{SESSION_PREFIX}20261217_030405"
        )));
    }

    #[test]
    fn only_a_stamped_test_capture_folder_counts() {
        assert!(is_test_capture_session("test_capture_20261217_031500"));
        assert!(!is_test_capture_session("test_capture_"));
        assert!(!is_test_capture_session("test_capture_of_mine"));
        assert!(!is_test_capture_session("session_20261217_031500"));
        assert!(!is_test_capture_session("obs_test_20261217_120fps"));
    }

    #[test]
    fn the_earlier_test_captures_are_found_and_nothing_else() {
        let root = Scratch::new("test_capture_earlier");
        for name in [
            "test_capture_20261216_100000",
            "test_capture_20261217_100000",
            "session_20261217_100000",
            "test_capture_notes",
        ] {
            std::fs::create_dir_all(root.join(name)).unwrap();
        }
        std::fs::write(root.join("test_capture_20261215_100000"), b"a file").unwrap();
        assert_eq!(
            earlier_test_captures(&root, "test_capture_20261217_100000"),
            [root.join("test_capture_20261216_100000")]
        );
        assert!(earlier_test_captures(&root.join("missing"), "x").is_empty());
    }
}
