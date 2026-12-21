// demo_preview.rs
// Launch Preview: the game plays the original demo (or its trimmed or
// converted copy) and opens the in-game window's Highlights tab, in a game
// started for it or one already running (`preview_in_place`, #434). Nothing
// is patched: a demo the game can't play where it is is refused, saying why
// (#2269).

use lock_recover::lock_or_recover;
use std::path::{Path, PathBuf};

use crate::capture_manager::SerializedStreak;
use crate::copy_progress::{CopiesFor, emit_waiting};
use crate::game_process_manager::{LaunchRequest, launch_config, saved_settings};
use crate::trimmed_demos::PreviewSource;
use native::log_markdown;
use native::patch::PatcherConfig;
use native::patch::launch_settings::RunningGameCheck;
use tauri::Manager;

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

/// Starts the game on the demo of `streaks` and opens its Highlights tab
/// (`preview_in_place::launch`). `Err` (logged) says why it didn't start.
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
        // The `<stem>_preview.dem` copies an older Launch Preview patched.
        if let Some(game_root) = Path::new(&game_path).parent() {
            native::shared::paths::remove_old_previews(game_root);
        }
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
        let launched = launch_preview_game(app, patcher_config, &dod_dir, first, source);
        crate::map_builds_manager::after_preview_launch(placement, launched.is_ok());
        launched
    }))
    .await
}

/// Starts the game on the preview of `first` (or its trimmed copy, as
/// `source` says): the original in place, or a protocol-47 demo's converted
/// copy (#1549). `Err` (logged) when the game can't play it, and nothing
/// starts.
fn launch_preview_game(
    app: tauri::AppHandle,
    patcher_config: PatcherConfig,
    dod_dir: &Path,
    first: Option<PathBuf>,
    source: PreviewSource,
) -> Result<(), String> {
    // A protocol-47 demo plays its converted copy (#1549); a conversion that
    // fails returns here, and the caller takes the placed map build out.
    let arg = playable_arg(&app, &patcher_config, dod_dir, first.as_deref(), &source)?;
    emit_waiting(
        &app,
        CopiesFor::Preview,
        crate::messages::preview_start::STARTING_PREVIEW,
    );
    crate::preview_in_place::launch(app, &patcher_config, &arg, source.originals)
}

/// The `viewdemo` argument the game plays the preview of `first` by (its
/// trimmed copy, as `source` says). `Err` (logged) says why there is none:
/// no highlights, no hook DLL, or a demo the game can't reach (#2269).
fn playable_arg(
    app: &tauri::AppHandle,
    patcher_config: &PatcherConfig,
    dod_dir: &Path,
    first: Option<&Path>,
    source: &PreviewSource,
) -> Result<String, String> {
    let Some(demo) = source.trimmed.as_deref().or(first) else {
        return Err(crate::messages::NO_HIGHLIGHTS_TO_PREVIEW.to_string());
    };
    crate::preview_in_place::plan_playable(app, patcher_config, dod_dir, demo).inspect_err(|line| {
        log_markdown(&crate::messages::preview_start::preview_not_started(line))
    })
}

/// Launch Preview for a game that is already running (#413): instead of
/// launching a second game, sends the demo `launch_demo_preview` would play
/// to the running one over its hook DLL's pipe, and opens its Highlights tab.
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
        let arg = playable_arg(&app, &patcher_config, &dod_dir, first.as_deref(), &source)?;
        emit_waiting(
            &app,
            CopiesFor::Preview,
            crate::messages::preview_start::STARTING_PREVIEW,
        );
        let sent = crate::preview_in_place::send_to_running(&pids, &arg, &source.originals);
        if let (Ok(Some(_)), Some(demo)) = (&sent, &first) {
            // That game keeps the map builds it has loaded (#1547).
            crate::map_builds_manager::warn_for_open_game(&app, &game_path, demo);
        }
        sent
    }))
    .await
}
