//! The project session commands (#1174). File I/O for paths the user picked
//! happens here in Rust (std::fs), same as the settings commands. Tauri's fs
//! plugin was dropped: its default scope covers only the app's own
//! config/data dirs, so it could never reach a path a save/open dialog
//! returns.

use crate::changed_demos;
use crate::file_replace;
use crate::messages;
use crate::scan_manager;
use native::moved_demos::{
    self, FileMatch, KnownDemo, LocateProgress, LocateRequest, MissingDemo, MovedFile,
    RelocatedDemo,
};
use native::sys::file_presence::FilePresence;

#[tauri::command]
pub async fn save_project_session(path: String, contents: String) -> Result<(), String> {
    messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        file_replace::replace_file(std::path::Path::new(&path), &contents)
    }))
    .await
}

/// `Documents\dod-studio\projects`, made if it's missing: where Save and
/// Load Project start (#354), so project files don't land wherever the last
/// file dialog happened to be.
#[tauri::command]
pub async fn default_projects_dir() -> Result<String, String> {
    messages::flatten_spawn_blocking(tokio::task::spawn_blocking(|| {
        let dir = dirs::document_dir()
            .ok_or_else(|| messages::NO_DOCUMENTS_FOLDER.to_string())?
            .join("dod-studio")
            .join("projects");
        std::fs::create_dir_all(&dir)
            .map_err(|e| messages::failed_to_write_file(&dir.to_string_lossy(), e))?;
        Ok(dir.to_string_lossy().to_string())
    }))
    .await
}

/// Which of `demos` are missing, and where each one moved, if a file with the
/// same key turns up in `search_dirs` (#21). `taken` are the files the queue's
/// rows use, never offered; `moved` is a demo just located by hand, whose
/// folder's others are looked for at the same place first (#1964). Emits
/// `missing_demos_search` once, `{ id, missing }`, when the search for them
/// starts (#958), and `missing_demos_same_place`, `{ id, done, total }`, at
/// most every ~33 ms and on the last demo while it looks at the same place.
/// `id` is the caller's `search_id`: two searches can run at once.
#[tauri::command]
pub async fn locate_missing_demos(
    app_handle: tauri::AppHandle,
    demos: Vec<KnownDemo>,
    search_dirs: Vec<std::path::PathBuf>,
    taken: Vec<String>,
    moved: Option<MovedFile>,
    search_id: u32,
) -> Result<Vec<MissingDemo>, String> {
    messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        use tauri::Emitter;
        let request = LocateRequest {
            demos,
            search_dirs,
            taken,
            moved,
        };
        let started = std::time::Instant::now();
        let last_emit = std::sync::atomic::AtomicU32::new(u32::MAX);
        Ok(moved_demos::locate_missing_demos(
            &request,
            &mut |progress| match progress {
                LocateProgress::Searching { missing } => {
                    let _ = app_handle.emit(
                        "missing_demos_search",
                        serde_json::json!({ "id": search_id, "missing": missing }),
                    );
                }
                LocateProgress::SamePlace { done, total } => {
                    let now_ms = started.elapsed().as_millis().min(u32::MAX as u128 - 1) as u32;
                    if scan_manager::count_progress_due(&last_emit, now_ms, done, total) {
                        let _ = app_handle.emit(
                            "missing_demos_same_place",
                            serde_json::json!({ "id": search_id, "done": done, "total": total }),
                        );
                    }
                }
            },
        ))
    }))
    .await
}

/// Whether each file is the demo with the key beside it: one `same`,
/// `different` or `unreadable` per file. Reads the first 64 KB of each.
#[tauri::command]
pub async fn match_demo_files(files: Vec<KnownDemo>) -> Result<Vec<FileMatch>, String> {
    messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        Ok(moved_demos::match_files(&files))
    }))
    .await
}

/// Moves the analyzer cache entries of demos the queue now reads from another
/// file of the same recording (#1973), so the match grouping places them
/// without a parse. Resolves how many have an entry at their new path; the
/// line in the activity log is native's.
#[tauri::command]
pub async fn follow_relocated_demos(demos: Vec<RelocatedDemo>) -> Result<usize, String> {
    messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        Ok(moved_demos::follow_cache_entries(&demos))
    }))
    .await
}

/// Which demos are no longer the file they were scanned from (#21). Emits
/// `changed_demos_progress` ({ done, total }, at most every ~33 ms and on
/// the last demo) for Start Capture's line (#953).
///
/// `unreadable_too` is for a caller that acts on a demo being unchanged
/// (#1963): the answer then also lists the demos that are missing, can't be
/// read or have no key to compare, and no progress is sent.
#[tauri::command]
pub async fn changed_demos(
    app_handle: tauri::AppHandle,
    demos: Vec<KnownDemo>,
    unreadable_too: Option<bool>,
) -> Result<Vec<String>, String> {
    messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        use tauri::Emitter;
        if unreadable_too == Some(true) {
            return Ok(changed_demos::demos_not_as_scanned(&demos));
        }
        let started = std::time::Instant::now();
        let last_emit = std::sync::atomic::AtomicU32::new(u32::MAX);
        Ok(changed_demos::changed_demos_with_progress(
            &demos,
            |done, total| {
                let now_ms = started.elapsed().as_millis().min(u32::MAX as u128 - 1) as u32;
                if scan_manager::count_progress_due(&last_emit, now_ms, done, total) {
                    let _ = app_handle.emit(
                        "changed_demos_progress",
                        serde_json::json!({ "done": done, "total": total }),
                    );
                }
            },
        ))
    }))
    .await
}

#[tauri::command]
pub async fn load_project_session(path: String) -> Result<String, String> {
    messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        std::fs::read_to_string(&path).map_err(|e| messages::failed_to_read_file(&path, e))
    }))
    .await
}

/// One `true` per path that is a file that's there: File → Open Recent dims
/// the rest (#935). Off the main thread, since a path on a sleeping network
/// or cloud drive can take seconds to answer (#789); a drive that is gone is
/// asked once, not once per file.
#[tauri::command]
pub async fn files_exist(paths: Vec<String>) -> Result<Vec<bool>, String> {
    messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let mut presence = FilePresence::new();
        Ok(paths
            .iter()
            .map(|p| presence.is_file(std::path::Path::new(p)))
            .collect())
    }))
    .await
}
