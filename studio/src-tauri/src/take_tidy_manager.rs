//! Tidy Take Folders (#1527): the Render tab's one-off clean-up of take
//! folders older Studio versions left holding only `dodstudio_take.json`.
//!
//! Two calls, so the confirm shows what will happen first:
//! `find_json_only_take_folders` only looks, `tidy_json_only_take_folders`
//! checks each folder again and tidies it. What may go, and keeping each
//! record in app data, is `native::hlcr::take_tidy`'s; this layer adds what
//! only Studio knows: the Destinations folders (never removed), and whether a
//! capture batch may still write into a folder.

use crate::settings_manager::SettingsManager;
use crate::take_delete_manager::{
    a_capture_may_be_running, capture_dirs, captures_into, planned_take_folders, session_in_use,
};
use native::hlcr::take_record::block_folder_of;
use native::hlcr::take_tidy::{TidyError, TidyRun, find_json_only_folders, tidy_folders};
use native::log_markdown;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

use crate::messages::take_tidy as msg;

/// What the look found, for the confirm.
#[derive(Serialize, Debug)]
pub struct FoundTakeFolders {
    /// Folders holding only a readable `dodstudio_take.json`: these would go.
    pub folders: Vec<String>,
    /// Why each folder left alone was, one line each.
    pub left_alone: Vec<String>,
    pub folders_checked: usize,
    /// Where the records go (app data's `take_records`), so the confirm can
    /// say where the only copy will be.
    pub records_folder: String,
    /// The look was cancelled: nothing to confirm.
    pub cancelled: bool,
}

impl FoundTakeFolders {
    fn cancelled(folders_checked: usize) -> Self {
        Self {
            folders: Vec::new(),
            left_alone: Vec::new(),
            folders_checked,
            records_folder: String::new(),
            cancelled: true,
        }
    }
}

/// What tidying did, for the toast.
#[derive(Serialize, Debug)]
pub struct TidyTakeFoldersResult {
    pub removed: usize,
    pub sessions_removed: usize,
    pub records_kept: usize,
    /// Why each folder that wasn't tidied wasn't, one line each.
    pub failed: Vec<String>,
    /// Folders deliberately left alone at tidy time (a planned batch's
    /// session), one line each: not failures.
    pub left_alone: Vec<String>,
    pub records_folder: String,
}

/// The steps a `take_tidy_progress` event names.
#[derive(Clone, Copy)]
enum Step {
    Looking,
    Tidying,
}

impl Step {
    fn as_str(self) -> &'static str {
        match self {
            Self::Looking => "looking",
            Self::Tidying => "tidying",
        }
    }
}

/// `take_tidy_progress` events: the step, and how many done of `total` (0
/// while looking, when the total isn't known). At most one every ~33 ms, plus
/// the first and the last.
struct Progress {
    app: AppHandle,
    step: Step,
    total: usize,
    last: Option<Instant>,
}

impl Progress {
    fn new(app: AppHandle, step: Step, total: usize) -> Self {
        Self {
            app,
            step,
            total,
            last: None,
        }
    }

    fn report(&mut self, done: usize, last_one: bool) {
        let due = last_one
            || self
                .last
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(33));
        if !due {
            return;
        }
        self.last = Some(Instant::now());
        let _ = self.app.emit(
            "take_tidy_progress",
            serde_json::json!({ "step": self.step.as_str(), "done": done, "total": self.total }),
        );
    }
}

/// Set by `cancel_take_tidy_look`, checked by the look before each folder.
/// One look runs at a time (the button is off while one does), so one flag.
static LOOK_CANCEL: AtomicBool = AtomicBool::new(false);

/// Looks under `root` for take folders holding only `dodstudio_take.json`.
/// Changes nothing on disk; sends `take_tidy_progress` events and writes
/// `[take-tidy]` activity-log lines (start, end with counts and time, a
/// failure). Refused while a capture may be running, so nobody waits for a
/// look only to be refused at the end. Folders in a session a planned batch
/// names come back as left alone.
#[tauri::command]
pub async fn find_json_only_take_folders(
    app: AppHandle,
    settings: tauri::State<'_, SettingsManager>,
    root: String,
) -> Result<FoundTakeFolders, String> {
    let protected = capture_dirs(&settings);
    LOOK_CANCEL.store(false, Ordering::Relaxed);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let capturing = a_capture_may_be_running(&app);
        let mut progress = Progress::new(app, Step::Looking, 0);
        let mut checked = 0;
        let found = look(Path::new(&root), &protected, capturing, |n| {
            checked = n;
            progress.report(n, false);
        });
        if checked > 0 {
            progress.report(checked, true);
        }
        found
    }))
    .await
}

/// The look, once Studio has said whether a capture may be running: refused
/// (and logged) before anything is read when one may.
fn look(
    root: &Path,
    protected: &[PathBuf],
    capture_may_be_running: bool,
    mut on_checked: impl FnMut(usize),
) -> Result<FoundTakeFolders, String> {
    refuse_while_capturing(capture_may_be_running)?;
    let started = Instant::now();
    log_markdown(&msg::looking(root.display()));
    let mut checked = 0;
    let plan = find_json_only_folders(root, protected, &LOOK_CANCEL, |n| {
        checked = n;
        on_checked(n);
    });
    let plan = match plan {
        Ok(plan) => plan,
        Err(TidyError::Cancelled) => {
            log_markdown(&msg::look_cancelled(checked, started.elapsed().as_millis()));
            return Ok(FoundTakeFolders::cancelled(checked));
        }
        Err(e) => {
            log_markdown(&msg::look_failed(&e));
            return Err(e.to_string());
        }
    };
    let (folders, planned) = split_off_planned(plan.folders);
    let left_alone: Vec<String> = plan
        .left_alone
        .iter()
        .map(ToString::to_string)
        .chain(planned.iter().map(|f| msg::skipped_planned(f.display())))
        .collect();
    log_markdown(&msg::found(
        folders.len(),
        left_alone.len(),
        plan.folders_checked,
        started.elapsed().as_millis(),
    ));
    Ok(FoundTakeFolders {
        folders: folders.iter().map(|f| f.display().to_string()).collect(),
        left_alone,
        folders_checked: plan.folders_checked,
        records_folder: records_folder(),
        cancelled: false,
    })
}

/// Stops a running look at its next folder; it then resolves as cancelled.
#[tauri::command]
pub fn cancel_take_tidy_look() {
    LOOK_CANCEL.store(true, Ordering::Relaxed);
}

/// Tidies `folders` (from `find_json_only_take_folders` over the same
/// `root`): each record kept in app data, the file and folder removed, and
/// emptied session folders after. Refused while a capture may be running; a
/// folder in a session a planned batch names is left alone.
#[tauri::command]
pub async fn tidy_json_only_take_folders(
    app: AppHandle,
    settings: tauri::State<'_, SettingsManager>,
    root: String,
    folders: Vec<String>,
) -> Result<TidyTakeFoldersResult, String> {
    if folders.is_empty() {
        return Err(msg::NOTHING_TO_TIDY.to_string());
    }
    let protected = capture_dirs(&settings);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        refuse_while_capturing(a_capture_may_be_running(&app))?;
        let started = Instant::now();
        let root = PathBuf::from(root);
        log_markdown(&msg::tidying(folders.len(), root.display()));
        let (folders, planned) =
            split_off_planned(folders.into_iter().map(PathBuf::from).collect());
        for folder in &planned {
            log_markdown(&msg::failed(msg::skipped_planned(folder.display())));
        }
        let mut progress = Progress::new(app.clone(), Step::Tidying, folders.len());
        let run = tidy_folders(
            &folders,
            &root,
            &protected,
            |s| session_in_use(&app, s),
            |n| progress.report(n, n == folders.len()),
        );
        for error in &run.failed {
            log_markdown(&msg::failed(error));
        }
        let result = result_of(run, &planned);
        log_markdown(&msg::tidied(
            &msg::TidiedCounts {
                removed: result.removed,
                sessions: result.sessions_removed,
                records: result.records_kept,
                failed: result.failed.len(),
                left_alone: result.left_alone.len(),
            },
            &result.records_folder,
            started.elapsed().as_millis(),
        ));
        Ok(result)
    }))
    .await
}

/// Refuses (and logs) while a capture batch of this Studio runs or a game
/// with HLAE in it is open (`a_capture_may_be_running`): a batch writes into
/// its session folders, and a game left open may be one Studio isn't
/// watching after a restart (#545).
fn refuse_while_capturing(capture_may_be_running: bool) -> Result<(), String> {
    if capture_may_be_running {
        log_markdown(&msg::failed(msg::CAPTURE_MAY_BE_RUNNING));
        return Err(msg::CAPTURE_MAY_BE_RUNNING.to_string());
    }
    Ok(())
}

/// Where the records go, for the confirm and the log.
fn records_folder() -> String {
    native::hlcr::take_record::store_folder()
        .map(|f| f.display().to_string())
        .unwrap_or_default()
}

/// The folders that may be tidied, and those in a session a planned capture
/// batch names, which stay.
fn split_off_planned(folders: Vec<PathBuf>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let planned = planned_take_folders();
    folders
        .into_iter()
        .partition(|folder| !in_planned_session(folder, &planned))
}

fn in_planned_session(folder: &Path, planned: &[PathBuf]) -> bool {
    block_folder_of(folder)
        .and_then(Path::parent)
        .is_some_and(|session| captures_into(planned.iter().map(PathBuf::as_path), session))
}

fn result_of(run: TidyRun, planned: &[PathBuf]) -> TidyTakeFoldersResult {
    TidyTakeFoldersResult {
        removed: run.tidied.folders_removed,
        sessions_removed: run.tidied.sessions_removed,
        records_kept: run.tidied.records_kept,
        failed: run.failed.iter().map(ToString::to_string).collect(),
        left_alone: planned
            .iter()
            .map(|f| msg::skipped_planned(f.display()))
            .collect(),
        records_folder: records_folder(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The look is refused before it reads anything while a capture may be
    /// running, so nobody waits for a look only to be refused at the end.
    #[test]
    fn the_look_is_refused_before_it_starts_while_a_capture_may_be_running() {
        // A folder that isn't there: a look that ran would fail differently.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("take_tidy_no_such_folder");
        let mut looked = 0;
        let refused = look(&root, &[], true, |_| looked += 1);
        assert_eq!(refused.unwrap_err(), msg::CAPTURE_MAY_BE_RUNNING);
        assert_eq!(looked, 0, "no folder was looked in");
    }

    #[test]
    fn a_planned_batch_s_folder_is_left_alone_not_failed() {
        let planned = vec![PathBuf::from("D:/cap/session_1/dodstudio_chain_01_b0")];
        let result = result_of(TidyRun::default(), &planned);
        assert!(result.failed.is_empty());
        assert_eq!(result.left_alone.len(), 1);
        assert!(result.left_alone[0].contains("planned capture batch"));
    }

    #[test]
    fn a_folder_in_a_planned_batch_s_session_stays() {
        let planned = vec![PathBuf::from(
            "D:/cap/session_1/dodstudio_chain_01_b3/take0000",
        )];
        assert!(in_planned_session(
            Path::new("D:/cap/session_1/dodstudio_chain_01_b0"),
            &planned
        ));
        assert!(in_planned_session(
            Path::new("d:/CAP/session_1/dodstudio_chain_01_b0/take0000"),
            &planned
        ));
        assert!(!in_planned_session(
            Path::new("D:/cap/session_2/dodstudio_chain_01_b0"),
            &planned
        ));
    }
}
