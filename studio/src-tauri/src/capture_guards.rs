//! Refusals `start_capture_batch_impl` makes before it claims the batch: for
//! payloads the frontend's launch guard (`capture_pane.js`'s
//! `refreshLaunchGuard`) should never have sent, and for a Capture Codec this
//! PC can't record with.

use native::log_markdown;
use native::patch::{CaptureMode, PatcherConfig};
use native::shared::{encoder_check, hlae_ffmpeg};
use std::path::Path;

/// An AGR batch needs its own AGR FPS: AGR's rate never follows Capture FPS,
/// and a high default would make Blender renders far slower. The Start button
/// is the only start path and the UI blocks a blank box, so this catches a
/// payload from an older build or a direct IPC call. `DEFAULT_AGR_FPS` stays
/// as the fallback for readers that start no batch (catch-up of old
/// manifests). Takes the resolved config so the legacy `ffmpeg_capture` flag
/// and an empty `capture_mode` map to a mode exactly as the batch does.
pub fn require_agr_rate(config: &PatcherConfig) -> Result<(), String> {
    if config.capture_mode == CaptureMode::Agr && config.agr_fps <= 0 {
        log_markdown(&format!(
            "**Capture batch refused:** {}",
            crate::messages::AGR_FPS_REQUIRED
        ));
        return Err(crate::messages::AGR_FPS_REQUIRED.to_string());
    }
    Ok(())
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

/// Refuses a batch whose Capture Codec runs on the graphics card when HLAE's
/// own FFmpeg can't encode with it here (#1863): no such card, an old driver,
/// an FFmpeg built without it. HLAE starts FFmpeg only as a clip records, so
/// the batch would run to its end and leave takes with no picture. An HLAE
/// with no FFmpeg at all has its own warning (`hlae_ffmpeg`) and isn't asked.
///
/// Takes about a second.
pub async fn require_working_encoder(config: &PatcherConfig) -> Result<(), String> {
    if config.capture_mode != CaptureMode::DirectToVideo
        || !config.ffmpeg_capture_codec.records_finished_picture()
    {
        return Ok(());
    }
    let game_dir = Path::new(&config.game_path).parent();
    let found = hlae_ffmpeg::detect_in(Path::new(&config.hlae_path), game_dir);
    let Some(ffmpeg) = found.program() else {
        return Ok(());
    };
    let test = encoder_check::EncoderTest {
        ffmpeg,
        codec_args: config.ffmpeg_capture_codec.args(),
        width: config.resolution_width,
        height: config.resolution_height,
        fps: config.capture_fps,
    };
    match test.run().await {
        Ok(()) => {
            log_markdown(&crate::messages::capture::nvenc_check_passed(
                ffmpeg.display(),
            ));
            Ok(())
        }
        Err(why) => {
            log_markdown(&crate::messages::capture::nvenc_check_failed(
                ffmpeg.display(),
                &why,
            ));
            Err(crate::messages::capture::nvenc_unavailable(
                &encoder_check::in_short(&why),
            ))
        }
    }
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

    #[tokio::test]
    async fn only_the_graphics_cards_codec_asks_ffmpeg_first() {
        use native::patch::CaptureCodec;
        let root = crate::test_support::Scratch::new("guard_nvenc");
        let ffmpeg = root.join("ffmpeg").join("bin");
        std::fs::create_dir_all(&ffmpeg).unwrap();
        std::fs::write(root.join("HLAE.exe"), b"").unwrap();
        // Not a program, so asking it fails.
        std::fs::write(ffmpeg.join("ffmpeg.exe"), b"").unwrap();
        let mut cfg = config(CaptureMode::DirectToVideo, 0);
        cfg.hlae_path = root.join("HLAE.exe").to_string_lossy().into_owned();
        assert_eq!(require_working_encoder(&cfg).await, Ok(()));
        cfg.ffmpeg_capture_codec = CaptureCodec::HevcNvenc;
        assert!(require_working_encoder(&cfg).await.is_err());
        // Another mode never runs it, and an HLAE with no FFmpeg isn't asked.
        cfg.capture_mode = CaptureMode::Obs;
        assert_eq!(require_working_encoder(&cfg).await, Ok(()));
        cfg.capture_mode = CaptureMode::DirectToVideo;
        cfg.hlae_path = root.join("nowhere.exe").to_string_lossy().into_owned();
        assert_eq!(require_working_encoder(&cfg).await, Ok(()));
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
