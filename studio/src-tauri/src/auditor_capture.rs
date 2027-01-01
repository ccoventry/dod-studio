//! What keeps the Demo Auditor from changing a demo a running capture needs.

use tauri::AppHandle;

use crate::messages::demo_rename::CAPTURE_MAY_BE_RUNNING;
use crate::take_delete_manager::a_capture_may_be_running;

/// Refuses while a capture may be running, and logs it in the tool's own words
/// (`logged`): what is left of its batch plays the demos by the names, and in
/// the format, it started with.
pub fn refuse_while_capturing(
    app: &AppHandle,
    logged: impl FnOnce(&str) -> String,
) -> Result<(), String> {
    refuse_when(a_capture_may_be_running(app), logged)
}

fn refuse_when(capturing: bool, logged: impl FnOnce(&str) -> String) -> Result<(), String> {
    if !capturing {
        return Ok(());
    }
    native::log_markdown(&logged(CAPTURE_MAY_BE_RUNNING));
    Err(CAPTURE_MAY_BE_RUNNING.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #2273: each command that gives a demo another name or other contents asks first.
    #[test]
    fn no_demo_is_renamed_or_converted_while_a_capture_may_be_running() {
        assert_eq!(refuse_when(false, |_| unreachable!()), Ok(()));
        let refused = refuse_when(true, crate::messages::demo_rename::rename_refused);
        assert_eq!(refused.unwrap_err(), CAPTURE_MAY_BE_RUNNING);
        let rename = include_str!("demo_rename_manager.rs").replace("\r\n", "\n");
        let convert = include_str!("protocol47_convert_manager.rs").replace("\r\n", "\n");
        for (source, command) in [
            (&rename, "demo_rename_apply"),
            (&rename, "demo_rename_undo"),
            (&convert, "convert_protocol47_demos_cmd"),
            (&convert, "undo_protocol47_convert_cmd"),
        ] {
            let body = source.split(&format!("pub async fn {command}(")).nth(1);
            let body = body.and_then(|b| b.split("\n}\n").next()).unwrap();
            let job = body.split("spawn_blocking(move || {").nth(1).unwrap();
            assert!(
                job.trim_start()
                    .starts_with("refuse_while_capturing(&app_handle, "),
                "{command}"
            );
        }
    }
}
