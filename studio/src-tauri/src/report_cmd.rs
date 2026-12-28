//! Help > Report a problem / Suggest something (#934): the files a report can
//! attach, the versions it carries, and saving its zip. The rules live in
//! `native::problem_report`; these commands read this PC's folders and
//! settings and send the zip's progress. Sending a report is
//! `report_send_cmd.rs`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use native::problem_report::{
    self as report, BundleProgress, BundleSummary, CheckedFiles, Identity, ReportBundle,
    ReportFile, ReportSources, ReportVersions, VersionSources,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::messages::report as msg;
use crate::settings_manager::SettingsManager;

/// The zip's progress event: [`BundleProgress`].
const PROGRESS_EVENT: &str = "report_progress";
/// At most one progress event this often (CLAUDE.md, ~30 a second).
const PROGRESS_EVERY_MS: u32 = 33;

/// What the dialog lists: the files, and the Desktop the save dialog
/// starts in.
#[derive(Serialize)]
pub struct ReportFiles {
    files: Vec<ReportFile>,
    desktop_dir: Option<String>,
}

/// This PC's report folders, with the running exe's dumps counted as
/// Studio's. Also the crash notices' (`crash_notice_cmd.rs`).
pub(crate) fn sources() -> ReportSources {
    let exe = std::env::current_exe().ok();
    let exe_name = exe
        .as_deref()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().to_string());
    ReportSources::for_this_pc(exe_name.as_deref())
}

/// The files a report can attach today: the last two days' logs, the last
/// game's console log and the newest crash dump, with their sizes. Reads
/// folder listings and at most a few KB of the console log.
#[tauri::command(async)]
pub fn report_files() -> ReportFiles {
    ReportFiles {
        files: report::list_report_files_today(&sources()),
        desktop_dir: dirs::desktop_dir().map(|d| d.to_string_lossy().to_string()),
    }
}

/// The versions a report carries. Reads HLAE's version and the engine's
/// DLLs, so off the window's thread.
#[tauri::command]
pub async fn report_versions(
    app: AppHandle,
    settings: tauri::State<'_, SettingsManager>,
) -> Result<ReportVersions, String> {
    let (hlae, game, channel) = {
        let s = lock_recover::lock_or_recover(&settings.inner);
        (
            s.hlae_path.clone(),
            s.hl_path.clone(),
            s.update_channel.clone(),
        )
    };
    let studio = app.package_info().version.to_string();
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        report::report_versions(&VersionSources {
            studio_version: &studio,
            channel: &channel,
            hlae_exe: Path::new(&hlae),
            game_exe: Path::new(&game),
        })
    }))
    .await
}

/// Checks the files at `paths` (the ones the dialog showed and ticked)
/// again just before a save: the ones still there with their sizes now, and
/// the names of any gone, for the report to say so. Reads file sizes only.
#[tauri::command(async)]
pub fn report_check_files(paths: Vec<String>) -> CheckedFiles {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    report::check_report_files_today(&sources(), &paths)
}

/// The files at `paths` with their sizes now, or, when one is gone or is not
/// one a report may attach any more, the error that names it.
pub(crate) fn files_still_there(paths: &[PathBuf]) -> Result<Vec<ReportFile>, String> {
    let checked = report::check_report_files_today(&sources(), paths);
    if checked.missing.is_empty() {
        return Ok(checked.files);
    }
    native::log_markdown(&msg::files_gone(checked.missing.len()));
    Err(native::messages::problem_report::files_gone(
        &checked.missing.join(", "),
    ))
}

/// Sends a zip's progress to the page as `report_progress`, at most every
/// [`PROGRESS_EVERY_MS`] and always at the end.
pub(crate) fn progress_events(app: &AppHandle) -> impl FnMut(BundleProgress) {
    let app = app.clone();
    let started = std::time::Instant::now();
    let last = AtomicU32::new(0);
    move |p: BundleProgress| {
        let now = started.elapsed().as_millis() as u32;
        let at_end = p.done_bytes >= p.total_bytes;
        if !at_end && now.saturating_sub(last.load(Ordering::Relaxed)) < PROGRESS_EVERY_MS {
            return;
        }
        last.store(now, Ordering::Relaxed);
        let _ = app.emit(PROGRESS_EVENT, &p);
    }
}

/// Saves a report to `dest`: `report_text` and the files at `paths`, each
/// of which must still be one [`report_check_files`] keeps; when one is not,
/// nothing is saved and the error names it. The user name is taken out of
/// every file. Sends `report_progress` as it goes and logs its start and end.
#[tauri::command]
pub async fn save_problem_report(
    app: AppHandle,
    report_text: String,
    paths: Vec<String>,
    dest: String,
) -> Result<BundleSummary, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        let files = files_still_there(&paths)?;
        let dest = PathBuf::from(dest);
        let total: u64 = files
            .iter()
            .map(|f| f.kept_bytes.unwrap_or(f.size_bytes))
            .sum();
        native::log_markdown(&msg::saving(files.len(), total, dest.display()));
        let started = std::time::Instant::now();
        let identity = Identity::for_this_pc();
        let bundle = ReportBundle {
            report_text: &report_text,
            files: &files,
            identity: &identity,
        };
        let result = report::write_report_zip(&bundle, &dest, &mut progress_events(&app));
        let secs = started.elapsed().as_secs_f64();
        match result {
            Ok(summary) => {
                native::log_markdown(&msg::saved(&summary, secs));
                Ok(summary)
            }
            Err(e) => {
                native::log_markdown(&msg::failed(&e));
                Err(e.to_string())
            }
        }
    }))
    .await
}
