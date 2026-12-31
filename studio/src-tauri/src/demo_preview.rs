// demo_preview.rs
// Launch Preview: the game plays the original demo (or its trimmed or
// converted copy) and opens the in-game window's Highlights tab, in a game
// started for it or one already running (`preview_in_place`, #434). Nothing
// is patched: a demo the game can't play where it is is refused, saying why
// (#2269).

use serde::Serialize;
use std::path::{Path, PathBuf};

use crate::capture_manager::SerializedStreak;
use crate::copy_progress::{CopiesFor, emit_waiting};
use crate::game_process_manager::{LaunchRequest, launch_config, saved_settings};
use crate::trimmed_demos::PreviewSource;
use native::log_markdown;
use native::patch::PatcherConfig;
use native::patch::launch_settings::RunningGameCheck;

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
        Self::refused_logged(line)
    }

    /// A refusal whose line was logged where it was found (`trimmed_demos`,
    /// `protocol48_demos`): a demo that can't be read, trimmed or converted.
    pub fn refused_logged(line: String) -> Self {
        Self {
            message: line,
            refused: true,
        }
    }
}

/// The hook DLL that plays the preview. Refuses it before anything is read
/// or placed when there is none (#2269).
fn needs_hook_dll(patcher_config: &PatcherConfig) -> Result<PathBuf, PreviewError> {
    patcher_config.goldsrc_hooks_dll().ok_or_else(|| {
        PreviewError::refused(crate::capture_guards::hook_dll_missing_for(
            patcher_config,
            crate::messages::preview_start::preview_needs_hook_dll,
        ))
    })
}

/// Launch Preview's first check (`hook_dll_check.js`), ahead of its demo
/// file check, Google Drive question and copy and Repair first, which a
/// preview refused for its hook DLL never needed: the refusal both preview
/// commands would give for these two paths, logged as theirs is, or nothing
/// when the hook DLL is found. `needs_hook_dll` in those commands stays the
/// guard. It checks only the hook DLL, not the HLAE and `hl.exe` paths that
/// `resolve_preview_env` checks first, so with one of those missing too it
/// names the hook DLL, and the commands name the other on the next click.
#[tauri::command(async)]
pub fn preview_hook_dll_missing(
    hlae_path: String,
    goldsrc_hooks_dll_path: Option<String>,
) -> Option<String> {
    let config = crate::capture_guards::hook_dll_config(hlae_path, goldsrc_hooks_dll_path);
    needs_hook_dll(&config).err().map(|err| err.message)
}

/// What Launch Preview sent a running game: the command, and the lines
/// saying the preview plays a copy ([`copy_lines`]).
#[derive(Debug, Serialize)]
pub struct PreviewSent {
    pub command: String,
    pub copies: Vec<String>,
}

/// The lines saying the preview plays a trimmed or converted copy, which the
/// page toasts once the command returns (`copy_progress.js`
/// `toastPreviewCopies`): returned rather than sent as an event, which could
/// arrive after the page stopped listening (#2269).
fn copy_lines(
    source: &PreviewSource,
    playable: &crate::preview_in_place::PlayablePreview,
) -> Vec<String> {
    let converted = playable
        .converted
        .then(|| crate::messages::PREVIEW_PLAYS_CONVERTED_COPY.to_string());
    source.copy_line.iter().cloned().chain(converted).collect()
}

/// Clears the `<stem>_preview.dem` copies an older Studio patched, keeping
/// the demo this preview plays (`native::shared::paths::remove_old_previews`).
/// Run once the game has the new demo, so a copy it played last can go.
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
/// (`preview_in_place::launch`). Resolves to the lines saying it plays a
/// copy ([`copy_lines`]). `Err` says why it didn't start; a refusal is
/// logged. `resolution_width`/`resolution_height`: an open project's own
/// window size (#1085), else the saved one.
#[tauri::command]
pub async fn launch_demo_preview(
    app: tauri::AppHandle,
    hlae_path: String,
    game_path: String,
    streaks: Vec<SerializedStreak>,
    goldsrc_hooks_dll_path: Option<String>,
    resolution_width: Option<i32>,
    resolution_height: Option<i32>,
) -> Result<Vec<String>, PreviewError> {
    // The size Launch Game would use (#358, #1085): the preview config
    // otherwise keeps PatcherConfig's 1280x720 default.
    let resolution = {
        let launch = launch_config(
            &saved_settings(&app),
            &LaunchRequest {
                resolution_width,
                resolution_height,
                ..LaunchRequest::default()
            },
        );
        (launch.resolution_width, launch.resolution_height)
    };
    tokio::task::spawn_blocking(move || -> Result<Vec<String>, PreviewError> {
        let (mut patcher_config, dod_dir) =
            resolve_preview_env(&hlae_path, &game_path, goldsrc_hooks_dll_path)?;
        let dll = needs_hook_dll(&patcher_config)?;
        (
            patcher_config.resolution_width,
            patcher_config.resolution_height,
        ) = resolution;
        // Over the engine's entity limit: a trimmed copy plays (#207).
        let first = streaks.first().map(|s| PathBuf::from(&s.source_demo));
        let mut source = match &first {
            Some(demo) => crate::trimmed_demos::for_preview(&app, demo, &game_path)
                .map_err(PreviewError::refused_logged)?,
            None => PreviewSource::default(),
        };
        // The build of the demo's map from Studio's library, for this fresh
        // game only (#1547); out again once it closes, or now on a failure.
        let placement = first
            .as_deref()
            .and_then(|demo| crate::map_builds_manager::place_for_preview(&app, &game_path, demo));
        let launched = launch_preview_game(
            &app,
            patcher_config,
            &dll,
            &dod_dir,
            first.as_deref(),
            &mut source,
        );
        crate::map_builds_manager::after_preview_launch(placement, launched.is_ok());
        if launched.is_ok() {
            remove_old_previews(&game_path, first.as_deref(), &source);
        }
        launched
    })
    .await
    .map_err(|e| PreviewError::from(crate::messages::background_task_crashed(e)))?
}

/// Starts the game on the preview of `first` (or its trimmed copy, as
/// `source` says) with the hook DLL `dll`: the original in place, or a
/// protocol-47 demo's converted copy (#1549). Hands the game `source`'s
/// checked originals ([`PreviewSource::take_originals`]). Resolves to the
/// lines saying it plays a copy; `Err` when the game can't play it, and
/// nothing starts.
fn launch_preview_game(
    app: &tauri::AppHandle,
    patcher_config: PatcherConfig,
    dll: &Path,
    dod_dir: &Path,
    first: Option<&Path>,
    source: &mut PreviewSource,
) -> Result<Vec<String>, PreviewError> {
    // A protocol-47 demo plays its converted copy (#1549); a conversion that
    // fails returns here, and the caller takes the placed map build out.
    let playable = playable_arg(app, dll, dod_dir, first, source)?;
    emit_waiting(
        app,
        CopiesFor::Preview,
        crate::messages::preview_start::STARTING_PREVIEW,
    );
    crate::preview_in_place::launch(
        app.clone(),
        &patcher_config,
        &playable.arg,
        source.take_originals(),
    )
    .map_err(PreviewError::from)?;
    Ok(copy_lines(source, &playable))
}

/// What the game plays for the preview of `first` (its trimmed copy, as
/// `source` says) with the hook DLL `dll`. `Err` says why there is none: no
/// highlights, or a demo the game can't reach (#2269).
fn playable_arg(
    app: &tauri::AppHandle,
    dll: &Path,
    dod_dir: &Path,
    first: Option<&Path>,
    source: &PreviewSource,
) -> Result<crate::preview_in_place::PlayablePreview, PreviewError> {
    let Some(original) = first else {
        return Err(PreviewError::refused(
            crate::messages::NO_HIGHLIGHTS_TO_PREVIEW.to_string(),
        ));
    };
    crate::preview_in_place::plan_playable(app, dll, dod_dir, original, source.trimmed.as_deref())
}

/// Launch Preview for a game that is already running (#413): instead of
/// launching a second game, sends the demo `launch_demo_preview` would play
/// to the running one over its hook DLL's pipe, and opens its Highlights tab.
///
/// Resolves to the command sent and the lines saying it plays a copy, or
/// `None` when no running game takes commands -- one Studio didn't start,
/// with its hooks off, or started with other launch settings (#666) -- so
/// the caller can fall back to the "already running" prompt. A refusal is not such a case: it is an `Err`
/// with `refused` set, and the page offers no relaunch.
#[tauri::command]
pub async fn send_preview_to_running_game(
    app: tauri::AppHandle,
    hlae_path: String,
    game_path: String,
    streaks: Vec<SerializedStreak>,
    goldsrc_hooks_dll_path: Option<String>,
    resolution_width: Option<i32>,
    resolution_height: Option<i32>,
) -> Result<Option<PreviewSent>, PreviewError> {
    let request = LaunchRequest {
        hlae_path: Some(hlae_path.clone()),
        game_path: Some(game_path.clone()),
        goldsrc_hooks_dll_path: goldsrc_hooks_dll_path.clone(),
        resolution_width,
        resolution_height,
    };
    let launch = launch_config(&saved_settings(&app), &request);
    tokio::task::spawn_blocking(move || -> Result<Option<PreviewSent>, PreviewError> {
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
        let dll = needs_hook_dll(&patcher_config)?;
        let first = streaks.first().map(|s| PathBuf::from(&s.source_demo));
        let source = match &first {
            Some(demo) => crate::trimmed_demos::for_preview(&app, demo, &game_path)
                .map_err(PreviewError::refused_logged)?,
            None => PreviewSource::default(),
        };
        let playable = playable_arg(&app, &dll, &dod_dir, first.as_deref(), &source)?;
        emit_waiting(
            &app,
            CopiesFor::Preview,
            crate::messages::preview_start::STARTING_PREVIEW,
        );
        let Some(command) =
            crate::preview_in_place::send_to_running(&pids, &playable.arg, &source.originals)?
        else {
            return Ok(None);
        };
        remove_old_previews(&game_path, first.as_deref(), &source);
        if let Some(demo) = &first {
            // That game keeps the map builds it has loaded (#1547).
            crate::map_builds_manager::warn_for_open_game(&app, &game_path, demo);
        }
        Ok(Some(PreviewSent {
            command,
            copies: copy_lines(&source, &playable),
        }))
    })
    .await
    .map_err(|e| PreviewError::from(crate::messages::background_task_crashed(e)))?
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A config naming `dll` as the hook DLL, in the scratch folder `dir`.
    fn config(dir: &Path, dll: &Path) -> PatcherConfig {
        PatcherConfig {
            hlae_path: dir.join("hlae.exe").to_string_lossy().into_owned(),
            goldsrc_hooks_dll_path: Some(dll.to_string_lossy().into_owned()),
            ..PatcherConfig::default()
        }
    }

    /// No hook DLL: refused before anything is read (#2269). A configured
    /// DLL that isn't there falls back to one beside Studio's own exe or
    /// HLAE, which a test's `target/debug/deps` and scratch folder don't have.
    #[test]
    fn needs_hook_dll_refuses_without_a_dll() {
        let dir = crate::test_support::Scratch::new("preview_no_dll");
        let err = needs_hook_dll(&config(&dir, &dir.join("missing.dll"))).unwrap_err();
        assert!(err.refused);
        // It names the file and folder it was looked for in, and the fix
        // (#2409's review), as Start Capture Batch's refusal does.
        assert!(
            err.message.starts_with(&format!(
                "DoD Studio's hook DLL, missing.dll, isn't in {}",
                dir.display()
            )),
            "{}",
            err.message
        );
        assert!(
            err.message.contains("Launch Preview needs it"),
            "{}",
            err.message
        );
    }

    /// The configured hook DLL is the one the preview plays with.
    #[test]
    fn needs_hook_dll_passes_with_the_configured_dll() {
        let dir = crate::test_support::Scratch::new("preview_dll");
        let dll = dir.join("hooks.dll");
        std::fs::write(&dll, b"dll").unwrap();
        let got = needs_hook_dll(&config(&dir, &dll)).unwrap();
        assert_eq!(got.file_name(), dll.file_name());
    }

    /// The early check Launch Preview makes gives the preview's own text,
    /// and nothing once the file is there (#2409's review).
    #[test]
    fn the_early_check_gives_the_previews_text() {
        let dir = crate::test_support::Scratch::new("preview_early_hook_dll");
        let hlae = dir.join("hlae.exe").display().to_string();
        let dll = dir.join(native::patch::batch_reuse::HOOK_DLL_NAME);
        let config =
            crate::capture_guards::hook_dll_config(hlae.clone(), Some(dll.display().to_string()));
        let early = preview_hook_dll_missing(hlae.clone(), Some(dll.display().to_string()));
        assert_eq!(early, needs_hook_dll(&config).err().map(|e| e.message));
        assert!(early.unwrap().contains("Launch Preview needs it"));
        std::fs::write(&dll, b"dll").unwrap();
        assert_eq!(
            preview_hook_dll_missing(hlae, Some(dll.display().to_string())),
            None
        );
    }

    /// The source and plan of a preview: a trimmed copy's line when
    /// `trimmed`, and whether it plays a converted copy.
    fn copies_of(trimmed: bool, converted: bool) -> Vec<String> {
        let source = PreviewSource {
            copy_line: trimmed.then(|| "plays a trimmed copy".to_string()),
            ..PreviewSource::default()
        };
        let playable = crate::preview_in_place::PlayablePreview {
            arg: "../demos/a".to_string(),
            converted,
        };
        copy_lines(&source, &playable)
    }

    #[test]
    fn a_trimmed_copy_says_so() {
        assert_eq!(copies_of(true, false), ["plays a trimmed copy"]);
    }

    #[test]
    fn a_converted_copy_says_so() {
        assert_eq!(
            copies_of(false, true),
            [crate::messages::PREVIEW_PLAYS_CONVERTED_COPY]
        );
    }

    #[test]
    fn a_trimmed_and_converted_copy_says_both_trimmed_first() {
        assert_eq!(
            copies_of(true, true),
            [
                "plays a trimmed copy",
                crate::messages::PREVIEW_PLAYS_CONVERTED_COPY
            ]
        );
    }

    #[test]
    fn the_original_says_nothing() {
        assert!(copies_of(false, false).is_empty());
    }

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
