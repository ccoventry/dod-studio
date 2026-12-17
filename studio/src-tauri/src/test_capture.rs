//! Test Capture (#2113), the backend half. The page runs it as a normal
//! capture batch of one highlight cut to 1 s at its first kill
//! (`watch_in_game_logic.js`), so its frames are what a capture records;
//! its session id starts with `native::hlcr::test_capture::SESSION_PREFIX`.
//! Its takes are reported as [`TAKES_EVENT`], not `capture_takes_verified`,
//! so it never marks a highlight captured, fills Last Batch or starts Finish
//! clips (the OBS capture test's way, #646), and the Render tab's scan skips
//! its folder. Each Test Capture removes the earlier ones first.

use std::path::Path;

/// The event a Test Capture's takes are reported as.
pub const TAKES_EVENT: &str = "test_capture_takes_verified";

/// Whether a batch's session id is a Test Capture's.
pub fn is_test_session(session_id: &str) -> bool {
    native::hlcr::test_capture::is_test_capture_session(session_id)
}

/// Removes the Test Capture folders an earlier Test Capture left in each of
/// `capture_dirs`, keeping `session`'s, before a new one records. Only
/// folders named as a Test Capture's are touched (`is_test_capture_session`).
pub fn clear_earlier(capture_dirs: &[String], session: &str) {
    for dir in capture_dirs {
        let earlier = native::hlcr::test_capture::earlier_test_captures(Path::new(dir), session);
        let mut removed = 0;
        for folder in &earlier {
            match std::fs::remove_dir_all(folder) {
                Ok(()) => removed += 1,
                Err(e) => native::log_markdown(
                    &crate::messages::watch_in_game::earlier_test_capture_not_removed(
                        folder.display(),
                        e,
                    ),
                ),
            }
        }
        if removed > 0 {
            native::log_markdown(
                &crate::messages::watch_in_game::earlier_test_captures_removed(
                    removed,
                    Path::new(dir).display(),
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_test_capture_removes_only_the_earlier_ones() {
        let root = crate::test_support::Scratch::new("test_capture_clear");
        for name in [
            "test_capture_20261216_100000",
            "test_capture_20261217_100000",
            "session_20261216_100000",
        ] {
            std::fs::create_dir_all(root.join(name).join("dodstudio_chain_01_b0")).unwrap();
        }
        clear_earlier(
            &[root.display().to_string()],
            "test_capture_20261217_100000",
        );
        assert!(!root.join("test_capture_20261216_100000").exists());
        assert!(root.join("test_capture_20261217_100000").exists());
        assert!(root.join("session_20261216_100000").exists());
        assert!(is_test_session("test_capture_20261217_100000"));
        assert!(!is_test_session("session_20261217_100000"));
    }
}
