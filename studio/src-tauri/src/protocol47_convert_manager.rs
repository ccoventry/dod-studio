//! Converting protocol-47 demos in place from the Demo Auditor's Repair tab
//! (#1553), and its Undo. The work is `native::patch::protocol47_files`; this
//! is the IPC around it: progress events, one job at a time, Cancel, putting
//! right a step an earlier run left cut short, the activity log, and the
//! review library's marks following each demo to its new key.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Instant;

use native::patch::protocol47_files::{
    self as files, Outcome, Pick, Places, Step, UndoWhich, UndoableBatch, find, record,
};
use native::utils::duration_text::duration_text;
use tauri::{AppHandle, Emitter, Manager};

use crate::messages::protocol47_convert as msg;

/// Progress events at most this often (~30 fps), per the event-loop rule.
const PROGRESS_EVERY_MS: u32 = 33;

#[derive(Default)]
pub struct Protocol47ConvertManager {
    /// The running search's cancel flag.
    scan_cancel: Arc<AtomicBool>,
    /// The running Convert's or Undo's cancel flag, checked between demos.
    run_cancel: Arc<AtomicBool>,
    /// A Convert, an Undo or a recovery is running: another is refused,
    /// since two would move the same files.
    busy: Arc<AtomicBool>,
}

/// Holds [`Protocol47ConvertManager::busy`] for one job.
struct Busy(Arc<AtomicBool>);

impl Busy {
    fn claim(flag: &Arc<AtomicBool>) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| Self(Arc::clone(flag)))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn record_dir() -> PathBuf {
    native::shared::paths::get_appdata_dir().join(record::RECORD_FOLDER)
}

/// Runs `f` with the record folder, the analyzer cache and the audit keys.
fn with_places<T>(f: impl FnOnce(Places<'_>) -> T) -> T {
    let (records, analyzer, keys) = (
        record_dir(),
        native::analyzer_cache_root(),
        crate::audit_manager::key_cache_file(),
    );
    f(Places {
        record_dir: &records,
        analyzer_root: &analyzer,
        audit_keys: &keys,
    })
}

/// A progress callback that emits `event` at most every
/// [`PROGRESS_EVERY_MS`], and always for a new step and the last demo.
fn progress_events<'a>(
    app: &'a AppHandle,
    event: &'a str,
    started: Instant,
) -> impl FnMut(Step, usize, usize, &Path) + 'a {
    let last = AtomicU32::new(0);
    let mut last_step = None;
    move |step, done, total, demo| {
        let now = started.elapsed().as_millis() as u32;
        if last_step == Some(step)
            && done < total
            && now.saturating_sub(last.load(Ordering::Relaxed)) < PROGRESS_EVERY_MS
        {
            return;
        }
        last_step = Some(step);
        last.store(now, Ordering::Relaxed);
        let _ = app.emit(
            event,
            serde_json::json!({
                "step": step,
                "done": done,
                "total": total,
                "demo": demo.file_name().map(|n| n.to_string_lossy().to_string()),
            }),
        );
    }
}

/// Finishes or rolls back what an earlier run left cut short, when no job
/// runs; a running one owns the records, and the next Find catches up.
fn put_right_if_idle(busy: &Arc<AtomicBool>) {
    if let Some(_busy) = Busy::claim(busy) {
        files::put_right(&record_dir());
    }
}

/// At start-up, off the main thread: a convert or Undo the last run left
/// cut short is put right before anything lists the demos (#1553).
pub fn put_right_at_start(app: &AppHandle) {
    let busy = Arc::clone(&app.state::<Protocol47ConvertManager>().busy);
    std::thread::spawn(move || put_right_if_idle(&busy));
}

/// Lists the protocol-47 demos in `folder` (and its subfolders when
/// `recursive`) and the converted ones Undo can put back, emitting
/// `p47_scan_progress` as it reads them.
#[tauri::command]
pub async fn find_protocol47_demos_cmd(
    app_handle: AppHandle,
    state: tauri::State<'_, Protocol47ConvertManager>,
    folder: String,
    recursive: bool,
) -> Result<find::Listing, String> {
    let cancel = Arc::clone(&state.scan_cancel);
    let busy = Arc::clone(&state.busy);
    cancel.store(false, Ordering::SeqCst);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let folder = PathBuf::from(&folder);
        if !folder.is_dir() {
            return Err(msg::not_a_folder(folder.display()));
        }
        let started = Instant::now();
        native::log_markdown(&msg::scan_started(folder.display(), recursive));
        put_right_if_idle(&busy);
        let mut progress = progress_events(&app_handle, "p47_scan_progress", started);
        let (records, keys) = (record_dir(), crate::audit_manager::key_cache_file());
        let listing = find::find_old_demos(
            find::Search {
                folder: &folder,
                recursive,
                record_dir: &records,
                audit_keys: &keys,
            },
            &cancel,
            &mut progress,
        );
        for part in &listing.removed_parts {
            native::log_markdown(&native::messages::protocol47::part_file_removed(
                part.display(),
            ));
        }
        native::log_markdown(&msg::scan_ended(
            listing.old.len(),
            listing.old.iter().filter(|d| d.twin.is_some()).count(),
            listing.converted.len(),
            &duration_text(started.elapsed().as_secs_f64()),
            cancel.load(Ordering::Relaxed),
        ));
        Ok(listing)
    }))
    .await
}

#[tauri::command]
pub fn cancel_protocol47_scan(state: tauri::State<'_, Protocol47ConvertManager>) {
    state.scan_cancel.store(true, Ordering::SeqCst);
}

/// Stops the running Convert or Undo after the demo it is on.
#[tauri::command]
pub fn cancel_protocol47_run(state: tauri::State<'_, Protocol47ConvertManager>) {
    state.run_cancel.store(true, Ordering::SeqCst);
}

/// Converts each picked demo in place, emitting `p47_convert_progress`.
#[tauri::command]
pub async fn convert_protocol47_demos_cmd(
    app_handle: AppHandle,
    state: tauri::State<'_, Protocol47ConvertManager>,
    picks: Vec<Pick>,
) -> Result<Outcome, String> {
    let Some(busy) = Busy::claim(&state.busy) else {
        return Err(msg::BUSY.to_string());
    };
    let cancel = Arc::clone(&state.run_cancel);
    cancel.store(false, Ordering::SeqCst);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let _busy = busy;
        let started = Instant::now();
        native::log_markdown(&msg::convert_started(picks.len()));
        files::put_right(&record_dir());
        let mut progress = progress_events(&app_handle, "p47_convert_progress", started);
        let outcome = with_places(|places| {
            files::convert_all(&picks, places, now_unix_secs(), &cancel, &mut progress)
        })
        .map_err(|e| {
            let why = msg::record_not_started(record_dir().display(), &e);
            native::log_markdown(&why);
            why
        })?;
        carry_review_marks(&outcome);
        native::log_markdown(&msg::convert_ended(
            outcome.done.len(),
            outcome.done.iter().filter(|d| d.twin.is_some()).count(),
            outcome.skipped.len(),
            &duration_text(started.elapsed().as_secs_f64()),
            outcome.record.as_deref().map(Path::display),
            outcome.cancelled,
        ));
        Ok(outcome)
    }))
    .await
}

/// What an Undo puts back: the newest batch, or the demos named.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum UndoRequest {
    LastBatch,
    Demos { paths: Vec<PathBuf> },
}

/// Puts converted demos back, emitting `p47_convert_progress`.
#[tauri::command]
pub async fn undo_protocol47_convert_cmd(
    app_handle: AppHandle,
    state: tauri::State<'_, Protocol47ConvertManager>,
    request: UndoRequest,
) -> Result<Outcome, String> {
    let Some(busy) = Busy::claim(&state.busy) else {
        return Err(msg::BUSY.to_string());
    };
    let cancel = Arc::clone(&state.run_cancel);
    cancel.store(false, Ordering::SeqCst);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let _busy = busy;
        let started = Instant::now();
        let which = match request {
            UndoRequest::LastBatch => UndoWhich::LastBatch,
            UndoRequest::Demos { paths } => UndoWhich::Demos(paths),
        };
        native::log_markdown(&msg::undo_started(&which));
        let mut progress = progress_events(&app_handle, "p47_convert_progress", started);
        let outcome = with_places(|places| files::undo(&which, places, &cancel, &mut progress));
        carry_review_marks(&outcome);
        for leftover in &outcome.leftovers {
            native::log_markdown(&msg::undo_leftover(leftover.display()));
        }
        native::log_markdown(&msg::undo_ended(
            outcome.done.len(),
            outcome.skipped.len(),
            &duration_text(started.elapsed().as_secs_f64()),
            outcome.cancelled,
        ));
        Ok(outcome)
    }))
    .await
}

/// Stops offering Undo for the converted demos at `paths`; their files
/// stay as they are. Resolves how many were found.
#[tauri::command]
pub async fn forget_protocol47_convert_cmd(
    state: tauri::State<'_, Protocol47ConvertManager>,
    paths: Vec<PathBuf>,
) -> Result<usize, String> {
    let Some(busy) = Busy::claim(&state.busy) else {
        return Err(msg::BUSY.to_string());
    };
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let _busy = busy;
        let count = files::forget(&paths, &record_dir()).map_err(|e| {
            let why = msg::forget_failed(&e);
            native::log_markdown(&why);
            why
        })?;
        native::log_markdown(&msg::forgotten(count));
        Ok(count)
    }))
    .await
}

/// The batch "Undo Last Convert" would put back, if any.
#[tauri::command]
pub async fn protocol47_undoable_cmd() -> Result<Option<UndoableBatch>, String> {
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(|| {
        files::undoable(&record_dir())
    }))
    .await
}

/// The review library's marks of each demo a run changed follow it to its
/// new file key (the key it had before is its key in the other protocol).
fn carry_review_marks(outcome: &Outcome) {
    let pairs: Vec<(String, String)> = outcome
        .done
        .iter()
        .filter_map(|d| native::utils::demo_hasher::key_texts_both_protocols(&d.path))
        .collect();
    if let Err(e) = crate::review_library::carry_marks(&pairs) {
        native::log_markdown(&msg::review_marks_not_carried(&e));
    }
}

fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One job at a time: a second claim fails while the first is held, and
    /// succeeds once it is dropped (a Convert ending, even by an error).
    #[test]
    fn the_busy_flag_lets_one_job_run_at_a_time() {
        let flag = Arc::new(AtomicBool::new(false));
        let first = Busy::claim(&flag).unwrap();
        assert!(Busy::claim(&flag).is_none());
        drop(first);
        assert!(Busy::claim(&flag).is_some());
        assert!(!flag.load(Ordering::SeqCst));
    }
}
