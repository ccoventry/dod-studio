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
        log_markdown(&format!(
            "**Capture batch refused:** {}",
            crate::messages::AGR_FPS_REQUIRED
        ));
        return Err(crate::messages::AGR_FPS_REQUIRED.to_string());
    }
    Ok(())
}

/// Every capture batch needs DoD Studio's hook DLL: without it the game
/// still plays the batch, but its clips miss the hook's fixes, so the batch
/// is refused before it claims the run or starts the game. Start Capture
/// Batch, Test Capture and the OBS capture test all start here; Watch in
/// Game refuses in its own plan (`watch_in_game.rs`).
fn require_hook_dll(config: &PatcherConfig) -> Result<(), String> {
    if config.goldsrc_hooks_dll().is_some() {
        return Ok(());
    }
    let text = hook_dll_missing_text(
        config.goldsrc_hooks_dll_path.as_deref(),
        native::shared::paths::default_goldsrc_hooks_dll_path(),
        crate::updater_manager::hook_dll_override_allowed(),
    );
    log_markdown(&crate::messages::capture::batch_not_started_line(&text));
    Err(text)
}

/// The refusal's text for a hook DLL found nowhere. It names the override's
/// file and folder when one is set (the payload carries one only in a build
/// that uses it, `allowed_hook_dll`), else the install's bundled spot; the
/// legacy spot beside `hlae.exe` is left out, as no install puts it there.
fn hook_dll_missing_text(
    override_path: Option<&str>,
    bundled: Option<PathBuf>,
    dev_build: bool,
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
    crate::messages::capture::hook_dll_missing(file, folder, dev_build)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let text = hook_dll_missing_text(None, Some(install()), false);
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
        let text = hook_dll_missing_text(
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
        let blank = hook_dll_missing_text(Some("  "), Some(install()), true);
        assert!(
            blank.contains("isn't in C:/Program Files/DoD Studio/goldsrc-hooks"),
            "{blank}"
        );
    }

    #[test]
    fn no_install_folder_still_names_the_file() {
        let text = hook_dll_missing_text(None, None, false);
        assert!(text.contains(HOOK_DLL_NAME), "{text}");
        assert!(
            text.contains(crate::messages::capture::HOOK_DLL_FOLDER_UNKNOWN),
            "{text}"
        );
    }
}
