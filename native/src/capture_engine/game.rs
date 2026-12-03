//! Ending the game a batch ran in: closing an hl.exe the batch started, or
//! leaving one it borrowed (#725) open at its menu. Only the batch's own
//! hl.exe is ever closed, by its pid (#1213): another game open on the
//! machine is not the batch's to end.

use super::processes::{GameProcess, Processes};
use crate::log_markdown;
use crate::sys::launched_game::LaunchedGame;

/// Which hl.exe is the batch's (`sys::launched_game`), read from the
/// batch's process list.
#[derive(Debug, Default)]
pub(super) struct BatchGame(LaunchedGame);

impl BatchGame {
    pub(super) fn new(before_launch: Vec<GameProcess>, reuse: Option<u32>) -> Self {
        Self(LaunchedGame::new(before_launch, reuse))
    }

    /// The batch's game among `games`, when it is there. The first one found
    /// is the batch's from then on.
    pub(super) fn find(&mut self, games: &[GameProcess]) -> Option<GameProcess> {
        self.0.find(games)
    }

    /// The batch's game's pid in the list as last read, when it is there.
    pub(super) fn pid_in(&mut self, procs: &dyn Processes) -> Option<u32> {
        self.find(&procs.games()).map(|g| g.pid)
    }

    /// The batch's game as first found, whether or not it still runs.
    fn seen(&self) -> Option<GameProcess> {
        self.0.seen()
    }
}

/// Waits, briefly, for the batch's game to actually leave the process list
/// after a `taskkill /F` -- `taskkill` returning only means Windows has been
/// asked to end the process, not that it (and its open file handles) are gone
/// yet. `CaptureCleanupGuard`'s `Drop` deletes this batch's demo files the
/// moment the batch's thread returns, right after every `taskkill` call site
/// in the batch's poll loop ends it -- without this wait, the very last demo
/// in the chain can still be open when that delete runs. See #198.
///
/// Bounded to 3 seconds so a process that was already gone when `taskkill`
/// ran (the game crashed on its own, or was closed by the user moments
/// earlier) can never turn this into an extra wait on every batch --
/// `remove_file_retrying` is the second, independent line of defence for
/// whatever this window doesn't cover. Not cut short by Cancel: a cancelled
/// batch removes its demo copies too, which is what the wait is for.
///
/// A batch whose game was never seen ended nothing, so there is nothing to
/// wait for.
pub(super) fn wait_for_hl_exe_to_exit(procs: &mut dyn Processes, game: &BatchGame) {
    let Some(own) = game.seen() else {
        return;
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        procs.refresh();
        if !procs.games().contains(&own) || std::time::Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Ends the batch's game by its pid and waits for it to go, as
/// [`wait_for_hl_exe_to_exit`] describes. Every way out of a batch's loop
/// that leaves the game running goes through here.
///
/// A batch that never saw its game (a cancel while HLAE was still starting
/// it) ends nothing and says so: every hl.exe in the list then was running
/// before the launch, so none of them is the batch's to end (#1212, #1213).
/// A game seen and already gone is left at that. A killed game can't release
/// the mouse it confined, so once no game is left Studio does (#1095).
pub(super) fn kill_hl_exe_and_wait(procs: &mut dyn Processes, game: &mut BatchGame) {
    procs.refresh();
    let own = game.find(&procs.games());
    match (own, game.seen()) {
        (Some(own), _) => {
            procs.kill_pid(own.pid);
            wait_for_hl_exe_to_exit(procs, game);
        }
        (None, Some(_)) => {}
        (None, None) => log_markdown(crate::messages::GAME_NEVER_SEEN_LOG),
    }
    if procs.games().is_empty() && procs.release_cursor() {
        log_markdown(crate::messages::MOUSE_RELEASED_LOG);
    }
}

/// How a reused game is left when the batch ends or is cancelled:
/// open, at its menu, instead of closed.
pub(super) fn leave_game(pid: u32) {
    let lines: Vec<String> = crate::patch::batch_reuse::LEAVE_LINES
        .iter()
        .map(|l| l.to_string())
        .collect();
    match crate::sys::game_remote::send_console_commands(pid, &lines) {
        Ok(crate::sys::game_remote::Sent::Delivered) => {
            log_markdown(&crate::messages::game_left_open(pid, lines.join("; ")))
        }
        other => log_markdown(&crate::messages::game_unreachable_to_stop(pid, other)),
    }
}

/// Ends the batch's game the way its end calls for: a borrowed game is left
/// open, one the batch started is closed.
pub(super) fn end_game(reuse_game: Option<u32>, procs: &mut dyn Processes, game: &mut BatchGame) {
    match reuse_game {
        Some(pid) => leave_game(pid),
        None => kill_hl_exe_and_wait(procs, game),
    }
}
