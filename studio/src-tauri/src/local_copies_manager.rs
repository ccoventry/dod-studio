//! Copies on this PC of demos that are on Google Drive (#1993): the IPC
//! around `native::local_copies`, which finds the demos and copies them.
//! `studio/src/local_copies.js` asks the user and points the project's rows
//! at the copies.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use native::local_copies::{self, CopyProgress, CopyReport, CopyRequest, CopyRoom, DriveDemo};
use native::moved_demos::KnownDemo;
use tauri::{AppHandle, Emitter};

use crate::copy_throttle::{Moment, throttled};

#[derive(Default)]
pub struct LocalCopiesManager {
    cancel: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
}

/// Which of `paths` are on Google Drive's streaming drive, with their sizes.
/// Reads no demo.
#[tauri::command]
pub async fn demos_on_google_drive(paths: Vec<String>) -> Result<Vec<DriveDemo>, String> {
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        local_copies::demos_on_google_drive(&paths)
    }))
    .await
}

/// Whether `folder` can take copies of the demos at `paths`. `taken` are the
/// files the project's rows use. Reads no demo.
#[tauri::command]
pub async fn local_copy_room(
    folder: String,
    paths: Vec<String>,
    taken: Vec<String>,
) -> Result<CopyRoom, String> {
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        local_copies::copy_room(&PathBuf::from(folder), &paths, &taken)
    }))
    .await
}

/// Copies `demos` to `folder`, emitting `local_copy_progress`
/// ([`CopyProgress`], [`throttled`]). `taken` are the files the project's rows use.
/// [`cancel_local_copies`] stops it; the demos finished by then stay. `Err`
/// only when a copy job already runs: a demo that fails is in the report.
#[tauri::command]
pub async fn start_local_copies(
    app_handle: AppHandle,
    state: tauri::State<'_, LocalCopiesManager>,
    folder: String,
    demos: Vec<KnownDemo>,
    taken: Vec<String>,
) -> Result<CopyReport, String> {
    if state.running.swap(true, Ordering::SeqCst) {
        let why = crate::messages::LOCAL_COPIES_ALREADY_RUNNING.to_string();
        native::log_markdown(&native::messages::local_copies::copy_failed(&why));
        return Err(why);
    }
    let running = Arc::clone(&state.running);
    let cancel = Arc::clone(&state.cancel);
    cancel.store(false, Ordering::SeqCst);
    let request = CopyRequest {
        demos,
        folder: PathBuf::from(folder),
        taken,
    };
    let report = crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        let moment = |p: &CopyProgress| Moment {
            demo: p.demo,
            step: p.step,
            finished: p.done_bytes == p.total_bytes,
        };
        let mut send = throttled(moment, |p| {
            let _ = app_handle.emit("local_copy_progress", p);
        });
        local_copies::copy_demos(&request, &cancel, &mut send)
    }))
    .await;
    running.store(false, Ordering::SeqCst);
    report
}

/// Stops the running copy job at its next chunk.
#[tauri::command]
pub fn cancel_local_copies(state: tauri::State<'_, LocalCopiesManager>) {
    state.cancel.store(true, Ordering::SeqCst);
}
