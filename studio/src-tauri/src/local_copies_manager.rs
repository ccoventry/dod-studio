//! Copies on this PC of demos that are on Google Drive (#1993): the IPC
//! around `native::local_copies`, which finds the demos and copies them.
//! `studio/src/local_copies.js` asks the user and points the project's rows
//! at the copies.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use native::local_copies::{self, CopyProgress, CopyReport, CopyRequest, CopyRoom, DriveDemo};
use native::moved_demos::KnownDemo;
use tauri::{AppHandle, Emitter};

/// The least time between two progress events (CLAUDE.md's ~33 ms).
const PROGRESS_EVERY: Duration = Duration::from_millis(33);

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
/// ([`CopyProgress`]) at most every [`PROGRESS_EVERY`], and at once when the
/// demo or the step changes. `taken` are the files the project's rows use.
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
        let mut send = throttled(|p| {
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

/// Calls `send` with each progress, at most every [`PROGRESS_EVERY`] while it
/// is about one demo's one step.
fn throttled(mut send: impl FnMut(&CopyProgress)) -> impl FnMut(&CopyProgress) {
    let mut last: Option<(Instant, usize, local_copies::CopyStep)> = None;
    move |p: &CopyProgress| {
        let same_step = |&(at, demo, step): &(Instant, usize, local_copies::CopyStep)| {
            demo == p.demo && step == p.step && at.elapsed() < PROGRESS_EVERY
        };
        let finished = p.done_bytes == p.total_bytes;
        if !finished && last.as_ref().is_some_and(same_step) {
            return;
        }
        last = Some((Instant::now(), p.demo, p.step));
        send(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use local_copies::CopyStep;

    #[test]
    fn a_new_demo_a_new_step_and_the_end_are_sent_at_once() {
        let mut sent = Vec::new();
        let at = |step, demo, done_bytes| CopyProgress {
            step,
            file: "a.dem".into(),
            demo,
            demos: 2,
            done_bytes,
            total_bytes: 100,
        };
        let mut send = throttled(|p| sent.push((p.step, p.demo, p.done_bytes)));
        for p in [
            at(CopyStep::Comparing, 1, 0),
            at(CopyStep::Copying, 1, 0),
            at(CopyStep::Copying, 1, 10),
            at(CopyStep::Copying, 2, 50),
            at(CopyStep::Copying, 2, 100),
        ] {
            send(&p);
        }
        drop(send);
        assert_eq!(
            sent,
            [
                (CopyStep::Comparing, 1, 0),
                (CopyStep::Copying, 1, 0),
                (CopyStep::Copying, 2, 50),
                (CopyStep::Copying, 2, 100),
            ]
        );
    }
}
