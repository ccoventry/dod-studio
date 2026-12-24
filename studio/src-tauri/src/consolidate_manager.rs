//! The Demo Auditor's Consolidate (#872): Tauri commands over
//! `native::demo_consolidate`. Every command runs off the main thread; a
//! move between drives copies 100+ GB, with byte progress and Cancel.

use crate::messages::consolidate as msg;
use native::demo_consolidate::{self, Outcome, Places, Plan, Progress, Request, UndoableBatch};
use native::patch::protocol47_files::record::RECORD_FOLDER;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Instant;
use tauri::{AppHandle, Emitter};

#[derive(Default)]
pub struct ConsolidateManager {
    cancel: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
}

fn log_dir() -> PathBuf {
    native::shared::paths::get_appdata_dir().join(demo_consolidate::LOG_FOLDER)
}

/// The protocol-47 convert records a converted demo's move updates (#1553).
fn convert_records() -> PathBuf {
    native::shared::paths::get_appdata_dir().join(RECORD_FOLDER)
}

/// Runs `job` with Studio's own folders, and writes how it ended and
/// how long it took to the activity log.
fn logged(
    what: &str,
    job: impl FnOnce(Places<'_>) -> Result<Outcome, String>,
) -> Result<Outcome, String> {
    let started = Instant::now();
    let (logs, records) = (log_dir(), convert_records());
    let result = job(Places {
        log_dir: &logs,
        convert_records: &records,
    });
    for line in msg::end_logs(what, &result, started.elapsed().as_secs_f64()) {
        native::log_markdown(&line);
    }
    result
}

/// `consolidate_progress`, at most every ~33 ms (CLAUDE.md), plus the last
/// report of each step so the bar ends full.
fn emitter(app_handle: AppHandle) -> impl FnMut(&Progress) {
    let started = Instant::now();
    let last_emit = AtomicU32::new(u32::MAX);
    move |p: &Progress| {
        let now_ms = started.elapsed().as_millis().min(u32::MAX as u128 - 1) as u32;
        let step_done = p.files_done == p.files_total;
        if step_done || crate::scan_manager::progress_emit_due(&last_emit, now_ms) {
            let _ = app_handle.emit("consolidate_progress", p.clone());
        }
    }
}

/// Runs `job` with the cancel token cleared, refusing a second job while
/// one runs.
async fn exclusive<T: Send + 'static>(
    state: &ConsolidateManager,
    job: impl FnOnce(&AtomicBool) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    if state.running.swap(true, Ordering::SeqCst) {
        return Err(crate::messages::CONSOLIDATE_ALREADY_RUNNING.to_string());
    }
    state.cancel.store(false, Ordering::SeqCst);
    let cancel = Arc::clone(&state.cancel);
    let result =
        crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || job(&cancel)))
            .await;
    state.running.store(false, Ordering::SeqCst);
    result
}

/// The request without any demo inside a zip (#929), moved or recycled, or
/// any copy checked against one: a zip is never changed, and its shown name
/// (`<zip> › <entry>`) is no file to move. The frontend already leaves them
/// out (`audit_consolidate.js`); this keeps a stale or hand-made request
/// from reaching the disk with one.
fn without_zip_entries(mut request: Request) -> Request {
    let in_zip = |p: &str| p.contains(hl_demo_auditor::archive::SEPARATOR);
    request.keep.retain(|d| !in_zip(&d.path));
    request
        .recycle
        .retain(|d| !in_zip(&d.path) && !in_zip(&d.keep));
    request
}

/// What Consolidate would do, for the preview. Reads the disk only.
#[tauri::command]
pub async fn consolidate_plan(request: Request) -> Result<Plan, String> {
    let request = without_zip_entries(request);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        demo_consolidate::plan_on_disk(&request, &convert_records())
    }))
    .await
}

/// Moves the demos and recycles the copies, logging the moves for Undo.
#[tauri::command]
pub async fn consolidate_run(
    app_handle: AppHandle,
    state: tauri::State<'_, ConsolidateManager>,
    request: Request,
) -> Result<Outcome, String> {
    let request = without_zip_entries(request);
    exclusive(state.inner(), move |cancel| {
        let mut emit = emitter(app_handle);
        native::log_markdown(&msg::start_log(&request));
        logged(msg::MOVED, |places| {
            demo_consolidate::run(&request, places, cancel, &mut emit)
        })
    })
    .await
}

/// Puts the newest batch's demos back where they were.
#[tauri::command]
pub async fn consolidate_undo(
    app_handle: AppHandle,
    state: tauri::State<'_, ConsolidateManager>,
) -> Result<Outcome, String> {
    exclusive(state.inner(), move |cancel| {
        let mut emit = emitter(app_handle);
        native::log_markdown(msg::UNDO_START_LOG);
        logged(msg::PUT_BACK, |places| {
            demo_consolidate::undo_last(places, cancel, &mut emit)
        })
    })
    .await
}

/// The batch Undo would put back, if any. It reads every log.
#[tauri::command]
pub async fn consolidate_undoable() -> Result<Option<UndoableBatch>, String> {
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        demo_consolidate::undoable(&log_dir())
    }))
    .await
}

#[tauri::command]
pub fn consolidate_cancel(state: tauri::State<'_, ConsolidateManager>) {
    state.cancel.store(true, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;
    use native::demo_consolidate::AuditedDemo;

    fn demo(path: &str, keep: &str) -> AuditedDemo {
        AuditedDemo {
            path: path.to_string(),
            size: 1,
            game_folder: false,
            keep: keep.to_string(),
        }
    }

    #[test]
    fn a_demo_inside_a_zip_never_reaches_the_move_or_the_recycle() {
        let zipped = format!("D:/old.zip{}m.dem", hl_demo_auditor::archive::SEPARATOR);
        let request = without_zip_entries(Request {
            keep: vec![demo(&zipped, ""), demo("E:/m.dem", "")],
            recycle: vec![
                demo("F:/m.dem", &zipped),
                demo("G:/m.dem", "E:/m.dem"),
                demo(&zipped, "E:/m.dem"),
            ],
            ..Request::default()
        });
        assert_eq!(request.keep, vec![demo("E:/m.dem", "")]);
        assert_eq!(request.recycle, vec![demo("G:/m.dem", "E:/m.dem")]);
    }
}
