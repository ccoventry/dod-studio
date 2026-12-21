// demo_preview.rs
// Launch Preview: the game plays the original demo (or its trimmed or
// converted copy) and opens the in-game window's Highlights tab, in a game
// started for it or one already running (`preview_in_place`, #434). Nothing
// is patched: a demo the game can't play where it is is refused, saying why
// (#2269).

use lock_recover::lock_or_recover;
use serde::Serialize;
use std::path::{Path, PathBuf};

use crate::capture_manager::SerializedStreak;
use crate::copy_progress::{CopiesFor, emit_waiting};
use crate::game_process_manager::{LaunchRequest, launch_config, saved_settings};
use crate::trimmed_demos::PreviewSource;
use native::log_markdown;
use native::patch::PatcherConfig;
use native::patch::launch_settings::RunningGameCheck;
use tauri::Manager;

/// Why Launch Preview didn't start, as the page reads it: the text to show,
/// and whether the demo was refused (no hook DLL, no highlights, a path the
/// game can't open) rather than a step failing. A refusal offers no
/// relaunch: starting the game again would be refused the same way (#2269).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PreviewError {
    pub message: String,
    pub refused: bool,
}

impl From<String> for PreviewError {
    fn from(message: String) -> Self {
        Self {
            message,
            refused: false,
        }
    }
}

impl PreviewError {
    /// A refusal, logged as the preview not starting.
    pub fn refused(line: String) -> Self {
        log_markdown(&crate::messages::preview_start::preview_not_started(&line));
        Self {
            message: line,
            refused: true,
        }
    }
}

/// Refuses the preview before anything is read or placed when there is no
/// hook DLL to play it (#2269).
fn needs_hook_dll(patcher_config: &PatcherConfig) -> Result<(), PreviewError> {
    match patcher_config.goldsrc_hooks_dll() {
        Some(_) => Ok(()),
        None => Err(PreviewError::refused(
            crate::messages::preview_start::PREVIEW_NEEDS_HOOK_DLL.to_string(),
        )),
    }
}

/// Clears the `<stem>_preview.dem` copies an older Studio patched, keeping
/// the demo this preview plays (`native::shared::paths::remove_old_previews`).
fn remove_old_previews(game_path: &str, first: Option<&Path>, source: &PreviewSource) {
    if let Some(game_root) = Path::new(game_path).parent() {
        let keep: Vec<&Path> = first.into_iter().chain(source.trimmed.as_deref()).collect();
        native::shared::paths::remove_old_previews(game_root, &keep);
    }
}

/// Validates the HLAE/hl.exe paths, ensures `<hl_parent>/dod` exists, and
/// builds a minimal `PatcherConfig` carrying just the fields
/// `build_hlae_process` and `preview_in_place` read (hlae_path/game_path/
/// resolution/goldsrc_hooks_dll_path): both commands need the hook DLL,
/// which plays every preview.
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

/// Starts the game on the demo of `streaks` and opens its Highlights tab
/// (`preview_in_place::launch`). `Err` says why it didn't start; a refusal
/// is logged.
#[tauri::command]
pub async fn launch_demo_preview(
    app: tauri::AppHandle,
    hlae_path: String,
    game_path: String,
    streaks: Vec<SerializedStreak>,
    goldsrc_hooks_dll_path: Option<String>,
) -> Result<(), PreviewError> {
    // The saved resolution, as Launch Game uses it (#358): the preview
    // config otherwise keeps PatcherConfig's 1280x720 default.
    let resolution = {
        let settings_state = app.state::<crate::settings_manager::SettingsManager>();
        let guard = lock_or_recover(&settings_state.inner);
        (guard.resolution_width, guard.resolution_height)
    };
    tokio::task::spawn_blocking(move || -> Result<(), PreviewError> {
        let (mut patcher_config, dod_dir) =
            resolve_preview_env(&hlae_path, &game_path, goldsrc_hooks_dll_path)?;
        needs_hook_dll(&patcher_config)?;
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
        remove_old_previews(&game_path, first.as_deref(), &source);
        // The build of the demo's map from Studio's library, for this fresh
        // game only (#1547); out again once it closes, or now on a failure.
        let placement = first
            .as_deref()
            .and_then(|demo| crate::map_builds_manager::place_for_preview(&app, &game_path, demo));
        let launched = launch_preview_game(app, patcher_config, &dod_dir, first, source);
        crate::map_builds_manager::after_preview_launch(placement, launched.is_ok());
        launched
    })
    .await
    .map_err(|e| PreviewError::from(crate::messages::background_task_crashed(e)))?
}

/// Starts the game on the preview of `first` (or its trimmed copy, as
/// `source` says): the original in place, or a protocol-47 demo's converted
/// copy (#1549). `Err` when the game can't play it, and nothing starts.
fn launch_preview_game(
    app: tauri::AppHandle,
    patcher_config: PatcherConfig,
    dod_dir: &Path,
    first: Option<PathBuf>,
    source: PreviewSource,
) -> Result<(), PreviewError> {
    // A protocol-47 demo plays its converted copy (#1549); a conversion that
    // fails returns here, and the caller takes the placed map build out.
    let arg = playable_arg(&app, &patcher_config, dod_dir, first.as_deref(), &source)?;
    emit_waiting(
        &app,
        CopiesFor::Preview,
        crate::messages::preview_start::STARTING_PREVIEW,
    );
    crate::preview_in_place::launch(app, &patcher_config, &arg, source.originals)
        .map_err(PreviewError::from)
}

/// The `viewdemo` argument the game plays the preview of `first` by (its
/// trimmed copy, as `source` says), once the page has been told a trimmed
/// copy plays. `Err` says why there is none: no highlights, or a demo the
/// game can't reach (#2269).
fn playable_arg(
    app: &tauri::AppHandle,
    patcher_config: &PatcherConfig,
    dod_dir: &Path,
    first: Option<&Path>,
    source: &PreviewSource,
) -> Result<String, PreviewError> {
    let Some(original) = first else {
        return Err(PreviewError::refused(
            crate::messages::NO_HIGHLIGHTS_TO_PREVIEW.to_string(),
        ));
    };
    let arg = crate::preview_in_place::plan_playable(
        app,
        patcher_config,
        dod_dir,
        original,
        source.trimmed.as_deref(),
    )?;
    source.announce_copy(app);
    Ok(arg)
}

/// Launch Preview for a game that is already running (#413): instead of
/// launching a second game, sends the demo `launch_demo_preview` would play
/// to the running one over its hook DLL's pipe, and opens its Highlights tab.
///
/// Resolves to the command sent, or `None` when no running game takes
/// commands -- one Studio didn't start, with its hooks off, or started with
/// other launch settings (#666) -- so the caller can fall back to the
/// "already running" prompt. A refusal is not such a case: it is an `Err`
/// with `refused` set, and the page offers no relaunch.
#[tauri::command]
pub async fn send_preview_to_running_game(
    app: tauri::AppHandle,
    hlae_path: String,
    game_path: String,
    streaks: Vec<SerializedStreak>,
    goldsrc_hooks_dll_path: Option<String>,
) -> Result<Option<String>, PreviewError> {
    let request = LaunchRequest {
        hlae_path: Some(hlae_path.clone()),
        game_path: Some(game_path.clone()),
        goldsrc_hooks_dll_path: goldsrc_hooks_dll_path.clone(),
        ..LaunchRequest::default()
    };
    let launch = launch_config(&saved_settings(&app), &request);
    tokio::task::spawn_blocking(move || -> Result<Option<String>, PreviewError> {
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
        needs_hook_dll(&patcher_config)?;
        let first = streaks.first().map(|s| PathBuf::from(&s.source_demo));
        let source = match &first {
            Some(demo) => crate::trimmed_demos::for_preview(&app, demo, &game_path)?,
            None => PreviewSource::default(),
        };
        remove_old_previews(&game_path, first.as_deref(), &source);
        let arg = playable_arg(&app, &patcher_config, &dod_dir, first.as_deref(), &source)?;
        emit_waiting(
            &app,
            CopiesFor::Preview,
            crate::messages::preview_start::STARTING_PREVIEW,
        );
        let sent = crate::preview_in_place::send_to_running(&pids, &arg, &source.originals)?;
        if let (Some(_), Some(demo)) = (&sent, &first) {
            // That game keeps the map builds it has loaded (#1547).
            crate::map_builds_manager::warn_for_open_game(&app, &game_path, demo);
        }
        Ok(sent)
    })
    .await
    .map_err(|e| PreviewError::from(crate::messages::background_task_crashed(e)))?
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page tells a refusal from a failure by `refused` (`preview_error.js`).
    #[test]
    fn a_refusal_says_so_and_a_failure_does_not() {
        let failed = PreviewError::from("pipe closed".to_string());
        assert!(!failed.refused);
        let refused = PreviewError::refused("no".to_string());
        assert!(refused.refused);
        assert_eq!(
            serde_json::to_value(&refused).unwrap(),
            serde_json::json!({ "message": "no", "refused": true })
        );
    }
}
