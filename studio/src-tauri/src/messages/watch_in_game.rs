// messages/watch_in_game.rs
// Activity-log and error lines of Watch in Game and Test Capture
// (`watch_in_game.rs`, `test_capture.rs`, #2113).

use native::utils::plural::{counted, plural};
use std::fmt::Display;

/// A watch is refused while a capture batch runs: it would plan over the
/// batch's files in the game folder.
pub const CAPTURE_RUNNING: &str =
    "Watch in Game waits for the capture batch to end: it uses the same game and files.";

/// No game takes the watch: one is open that Studio can't use (another
/// Studio's, one started from Steam, or with other launch settings).
pub fn open_game_cannot_watch(why: impl Display) -> String {
    format!(
        "The open game can't play the highlight ({why}). Close it, then click Watch in Game again."
    )
}

/// The game Studio started for the watch never took commands.
pub const GAME_DID_NOT_TAKE_COMMANDS: &str = "The game Studio started for Watch in Game did not take commands in two minutes. If it shows an error box, answer that, then try again.";

/// The game Studio started for the watch never opened, closed, or runs
/// without a hook DLL (#1726).
pub const GAME_CLOSED_AT_START: &str = "The game didn't open, closed, or opened without HLAE or DoD Studio's hook DLL, so it can't play the highlight.";

/// The game took no commands when Studio sent the watch.
pub const GAME_NOT_LISTENING: &str =
    "The game did not take the highlight: it stopped taking commands. Close it and try again.";

/// The game could not be sent the watch.
pub fn send_failed(e: impl Display) -> String {
    format!("Could not send the highlight to the game: {e}")
}

/// Watch in Game needs the hook DLL: the hook runs its batch. Where it was
/// looked for and the fix are Start Capture Batch's (`hook_dll_missing_for`).
pub fn needs_hook_dll(file: impl Display, folder: impl Display, dev_build: bool) -> String {
    super::capture::hook_dll_missing_for(
        "Watch in Game needs it to play the highlight in the game",
        file,
        folder,
        dev_build,
    )
}

/// Watch in Game plays one highlight at a time.
pub const ONE_HIGHLIGHT: &str = "Watch in Game plays one highlight at a time.";

/// The game Studio started for the watch took its batch.
pub fn game_started(took: std::time::Duration) -> String {
    format!(
        "[watch] the game Studio started took the batch {:.1} s after the click",
        took.as_secs_f64()
    )
}

/// The click, in the activity log.
pub fn watch_started(demo: impl Display, kills: usize, recording_only: usize) -> String {
    format!(
        "[watch] Watch in Game: {demo}, {}; planning as a capture, its recording lines left out ({recording_only} recording-only {} nothing on screen)",
        counted(kills, "kill", "kills"),
        plural(recording_only, "command shows", "commands show")
    )
}

/// The batch went to the game.
pub fn sent(pid: u32, launched: bool, took: std::time::Duration) -> String {
    format!(
        "[watch] batch sent to game {pid} ({}) {:.1} s after the click",
        if launched {
            "started for it"
        } else {
            "already open"
        },
        took.as_secs_f64()
    )
}

/// How bringing an open game to the front went.
pub fn brought_forward(outcome: native::sys::bring_forward::Outcome) -> String {
    format!(
        "[watch] {}",
        native::messages::bring_forward_outcome(outcome, std::time::Duration::ZERO)
    )
}

/// The watch reached the clip's pre-roll.
pub fn at_pre_roll(took: std::time::Duration) -> String {
    format!(
        "[watch] the clip's pre-roll plays {:.1} s after the click; the demo pauses at the clip's end",
        took.as_secs_f64()
    )
}

/// The demo paused at the clip's end, `at` on the demo player's clock as the
/// batch file wrote it.
pub fn paused(at: &str, took: std::time::Duration) -> String {
    format!(
        "[watch] the clip ended and the demo paused at {at} s on the demo's clock, {:.1} s after the click",
        took.as_secs_f64()
    )
}

/// The follow ended after the pre-roll without seeing the pause: `why` says
/// how (another watch, a capture or a review took the game; the game closed;
/// no pause in the time given).
pub fn no_pause_seen(why: impl Display, took: std::time::Duration) -> String {
    format!(
        "[watch] stopped following the clip before its end, {:.1} s after the click: {why}",
        took.as_secs_f64()
    )
}

/// [`no_pause_seen`]'s reasons.
pub const NO_PAUSE_TAKEN: &str = "another watch, a capture or a review took the game";
pub const NO_PAUSE_GAME_CLOSED: &str = "the game closed";
pub const NO_PAUSE_TIMED_OUT: &str = "no pause seen in 10 minutes";

/// The demo loaded and the seek to the clip began.
pub fn seeking(took: std::time::Duration) -> String {
    format!(
        "[watch] demo loaded, seeking to the clip, {:.1} s after the click",
        took.as_secs_f64()
    )
}

/// The hook skipped the demo or could not read the batch.
pub fn problem(why: impl Display, took: std::time::Duration) -> String {
    format!(
        "[watch] the game did not play the highlight, {:.1} s after the click: {why}",
        took.as_secs_f64()
    )
}

/// No pre-roll in the time a demo load is given.
pub fn gave_up(took: std::time::Duration) -> String {
    format!(
        "[watch] no word from the game that the clip plays after {:.0} s; stopped following it",
        took.as_secs_f64()
    )
}

/// The game closed before the pre-roll.
pub fn game_closed(took: std::time::Duration) -> String {
    format!(
        "[watch] the game closed {:.1} s after the click, before the clip played",
        took.as_secs_f64()
    )
}

/// Lines an earlier batch left on the game's events pipe, dropped before a
/// watch's batch is sent.
pub fn backlog_dropped(count: usize) -> String {
    format!(
        "[watch] dropped {} an earlier batch left on the game's events pipe",
        counted(count, "line", "lines")
    )
}

/// A review in the game had not ended 2 s after its stop; the batch goes
/// anyway.
pub const REVIEW_STILL_RUNNING: &str =
    "[watch] the review in the game had not ended 2 s after its stop; sending the batch anyway";

/// A review or a newer watch took the game before this watch's batch was sent.
pub const TAKEN_BEFORE_SENT: &str =
    "a review or another Watch in Game took the game before this one reached it";

/// A newer watch, a capture or a review took over the game's events pipe.
pub const SUPERSEDED: &str =
    "[watch] stopped following the watch: another watch, a capture or a review started";

/// A watch failed before the game had it.
pub fn failed(why: impl Display, took: std::time::Duration) -> String {
    format!(
        "[watch] Watch in Game not started after {:.1} s: {why}",
        took.as_secs_f64()
    )
}

/// A watch refused at its first check, at the click (`hook_dll_check.js`):
/// no time, since nothing was timed (#2409's review).
pub fn refused(why: impl Display) -> String {
    format!("[watch] Watch in Game not started: {why}")
}

/// Test Capture cleared the earlier test captures from a capture folder.
pub fn earlier_test_captures_removed(count: usize, folder: impl Display) -> String {
    format!(
        "[test capture] removed {count} earlier test capture {} from {folder}",
        plural(count, "folder", "folders")
    )
}

/// An earlier test capture could not be removed.
pub fn earlier_test_capture_not_removed(folder: impl Display, e: impl Display) -> String {
    format!("[test capture] could not remove the earlier test capture {folder}: {e}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A watch refused at the click says so with no time; one that failed
    /// later says how long it took.
    #[test]
    fn a_watch_refused_at_the_click_gives_no_time() {
        assert_eq!(
            refused("no hook DLL"),
            "[watch] Watch in Game not started: no hook DLL"
        );
        assert_eq!(
            failed("no game", std::time::Duration::from_millis(2500)),
            "[watch] Watch in Game not started after 2.5 s: no game"
        );
    }

    /// The missing hook DLL names the file, the folder and the fix for the
    /// kind of build, as Start Capture Batch's refusal does.
    #[test]
    fn the_missing_hook_dll_names_the_file_the_folder_and_the_fix() {
        let installed = needs_hook_dll(
            "dodstudio_goldsrc_hooks.dll",
            "C:/Studio/goldsrc-hooks",
            false,
        );
        assert!(
            installed.starts_with("DoD Studio's hook DLL, dodstudio_goldsrc_hooks.dll, isn't in C:/Studio/goldsrc-hooks, and Watch in Game needs it to play the highlight in the game."),
            "{installed}"
        );
        assert!(installed.contains("installer again"), "{installed}");
        let dev = needs_hook_dll("dodstudio_goldsrc_hooks.dll", "D:/repo/target", true);
        assert!(
            dev.contains("dodstudio_goldsrc_hooks.dll, isn't in D:/repo/target"),
            "{dev}"
        );
        assert!(dev.contains("cargo build -p goldsrc-hooks"), "{dev}");
    }
}
