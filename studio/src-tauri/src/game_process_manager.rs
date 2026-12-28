// game_process_manager.rs
// The game, HLAE and Steam as processes: Launch Game, reusing or closing a
// game that is already running, and the running-process guard. Watching a
// launch for the game's error boxes is `launch_error_boxes.rs`.

use lock_recover::lock_or_recover;
use std::path::Path;

use native::log_markdown;
use native::patch::PatcherConfig;
use native::patch::launch_settings::RunningGameCheck;
use serde::Deserialize;
use tauri::Manager;

/// Process ids of every running `hl.exe` -- the games Studio could be talking
/// to. `hlae.exe` is left out: it is the launcher, not the game.
pub(crate) fn running_game_pids() -> Vec<u32> {
    native::sys::process::game_pids()
}

// ── Standalone Game Launch ──────────────────────────────────────────────────────
//
// Boots the GoldSrc engine environment through HLAE without a demo loaded —
// same `build_hlae_process` plumbing as the preview launchers
// (demo_preview.rs), minus any `+playdemo`/`+viewdemo` engine arg. Reads the persisted `AppSettings`
// (not an IPC payload) since this is a standalone action triggered from the
// global actions area rather than the per-demo detail pane.

/// Launches HLAE directly against `hl.exe` with no demo loaded, applying the
/// persisted resolution/HUD configuration from `AppSettings`, with `request`
/// over it: an open project's own window size (#1085). Deliberately
/// does not apply Initial Commands: this button is for quickly opening
/// HLAE+DoD, not for reproducing a capture batch's config state, and Initial
/// Commands lack the guaranteed-last-word property here that they have in a
/// real batch (no demo to STUFFTEXT-inject into, so they would just be raw
/// command-line args that config.cfg/movie.cfg can still override).
#[tauri::command]
pub async fn launch_standalone_game(
    app: tauri::AppHandle,
    request: Option<LaunchRequest>,
) -> Result<(), String> {
    launch_game_watched(app, request.unwrap_or_default())
        .await
        .map(|_| ())
}

/// Launch Game's launch, and the watch on it, for a caller that waits on the
/// game (Review highlights, #1598).
pub(crate) async fn launch_game_watched(
    app: tauri::AppHandle,
    request: LaunchRequest,
) -> Result<crate::launch_error_boxes::LaunchWatch, String> {
    let settings = saved_settings(&app);

    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        if settings.hlae_path.trim().is_empty() || settings.hl_path.trim().is_empty() {
            return Err(crate::messages::configure_paths_before("launching"));
        }
        if !Path::new(&settings.hlae_path).is_file() {
            return Err(crate::messages::HLAE_NOT_FOUND_AT_CONFIGURED_PATH.to_string());
        }
        if !Path::new(&settings.hl_path).is_file() {
            return Err(crate::messages::HL_NOT_FOUND_AT_CONFIGURED_PATH.to_string());
        }

        let patcher_config = launch_config(&settings, &request);
        let mut cmd = patcher_config.build_hlae_process("");
        native::tool_versions::log_hlae_launch(&patcher_config);
        native::problem_report::console_log::note_launch(Path::new(&patcher_config.game_path));
        let before_launch = native::sys::process::games();
        let launcher = native::sys::launcher::Launcher::spawn(&mut cmd)
            .map_err(crate::messages::failed_to_launch_hlae)?;
        let watch =
            crate::launch_error_boxes::watch_for_error_dialogs(app, launcher, before_launch);
        // Configuration > Players' box (#428), once the game takes commands.
        crate::players_tab::send_when_listening(settings.players.use_in_game);

        Ok(watch)
    }))
    .await
}

// ── Reusing a running game (#666) ─────────────────────────────────────────────
//
// Some settings only take effect when the game starts (which install, the
// resolution). Every path that would reuse a running game first checks it
// was started with the settings a launch would use now; one that wasn't is
// closed and started again, after the frontend asks.

pub(crate) fn saved_settings(app: &tauri::AppHandle) -> crate::settings_manager::AppSettings {
    let settings_state = app.state::<crate::settings_manager::SettingsManager>();
    let guard = lock_or_recover(&settings_state.inner);
    guard.clone()
}

/// Launch settings a caller has that may not be saved yet: Launch Preview's
/// paths, a capture batch's payload. Anything left out comes from the saved
/// settings, as Launch Game and Review use them.
#[derive(Debug, Default, Clone, Deserialize)]
pub struct LaunchRequest {
    #[serde(default)]
    pub hlae_path: Option<String>,
    #[serde(default)]
    pub game_path: Option<String>,
    #[serde(default)]
    pub goldsrc_hooks_dll_path: Option<String>,
    #[serde(default)]
    pub resolution_width: Option<i32>,
    #[serde(default)]
    pub resolution_height: Option<i32>,
}

/// The config a launch from `settings` with `request` on top starts the game
/// with: Launch Game launches from exactly this, and the running-game check
/// compares against it.
pub(crate) fn launch_config(
    settings: &crate::settings_manager::AppSettings,
    request: &LaunchRequest,
) -> PatcherConfig {
    let pick = |given: &Option<String>, saved: &str| {
        given
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| saved.to_string())
    };
    PatcherConfig {
        hlae_path: pick(&request.hlae_path, &settings.hlae_path),
        game_path: pick(&request.game_path, &settings.hl_path),
        resolution_width: request
            .resolution_width
            .unwrap_or(settings.resolution_width),
        resolution_height: request
            .resolution_height
            .unwrap_or(settings.resolution_height),
        ffmpeg_capture: settings.ffmpeg_capture,
        ffmpeg_capture_codec: native::patch::CaptureCodec::from_str_id(
            &settings.ffmpeg_capture_codec,
        ),
        goldsrc_hooks_dll_path: crate::updater_manager::allowed_hook_dll(
            request
                .goldsrc_hooks_dll_path
                .clone()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| settings.goldsrc_hooks_dll_path.clone()),
        ),
        ..PatcherConfig::default()
    }
}

/// Whether a game is running, and whether it was started with the launch
/// settings `request` (over the saved ones) would start one with.
#[tauri::command]
pub async fn check_running_game(
    app: tauri::AppHandle,
    request: Option<LaunchRequest>,
) -> Result<RunningGameCheck, String> {
    let launch = launch_config(&saved_settings(&app), &request.unwrap_or_default());
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let check = native::patch::launch_settings::check_running_game(&launch.launch_settings());
        if let RunningGameCheck::Mismatch {
            pid,
            running,
            wanted,
            differs,
        } = &check
        {
            log_markdown(&crate::messages::game_process::launch_game_other_settings(
                *pid,
                differs,
                &running.exe,
                running.width,
                running.height,
                &wanted.exe,
                launch.resolution_width,
                launch.resolution_height,
                format!(
                    "{}{}",
                    hook_dll_log(running, wanted, differs),
                    data_folder_log(running, wanted, differs)
                ),
            ));
        }
        Ok(check)
    }))
    .await
}

/// The hook DLL part of the activity log's mismatch line (#1143), empty when
/// the hook DLL is not what differs.
fn hook_dll_log(
    running: &native::patch::launch_settings::GameLaunch,
    wanted: &native::patch::launch_settings::GameLaunch,
    differs: &[native::patch::launch_settings::LaunchDifference],
) -> String {
    use native::patch::launch_settings::LaunchDifference;
    let side = |launch: &native::patch::launch_settings::GameLaunch| {
        crate::messages::game_process::launch_hook_side(
            launch
                .hook_build
                .as_deref()
                .unwrap_or("from before build ids"),
            launch.hook_dll.as_deref().unwrap_or("?"),
        )
    };
    if differs.contains(&LaunchDifference::HookUnreadable) {
        crate::messages::game_process::launch_hook_unreadable(side(wanted))
    } else if differs.contains(&LaunchDifference::HookDll)
        || differs.contains(&LaunchDifference::HookBuild)
    {
        crate::messages::game_process::launch_hook_differs(side(running), side(wanted))
    } else {
        String::new()
    }
}

/// The data folder part of the activity log's mismatch line (#1923), empty
/// when the hook's data folder is not what differs.
fn data_folder_log(
    running: &native::patch::launch_settings::GameLaunch,
    wanted: &native::patch::launch_settings::GameLaunch,
    differs: &[native::patch::launch_settings::LaunchDifference],
) -> String {
    use native::patch::launch_settings::LaunchDifference;
    if !differs.contains(&LaunchDifference::DataFolder) {
        return String::new();
    }
    crate::messages::game_process::launch_data_folder_differs(
        running.data_folder.as_deref().unwrap_or("?"),
        wanted.data_folder.as_deref().unwrap_or("?"),
    )
}

/// The open game a capture batch can run in instead of Force Relaunch
/// (#725), by PID, or `None` when it needs a fresh game. The activity log
/// says why not (`native::patch::batch_reuse`).
#[tauri::command]
pub async fn running_game_for_batch(
    app: tauri::AppHandle,
    request: Option<LaunchRequest>,
    capture_mode: String,
    hook_runs_batch: bool,
) -> Result<Option<u32>, String> {
    let launch = launch_config(&saved_settings(&app), &request.unwrap_or_default());
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        Ok(open_game_for_batch(
            &launch,
            native::patch::CaptureMode::from_str_id(&capture_mode),
            hook_runs_batch,
        )
        .ok())
    }))
    .await
}

/// The open game a batch launched with `launch` would run in (#725), or why
/// none can take it (`batch_reuse::game_to_reuse`); either is logged. Blocks:
/// it reads the game's modules and asks its pipe. Also Watch in Game's
/// (#2113).
pub(crate) fn open_game_for_batch(
    launch: &PatcherConfig,
    capture_mode: native::patch::CaptureMode,
    hook_runs_batch: bool,
) -> Result<u32, String> {
    use native::patch::batch_reuse::{ReuseFacts, game_to_reuse};
    let running = native::patch::launch_settings::check_running_game(&launch.launch_settings());
    let pid = match &running {
        RunningGameCheck::Match { pid } | RunningGameCheck::Mismatch { pid, .. } => Some(*pid),
        RunningGameCheck::None => None,
    };
    let modules = pid.and_then(native::sys::modules::loaded_modules);
    let pipe_answers = pid.is_some_and(|pid| {
        matches!(
            native::sys::game_remote::send_console_commands(pid, &[]),
            Ok(native::sys::game_remote::Sent::Delivered)
        )
    });
    let hook_dll = launch.goldsrc_hooks_dll();
    let verdict = game_to_reuse(&ReuseFacts {
        hook_runs_batch,
        capture_mode,
        running: &running,
        hook_dll: hook_dll.as_deref(),
        modules: modules.as_deref(),
        pipe_answers,
        asks_this_studio: pid.is_some_and(native::sys::studio_pipe::game_asks_this_studio),
    });
    match &verdict {
        Ok(pid) => log_markdown(&crate::messages::game_process::launch_batch_reuses_game(
            *pid,
        )),
        Err(why) => {
            log_markdown(&crate::messages::game_process::launch_open_game_cannot_take_batch(why))
        }
    }
    verdict
}

/// How long a game gets to close before the restart gives up.
const CLOSE_GAME_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Closes game `pid` so it can start again with the settings Studio has now,
/// and resolves once it has gone.
#[tauri::command]
pub async fn close_running_game(pid: u32) -> Result<(), String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        log_markdown(&crate::messages::game_process::launch_closing_game(pid));
        if native::sys::process::close_game(pid, CLOSE_GAME_TIMEOUT) {
            Ok(())
        } else {
            Err(crate::messages::GAME_DID_NOT_CLOSE.to_string())
        }
    }))
    .await
}

// ── Running Process Guard ───────────────────────────────────────────────────────
//
// Launching a fresh HLAE Game Capture preview against a demo while a prior
// `hl.exe`/`hlae.exe` instance is still alive corrupts the new session (the
// old instance holds the game's `dod` directory and console). These two
// commands back the pre-flight "Half-Life Preview Detector" modal: check
// before launching, and let the user force-kill stragglers instead of
// hunting them down in Task Manager.

/// The game and its launcher: what Launch Preview and Kill Engine look for.
const ENGINE_PROCESS_NAMES: &[&str] = &["hl.exe", "hlae.exe"];

/// True if any `hl.exe` or `hlae.exe` process is currently running.
#[tauri::command(async)]
pub fn check_engine_processes() -> bool {
    native::sys::process::is_running(ENGINE_PROCESS_NAMES)
}

/// Steam's state before a game launch: "not_running", "signed_out" or
/// "ready". `hl.exe` started without Steam exits straight away, reported
/// only as "Failed to initalize authentication interface".
#[tauri::command]
pub async fn steam_state() -> Result<String, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(|| {
        Ok(native::sys::steam::state().as_str().to_string())
    }))
    .await
}

/// Starts Steam from where it recorded its own install. Steam outlives
/// DoD Studio, so the child is not tracked.
///
/// Handed to `explorer.exe`, which passes it to the running shell and exits,
/// so Steam's parent is the shell rather than DoD Studio. Started directly,
/// Steam joined any job object DoD Studio runs in -- `cargo run`, under
/// `npm run tauri dev`, puts it in one that kills every process inside when
/// cargo exits -- so closing or rebuilding Studio closed Steam too.
#[tauri::command(async)]
pub fn start_steam() -> Result<(), String> {
    let exe = native::sys::steam::steam_exe().ok_or(crate::messages::STEAM_NOT_FOUND)?;
    // The registry spells it `c:/program files (x86)/steam/steam.exe`, and
    // explorer.exe reads a leading `/` in an argument as a switch.
    let exe = exe.to_string_lossy().replace('/', "\\");
    std::process::Command::new("explorer.exe")
        .arg(exe)
        .spawn()
        .map(|_| ())
        .map_err(crate::messages::steam_would_not_start)
}

/// Aggressively terminates every running `hl.exe`/`hlae.exe` instance.
#[tauri::command(async)]
pub fn kill_engine_processes() -> Result<(), String> {
    let sys = native::sys::process::snapshot();
    for process in sys.processes().values() {
        if native::sys::process::is_named(process, ENGINE_PROCESS_NAMES) && !process.kill() {
            log_markdown(&crate::messages::game_process::engine_kill_failed(
                process.pid(),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The running-game check compares against what a launch would use: the
    /// caller's unsaved values over the saved settings, blanks ignored (#666).
    #[test]
    fn launch_config_puts_the_callers_values_over_the_saved_ones() {
        let saved = crate::settings_manager::AppSettings {
            hlae_path: "C:/hlae/hlae.exe".into(),
            hl_path: "C:/pre/hl.exe".into(),
            goldsrc_hooks_dll_path: Some("C:/hooks.dll".into()),
            resolution_width: 1920,
            resolution_height: 1080,
            ..Default::default()
        };
        let cfg = launch_config(&saved, &LaunchRequest::default());
        assert_eq!(cfg.game_path, "C:/pre/hl.exe");
        assert_eq!((cfg.resolution_width, cfg.resolution_height), (1920, 1080));
        assert_eq!(cfg.goldsrc_hooks_dll_path.as_deref(), Some("C:/hooks.dll"));

        let request = LaunchRequest {
            game_path: Some("C:/post/hl.exe".into()),
            hlae_path: Some("  ".into()),
            resolution_width: Some(3440),
            resolution_height: Some(1440),
            ..Default::default()
        };
        let cfg = launch_config(&saved, &request);
        assert_eq!(cfg.game_path, "C:/post/hl.exe");
        assert_eq!(cfg.hlae_path, "C:/hlae/hlae.exe");
        assert_eq!((cfg.resolution_width, cfg.resolution_height), (3440, 1440));
    }

    /// The activity log's mismatch line names both data folders when the
    /// running game's hook keeps its files in another Studio's (#1923).
    #[test]
    fn the_mismatch_log_names_both_data_folders_only_when_they_differ() {
        use native::patch::launch_settings::{GameLaunch, LaunchDifference};
        let side = |folder: &str| GameLaunch {
            install: "PRE".into(),
            exe: "C:/pre/hl.exe".into(),
            width: None,
            height: None,
            game_folder: None,
            hook_dll: None,
            hook_label: None,
            hook_build: None,
            data_folder: Some(folder.into()),
        };
        let running = side("G:/live/dod-studio");
        let wanted = side("C:/Users/x/AppData/Roaming/dod-studio");
        let line = data_folder_log(&running, &wanted, &[LaunchDifference::DataFolder]);
        assert!(line.contains("G:/live/dod-studio"), "{line}");
        assert!(
            line.contains("C:/Users/x/AppData/Roaming/dod-studio"),
            "{line}"
        );
        assert_eq!(
            data_folder_log(&running, &wanted, &[LaunchDifference::Resolution]),
            ""
        );
    }
}
