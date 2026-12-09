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

/// Lists every setting. Asking the game can wait seconds for a frame, so it
/// runs on a blocking thread, never the window's.
#[tauri::command]
pub async fn setting_values(
    game_path: String,
    init_commands: Vec<String>,
    custom_commands: Vec<CustomCommandPayload>,
    capture_fps: Option<i32>,
    decal_flush: Option<bool>,
    hook_runs_batch: Option<bool>,
) -> Result<SettingValues, String> {
    let request = CfgReportRequest {
        game_path,
        init_commands,
        scheduled_commands: custom_commands.iter().map(CustomCommand::from).collect(),
        capture_fps,
        decal_flush,
        hook_runs_batch,
    };
    log_markdown(crate::messages::setting_values::STARTED);
    let started = std::time::Instant::now();
    let view = tokio::task::spawn_blocking(move || build_view(&request))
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
    use crate::messages::setting_values::{listed_from_files, listed_live, not_live};
    if let (true, Some(pid)) = (view.live, view.pid) {
        return listed_live(view.rows.len(), pid, ms);
    }
    let why = match view.not_live {
        None => String::new(),
        Some(NotLive::OtherInstall) => not_live("it is another install's game"),
        Some(NotLive::NotListening) => {
            not_live("it was not started by Studio, or its hook DLL is older")
        }
        Some(NotLive::Busy) => not_live("it ran no frame within 3 s"),
        Some(NotLive::Failed) => not_live(view.error.as_deref().unwrap_or("unknown error")),
    };
    listed_from_files(view.rows.len(), why, ms)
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
        let closed = outcome_line(&SettingValues::default(), 3);
        assert!(!closed.contains("game running"));
    }
}
