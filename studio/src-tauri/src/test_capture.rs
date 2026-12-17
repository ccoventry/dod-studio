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

/// The event a batch's checked takes go out as: a test's own (the OBS
/// capture test's, #646, or a Test Capture's), or `capture_takes_verified`
/// for a real batch.
pub fn takes_event(session_id: Option<&str>) -> &'static str {
    let session_id = session_id.unwrap_or("");
    if crate::obs_test_manager::is_test_session(session_id) {
        "obs_test_takes_verified"
    } else if is_test_session(session_id) {
        TAKES_EVENT
    } else {
        "capture_takes_verified"
    }
}

/// Whether a batch's takes are rendered as they land: Render While
/// Capturing is on and the batch is not AGR (#861), and not a Test Capture.
pub fn renders_takes(
    app: &tauri::AppHandle,
    config: &native::patch::PatcherConfig,
    session_id: &str,
) -> bool {
    renders_while_capturing(
        crate::capture_room_manager::enabled(app)
            && config.capture_mode != native::patch::CaptureMode::Agr,
        session_id,
    )
}

/// Whether a batch renders its takes as they land (Render While Capturing,
/// #861): `setting_on` for a real batch, never for a Test Capture, whose
/// take is the test's to look at and must not be rendered or deleted.
pub fn renders_while_capturing(setting_on: bool, session_id: &str) -> bool {
    setting_on && !is_test_session(session_id)
}

/// Before any capture batch records: a Test Capture removes the earlier
/// ones' folders, off the async runtime's threads (a take can be hundreds of
/// files on a slow drive); any other batch leaves them.
pub async fn before_batch(capture_dirs: &[String], session: &str) {
    if !is_test_session(session) {
        return;
    }
    let dirs = capture_dirs.to_vec();
    let session = session.to_string();
    // A panic in the clean-up leaves the folders; the batch still records.
    let _ = tokio::task::spawn_blocking(move || clear_earlier(&dirs, &session)).await;
}

/// Removes the Test Capture folders an earlier Test Capture left in each of
/// `capture_dirs`, keeping `session`'s, before a new one records. Only
/// folders named as a Test Capture's are touched (`is_test_capture_session`).
fn clear_earlier(capture_dirs: &[String], session: &str) {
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

    #[test]
    fn a_test_captures_take_is_never_rendered_while_capturing() {
        assert!(!renders_while_capturing(
            true,
            "test_capture_20261217_100000"
        ));
        assert!(renders_while_capturing(true, "session_20261217_100000"));
        assert!(!renders_while_capturing(false, "session_20261217_100000"));
    }

    #[test]
    fn a_real_batch_leaves_the_test_captures_alone() {
        let root = crate::test_support::Scratch::new("test_capture_real_batch");
        std::fs::create_dir_all(root.join("test_capture_20261216_100000")).unwrap();
        tauri::async_runtime::block_on(before_batch(
            &[root.display().to_string()],
            "session_20261217_100000",
        ));
        assert!(root.join("test_capture_20261216_100000").exists());
    }

    /// A test batch's takes go out as that test's own event, so they never
    /// mark a highlight captured or fill Last Batch (#646, #2113).
    #[test]
    fn a_test_batchs_takes_go_out_as_its_own_event() {
        assert_eq!(
            takes_event(Some("session_20261217_100000")),
            "capture_takes_verified"
        );
        assert_eq!(takes_event(None), "capture_takes_verified");
        assert_eq!(
            takes_event(Some("obs_test_20261217_100000_120fps")),
            "obs_test_takes_verified"
        );
        assert_eq!(
            takes_event(Some("test_capture_20261217_100000")),
            "test_capture_takes_verified"
        );
    }
}
