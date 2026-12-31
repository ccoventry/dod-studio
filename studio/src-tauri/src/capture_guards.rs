//! Refusals `start_capture_batch_impl` makes before it claims the batch: for
//! payloads the frontend's launch guard (`capture_pane.js`'s
//! `refreshLaunchGuard`) should never have sent, and for a Studio whose hook
//! DLL is missing.

use native::log_markdown;
use native::patch::batch_reuse::HOOK_DLL_NAME;
use native::patch::{CaptureMode, PatcherConfig};
use std::path::{Path, PathBuf};

/// Every refusal below, in order: the first one that applies is the error.
pub fn refuse_before_start(config: &PatcherConfig) -> Result<(), String> {
    require_agr_rate(config)?;
    require_hook_dll(config)
}

/// An AGR batch needs its own AGR FPS: AGR's rate never follows Capture FPS,
/// and a high default would make Blender renders far slower. The Start button
/// is the only start path and the UI blocks a blank box, so this catches a
/// payload from an older build or a direct IPC call. `DEFAULT_AGR_FPS` stays
/// as the fallback for readers that start no batch (catch-up of old
/// manifests). Takes the resolved config so the legacy `ffmpeg_capture` flag
/// and an empty `capture_mode` map to a mode exactly as the batch does.
fn require_agr_rate(config: &PatcherConfig) -> Result<(), String> {
    if config.capture_mode == CaptureMode::Agr && config.agr_fps <= 0 {
        log_markdown(&crate::messages::capture::batch_refused(
            crate::messages::AGR_FPS_REQUIRED,
        ));
        return Err(crate::messages::AGR_FPS_REQUIRED.to_string());
    }
    Ok(())
}

/// Start Capture Batch's, Test Capture's and the OBS capture test's first
/// check (`hook_dll_check.js`): the refusal `start_capture_batch` would give
/// for a batch with these two paths, logged as that one is, or nothing when
/// the hook DLL is found. It runs ahead of the frontend's slow steps (a
/// Google Drive copy, Repair first, closing a running game, starting OBS or
/// Steam), which a batch refused here never needed. The paths go through
/// `allowed_hook_dll` as `config_from_payload` passes them, so the lookup is
/// the batch's own; `require_hook_dll` in the batch start stays the guard.
#[tauri::command(async)]
pub fn capture_hook_dll_missing(
    hlae_path: String,
    goldsrc_hooks_dll_path: Option<String>,
) -> Option<String> {
    require_hook_dll(&hook_dll_config(hlae_path, goldsrc_hooks_dll_path)).err()
}

/// A config with only the two paths the hook DLL lookup reads, the override
/// passed through `allowed_hook_dll` as `config_from_payload` passes it, so
/// an early check looks where its batch or watch would.
pub(crate) fn hook_dll_config(
    hlae_path: String,
    goldsrc_hooks_dll_path: Option<String>,
) -> PatcherConfig {
    PatcherConfig {
        hlae_path,
        goldsrc_hooks_dll_path: crate::updater_manager::allowed_hook_dll(goldsrc_hooks_dll_path),
        ..PatcherConfig::default()
    }
}

/// Every capture batch needs DoD Studio's hook DLL: without it the game
/// still plays the batch, but its clips miss the hook's fixes, so the batch
/// is refused before it claims the run or starts the game. Start Capture
/// Batch, Test Capture and the OBS capture test all start here, and check it
/// first through `capture_hook_dll_missing`; Watch in Game and Launch Preview
/// refuse in their own plans and Review highlights before it starts a game
/// (`review_hook_dll_missing`), all worded the same (`hook_dll_missing_for`).
fn require_hook_dll(config: &PatcherConfig) -> Result<(), String> {
    if config.goldsrc_hooks_dll().is_some() {
        return Ok(());
    }
    let text = hook_dll_missing_for(config, crate::messages::capture::hook_dll_missing);
    log_markdown(&crate::messages::capture::batch_not_started_line(&text));
    Err(text)
}

/// The text for `config`'s hook DLL found nowhere, worded by `text` (the
/// feature's own message, given the file, the folder and whether this is a
/// build made from the source tree). Start Capture Batch, Watch in Game,
/// Launch Preview and Review highlights all refuse a missing hook DLL through
/// this.
pub(crate) fn hook_dll_missing_for(
    config: &PatcherConfig,
    text: impl Fn(String, String, bool) -> String,
) -> String {
    hook_dll_missing_text(
        config.goldsrc_hooks_dll_path.as_deref(),
        native::shared::paths::default_goldsrc_hooks_dll_path(),
        crate::updater_manager::hook_dll_override_allowed(),
        text,
    )
}

/// The refusal's text for a hook DLL found nowhere. It names the override's
/// file and folder when one is set (the payload carries one only in a build
/// that uses it, `allowed_hook_dll`), else the install's bundled spot; the
/// legacy spot beside `hlae.exe` is left out, as no install puts it there.
fn hook_dll_missing_text(
    override_path: Option<&str>,
    bundled: Option<PathBuf>,
    dev_build: bool,
    text: impl Fn(String, String, bool) -> String,
) -> String {
    let looked_for = override_path
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or(bundled);
    let file = looked_for.as_deref().and_then(Path::file_name).map_or_else(
        || HOOK_DLL_NAME.to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let folder = looked_for.as_deref().and_then(Path::parent).map_or_else(
        || crate::messages::capture::HOOK_DLL_FOLDER_UNKNOWN.to_string(),
        |f| f.display().to_string(),
    );
    text(file, folder, dev_build)
}

/// `Some(message)` when `init_commands` or any `custom_commands` entry is too
/// long for a demo's ConsoleCommand frame (`native::game_config::too_long_commands`),
/// names a `native::game_config::cfg_scan::BANNED_COMMANDS` cvar (refused everywhere), or
/// `custom_commands` names a `SCHEDULED_BANNED_COMMANDS` one (fine in Initial
/// Commands, refused only here) — the first one found, checking the
/// everywhere-banned tier before the scheduled-only tier. `None` means clean.
///
/// Pure so it can be tested without a `tauri::AppHandle`; `start_capture_batch_impl`
/// is the only caller.
pub fn first_banned_command_error(
    init_commands: &[String],
    custom_commands: &[crate::capture_manager::CustomCommandPayload],
) -> Option<String> {
    let custom_texts: Vec<String> = custom_commands.iter().map(|c| c.command.clone()).collect();

    // Each command is written into one ConsoleCommand frame as typed; one that
    // does not fit used to abort the whole app partway through patching (#453).
    let mut too_long = native::game_config::too_long_commands(init_commands);
    too_long.extend(native::game_config::too_long_commands(&custom_texts));
    // The error is a toast, and toasts are logged: a command quoted in it
    // shows no password's value (#1955).
    let shown = |command: &str| native::game_config::command_mask::masked(command).into_owned();
    if let Some(command) = too_long.first() {
        return Some(format!(
            "\"{}\" is {} bytes — Initial and Scheduled Commands must be under {} bytes each to fit in a demo. Split it into shorter commands.",
            shown(command),
            command.len(),
            native::patch::MAX_CONSOLE_CMD_LEN
        ));
    }

    let mut banned = native::game_config::cfg_scan::banned_commands(init_commands);
    banned.extend(native::game_config::cfg_scan::banned_commands(
        &custom_texts,
    ));
    if let Some((cvar, command)) = banned.first() {
        return Some(format!(
            "\"{}\" is not allowed in Initial or Scheduled Commands — {cvar} is controlled entirely by the app.",
            shown(command)
        ));
    }

    // Fine in Initial Commands — that's how the decal flush is meant to be
    // configured — but the flush sizes itself against these once, before the
    // demo plays, so a Scheduled Command changing one mid-demo would silently
    // break that sizing rather than merely surprise.
    let scheduled_banned = native::game_config::cfg_scan::scheduled_banned_commands(&custom_texts);
    scheduled_banned.first().map(|(cvar, command)| {
        format!(
            "\"{}\" is not allowed in Scheduled Commands — {cvar} must not change mid-demo; set it in Initial Commands instead.",
            shown(command)
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture_manager::CustomCommandPayload;

    fn config(mode: CaptureMode, agr_fps: i32) -> PatcherConfig {
        let mut cfg = PatcherConfig::default();
        cfg.capture_mode = mode;
        cfg.agr_fps = agr_fps;
        cfg
    }

    #[test]
    fn an_agr_batch_without_its_own_rate_is_refused() {
        for fps in [0, -5] {
            let err = require_agr_rate(&config(CaptureMode::Agr, fps)).unwrap_err();
            assert_eq!(err, crate::messages::AGR_FPS_REQUIRED);
        }
        assert!(require_agr_rate(&config(CaptureMode::Agr, 30)).is_ok());
    }

    #[test]
    fn other_modes_ignore_the_field() {
        for mode in [
            CaptureMode::FrameSequence,
            CaptureMode::DirectToVideo,
            CaptureMode::Obs,
        ] {
            assert!(require_agr_rate(&config(mode, 0)).is_ok());
        }
    }

    /// Start Capture Batch's wording of a missing hook DLL.
    fn capture_text(override_path: Option<&str>, bundled: Option<PathBuf>, dev: bool) -> String {
        hook_dll_missing_text(
            override_path,
            bundled,
            dev,
            crate::messages::capture::hook_dll_missing,
        )
    }

    /// A made-up install folder; nothing is read from it.
    fn install() -> PathBuf {
        PathBuf::from("C:/Program Files/DoD Studio/goldsrc-hooks").join(HOOK_DLL_NAME)
    }

    #[test]
    fn a_batch_with_no_hook_dll_anywhere_is_refused() {
        let dir = crate::test_support::Scratch::new("capture_guards_no_hook");
        let mut cfg = PatcherConfig::default();
        cfg.hlae_path = dir.path().join("HLAE.exe").display().to_string();
        cfg.goldsrc_hooks_dll_path = Some(dir.path().join(HOOK_DLL_NAME).display().to_string());
        let err = require_hook_dll(&cfg).unwrap_err();
        assert!(err.contains(HOOK_DLL_NAME), "{err}");
        assert!(err.contains(&dir.path().display().to_string()), "{err}");

        std::fs::write(dir.path().join(HOOK_DLL_NAME), b"dll").unwrap();
        assert!(require_hook_dll(&cfg).is_ok());
    }

    #[test]
    fn the_agr_rate_is_checked_before_the_hook_dll() {
        let dir = crate::test_support::Scratch::new("capture_guards_order");
        let mut cfg = config(CaptureMode::Agr, 0);
        cfg.hlae_path = dir.path().join("HLAE.exe").display().to_string();
        assert_eq!(
            refuse_before_start(&cfg).unwrap_err(),
            crate::messages::AGR_FPS_REQUIRED
        );
        cfg.agr_fps = 30;
        assert!(
            refuse_before_start(&cfg)
                .unwrap_err()
                .contains(HOOK_DLL_NAME)
        );
        std::fs::write(dir.path().join(HOOK_DLL_NAME), b"dll").unwrap();
        assert!(refuse_before_start(&cfg).is_ok());
    }

    #[test]
    fn an_installed_build_names_its_own_folder_and_says_reinstall() {
        let text = capture_text(None, Some(install()), false);
        assert_eq!(
            text,
            crate::messages::capture::hook_dll_missing(
                HOOK_DLL_NAME,
                "C:/Program Files/DoD Studio/goldsrc-hooks",
                false
            )
        );
        assert!(text.contains("installer again"), "{text}");
    }

    #[test]
    fn a_dev_build_names_the_override_and_says_build_it() {
        let text = capture_text(
            Some("D:/builds/test-910/dodstudio_goldsrc_hooks_910.dll"),
            Some(install()),
            true,
        );
        assert!(
            text.contains("dodstudio_goldsrc_hooks_910.dll, isn't in D:/builds/test-910"),
            "{text}"
        );
        assert!(text.contains("cargo build -p goldsrc-hooks"), "{text}");
        // A blank override names the install's spot instead.
        let blank = capture_text(Some("  "), Some(install()), true);
        assert!(
            blank.contains("isn't in C:/Program Files/DoD Studio/goldsrc-hooks"),
            "{blank}"
        );
    }

    #[test]
    fn no_install_folder_still_names_the_file() {
        let text = capture_text(None, None, false);
        assert!(text.contains(HOOK_DLL_NAME), "{text}");
        assert!(
            text.contains(crate::messages::capture::HOOK_DLL_FOLDER_UNKNOWN),
            "{text}"
        );
    }

    /// The early check Start Capture Batch, Test Capture and the OBS test
    /// make gives the batch guard's own text, and nothing once the file is
    /// there (#2409's review).
    #[test]
    fn the_early_check_gives_the_batch_guards_text() {
        let dir = crate::test_support::Scratch::new("capture_guards_early");
        let hlae = dir.path().join("HLAE.exe").display().to_string();
        let dll = dir.path().join(HOOK_DLL_NAME).display().to_string();
        let cfg = PatcherConfig {
            hlae_path: hlae.clone(),
            goldsrc_hooks_dll_path: crate::updater_manager::allowed_hook_dll(Some(dll.clone())),
            ..PatcherConfig::default()
        };
        let early = capture_hook_dll_missing(hlae.clone(), Some(dll.clone()));
        assert_eq!(early, require_hook_dll(&cfg).err());
        assert!(early.unwrap().contains(HOOK_DLL_NAME));

        std::fs::write(&dll, b"dll").unwrap();
        assert_eq!(capture_hook_dll_missing(hlae, Some(dll)), None);
    }

    /// Watch in Game and Launch Preview name the same file and folder as
    /// Start Capture Batch, each with its own clause (#2409's review).
    #[test]
    fn watch_in_game_and_launch_preview_name_the_file_and_folder_too() {
        let dir = crate::test_support::Scratch::new("capture_guards_siblings");
        let cfg = PatcherConfig {
            hlae_path: dir.path().join("HLAE.exe").display().to_string(),
            goldsrc_hooks_dll_path: Some(dir.path().join(HOOK_DLL_NAME).display().to_string()),
            ..PatcherConfig::default()
        };
        let folder = dir.path().display().to_string();
        let watch = hook_dll_missing_for(&cfg, crate::messages::watch_in_game::needs_hook_dll);
        let preview =
            hook_dll_missing_for(&cfg, crate::messages::preview_start::preview_needs_hook_dll);
        for text in [&watch, &preview] {
            assert!(
                text.contains(&format!("{HOOK_DLL_NAME}, isn't in {folder}")),
                "{text}"
            );
        }
        assert!(watch.contains("Watch in Game needs it"), "{watch}");
        assert!(preview.contains("Launch Preview needs it"), "{preview}");
    }

    #[test]
    fn a_command_too_long_for_a_demo_frame_is_refused_in_either_list() {
        let long = format!("echo {}", "x".repeat(59)); // 64 bytes
        let err = first_banned_command_error(std::slice::from_ref(&long), &[]);
        assert!(err.is_some_and(|e| e.contains("64 bytes")));

        let scheduled = vec![CustomCommandPayload {
            command: long,
            relation: "Before".to_string(),
            offset_seconds: 1.0,
        }];
        assert!(first_banned_command_error(&[], &scheduled).is_some());

        let fits = format!("echo {}", "x".repeat(58)); // 63 bytes
        assert!(first_banned_command_error(&[fits], &[]).is_none());
    }

    /// The error is a toast, and toasts are logged: each of the three errors
    /// quotes the command with a password's value hidden (#1955).
    #[test]
    fn a_refused_command_is_quoted_without_a_passwords_value() {
        let secret = "hunter2";
        let long = format!("rcon_password {secret}; echo {}", "x".repeat(50));
        let err = first_banned_command_error(std::slice::from_ref(&long), &[]).unwrap();
        assert!(
            err.contains("\"rcon_password <hidden>; echo x") && !err.contains(secret),
            "{err}"
        );
        assert!(err.contains(&format!("{} bytes", long.len())), "{err}");

        let banned = "rcon_password hunter2; host_framerate 0.05".to_string();
        let err = first_banned_command_error(&[banned], &[]).unwrap();
        assert!(
            err.contains("\"rcon_password <hidden>; host_framerate 0.05\"")
                && !err.contains(secret),
            "{err}"
        );

        let scheduled = vec![CustomCommandPayload {
            command: "sv_password hunter2; mirv_fov 105".to_string(),
            relation: "Before".to_string(),
            offset_seconds: 1.0,
        }];
        let err = first_banned_command_error(&[], &scheduled).unwrap();
        assert!(
            err.contains("\"sv_password <hidden>; mirv_fov 105\"") && !err.contains(secret),
            "{err}"
        );
    }

    #[test]
    fn a_banned_command_in_init_commands_is_refused() {
        let err = first_banned_command_error(&["mirv_recordmovie_start".to_string()], &[]);
        assert!(err.is_some(), "must be refused");
        assert!(err.unwrap().contains("mirv_recordmovie_start"));
    }

    #[test]
    fn mirv_movie_filename_is_no_longer_refused_in_init_commands() {
        // Inert in Initial Commands (see
        // cfg_scan::NOOP_IN_INIT_COMMANDS), only dangerous once scheduled.
        let err = first_banned_command_error(&["mirv_movie_filename foo".to_string()], &[]);
        assert!(err.is_none(), "{:?}", err);
    }

    #[test]
    fn mirv_movie_filename_is_still_refused_when_scheduled() {
        let scheduled = vec![CustomCommandPayload {
            command: "mirv_movie_filename foo".to_string(),
            relation: "Before".to_string(),
            offset_seconds: 1.0,
        }];
        let err = first_banned_command_error(&[], &scheduled);
        assert!(err.is_some(), "must be refused");
        assert!(err.unwrap().contains("mirv_movie_filename"));
    }

    #[test]
    fn a_banned_command_in_scheduled_commands_is_refused() {
        let scheduled = vec![CustomCommandPayload {
            command: "host_framerate 0.05".to_string(),
            relation: "Before".to_string(),
            offset_seconds: 1.0,
        }];
        let err = first_banned_command_error(&[], &scheduled);
        assert!(err.is_some(), "must be refused");
        assert!(err.unwrap().contains("host_framerate"));
    }

    #[test]
    fn tier_2_and_tier_3_commands_are_not_refused() {
        let err = first_banned_command_error(
            &[
                "mirv_movie_fps 500".to_string(),
                "r_decals \"256\"".to_string(),
                "mirv_fov 90".to_string(),
            ],
            &[],
        );
        assert!(err.is_none(), "{:?}", err);
    }

    #[test]
    fn a_scheduled_only_banned_command_is_fine_in_init_commands() {
        // r_decals/mirv_fov/gl_widescreenfov are exactly how the decal flush
        // is meant to be configured when set once at demo load.
        let err = first_banned_command_error(
            &[
                "r_decals 512".to_string(),
                "mirv_fov 105".to_string(),
                "gl_widescreenfov 1".to_string(),
            ],
            &[],
        );
        assert!(err.is_none(), "{:?}", err);
    }

    #[test]
    fn a_scheduled_only_banned_command_is_refused_when_scheduled() {
        let scheduled = vec![CustomCommandPayload {
            command: "mirv_fov 105".to_string(),
            relation: "Before".to_string(),
            offset_seconds: 1.0,
        }];
        let err = first_banned_command_error(&[], &scheduled);
        assert!(err.is_some(), "must be refused");
        assert!(err.unwrap().contains("mirv_fov"));
    }

    #[test]
    fn clean_commands_are_not_refused() {
        let err = first_banned_command_error(&["sensitivity 3".to_string()], &[]);
        assert!(err.is_none());
    }
}
