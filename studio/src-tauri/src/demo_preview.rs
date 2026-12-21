// demo_preview.rs
// Launch Preview: a demo patched with bookmarks at its highlights, opened in
// the game (or sent to a game already running), and the Clear Previews sweep
// of the preview files left behind.

use lock_recover::lock_or_recover;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::capture_manager::SerializedStreak;
use crate::copy_progress::{CopiesFor, emit_waiting};
use crate::game_process_manager::{LaunchRequest, launch_config, saved_settings};
use crate::launch_error_boxes::watch_for_error_dialogs;
use crate::trimmed_demos::PreviewSource;
use native::log_markdown;
use native::patch::entity_counts::FileId;
use native::patch::launch_settings::RunningGameCheck;
use native::patch::settled_demo::CheckedDemos;
use native::patch::{
    CaptureStreak, PatchJob, PatcherConfig, StreamPatcher, build_preview_patch_jobs,
};
use serde::{Deserialize, Serialize};
use tauri::Manager;

// ── Bookmark Previews (.dodstudio_preview) ─────────────────────────────────────
//
// `build_preview_patch_jobs` (native/src/patch/builder.rs) groups a flat list
// of streaks by `source_demo` and, per demo, injects one `svc_director`
// STUFFTEXT "bookmark" event per selected highlight (plus MATCH_START/DEMO_END)
// into a copy of the original saved as `<stem>_preview.dem` — the events show
// up as named markers when the file is loaded through GoldSrc's `viewdemo` VCR
// UI. Each output file is marked with a hidden `.dodstudio_preview` sidecar so
// it's never mistaken for a real recorded demo. The sidecar holds the identity
// of the file the preview was patched from (`FileId`: size, header hash and
// modified time), so a preview is reused only for that same file, never for
// another demo with the same file name (#1977).
//
// `launch_demo_preview` uses it for a single demo when the game can't play
// the original in place (#434), then launches HLAE via `+viewdemo` against
// the patched preview once it's on disk.

/// Writes the hidden sidecar at `path` holding `source_id`, replacing any
/// sidecar there.
fn write_hidden_sidecar(path: &Path, source_id: &str) -> std::io::Result<()> {
    use std::fs::OpenOptions;
    use std::io::Write;
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_ATTRIBUTE_HIDDEN; also what lets an existing hidden sidecar
        // be replaced (CREATE_ALWAYS refuses one without it).
        options.custom_flags(0x00000002);
    }
    options.open(path)?.write_all(source_id.as_bytes())
}

/// Whether the preview `output` (its sidecar at `sidecar`) was patched from
/// the file `source` names, as that file is now (#1977). A sidecar from
/// before the identity was kept is empty, and a preview of another demo
/// with the same file name, or of this one before it was replaced, holds
/// another identity: neither is reused. A source that can't be read
/// (`None`) matches nothing.
fn preview_is_of(output: &Path, sidecar: &Path, source: Option<&FileId>) -> bool {
    let Some(source) = source else {
        return false;
    };
    output.is_file() && std::fs::read_to_string(sidecar).is_ok_and(|kept| kept == source.as_str())
}

/// Validates the HLAE/hl.exe paths, ensures `<hl_parent>/dod` exists, and
/// builds a minimal `PatcherConfig` carrying just the fields
/// `build_hlae_process` reads (hlae_path/game_path/resolution/
/// goldsrc_hooks_dll_path). `goldsrc_hooks_dll_path` matters only to callers
/// that launch HLAE (`launch_demo_preview`); one that never spawns a process
/// passes `None`.
fn resolve_preview_env(
    hlae_path: &str,
    game_path: &str,
    goldsrc_hooks_dll_path: Option<String>,
) -> Result<(PatcherConfig, PathBuf), String> {
    if hlae_path.trim().is_empty() || game_path.trim().is_empty() {
        return Err(crate::messages::configure_paths_before("previewing"));
    }
    let hlae_p = Path::new(hlae_path);
    let hl_p = Path::new(game_path);
    if !hlae_p.is_file() {
        return Err(crate::messages::HLAE_NOT_FOUND_AT_CONFIGURED_PATH.to_string());
    }
    if !hl_p.is_file() {
        return Err(crate::messages::HL_NOT_FOUND_AT_CONFIGURED_PATH.to_string());
    }

    let dod_dir = native::shared::paths::mod_dir_for_exe(hl_p)
        .ok_or_else(|| crate::messages::COULD_NOT_RESOLVE_DOD_DIRECTORY.to_string())?;
    std::fs::create_dir_all(&dod_dir).map_err(crate::messages::failed_to_create_dod_directory)?;

    let patcher_config = PatcherConfig {
        hlae_path: hlae_path.to_string(),
        game_path: game_path.to_string(),
        goldsrc_hooks_dll_path: crate::updater_manager::allowed_hook_dll(goldsrc_hooks_dll_path),
        ..PatcherConfig::default()
    };
    Ok((patcher_config, dod_dir))
}

/// Builds one bookmark-preview `PatchJob` per source demo present in
/// `streaks` and patches it — unless a previous run already left a
/// `<stem>_preview.dem` patched from this same file, its
/// `.dodstudio_preview` sidecar naming the file ([`preview_is_of`]), in which
/// case that existing file is reused as-is rather than regenerated. Returns the
/// full job list (every source demo, patched or reused — callers need the
/// resolved output path either way) alongside how many were freshly patched
/// this call, for a caller that wants to report "N generated" accurately.
///
/// `trimmed` is the demo's trimmed copy, when it is over the engine's entity
/// limit (#207): the preview is patched from it, after the original is
/// checked, and named for it, so a preview patched from the original earlier
/// is never reused for it.
fn patch_bookmark_previews(
    streaks: Vec<SerializedStreak>,
    dod_dir: &Path,
    patcher_config: &PatcherConfig,
    trimmed: Option<&Path>,
) -> Result<(Vec<PatchJob>, usize), String> {
    if streaks.is_empty() {
        return Err(crate::messages::NO_HIGHLIGHTS_TO_PREVIEW.to_string());
    }
    let mut capture_streaks: Vec<CaptureStreak> =
        streaks.into_iter().map(CaptureStreak::from).collect();
    // Same check as a capture batch (#196): a preview patched from a
    // different file crashes the game the same way. Unwrapped: the toast says
    // "Preview failed" (`STRINGS.IPC.previewFailed`).
    native::patch::check_sources_unchanged(&capture_streaks)?;
    if let Some(copy) = trimmed {
        for streak in &mut capture_streaks {
            streak.source_demo = copy.to_string_lossy().into_owned();
        }
    }
    let jobs = build_preview_patch_jobs(capture_streaks, Some(dod_dir));
    if jobs.is_empty() {
        return Err(crate::messages::FAILED_TO_BUILD_PREVIEW_JOBS.to_string());
    }

    let cancel_token = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut generated = 0usize;
    for job in &jobs {
        let sidecar_path = job
            .output_demo
            .with_extension(native::shared::paths::PREVIEW_SIDECAR_EXT);
        // Taken before the patch reads the file: one changed during it then
        // never matches, and is patched again next time.
        let source_id = FileId::of(Path::new(&job.source_demo));
        if preview_is_of(&job.output_demo, &sidecar_path, source_id.as_ref()) {
            // Already previewed in an earlier session from this same file —
            // the bookmark set is derived purely from this demo's own
            // highlights, which don't change between scans, so there's
            // nothing to regenerate.
            continue;
        }
        if sidecar_path.is_file() {
            // Emptied before the patch overwrites the old preview, so one cut
            // short is still ours (Clear Previews finds it) but matches no demo.
            write_hidden_sidecar(&sidecar_path, "")
                .map_err(crate::messages::failed_to_write_preview_sidecar)?;
        }

        StreamPatcher::new(&job.source_demo, &job.output_demo)
            .patch(job, patcher_config, &cancel_token)
            .map_err(|e| crate::messages::failed_to_patch_preview_demo(&job.source_demo, e))?;

        let kept_id = source_id.as_ref().map_or("", FileId::as_str);
        write_hidden_sidecar(&sidecar_path, kept_id)
            .map_err(crate::messages::failed_to_write_preview_sidecar)?;
        generated += 1;
    }
    Ok((jobs, generated))
}

/// Patches the given demo's highlights into a single bookmarked
/// `<stem>_preview.dem` — reusing one already on disk from an earlier run
/// instead of regenerating it — and immediately launches HLAE against it via
/// `+viewdemo <stem>_preview`.
#[tauri::command]
pub async fn launch_demo_preview(
    app: tauri::AppHandle,
    hlae_path: String,
    game_path: String,
    streaks: Vec<SerializedStreak>,
    goldsrc_hooks_dll_path: Option<String>,
) -> Result<(), String> {
    // The saved resolution, as Launch Game uses it (#358): the preview
    // config otherwise keeps PatcherConfig's 1280x720 default.
    let resolution = {
        let settings_state = app.state::<crate::settings_manager::SettingsManager>();
        let guard = lock_or_recover(&settings_state.inner);
        (guard.resolution_width, guard.resolution_height)
    };
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let (mut patcher_config, dod_dir) =
            resolve_preview_env(&hlae_path, &game_path, goldsrc_hooks_dll_path)?;
        (
            patcher_config.resolution_width,
            patcher_config.resolution_height,
        ) = resolution;
        // Over the engine's entity limit: a trimmed copy plays (#207).
        let first = streaks.first().map(|s| PathBuf::from(&s.source_demo));
        let source = match &first {
            Some(demo) => crate::trimmed_demos::for_preview(&app, demo, &game_path)?,
            None => PreviewSource::default(),
        };
        // The build of the demo's map from Studio's library, for this fresh
        // game only (#1547); out again once it closes, or now on a failure.
        let placement = first
            .as_deref()
            .and_then(|demo| crate::map_builds_manager::place_for_preview(&app, &game_path, demo));
        let launched = launch_preview_game(app, patcher_config, &dod_dir, streaks, first, source);
        crate::map_builds_manager::after_preview_launch(placement, launched.is_ok());
        launched
    }))
    .await
}

/// Starts the game on the preview of `first` (or its trimmed copy, as
/// `source` says): the original in place when the game can play it (#434), or a protocol-47
/// demo's converted copy (#1549), else a patched bookmark preview.
fn launch_preview_game(
    app: tauri::AppHandle,
    patcher_config: PatcherConfig,
    dod_dir: &Path,
    streaks: Vec<SerializedStreak>,
    first: Option<PathBuf>,
    source: PreviewSource,
) -> Result<(), String> {
    // A protocol-47 demo plays its converted copy (#1549); a conversion that
    // fails returns here, and the caller takes the placed map build out.
    let in_place = match source.trimmed.as_deref().or(first.as_deref()) {
        Some(demo) => crate::preview_in_place::plan_playable(&app, &patcher_config, dod_dir, demo)?,
        None => None,
    };
    emit_waiting(
        &app,
        CopiesFor::Preview,
        crate::messages::preview_start::STARTING_PREVIEW,
    );
    if let Some(arg) = in_place {
        return crate::preview_in_place::launch(app, &patcher_config, &arg, source.originals);
    }
    let preview_stem = patched_preview_stem(streaks, dod_dir, &patcher_config, &source)?;

    // With the hook DLL, the demo goes over its pipe once the game is up:
    // on the launch line its map loads before config.cfg/movie.cfg set
    // brightness and gamma, so the world is built darker than the models
    // are lit (#662, the same as #705 for batches). Without the DLL there
    // is no pipe, so the launch line keeps it.
    let line = format!("viewdemo {preview_stem}");
    let over_pipe = patcher_config.goldsrc_hooks_dll().is_some();
    // One read of the games before the launch, for the watcher and the pipe.
    let before_launch = native::sys::process::games();
    let before: Vec<u32> = before_launch.iter().map(|g| g.pid).collect();
    let extra = if over_pipe {
        String::new()
    } else {
        format!("+{line}")
    };
    let mut cmd = patcher_config.build_hlae_process(&extra);
    native::tool_versions::log_hlae_launch(&patcher_config);
    let launcher = native::sys::launcher::Launcher::spawn(&mut cmd)
        .map_err(crate::messages::failed_to_launch_hlae_for_preview)?;
    watch_for_error_dialogs(app, launcher, before_launch);
    if over_pipe {
        std::thread::spawn(move || {
            // It plays the patched file, which Studio wrote, so there is no
            // original left to refuse.
            let no_originals = CheckedDemos::default();
            let _ = crate::preview_in_place::send_when_ready(&before, &[line], &no_originals);
        });
    }

    Ok(())
}

/// Patches the preview of `streaks`' demo, or of its trimmed copy as `source`
/// says ([`patch_bookmark_previews`]), and returns the name `viewdemo` plays it
/// by. `Err` also (logged) when the original it was patched from isn't the file
/// that was checked any more: the preview must not start (#1962).
fn patched_preview_stem(
    streaks: Vec<SerializedStreak>,
    dod_dir: &Path,
    patcher_config: &PatcherConfig,
    source: &PreviewSource,
) -> Result<String, String> {
    let (jobs, _generated) =
        patch_bookmark_previews(streaks, dod_dir, patcher_config, source.trimmed.as_deref())?;
    crate::trimmed_demos::check_originals(&source.originals).inspect_err(|line| {
        log_markdown(&crate::messages::preview_start::preview_not_started(line));
    })?;
    let job = jobs
        .first()
        .ok_or_else(|| crate::messages::FAILED_TO_BUILD_PREVIEW_PATCH_JOB.to_string())?;
    job.output_demo
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::to_string)
        .ok_or_else(|| crate::messages::COULD_NOT_RESOLVE_PREVIEW_FILE_STEM.to_string())
}

/// Launch Preview for a game that is already running (#413): patches the
/// same `<stem>_preview.dem` `launch_demo_preview` would (reusing one already
/// on disk), then, instead of launching a second game, sends
/// `viewdemo <stem>_preview` to the running one over its hook DLL's pipe.
///
/// Resolves to the command sent, or `None` when no running game takes
/// commands -- one Studio didn't start, with its hooks off, or started with
/// other launch settings (#666) -- so the caller can fall back to the
/// "already running" prompt.
#[tauri::command]
pub async fn send_preview_to_running_game(
    app: tauri::AppHandle,
    hlae_path: String,
    game_path: String,
    streaks: Vec<SerializedStreak>,
    goldsrc_hooks_dll_path: Option<String>,
) -> Result<Option<String>, String> {
    let request = LaunchRequest {
        hlae_path: Some(hlae_path.clone()),
        game_path: Some(game_path.clone()),
        goldsrc_hooks_dll_path: goldsrc_hooks_dll_path.clone(),
        ..LaunchRequest::default()
    };
    let launch = launch_config(&saved_settings(&app), &request);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        // Only a game started with the settings a launch would use now: a
        // preview sent to any other plays at the old resolution or install.
        // Nor one another open Studio started, whose Highlights tab would ask
        // that Studio (#1235).
        let pids =
            match native::patch::launch_settings::check_running_game(&launch.launch_settings()) {
                RunningGameCheck::Match { pid } => vec![pid],
                RunningGameCheck::None | RunningGameCheck::Mismatch { .. } => return Ok(None),
            };
        if !pids
            .iter()
            .all(|&pid| native::sys::studio_pipe::game_asks_this_studio(pid))
        {
            log_markdown(crate::messages::preview_start::GAME_STARTED_BY_ANOTHER_STUDIO);
            return Ok(None);
        }
        let (patcher_config, dod_dir) =
            resolve_preview_env(&hlae_path, &game_path, goldsrc_hooks_dll_path)?;
        let first = streaks.first().map(|s| PathBuf::from(&s.source_demo));
        let source = match &first {
            Some(demo) => crate::trimmed_demos::for_preview(&app, demo, &game_path)?,
            None => PreviewSource::default(),
        };
        let in_place = match source.trimmed.as_deref().or(first.as_deref()) {
            Some(demo) => {
                crate::preview_in_place::plan_playable(&app, &patcher_config, &dod_dir, demo)?
            }
            None => None,
        };
        emit_waiting(
            &app,
            CopiesFor::Preview,
            crate::messages::preview_start::STARTING_PREVIEW,
        );
        if let Some(arg) = in_place {
            let sent = crate::preview_in_place::send_to_running(&pids, &arg, &source.originals);
            if let (Ok(Some(_)), Some(demo)) = (&sent, &first) {
                crate::map_builds_manager::warn_for_open_game(&app, &game_path, demo);
            }
            return sent;
        }
        let preview_stem = patched_preview_stem(streaks, &dod_dir, &patcher_config, &source)?;

        let command = format!("viewdemo {preview_stem}");
        for pid in pids {
            match native::sys::game_remote::send_console_commands(
                pid,
                std::slice::from_ref(&command),
            )
            .map_err(crate::messages::failed_to_send_to_running_game)?
            {
                native::sys::game_remote::Sent::Delivered => {
                    log_markdown(&crate::messages::preview_start::sent_to_running_game(
                        &command, pid,
                    ));
                    // That game keeps the map builds it has loaded (#1547).
                    if let Some(demo) = &first {
                        crate::map_builds_manager::warn_for_open_game(&app, &game_path, demo);
                    }
                    return Ok(Some(command));
                }
                native::sys::game_remote::Sent::NotListening => continue,
            }
        }
        Ok(None)
    }))
    .await
}

// ── Clear Previews audit (orphaned *_preview.dem sweep) ────────────────────────
//
// Bookmark previews (see the block comment above `patch_bookmark_previews`)
// pile up in `<hl>/dod` across capture sessions when `auto_clear_previews`
// is off. These two commands back the "Clear Previews" audit modal: scan for
// leftovers and let the user purge them on confirmation. A file only counts
// as an orphaned preview if it still carries its hidden `.dodstudio_preview`
// sidecar — the same marker `patch_bookmark_previews` stamps on every file
// it generates — so a real demo that happens to end in `_preview.dem` is
// never swept up.

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewFileSummary {
    pub demo_path: String,
    pub sidecar_path: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub modified_unix_secs: f64,
}

/// Resolves the game folder to sweep (`dod` unless the Game folder setting
/// says otherwise, #402), accepting either an `hl.exe` path or that folder
/// itself (mirrors `resolve_preview_env`'s hl.exe-relative resolution, but
/// tolerates being pointed at the folder directly since the frontend may pass
/// either).
fn resolve_dod_dir_for_sweep(game_dir: &str) -> Result<PathBuf, String> {
    let p = Path::new(game_dir);
    if p.is_file() {
        return native::shared::paths::mod_dir_for_exe(p)
            .ok_or_else(|| crate::messages::COULD_NOT_RESOLVE_DOD_DIRECTORY.to_string());
    }
    if p.is_dir() {
        let game_folder = native::shared::paths::game_folder();
        let is_dod_dir = p
            .file_name()
            .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&game_folder));
        if is_dod_dir {
            return Ok(p.to_path_buf());
        }
        return Ok(native::shared::paths::mod_dir(p));
    }
    Err(crate::messages::game_directory_not_found(game_dir))
}

/// Sweeps `<hl>/dod` for orphaned bookmark-preview demos and reports them
/// (with combined demo + sidecar size) for the audit modal.
#[tauri::command]
pub async fn scan_orphaned_previews(game_dir: String) -> Result<Vec<PreviewFileSummary>, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let dod_dir = resolve_dod_dir_for_sweep(&game_dir)?;
        if !dod_dir.is_dir() {
            return Ok(Vec::new());
        }

        let entries =
            std::fs::read_dir(&dod_dir).map_err(crate::messages::failed_to_read_dod_directory)?;

        let mut results = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let file_name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            if !file_name.to_lowercase().ends_with("_preview.dem") {
                continue;
            }

            let Some(sidecar_path) = native::shared::paths::preview_sidecar(&path) else {
                continue;
            };

            let demo_meta = match std::fs::metadata(&path) {
                Ok(m) => m,
                Err(_) => continue,
            };
            let sidecar_size = std::fs::metadata(&sidecar_path)
                .map(|m| m.len())
                .unwrap_or(0);
            let modified_unix_secs = demo_meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);

            results.push(PreviewFileSummary {
                demo_path: path.to_string_lossy().to_string(),
                sidecar_path: sidecar_path.to_string_lossy().to_string(),
                file_name,
                size_bytes: demo_meta.len() + sidecar_size,
                modified_unix_secs,
            });
        }

        results.sort_by(|a, b| a.file_name.cmp(&b.file_name));
        Ok(results)
    }))
    .await
}

/// Deletes the given orphaned preview demos and their `.dodstudio_preview`
/// sidecars. `file_paths` must be `demo_path` values as reported by
/// `scan_orphaned_previews` — anything not ending in `_preview.dem` is
/// skipped rather than deleted. Returns the count of demo files removed; a
/// missing sidecar does not fail the entry.
#[tauri::command]
pub async fn delete_orphaned_previews(file_paths: Vec<String>) -> Result<u32, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let mut deleted: u32 = 0;
        for demo_path in file_paths {
            let path = PathBuf::from(&demo_path);
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if !file_name.to_lowercase().ends_with("_preview.dem") {
                continue;
            }

            let sidecar_path = native::shared::paths::preview_sidecar(&path);
            let demo_removed = std::fs::remove_file(&path).is_ok();
            if let Some(sidecar_path) = sidecar_path {
                let _ = std::fs::remove_file(&sidecar_path);
            }

            if demo_removed {
                deleted += 1;
            }
        }
        Ok(deleted)
    }))
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The original is checked again after the patch, which reads its
    /// trimmed copy: here a preview of the copy reused from an earlier run.
    #[test]
    fn a_demo_replaced_before_its_patched_preview_starts_stops_it() {
        let mut demo = crate::test_support::CheckedDemo::new("patched_preview");
        let copies = crate::test_support::Scratch::new("patched_preview_copies");
        let copy = copies.join("a_trimmed.dem");
        std::fs::write(&copy, b"HLDEMO").unwrap();
        // A preview of the copy from an earlier run, so nothing has to be
        // patched.
        let game = crate::test_support::Scratch::new("patched_preview_game");
        let preview = game.join("a_trimmed_preview.dem");
        std::fs::write(&preview, b"HLDEMO").unwrap();
        let sidecar = native::shared::paths::PREVIEW_SIDECAR_EXT;
        let copy_id = FileId::of(&copy).unwrap();
        write_hidden_sidecar(&preview.with_extension(sidecar), copy_id.as_str()).unwrap();
        let streak: SerializedStreak = serde_json::from_value(serde_json::json!({
            "source_demo": demo.path, "target_player": null, "player_index": 0,
            "start_tick": 10, "end_tick": 20, "start_index": 10, "end_index": 20,
            "kill_count": 1, "kills": [[15, 1.5, "kar"]], "viewdemo_times": [1.5],
            "timeline_string": "", "duration_string": "",
            "total_demo_frames": 100, "demo_fps": 100.0,
        }))
        .unwrap();
        let source = PreviewSource {
            trimmed: Some(copy),
            originals: std::mem::take(&mut demo.originals),
        };
        let stem = || {
            let config = PatcherConfig::default();
            patched_preview_stem(vec![streak.clone()], &game, &config, &source)
        };
        assert_eq!(stem(), Ok("a_trimmed_preview".to_string()));
        demo.replace();
        let line = stem().unwrap_err();
        assert!(line.starts_with("a.dem could not be read"), "{line}");
    }

    /// A one-highlight streak of `demo`, with no source key, so the patch
    /// is not refused for it.
    fn streak_of(demo: &Path) -> SerializedStreak {
        serde_json::from_value(serde_json::json!({
            "source_demo": demo, "target_player": null, "player_index": 0,
            "start_tick": 10, "end_tick": 20, "start_index": 10, "end_index": 20,
            "kill_count": 1, "kills": [[15, 1.5, "kar"]], "viewdemo_times": [1.5],
            "timeline_string": "", "duration_string": "",
            "total_demo_frames": 100, "demo_fps": 100.0,
        }))
        .unwrap()
    }

    /// With no trimmed copy, where most previews run: a preview reused from
    /// an earlier run, then the demo replaced under its name, is patched
    /// again or refused, never started on the old preview (#1977).
    #[test]
    fn a_demo_replaced_before_its_preview_starts_stops_it_with_no_copy() {
        let mut demo = crate::test_support::CheckedDemo::new("preview_no_copy");
        let game = crate::test_support::Scratch::new("preview_no_copy_game");
        let preview = game.join("a_preview.dem");
        std::fs::write(&preview, b"HLDEMO").unwrap();
        let sidecar = preview.with_extension(native::shared::paths::PREVIEW_SIDECAR_EXT);
        let demo_id = FileId::of(&demo.path).unwrap();
        write_hidden_sidecar(&sidecar, demo_id.as_str()).unwrap();
        let streak = streak_of(&demo.path);
        let source = PreviewSource {
            trimmed: None,
            originals: std::mem::take(&mut demo.originals),
        };
        let stem = || {
            let config = PatcherConfig::default();
            patched_preview_stem(vec![streak.clone()], &game, &config, &source)
        };
        assert_eq!(stem(), Ok("a_preview".to_string()));
        demo.replace();
        // Either the re-patch of the stand-in fails, or the original's check
        // after it refuses: no viewdemo stem comes back.
        let refused = stem();
        assert!(refused.is_err(), "{refused:?}");
    }

    /// The issue's case through the patch itself: a second demo with the
    /// first's file name is patched over the first's preview and its sidecar
    /// names it; previewed again, that preview is reused (#1977).
    #[test]
    fn a_second_demo_with_the_same_name_is_patched_and_its_sidecar_names_it() {
        let dir = crate::test_support::Scratch::new("preview_same_name_patched");
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-fixtures/ci_fixture.dem");
        let (first, second) = (dir.join("one").join("a.dem"), dir.join("two").join("a.dem"));
        // Copies keep the fixture's modified time: each gets its own, so the
        // two are told apart as two recordings with one name would be.
        for (demo, secs) in [(&first, 1_000_000_000), (&second, 1_100_000_000)] {
            std::fs::create_dir_all(demo.parent().unwrap()).unwrap();
            std::fs::copy(&fixture, demo).unwrap();
            let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
            std::fs::File::options()
                .write(true)
                .open(demo)
                .and_then(|file| file.set_modified(at))
                .unwrap();
        }
        let game = dir.join("dod");
        std::fs::create_dir_all(&game).unwrap();
        let patch = |demo: &Path| {
            let config = PatcherConfig::default();
            let (jobs, generated) =
                patch_bookmark_previews(vec![streak_of(demo)], &game, &config, None).unwrap();
            (jobs[0].output_demo.clone(), generated)
        };
        let (preview, generated) = patch(&first);
        assert_eq!(generated, 1);
        assert_eq!(patch(&second), (preview.clone(), 1));
        let sidecar = preview.with_extension(native::shared::paths::PREVIEW_SIDECAR_EXT);
        assert_eq!(
            std::fs::read_to_string(&sidecar).unwrap(),
            FileId::of(&second).unwrap().as_str()
        );
        assert_eq!(patch(&second), (preview, 0));
    }

    /// Two demos named `a.dem` in two folders, and a preview patched from
    /// the first in the game's folder.
    struct SameNames {
        first: PathBuf,
        second: PathBuf,
        preview: PathBuf,
        sidecar: PathBuf,
        _dir: crate::test_support::Scratch,
    }

    impl SameNames {
        fn new(tag: &str) -> Self {
            let dir = crate::test_support::Scratch::new(format_args!("preview_same_name_{tag}"));
            let (first, second) = (dir.join("one").join("a.dem"), dir.join("two").join("a.dem"));
            for (demo, bytes) in [
                (&first, &b"HLDEMO one"[..]),
                (&second, &b"HLDEMO two, longer"[..]),
            ] {
                std::fs::create_dir_all(demo.parent().unwrap()).unwrap();
                std::fs::write(demo, bytes).unwrap();
            }
            let preview = dir.join("a_preview.dem");
            std::fs::write(&preview, b"HLDEMO").unwrap();
            let sidecar = preview.with_extension(native::shared::paths::PREVIEW_SIDECAR_EXT);
            let first_id = FileId::of(&first).unwrap();
            write_hidden_sidecar(&sidecar, first_id.as_str()).unwrap();
            Self {
                first,
                second,
                preview,
                sidecar,
                _dir: dir,
            }
        }

        fn is_of(&self, demo: &Path) -> bool {
            preview_is_of(&self.preview, &self.sidecar, FileId::of(demo).as_ref())
        }
    }

    #[test]
    fn a_preview_is_reused_for_the_demo_it_was_patched_from() {
        let s = SameNames::new("same");
        assert!(s.is_of(&s.first));
    }

    #[test]
    fn a_preview_of_another_demo_with_the_same_file_name_is_not_reused() {
        let s = SameNames::new("other");
        assert!(!s.is_of(&s.second));
    }

    #[test]
    fn a_preview_of_a_demo_since_replaced_under_its_name_is_not_reused() {
        let s = SameNames::new("replaced");
        std::fs::write(&s.first, b"HLDEMO one, recorded again").unwrap();
        assert!(!s.is_of(&s.first));
    }

    #[test]
    fn a_preview_from_before_the_sidecar_named_its_demo_is_not_reused() {
        let s = SameNames::new("empty");
        write_hidden_sidecar(&s.sidecar, "").unwrap();
        assert!(!s.is_of(&s.first));
    }

    /// Clear Previews still finds a preview by its sidecar, whatever the
    /// sidecar holds.
    #[test]
    fn a_sidecar_naming_its_demo_still_marks_the_preview_as_studios() {
        let s = SameNames::new("marked");
        assert_eq!(
            native::shared::paths::preview_sidecar(&s.preview),
            Some(s.sidecar.clone())
        );
    }
}
