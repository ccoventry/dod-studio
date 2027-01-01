//! The Demo Auditor's Split tab (#624): find the demos in a folder that
//! recorded more than one map, list each one's maps, and write the chosen
//! maps out as demos of their own. The work is `native::demo_split`,
//! `native::demo_split_run` and `native::demo_maps_scan`; this is the IPC around it.

use lock_recover::lock_or_recover;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use native::demo_maps_scan::{MultiMapSearch, find_multi_map_demos};
use native::demo_split_run::{
    Keep, MapFailure, SplitDone, SplitProgress, Written, split_file_report, sweep_left_parts,
};
use native::demo_split_status::{MapLengths, SplitStatus, map_lengths, split_status};
use native::patch::protocol47_files::record::named_part_files;
use tauri::{AppHandle, Emitter};

use crate::protocol47_convert_manager::record_dir;
use crate::settings_manager::SettingsManager;

#[derive(Default)]
pub struct DemoSplitManager {
    pub cancel: Arc<AtomicBool>,
    /// Each running Split Checked Maps' cancel flag, by the demo's path.
    pub splits: std::sync::Mutex<std::collections::HashMap<String, Arc<AtomicBool>>>,
}

/// What Split Checked Maps wrote, the maps that failed (the others still
/// run, #876), and whether Cancel stopped it first.
#[derive(serde::Serialize)]
pub struct SplitOutcome {
    pub written: Vec<Written>,
    pub failed: Vec<MapFailure>,
    pub cancelled: bool,
}

/// Progress events at most this often (~30 fps), per the event-loop rule.
const PROGRESS_EVERY_MS: u32 = 33;

#[tauri::command]
pub async fn find_multi_map_demos_cmd(
    app_handle: AppHandle,
    state: tauri::State<'_, DemoSplitManager>,
    folder: String,
    recursive: bool,
) -> Result<MultiMapSearch, String> {
    let cancel = Arc::clone(&state.cancel);
    cancel.store(false, Ordering::SeqCst);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let folder = crate::auditor_folder::as_typed(&folder);
        if let Err(why) = crate::auditor_folder::check(&folder) {
            native::log_markdown(&crate::messages::split::scan_failed(&why));
            return Err(why);
        }
        let started = std::time::Instant::now();
        native::log_markdown(&crate::messages::split::scan_started(
            folder.display(),
            recursive,
        ));
        let last = AtomicU32::new(0);
        let mut progress = |done: usize, total: usize, demo: &Path| {
            let now = started.elapsed().as_millis() as u32;
            if done < total && now.saturating_sub(last.load(Ordering::Relaxed)) < PROGRESS_EVERY_MS
            {
                return;
            }
            last.store(now, Ordering::Relaxed);
            let _ = app_handle.emit(
                "split_scan_progress",
                serde_json::json!({
                    "done": done,
                    "total": total,
                    "demo": demo.file_name().map(|n| n.to_string_lossy().to_string()),
                }),
            );
        };
        let found = find_multi_map_demos(
            &folder,
            recursive,
            &native::analyzer_cache_root(),
            &cancel,
            &mut progress,
        );
        for demo in &found.unread {
            native::log_markdown(&crate::messages::split::scan_unread(
                demo.path.display(),
                &demo.error,
            ));
        }
        native::log_markdown(&crate::messages::split::scan_ended(
            found.demos.len(),
            found.unread.len(),
            started.elapsed().as_secs_f64(),
            cancel.load(Ordering::Relaxed),
        ));
        Ok(found)
    }))
    .await
}

#[tauri::command]
pub fn cancel_multi_map_scan(state: tauri::State<'_, DemoSplitManager>) -> Result<(), String> {
    state.cancel.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
pub async fn demo_map_segments(path: String) -> Result<MapLengths, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        // Frame headers only; a full parse when the walk can't read a frame.
        map_lengths(Path::new(&path))
    }))
    .await
}

/// Whether the multi-map demo at `path` was already split next to it, for the
/// queue row and the Demo Analyzer's notice. Asked each time they are shown,
/// so a split made, or pieces deleted, since the scan count.
#[tauri::command]
pub async fn demo_split_status(
    path: String,
    maps: Vec<String>,
    min_seconds: f32,
) -> Result<SplitStatus, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        split_status(Path::new(&path), &maps, min_seconds)
    }))
    .await
}

/// Writes the ticked maps (`keep`) of the demo at `path` as demos of their
/// own; [`cancel_demo_split`] stops it (the maps already saved stay).
#[tauri::command]
pub async fn split_demo_maps(
    app_handle: AppHandle,
    settings: tauri::State<'_, SettingsManager>,
    state: tauri::State<'_, DemoSplitManager>,
    path: String,
    keep: Vec<usize>,
) -> Result<SplitOutcome, String> {
    let map_dirs = game_map_dirs(&settings);
    let cancel = Arc::new(AtomicBool::new(false));
    lock_or_recover(&state.splits).insert(path.clone(), Arc::clone(&cancel));
    let key = path.clone();
    let result = crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let stop = || cancel.load(Ordering::Relaxed);
        split_with_events(&app_handle, &path, Keep::These(&keep), &map_dirs, &stop).map(|done| {
            SplitOutcome {
                written: done.written,
                failed: done.failed,
                cancelled: done.cancelled,
            }
        })
    }))
    .await;
    lock_or_recover(&state.splits).remove(&key);
    result
}

/// Stops the running split of the demo at `path`, at its next step.
#[tauri::command]
pub fn cancel_demo_split(
    state: tauri::State<'_, DemoSplitManager>,
    path: String,
) -> Result<(), String> {
    if let Some(flag) = lock_or_recover(&state.splits).get(&path) {
        flag.store(true, Ordering::SeqCst);
    }
    Ok(())
}

/// Split now (#217): every map at least `min_seconds` long, with one parse of
/// the demo (the maps' lengths come from it too). Answers what it wrote and
/// the maps it left out as shorter, so the message that ends it names them
/// (#2368), or fails when any map did.
#[tauri::command]
pub async fn split_demo_auto(
    app_handle: AppHandle,
    settings: tauri::State<'_, SettingsManager>,
    path: String,
    min_seconds: f32,
) -> Result<SplitDone, String> {
    let map_dirs = game_map_dirs(&settings);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        split_with_events(
            &app_handle,
            &path,
            Keep::AtLeast(min_seconds),
            &map_dirs,
            &|| false,
        )
        .and_then(SplitDone::unless_failed)
    }))
    .await
}

/// The game's own maps folders, for a map whose BSP the demo's folder lacks.
fn game_map_dirs(settings: &SettingsManager) -> Vec<PathBuf> {
    let hl_path = lock_or_recover(&settings.inner).hl_path.clone();
    Path::new(&hl_path)
        .parent()
        .map(|game| {
            use native::shared::paths::{addon_dir, downloads_dir, mod_dir};
            [mod_dir(game), downloads_dir(game), addon_dir(game)]
                .iter()
                .map(|d| d.join("maps"))
                .collect()
        })
        .unwrap_or_default()
}

/// Clears the part files earlier splits left in the demo's folder, then runs
/// a split that `cancel` can stop, emitting `split_progress` (the
/// demo's path plus [`SplitProgress`]) at most every [`PROGRESS_EVERY_MS`],
/// and always when a map moves to a new stage, so a map's Finished or Failed
/// is never dropped while others are checked beside it (#876).
fn split_with_events(
    app_handle: &AppHandle,
    path: &str,
    keep: Keep,
    map_dirs: &[PathBuf],
    cancel: &(dyn Fn() -> bool + Sync),
) -> Result<SplitDone, String> {
    let started = std::time::Instant::now();
    let what = match &keep {
        Keep::These(maps) => crate::messages::split::ticked_maps(maps.len()),
        Keep::AtLeast(secs) => crate::messages::split::maps_of_at_least(*secs),
    };
    native::log_markdown(&crate::messages::split::split_started(path, &what));
    let named = named_part_files(&record_dir());
    for part in sweep_left_parts(Path::new(path), &named, std::time::SystemTime::now()) {
        native::log_markdown(&crate::messages::split::part_removed(part.display()));
    }
    let last = AtomicU32::new(0);
    let mut stages = StageChanges::default();
    let result = split_file_report(
        Path::new(path),
        keep,
        map_dirs,
        &mut |p: SplitProgress| {
            let now = started.elapsed().as_millis() as u32;
            let changed = stages.changed(p.part, p.stage);
            if !changed && now.saturating_sub(last.load(Ordering::Relaxed)) < PROGRESS_EVERY_MS {
                return;
            }
            last.store(now, Ordering::Relaxed);
            let _ = app_handle.emit(
                "split_progress",
                serde_json::json!({ "path": path, "progress": p }),
            );
        },
        cancel,
    );
    native::log_markdown(&crate::messages::split::end_line(
        path,
        &result,
        started.elapsed().as_secs_f64(),
    ));
    result
}

/// The stage each map (by its `part`; 0 is the read) was last sent at.
#[derive(Default)]
struct StageChanges(std::collections::HashMap<usize, &'static str>);

impl StageChanges {
    /// Whether map `part` is at a stage it wasn't last sent at; notes it.
    fn changed(&mut self, part: usize, stage: &'static str) -> bool {
        self.0.insert(part, stage) != Some(stage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_maps_stage_change_is_sent_even_between_others() {
        let mut s = StageChanges::default();
        assert!(s.changed(0, "reading"));
        assert!(!s.changed(0, "reading"));
        assert!(s.changed(1, "checking"));
        assert!(s.changed(2, "checking"));
        // Map 1's check goes on beside map 2's: only the clock lets it through.
        assert!(!s.changed(1, "checking"));
        assert!(s.changed(1, "finished"));
        assert!(!s.changed(2, "checking"));
        assert!(s.changed(2, "failed"));
    }
}
