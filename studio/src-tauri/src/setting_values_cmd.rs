// setting_values_cmd.rs
// The setting values view (#478): every setting, its value and where it came
// from, live from the running game or from the config files
// (`native::game_config::values_view`). Only converts the frontend's
// arguments, logs, and calls `native`. Read-only: nothing here writes a
// config file or sets anything in the game.

use crate::capture_manager::CustomCommandPayload;
use native::game_config::cfg_report::CfgReportRequest;
use native::game_config::values_view::{NotLive, SettingValues, setting_values as build_view};
use native::log_markdown;
use native::patch::CustomCommand;
use native::patch::seek_route::cannot_seek;

/// Lists every setting. Asking the game can wait seconds for a frame, so it
/// runs on a blocking thread, never the window's.
#[tauri::command]
pub async fn setting_values(
    app: tauri::AppHandle,
    game_path: String,
    init_commands: Vec<String>,
    custom_commands: Vec<CustomCommandPayload>,
    capture_fps: Option<i32>,
    decal_flush: Option<bool>,
) -> Result<SettingValues, String> {
    let launch = crate::config_checks_cmd::launch_for(&app, &game_path);
    let mut request = CfgReportRequest {
        game_path,
        init_commands,
        scheduled_commands: custom_commands.iter().map(CustomCommand::from).collect(),
        capture_fps,
        decal_flush,
        // Known once the DLLs are read, off the main thread below.
        hook_runs_batch: true,
    };
    log_markdown(crate::messages::setting_values::STARTED);
    let started = std::time::Instant::now();
    let view = tokio::task::spawn_blocking(move || {
        request.hook_runs_batch = cannot_seek(&launch).is_none();
        build_view(&request, launch.goldsrc_hooks_dll().as_deref())
    })
    .await
    .map_err(|e| {
        let message = crate::messages::setting_values::failed(e);
        log_markdown(&message);
        message
    })?;
    log_markdown(&outcome_line(&view, started.elapsed().as_millis()));
    Ok(view)
}

/// The activity-log line for a finished view.
fn outcome_line(view: &SettingValues, ms: u128) -> String {
    use crate::messages::setting_values as m;
    if let (true, Some(pid)) = (view.live, view.pid) {
        return m::listed_live(view.rows.len(), pid, ms);
    }
    let why = match view.not_live {
        None => String::new(),
        Some(NotLive::OtherInstall) => m::not_asked(m::OTHER_INSTALL),
        Some(NotLive::NoPath) => m::not_asked(m::NO_PATH),
        Some(NotLive::UnknownInstall) => m::not_asked(m::UNKNOWN_INSTALL),
        Some(NotLive::NotListening) => m::no_answer(m::NOT_LISTENING),
        Some(NotLive::Busy) => m::no_answer(m::BUSY),
        Some(NotLive::Failed) => m::no_answer(view.error.as_deref().unwrap_or(m::UNKNOWN_ERROR)),
    };
    m::listed_from_files(view.rows.len(), why, ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_line_says_where_the_values_came_from() {
        let live = SettingValues {
            live: true,
            pid: Some(7),
            ..SettingValues::default()
        };
        assert!(outcome_line(&live, 12).contains("live from the game (pid 7)"));
        let busy = SettingValues {
            not_live: Some(NotLive::Busy),
            ..SettingValues::default()
        };
        let line = outcome_line(&busy, 3);
        assert!(line.contains("from the config files") && line.contains("no frame"));
        assert!(line.contains("asked, no values"), "{line}");
        let no_path = SettingValues {
            not_live: Some(NotLive::NoPath),
            ..SettingValues::default()
        };
        assert!(outcome_line(&no_path, 3).contains("not asked: no hl.exe"));
        let closed = outcome_line(&SettingValues::default(), 3);
        assert!(!closed.contains("game running"));
    }
}
