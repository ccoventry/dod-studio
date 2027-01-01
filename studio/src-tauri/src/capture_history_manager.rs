//! Capture history (#439): what is still on disk for the takes a highlight was
//! captured into. The project's take record keeps when and how a take was
//! captured; this answers the two things only the disk knows, whether the take
//! folder is still there and what its renders came to (#438), so the history
//! list can mark a take gone while its line stays. A take Studio deleted
//! answers from the record it kept (#1527): a clip rendered and cleaned up
//! while its project wasn't open joins it with its video once it opens.

use crate::render_manager::{HistoryEntry, clip_history_for};
use crate::settings_manager::SettingsManager;
use lock_recover::lock_or_recover;
use native::hlcr::render_locate::{RecordedVideo, locate_videos};
use native::log_markdown;
use native::sys::cloud_file::CloudCheck;
use serde::Serialize;
use std::path::Path;
use std::time::Instant;
use tauri::{AppHandle, Manager};

/// One take folder's state on disk.
#[derive(Serialize)]
pub struct TakeCaptureState {
    /// The take folder is there.
    exists: bool,
    /// Its renders, oldest first. Of a take that is gone, those in the record
    /// Studio kept of it; empty when it kept none.
    renders: Vec<HistoryEntry>,
}

fn state_of(take_folder: &str, cloud: &mut CloudCheck) -> TakeCaptureState {
    let exists = !take_folder.is_empty() && Path::new(take_folder).is_dir();
    TakeCaptureState {
        exists,
        renders: clip_history_for(take_folder, cloud),
    }
}

/// One state per folder, in order. Off the main thread: a take on a sleeping
/// network or cloud drive can take seconds to answer (#789).
#[tauri::command(async)]
pub fn take_capture_states(take_folders: Vec<String>) -> Vec<TakeCaptureState> {
    let mut cloud = CloudCheck::new();
    take_folders
        .iter()
        .map(|f| state_of(f, &mut cloud))
        .collect()
}

/// Where each rendered video the project recorded is now (#1264), in order:
/// its own path while it is there, else the first file of that name that is it
/// in the render export folders (a video the user moved), else `None` (missing).
/// Off the main thread, like `take_capture_states`: a moved video means a
/// walk of the export folders, which can sit on a slow drive.
#[tauri::command(async)]
pub fn locate_rendered_videos(app: AppHandle, videos: Vec<RecordedVideo>) -> Vec<Option<String>> {
    let export_dirs = {
        let settings = app.state::<SettingsManager>();
        let s = lock_or_recover(&settings.inner);
        s.render_export_dirs.clone()
    };
    let started = Instant::now();
    let located = locate_videos(&videos, &export_dirs);
    let moved = located
        .iter()
        .zip(&videos)
        .filter(|(found, v)| found.as_deref().is_some_and(|f| f != Path::new(&v.path)))
        .count();
    let missing = located.iter().filter(|found| found.is_none()).count();
    // Only a lookup that had to search is worth a line: one per opened list
    // whose videos are all in place would bury the log.
    if moved + missing > 0 {
        log_markdown(&crate::messages::render::videos_located(
            videos.len(),
            moved,
            missing,
            started.elapsed().as_millis(),
        ));
    }
    located
        .into_iter()
        .map(|found| found.map(|p| p.display().to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_or_unrecorded_folder_is_gone_with_no_renders() {
        let gone = state_of("C:/made-up/session/chain_00_b0", &mut CloudCheck::new());
        assert!(!gone.exists && gone.renders.is_empty());
        assert!(!state_of("", &mut CloudCheck::new()).exists);
    }

    #[test]
    fn a_folder_that_is_there_exists_even_without_history() {
        let dir = std::env::temp_dir().join("dod_capture_history_state_test");
        std::fs::create_dir_all(&dir).unwrap();
        let state = state_of(&dir.to_string_lossy(), &mut CloudCheck::new());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(state.exists && state.renders.is_empty());
    }

    /// Studio keeps its record in app data, under the session folder's name.
    #[test]
    fn a_take_studio_deleted_keeps_its_renders() {
        use native::hlcr::take_meta::SessionMeta;
        use native::hlcr::take_record;
        let session = format!("dstest_gone_take_{}", std::process::id());
        let block = Path::new("C:/made-up").join(&session).join("chain_00_b0");
        let mut meta = SessionMeta::new(session.as_str(), 120);
        meta.renders = serde_json::from_value(serde_json::json!([{
            "started_unix_ms": 5,
            "stream": "all",
            "codec": "prores",
            "fps": 120,
            "outcome": "finished",
            "output_path": "E:/made-up/ace.mov",
        }]))
        .unwrap();
        take_record::keep(&block, &meta).unwrap();
        let state = state_of(&block.to_string_lossy(), &mut CloudCheck::new());
        let records = take_record::store_folder().unwrap().join(session);
        let _ = std::fs::remove_dir_all(records);
        assert!(!state.exists);
        assert_eq!(state.renders.len(), 1);
    }

    /// A Destination's own file is that of a take captured there by hand. An
    /// older build saved that take's renders with no name to tell them by.
    #[test]
    fn a_clip_with_no_file_of_its_own_has_none_of_the_destinations_renders() {
        use native::hlcr::take_meta::{self, SessionMeta};
        let destination = crate::test_support::Scratch::new("history_no_own_file");
        let block = destination.path().join("session_1").join("chain_00_b0");
        std::fs::create_dir_all(block.join("take0000")).unwrap();
        let mut meta = SessionMeta::new("", 0);
        meta.renders = serde_json::from_value(serde_json::json!([{
            "started_unix_ms": 5,
            "stream": "all",
            "codec": "prores",
            "fps": 120,
            "outcome": "finished",
            "output_path": "E:/made-up/ace.mov",
        }]))
        .unwrap();
        take_meta::write(destination.path(), &meta).unwrap();
        let state = state_of(&block.to_string_lossy(), &mut CloudCheck::new());
        assert!(state.exists && state.renders.is_empty());
    }

    /// A project knows a clip by its block folder, and the game puts the
    /// frames in a `take0000` below it: those date the clip, so another
    /// take's render in its file isn't taken for its own (#2365).
    #[test]
    fn a_clips_takes_tell_which_renders_in_its_file_can_be_its_own() {
        use native::hlcr::take_meta::{self, SessionMeta};
        use std::time::{Duration, UNIX_EPOCH};
        let scratch = crate::test_support::Scratch::new("history_block_takes");
        let block = scratch.path().join("session_1").join("chain_00_b0");
        let capture = |take: &str, at: u64| {
            let stream = block.join(take).join("all");
            std::fs::create_dir_all(&stream).unwrap();
            let frame = std::fs::File::create(stream.join("00000.bmp")).unwrap();
            frame
                .set_modified(UNIX_EPOCH + Duration::from_millis(at))
                .unwrap();
        };
        capture("take0000", 50_000);
        let mut meta = SessionMeta::new("session_1", 120);
        meta.renders = serde_json::from_value(serde_json::json!([4, 50_000, 90_000].map(
            |at| serde_json::json!({
                "started_unix_ms": at + 1,
                "stream": "all",
                "codec": "prores",
                "fps": 120,
                "outcome": "finished",
                "output_path": "E:/made-up/ace.mov",
                "take_recorded_unix_ms": at,
            })
        )))
        .unwrap();
        take_meta::write(&block, &meta).unwrap();
        let may_be_its = || -> Vec<bool> {
            let state = state_of(&block.to_string_lossy(), &mut CloudCheck::new());
            let sent = serde_json::to_value(&state).unwrap();
            let renders = sent["renders"].as_array().unwrap();
            renders
                .iter()
                .map(|render| render["may_be_its_render"].as_bool().unwrap())
                .collect()
        };
        assert_eq!(may_be_its(), [false, true, false]);
        capture("take0001", 90_000);
        assert_eq!(may_be_its(), [false, true, true]);
    }
}
