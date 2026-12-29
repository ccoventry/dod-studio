// messages/game_process.rs
// Activity-log lines of the running-game commands (`game_process_manager.rs`,
// `launch_error_boxes.rs`):
// the error-box watch, the running-game check, closing the game and killing
// the engine processes (#237). Each function returns the line only; the
// caller still writes it to the log.

use std::fmt::{Debug, Display};

pub fn launch_error_box(pid: u32, text: impl Display) -> String {
    format!("[launch] Error box from PID {pid}: {text}")
}

/// The game's Steam box was read, so the game is ended before its own exit
/// can raise the Anniversary engine's `!m_bMounted` assert box (#1598).
pub fn ended_game_after_steam_box(pid: u32) -> String {
    format!(
        "[launch] Steam isn't ready: ended the game (PID {pid}) so its exit leaves no second box"
    )
}

/// The game ended for its Steam box was still in the process list after the
/// wait (#1624): the box is still reported, but a second launch may meet it.
pub fn ended_game_still_running(pid: u32, secs: u64) -> String {
    format!("[launch] The game (PID {pid}) was still running {secs} s after it was ended")
}

/// A box left by a game already ended for its Steam box, answered Ignore so
/// its exit finishes (#1598).
pub fn answered_box_after_steam(text: impl Display) -> String {
    format!("[launch] Answered Ignore on the game's box as it exited: {text}")
}

/// The launch's game showed an assert box while Steam isn't ready: the
/// player closed its Steam box before the watcher read it, and the box is
/// the Anniversary assert of its exit, answered Ignore (#1627).
pub fn answered_assert_without_steam(pid: u32) -> String {
    format!(
        "[launch] Steam isn't ready: ended the game (PID {pid}) and answered Ignore on the assert box of its exit"
    )
}

/// A launch's error-box watcher started (#1627 review).
pub fn error_box_watch_started(launcher_pid: u32) -> String {
    format!("[launch] Watching the launch (launcher PID {launcher_pid}) for error boxes")
}

/// A new game appeared while a launch was starting, but the launch's
/// launcher didn't start it, so the watcher leaves its boxes alone
/// (#1627 review).
pub fn game_not_the_launchs(pid: u32, parent: Option<u32>, launcher_pid: u32) -> String {
    let parent = parent.map_or_else(|| "unknown".to_string(), |p| format!("PID {p}"));
    format!(
        "[launch] A game (PID {pid}) started while launcher PID {launcher_pid} was starting one, but its parent is {parent}, not the launcher: its error boxes are left alone"
    )
}

/// The launch's game closed, so whoever waits on the launch stops waiting
/// (#1726).
pub fn launchs_game_closed(pid: u32) -> String {
    format!("[launch] The game (PID {pid}) this launch started has closed")
}

/// A launch's error-box watcher stopped: its launcher and game are gone.
pub fn error_box_watch_ended(launcher_pid: u32, game_pid: Option<u32>) -> String {
    match game_pid {
        Some(pid) => format!(
            "[launch] Stopped watching the launch (launcher PID {launcher_pid}): it and its game (PID {pid}) are gone"
        ),
        None => format!(
            "[launch] Stopped watching the launch (launcher PID {launcher_pid}): it is gone, and no game of its was seen"
        ),
    }
}

/// A running game that was started with other settings than Studio has now.
/// `hook_note` is one of the `hook_*` notes below, or empty.
#[expect(
    clippy::too_many_arguments,
    reason = "one line that sets the running game beside the settings, one argument for each value"
)]
pub fn launch_game_other_settings(
    pid: u32,
    differs: impl Debug,
    running_exe: impl Display,
    running_width: impl Debug,
    running_height: impl Debug,
    wanted_exe: impl Display,
    wanted_width: impl Display,
    wanted_height: impl Display,
    hook_note: impl Display,
) -> String {
    format!(
        "[launch] Game {pid} was started with other settings ({differs:?}): {running_exe} at {running_width:?}x{running_height:?}; Studio is set to {wanted_exe} at {wanted_width}x{wanted_height}{hook_note}"
    )
}

/// One side of a hook DLL comparison.
pub fn launch_hook_side(build: &str, dll: &str) -> String {
    format!("hook build {build} ({dll})")
}

pub fn launch_hook_unreadable(wanted_side: impl Display) -> String {
    format!("; which hook DLL the game has could not be read, Studio would launch {wanted_side}")
}

pub fn launch_hook_differs(running_side: impl Display, wanted_side: impl Display) -> String {
    format!("; the game runs {running_side}, Studio would launch {wanted_side}")
}

pub fn launch_data_folder_differs(running: impl Display, wanted: impl Display) -> String {
    format!("; the game's hook keeps its files in {running}, Studio's are in {wanted}")
}

pub fn launch_batch_reuses_game(pid: u32) -> String {
    format!("[launch] The batch runs in the game that is already open (PID {pid}) (#725)")
}

pub fn launch_open_game_cannot_take_batch(why: impl Display) -> String {
    format!("[launch] The open game can't take the batch — {why}; asking to start it again")
}

pub fn launch_closing_game(pid: u32) -> String {
    format!("[launch] Closing game {pid} to start it with the current launch settings")
}

pub fn engine_kill_failed(pid: impl Display) -> String {
    format!("[engine] Failed to kill engine process pid={pid}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_lines_match_their_original_inline_text() {
        assert_eq!(
            launch_error_box(42, "Could not load"),
            "[launch] Error box from PID 42: Could not load"
        );
        assert_eq!(
            launch_batch_reuses_game(7),
            "[launch] The batch runs in the game that is already open (PID 7) (#725)"
        );
        assert_eq!(
            launch_hook_differs(
                launch_hook_side("1", "a.dll"),
                launch_hook_side("2", "b.dll")
            ),
            "; the game runs hook build 1 (a.dll), Studio would launch hook build 2 (b.dll)"
        );
    }
}
