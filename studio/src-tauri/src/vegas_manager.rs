//! The Render tab's "Add Scripts to VEGAS…" window (#429, #1514, #2067,
//! #1928): the Tauri surface over `native::vegas`. How VEGAS's menu folder
//! has each script Studio ships, installing the ticked ones, and sending an
//! old copy to the Recycle Bin on the user's click.

use std::path::PathBuf;
use std::time::Instant;

use native::sys::cloud_file::CloudCheck;
use native::vegas::menu::{self, Installed, ScriptState};
use native::vegas::{self, CATALOGUE, VegasError};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::messages::vegas as msg;

/// The window's rows and the folder they are about.
#[derive(Debug, Serialize)]
pub struct VegasMenuReport {
    /// `Documents\Vegas Script Menu`, made or not.
    pub folder: String,
    /// One per script of the catalogue, in its order.
    pub scripts: Vec<ScriptState>,
}

/// The scripts to install from (the bundle's, else the repo's) and the
/// user's Documents folder.
fn source_and_documents(app: &AppHandle) -> Result<(PathBuf, PathBuf), VegasError> {
    let bundled = app
        .path()
        .resource_dir()
        .ok()
        .map(|dir| dir.join("vegas-scripts"));
    let source = vegas::script_source(bundled.as_deref()).ok_or(VegasError::NoScripts)?;
    Ok((source, vegas::documents_dir()?))
}

/// How VEGAS's script menu has each script Studio ships: missing, current,
/// different or online-only (left unread), and any old copies under earlier
/// names. Reads files only.
///
/// Logs one line, at the end: it runs at every start-up and reads a few
/// small files, so a start line would only double it.
#[tauri::command(async)]
pub fn vegas_scripts_status(app: AppHandle) -> Result<VegasMenuReport, String> {
    let started = Instant::now();
    let mut cloud = CloudCheck::new();
    let result = source_and_documents(&app).and_then(|(source, documents)| {
        let scripts = menu::read_menu(&CATALOGUE, &source, &documents, &mut |path| {
            cloud.is_online_only(path)
        })?;
        Ok(VegasMenuReport {
            folder: vegas::menu_folder(&documents).display().to_string(),
            scripts,
        })
    });
    match &result {
        Ok(report) => native::log_markdown(&msg::menu_checked(
            &counts(&report.scripts),
            started.elapsed().as_millis(),
        )),
        Err(err) => native::log_markdown(&msg::menu_check_failed(err)),
    }
    cloud.log_drives_met();
    result.map_err(|err| err.to_string())
}

/// What the activity log says of the menu's copies.
fn counts(scripts: &[ScriptState]) -> msg::MenuCounts {
    let count = |installed| scripts.iter().filter(|s| s.installed == installed).count();
    msg::MenuCounts {
        scripts: scripts.len(),
        current: count(Installed::Current),
        different: count(Installed::Different),
        in_cloud: count(Installed::InCloud),
        old_copies: scripts.iter().map(|s| s.old_copies.len()).sum(),
    }
}

/// Copies the scripts `ids` names (with their icons) into the user's
/// `Documents\Vegas Script Menu`, replacing the copies of those names there.
/// Returns that folder's path.
#[tauri::command(async)]
pub fn vegas_install_scripts(app: AppHandle, ids: Vec<String>) -> Result<String, String> {
    let started = Instant::now();
    native::log_markdown(&msg::installing_scripts(ids.len()));
    let result = source_and_documents(&app).and_then(|(source, documents)| {
        menu::install_scripts(&CATALOGUE, &source, &documents, &ids)
    });
    match &result {
        Ok(report) => native::log_markdown(&msg::scripts_installed(
            report.scripts.len(),
            report.icons,
            report.folder.display(),
            started.elapsed().as_millis(),
        )),
        Err(err) => native::log_markdown(&msg::script_install_failed(err)),
    }
    result
        .map(|report| report.folder.display().to_string())
        .map_err(|err| err.to_string())
}

/// Sends the old copy `file_name` of one of Studio's scripts (and its icon)
/// from the menu folder to the Recycle Bin. Refuses any other file name.
#[tauri::command(async)]
pub fn vegas_remove_old_copy(file_name: String) -> Result<(), String> {
    let started = Instant::now();
    native::log_markdown(&msg::recycling_old_copy(&file_name));
    let result = vegas::documents_dir()
        .and_then(|documents| menu::recycle_old_copy(&CATALOGUE, &documents, &file_name));
    match &result {
        Ok(files) => native::log_markdown(&msg::old_copy_recycled(
            &file_name,
            *files,
            started.elapsed().as_millis(),
        )),
        Err(err) => native::log_markdown(&msg::old_copy_recycle_failed(&file_name, err)),
    }
    result.map(|_| ()).map_err(|err| err.to_string())
}
