//! Capture history (#439): what is still on disk for the takes a highlight was
//! captured into. The project's take record keeps when and how a take was
//! captured; this answers the two things only the disk knows, whether the take
//! folder is still there and what its renders came to (#438), so the history
//! list can mark a take gone while its line stays.

use crate::render_manager::{HistoryEntry, history_for};
use crate::settings_manager::SettingsManager;
use lock_recover::lock_or_recover;
use native::hlcr::render_locate::{RecordedVideo, locate_videos};
use native::hlcr::take_delete::size_on_disk;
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
    /// Its renders, oldest first; empty when the folder is gone.
    renders: Vec<HistoryEntry>,
}

fn state_of(take_folder: &str, cloud: &mut CloudCheck) -> TakeCaptureState {
    if take_folder.is_empty() || !Path::new(take_folder).is_dir() {
        return TakeCaptureState {
            exists: false,
            renders: Vec::new(),
        };
    }
    TakeCaptureState {
        exists: true,
        renders: history_for(take_folder, cloud),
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

/// What each take folder takes up on disk, in order; `None` for one that isn't
/// there. Asked for a clip's older takes only while it is open: a take of
/// thousands of frames is a walk of them all.
#[tauri::command]
pub async fn take_folder_sizes(take_folders: Vec<String>) -> Result<Vec<Option<u64>>, String> {
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        take_folders.iter().map(|f| size_of(f)).collect()
    }))
    .await
}

fn size_of(take_folder: &str) -> Option<u64> {
    let folder = Path::new(take_folder);
    (!take_folder.is_empty() && folder.is_dir()).then(|| size_on_disk(folder))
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
        std::fs::write(dir.join("frame.bmp"), [0; 7]).unwrap();
        let state = state_of(&dir.to_string_lossy(), &mut CloudCheck::new());
        let size = size_of(&dir.to_string_lossy());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(state.exists && state.renders.is_empty());
        assert_eq!(size, Some(7));
        assert_eq!(size_of(&dir.to_string_lossy()), None);
        assert_eq!(size_of(""), None);
    }
}
