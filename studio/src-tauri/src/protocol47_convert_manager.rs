//! Converting protocol-47 demos in place from the Demo Auditor's Repair tab
//! (#1553), and its Undo. The work is `native::patch::protocol47_files`; this
//! is the IPC around it: progress events, one job at a time (in this Studio
//! by the busy flag, across Studios by the record lock), Cancel, putting
//! right a step an earlier run left cut short and saying so, the activity
//! log, and the review library's marks following each demo to its new key.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use lock_recover::lock_or_recover;
use native::patch::protocol47_files::{
    self as files, Outcome, Pick, Places, Step, UndoWhich, UndoableBatch, find,
    lock::{self, RecordLock},
    record::{self, EntryRef},
    recover,
};
use native::utils::duration_text::duration_text;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::auditor_capture::refuse_while_capturing;
use crate::messages::protocol47_convert as msg;

/// Progress events at most this often (~30 fps), per the event-loop rule.
const PROGRESS_EVERY_MS: u32 = 33;

/// The event that says a recovery has a summary to show
/// ([`take_protocol47_recovery_cmd`]).
const RECOVERED_EVENT: &str = "p47_recovered";

#[derive(Default)]
pub struct Protocol47ConvertManager {
    /// The running search's cancel flag.
    scan_cancel: Arc<AtomicBool>,
    /// The running Convert's or Undo's cancel flag, checked between demos.
    run_cancel: Arc<AtomicBool>,
    /// A Convert, an Undo, a Forget or a recovery is running: another is
    /// refused, since two would move the same files.
    busy: Arc<AtomicBool>,
    /// The job holding `busy` is a recovery (start-up's or Find's), so a
    /// Convert asked meanwhile says it is finishing an earlier one.
    recovering: Arc<AtomicBool>,
    /// The last recovery's summary, until the page takes it: the start-up
    /// one ends before the page listens.
    last_recovery: Arc<Mutex<Option<RecoverySummary>>>,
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

/// A Convert, Undo or Forget holding both the busy flag and the record lock.
struct Job {
    _busy: Busy,
    lock: RecordLock,
}

/// Claims a job, or says why not: a job of this Studio's running (a
/// recovery said as one), or another Studio's holding the record lock.
/// Opens and locks a file: called off the async runtime (`spawn_blocking`).
fn claim_job(
    busy: &Arc<AtomicBool>,
    recovering: &AtomicBool,
    records: &Path,
) -> Result<Job, String> {
    let Some(claimed) = Busy::claim(busy) else {
        return Err(if recovering.load(Ordering::SeqCst) {
            msg::RECOVERING.to_string()
        } else {
            msg::BUSY.to_string()
        });
    };
    let lock = lock::try_hold(records).map_err(|e| {
        let why = e.to_string();
        native::log_markdown(&msg::refused(&why));
        why
    })?;
    Ok(Job {
        _busy: claimed,
        lock,
    })
}

/// Where the convert records are.
pub(crate) fn record_dir() -> PathBuf {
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

/// What a recovery did, for the page: a toast when it finished or put
/// back anything, and the steps that still wait.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RecoverySummary {
    pub converted: usize,
    pub put_back: usize,
    pub changed: usize,
    /// The steps cut short that still wait, each with its record entry for
    /// the page's Forget (#1561).
    pub waiting: Vec<recover::Waiting>,
}

impl From<&recover::Recovered> for RecoverySummary {
    fn from(r: &recover::Recovered) -> Self {
        Self {
            converted: r.converted.len(),
            put_back: r.put_back.len(),
            changed: r.changed.len(),
            waiting: r.waiting.clone(),
        }
    }
}

/// Keeps a recovery's summary for the page and tells it there is one.
fn report_recovery(
    app: &AppHandle,
    slot: &Mutex<Option<RecoverySummary>>,
    done: &recover::Recovered,
) {
    *lock_or_recover(slot) = Some(RecoverySummary::from(done));
    let _ = app.emit(RECOVERED_EVENT, ());
}

/// Recovery as its own step: finishes or rolls back what an earlier run
/// left cut short, when no job runs here and no other Studio holds the
/// record lock (its step may be mid-rename). A running job owns the
/// records; the next Find catches up.
fn recover_cut_short(
    app: &AppHandle,
    busy: &Arc<AtomicBool>,
    recovering: &AtomicBool,
    slot: &Mutex<Option<RecoverySummary>>,
) {
    let Some(_busy) = Busy::claim(busy) else {
        return;
    };
    recovering.store(true, Ordering::SeqCst);
    if let Some(done) = recover_when_free(&record_dir()) {
        report_recovery(app, slot, &done);
    }
    recovering.store(false, Ordering::SeqCst);
}

/// Recovery over `records` when no other job, here or in another Studio,
/// holds the record lock; `None` (logged) when one does or the lock can't
/// be taken.
fn recover_when_free(records: &Path) -> Option<recover::Recovered> {
    match lock::try_hold(records) {
        Ok(held) => Some(files::put_right(records, &held)),
        Err(lock::LockError::Held) => {
            native::log_markdown(native::messages::protocol47::RECOVER_SKIPPED_LOCKED);
            None
        }
        Err(e) => {
            native::log_markdown(&msg::refused(&e.to_string()));
            None
        }
    }
}

/// At start-up, off the main thread: a convert or Undo the last run left
/// cut short is put right before anything lists the demos (#1553).
pub fn put_right_at_start(app: &AppHandle) {
    let state = app.state::<Protocol47ConvertManager>();
    let (busy, recovering, slot) = (
        Arc::clone(&state.busy),
        Arc::clone(&state.recovering),
        Arc::clone(&state.last_recovery),
    );
    let app = app.clone();
    std::thread::spawn(move || recover_cut_short(&app, &busy, &recovering, &slot));
}

/// The part-file sweep as its own step, after a Find: removes the part
/// files a cut-short conversion left in the folders it looked in that no
/// record in `records` names, and logs each one removed or left for
/// recovery.
fn sweep_orphan_parts(
    records: &Path,
    folders: &[PathBuf],
    now: std::time::SystemTime,
) -> recover::Swept {
    let named = record::named_part_files(records);
    let swept = recover::sweep_part_files(folders.iter().map(PathBuf::as_path), &named, now);
    for part in &swept.removed {
        native::log_markdown(&native::messages::protocol47::part_file_removed(
            part.display(),
        ));
    }
    for part in &swept.left_for_recovery {
        native::log_markdown(&native::messages::protocol47::part_file_left_for_recovery(
            part.display(),
        ));
    }
    swept
}

/// Lists the protocol-47 demos in `folder` (and its subfolders when
/// `recursive`) and the converted ones Undo can put back, emitting
/// `p47_scan_progress` as it reads them. Recovery runs first and the
/// part-file sweep after, each its own step.
#[tauri::command]
pub async fn find_protocol47_demos_cmd(
    app_handle: AppHandle,
    state: tauri::State<'_, Protocol47ConvertManager>,
    folder: String,
    recursive: bool,
) -> Result<find::Listing, String> {
    let cancel = Arc::clone(&state.scan_cancel);
    let (busy, recovering, slot) = (
        Arc::clone(&state.busy),
        Arc::clone(&state.recovering),
        Arc::clone(&state.last_recovery),
    );
    cancel.store(false, Ordering::SeqCst);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let folder = crate::auditor_folder::as_typed(&folder);
        if let Err(why) = crate::auditor_folder::check(&folder) {
            native::log_markdown(&msg::scan_failed(&why));
            return Err(why);
        }
        let started = Instant::now();
        native::log_markdown(&msg::scan_started(folder.display(), recursive));
        recover_cut_short(&app_handle, &busy, &recovering, &slot);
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
        sweep_orphan_parts(&records, &listing.folders, std::time::SystemTime::now());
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

/// The last recovery's summary, once: the page shows it (a toast, and the
/// steps that wait with their Forget) and it is cleared.
#[tauri::command]
pub fn take_protocol47_recovery_cmd(
    state: tauri::State<'_, Protocol47ConvertManager>,
) -> Option<RecoverySummary> {
    lock_or_recover(&state.last_recovery).take()
}

/// Converts each picked demo in place, emitting `p47_convert_progress`.
#[tauri::command]
pub async fn convert_protocol47_demos_cmd(
    app_handle: AppHandle,
    state: tauri::State<'_, Protocol47ConvertManager>,
    picks: Vec<Pick>,
) -> Result<Outcome, String> {
    let (busy, recovering) = (Arc::clone(&state.busy), Arc::clone(&state.recovering));
    let cancel = Arc::clone(&state.run_cancel);
    let slot = Arc::clone(&state.last_recovery);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        refuse_while_capturing(&app_handle, msg::refused)?;
        let job = claim_job(&busy, &recovering, &record_dir())?;
        cancel.store(false, Ordering::SeqCst);
        let started = Instant::now();
        native::log_markdown(&msg::convert_started(picks.len()));
        let recovered = files::put_right(&record_dir(), &job.lock);
        report_recovery(&app_handle, &slot, &recovered);
        let mut progress = progress_events(&app_handle, "p47_convert_progress", started);
        let outcome = with_places(|places| {
            files::convert_all(&picks, places, now_unix_secs(), &cancel, &mut progress)
        })
        .map_err(|e| {
            let why = msg::record_not_started(record_dir().display(), &e);
            native::log_markdown(&why);
            why
        })?;
        drop(job);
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
    /// The rows' entries (#1561).
    Demos {
        demos: Vec<EntryRef>,
    },
}

/// Puts converted demos back, emitting `p47_convert_progress`.
#[tauri::command]
pub async fn undo_protocol47_convert_cmd(
    app_handle: AppHandle,
    state: tauri::State<'_, Protocol47ConvertManager>,
    request: UndoRequest,
) -> Result<Outcome, String> {
    let (busy, recovering) = (Arc::clone(&state.busy), Arc::clone(&state.recovering));
    let cancel = Arc::clone(&state.run_cancel);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        refuse_while_capturing(&app_handle, msg::refused)?;
        let job = claim_job(&busy, &recovering, &record_dir())?;
        cancel.store(false, Ordering::SeqCst);
        let started = Instant::now();
        let which = match request {
            UndoRequest::LastBatch => UndoWhich::LastBatch,
            UndoRequest::Demos { demos } => UndoWhich::Demos(demos),
        };
        native::log_markdown(&msg::undo_started(&which));
        let mut progress = progress_events(&app_handle, "p47_convert_progress", started);
        let outcome = with_places(|places| files::undo(&which, places, &cancel, &mut progress));
        drop(job);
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

/// Stops offering Undo for the rows' entries `demos` (converted, or a step
/// cut short that waits); their files stay as they are. Resolves how many
/// were found.
#[tauri::command]
pub async fn forget_protocol47_convert_cmd(
    state: tauri::State<'_, Protocol47ConvertManager>,
    demos: Vec<EntryRef>,
) -> Result<usize, String> {
    let (busy, recovering) = (Arc::clone(&state.busy), Arc::clone(&state.recovering));
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        forget_job(&busy, &recovering, &record_dir(), &demos)
    }))
    .await
}

/// Forget as a job: with the busy flag and the record lock, like every job
/// that writes the records.
fn forget_job(
    busy: &Arc<AtomicBool>,
    recovering: &AtomicBool,
    records: &Path,
    demos: &[EntryRef],
) -> Result<usize, String> {
    let _job = claim_job(busy, recovering, records)?;
    let count = files::forget(demos, records).map_err(|e| {
        let why = msg::forget_failed(&e);
        native::log_markdown(&why);
        why
    })?;
    native::log_markdown(&msg::forgotten(count));
    Ok(count)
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

    /// A Convert asked while a recovery holds the flag says so; one asked
    /// while another Studio holds the record lock is refused with that
    /// reason, and this Studio's flag is free again after.
    #[test]
    fn a_job_is_refused_while_a_recovery_or_another_studio_runs() {
        let dir = std::env::temp_dir().join(format!("p47_claim_{}", std::process::id()));
        let flag = Arc::new(AtomicBool::new(false));
        let recovering = AtomicBool::new(true);
        let held = Busy::claim(&flag).unwrap();
        assert_eq!(
            claim_job(&flag, &recovering, &dir).err().as_deref(),
            Some(msg::RECOVERING)
        );
        recovering.store(false, Ordering::SeqCst);
        assert_eq!(
            claim_job(&flag, &recovering, &dir).err().as_deref(),
            Some(msg::BUSY)
        );
        drop(held);
        let other_studio = lock::try_hold(&dir).unwrap();
        assert_eq!(
            claim_job(&flag, &recovering, &dir).err().as_deref(),
            Some(native::messages::protocol47::LOCK_HELD)
        );
        assert!(!flag.load(Ordering::SeqCst));
        drop(other_studio);
        assert!(claim_job(&flag, &recovering, &dir).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A fresh folder for one test.
    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("p47_mgr_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A record in `records` with one entry for `demo` in `state`.
    fn one_entry(records: &Path, demo: &Path, state: record::EntryState, part: Option<PathBuf>) {
        let mut file = record::start_batch(records, 1).unwrap();
        file.batch.entries.push(record::ConvertEntry {
            path: demo.to_path_buf(),
            kept: demo.with_file_name("a_p47.dem"),
            size_bytes: 1,
            hash: "00".into(),
            twin: None,
            part,
            aside: None,
            volume: None,
            state,
        });
        record::save(&file).unwrap();
    }

    fn state_now(records: &Path) -> record::EntryState {
        record::batches(records)[0].batch.entries[0].state
    }

    /// A second Studio (the lock held) skips the check of converts cut
    /// short: the first one's step may be between its two renames.
    #[test]
    fn recovery_is_skipped_while_another_studio_holds_the_lock() {
        let dir = scratch("recover_locked");
        let records = dir.join("records");
        let demo = dir.join("a.dem");
        std::fs::write(&demo, b"the original").unwrap();
        one_entry(&records, &demo, record::EntryState::Converting, None);
        let other_studio = lock::try_hold(&records).unwrap();
        assert!(recover_when_free(&records).is_none());
        assert_eq!(state_now(&records), record::EntryState::Converting);
        drop(other_studio);
        assert!(recover_when_free(&records).is_some());
        assert_ne!(state_now(&records), record::EntryState::Converting);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Forget writes the records, so it waits for the lock like Convert.
    #[test]
    fn forget_is_refused_while_the_lock_is_held() {
        let dir = scratch("forget_locked");
        let records = dir.join("records");
        let demo = dir.join("a.dem");
        std::fs::write(&demo, b"converted").unwrap();
        one_entry(&records, &demo, record::EntryState::Converted, None);
        let (flag, recovering) = (Arc::new(AtomicBool::new(false)), AtomicBool::new(false));
        let other_studio = lock::try_hold(&records).unwrap();
        let listed = record::live_entries(&records).remove(0);
        let paths = [EntryRef {
            path: demo.clone(),
            record: listed.record,
            index: listed.index,
        }];
        assert_eq!(
            forget_job(&flag, &recovering, &records, &paths)
                .err()
                .as_deref(),
            Some(native::messages::protocol47::LOCK_HELD)
        );
        assert_eq!(state_now(&records), record::EntryState::Converted);
        drop(other_studio);
        assert_eq!(forget_job(&flag, &recovering, &records, &paths), Ok(1));
        assert_eq!(state_now(&records), record::EntryState::Forgotten);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Find's sweep reads the records: a part file a step cut short names
    /// is left for recovery, one nobody names is removed.
    #[test]
    fn the_sweep_after_a_find_leaves_the_part_files_records_name() {
        let dir = scratch("sweep_named");
        let records = dir.join("records");
        // A process id no process has (Windows ids are multiples of 4).
        let named = dir.join("a.dem.4000000001-0.part");
        let orphan = dir.join("b.dem.4000000001-0.part");
        std::fs::write(&named, b"part").unwrap();
        std::fs::write(&orphan, b"part").unwrap();
        one_entry(
            &records,
            &dir.join("a.dem"),
            record::EntryState::Converting,
            Some(named.clone()),
        );
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
        let swept = sweep_orphan_parts(&records, std::slice::from_ref(&dir), later);
        assert_eq!(swept.removed, vec![orphan.clone()]);
        assert_eq!(swept.left_for_recovery, vec![named.clone()]);
        assert!(named.exists() && !orphan.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
