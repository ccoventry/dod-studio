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
use native::hlcr::take_tidy::{TidyRun, find_json_only_folders, tidy_folders};
use native::log_markdown;
use serde::Serialize;
use std::path::{Path, PathBuf};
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
}

/// What tidying did, for the toast.
#[derive(Serialize, Debug)]
pub struct TidyTakeFoldersResult {
    pub removed: usize,
    pub sessions_removed: usize,
    pub records_kept: usize,
    /// Why each folder that wasn't tidied wasn't, one line each.
    pub failed: Vec<String>,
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

/// Looks under `root` for take folders holding only `dodstudio_take.json`.
/// Reads only.
#[tauri::command]
pub async fn find_json_only_take_folders(
    app: AppHandle,
    settings: tauri::State<'_, SettingsManager>,
    root: String,
) -> Result<FoundTakeFolders, String> {
    let protected = capture_dirs(&settings);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let started = Instant::now();
        log_markdown(&msg::looking(Path::new(&root).display()));
        let mut progress = Progress::new(app, Step::Looking, 0);
        let mut checked = 0;
        let plan = find_json_only_folders(Path::new(&root), &protected, |n| {
            checked = n;
            progress.report(n, false);
        })
        .map_err(|e| {
            log_markdown(&msg::look_failed(&e));
            e.to_string()
        })?;
        progress.report(checked, true);
        log_markdown(&msg::found(
            plan.folders.len(),
            plan.left_alone.len(),
            plan.folders_checked,
            started.elapsed().as_millis(),
        ));
        Ok(FoundTakeFolders {
            folders: plan
                .folders
                .iter()
                .map(|f| f.display().to_string())
                .collect(),
            left_alone: plan.left_alone.iter().map(ToString::to_string).collect(),
            folders_checked: plan.folders_checked,
        })
    }))
    .await
}

/// Tidies `folders` (from `find_json_only_take_folders` over the same
/// `root`): each record kept in app data, the file and folder removed, and
/// emptied session folders after. Refused while a capture may be running,
/// since its newest block holds only the file at first; a folder in a session
/// a planned batch names is left alone.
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
        if a_capture_may_be_running(&app) {
            log_markdown(&msg::failed(msg::CAPTURE_RUNNING));
            return Err(msg::CAPTURE_RUNNING.to_string());
        }
        let started = Instant::now();
        let root = PathBuf::from(root);
        log_markdown(&msg::tidying(folders.len(), root.display()));
        let (folders, planned) = split_off_planned(folders);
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
            result.removed,
            result.sessions_removed,
            result.records_kept,
            result.failed.len(),
            started.elapsed().as_millis(),
        ));
        Ok(result)
    }))
    .await
}

/// The picked folders that may be tidied, and those in a session a planned
/// capture batch names, which stay.
fn split_off_planned(folders: Vec<String>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let planned = planned_take_folders();
    folders
        .into_iter()
        .map(PathBuf::from)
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
        failed: planned
            .iter()
            .map(|f| msg::skipped_planned(f.display()))
            .chain(run.failed.iter().map(ToString::to_string))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
