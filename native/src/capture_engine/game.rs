//! Ending the game a batch ran in: closing an hl.exe the batch started, or
//! leaving one it borrowed (#725) open at its menu. Only the batch's own
//! hl.exe is ever closed, by its pid (#1213): another game open on the
//! machine is not the batch's to end.

use super::processes::{GameProcess, Processes};
use crate::log_markdown;
use crate::sys::launched_game::LaunchedGame;
use std::sync::atomic::{AtomicU32, Ordering};

/// The pid of the game the running batch is in, 0 while it has none. A
/// Launch Game or preview watcher leaves that game's error boxes to the
/// batch, and only that game's (#1627).
static BATCH_GAME: AtomicU32 = AtomicU32::new(0);

/// The game the running batch is in, once the batch knows it.
pub fn batch_game_pid() -> Option<u32> {
    Some(BATCH_GAME.load(Ordering::SeqCst)).filter(|&pid| pid != 0)
}

/// Says in `slot` that a batch is in game `pid`.
fn publish(slot: &AtomicU32, pid: u32) {
    slot.store(pid, Ordering::SeqCst);
}

/// Takes `pid` back out of `slot`, unless a newer batch has put its own
/// game there since.
fn withdraw(slot: &AtomicU32, pid: u32) {
    let _ = slot.compare_exchange(pid, 0, Ordering::SeqCst, Ordering::SeqCst);
}

/// Which hl.exe is the batch's (`sys::launched_game`), read from the
/// batch's process list. Published in `BATCH_GAME` from the moment it is
/// known until the batch lets go of it.
#[derive(Debug, Default)]
pub(super) struct BatchGame {
    game: LaunchedGame,
    /// The pid this batch put in `BATCH_GAME`, 0 for none.
    published: u32,
}

impl BatchGame {
    pub(super) fn new(before_launch: Vec<GameProcess>, reuse: Option<u32>) -> Self {
        let mut game = Self {
            game: LaunchedGame::new(before_launch, reuse),
            published: 0,
        };
        if let Some(pid) = reuse {
            game.publish(pid);
        }
        game
    }

    /// The batch's game among `games`, when it is there. The first one found
    /// is the batch's from then on.
    pub(super) fn find(&mut self, games: &[GameProcess]) -> Option<GameProcess> {
        let found = self.game.find(games);
        if let Some(game) = found
            && self.published != game.pid
        {
            self.publish(game.pid);
        }
        found
    }

    /// The batch's game's pid in the list as last read, when it is there.
    pub(super) fn pid_in(&mut self, procs: &dyn Processes) -> Option<u32> {
        self.find(&procs.games()).map(|g| g.pid)
    }

    /// The batch's game as first found, whether or not it still runs.
    fn seen(&self) -> Option<GameProcess> {
        self.game.seen()
    }

    fn publish(&mut self, pid: u32) {
        publish(&BATCH_GAME, pid);
        self.published = pid;
    }
}

impl Drop for BatchGame {
    fn drop(&mut self) {
        if self.published != 0 {
            withdraw(&BATCH_GAME, self.published);
        }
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
    const WAIT_SECS: u64 = 3;
    if !wait_for_game_to_go(procs, &own, std::time::Duration::from_secs(WAIT_SECS)) {
        // Left running past the batch's end: say so (#2148).
        log_markdown(&crate::messages::game_still_running_after_kill(
            own.pid, WAIT_SECS,
        ));
    }
}

/// Polls the process list until `own` is gone, for at most `wait`: true when
/// it went.
fn wait_for_game_to_go(
    procs: &mut dyn Processes,
    own: &GameProcess,
    wait: std::time::Duration,
) -> bool {
    let deadline = std::time::Instant::now() + wait;
    loop {
        procs.refresh();
        if !procs.games().contains(own) {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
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
/// the mouse it confined or put its acceleration back, so once no game is left
/// Studio does (#1095). A mouse another program confines stays confined.
pub(super) fn kill_hl_exe_and_wait(procs: &mut dyn Processes, game: &mut BatchGame) {
    procs.refresh();
    let own = game.find(&procs.games());
    let others_mouse = own.and_then(|own| procs.mouse_held_by_another(own.pid));
    match (own, game.seen()) {
        (Some(own), _) => {
            procs.kill_pid(own.pid);
            wait_for_hl_exe_to_exit(procs, game);
        }
        (None, Some(_)) => {}
        (None, None) => log_markdown(crate::messages::GAME_NEVER_SEEN_LOG),
    }
    if !procs.games().is_empty() {
        return;
    }
    if procs.release_cursor(others_mouse) {
        log_markdown(crate::messages::mouse::RELEASED_LOG);
    }
    procs.put_mouse_acceleration_back();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::cursor_clip::Area;

    /// A batch's game is published while the batch has it, and taken back
    /// only by the batch that put it there (#1627).
    #[test]
    fn a_batch_publishes_its_game_and_takes_only_its_own_back() {
        let slot = AtomicU32::new(0);
        publish(&slot, 12);
        assert_eq!(slot.load(Ordering::SeqCst), 12);
        withdraw(&slot, 16);
        assert_eq!(
            slot.load(Ordering::SeqCst),
            12,
            "another batch's game stays"
        );
        withdraw(&slot, 12);
        assert_eq!(slot.load(Ordering::SeqCst), 0);
    }

    /// A process list that never changes, for the wait.
    struct Still(Vec<GameProcess>);

    impl Processes for Still {
        fn refresh(&mut self) {}
        fn games(&self) -> Vec<GameProcess> {
            self.0.clone()
        }
        fn injectors_of(&self, _launcher: u32) -> Vec<u32> {
            Vec::new()
        }
        fn launcher_status(
            &self,
            _launcher: &mut crate::sys::launcher::Launcher,
        ) -> std::io::Result<Option<String>> {
            Ok(None)
        }
        fn kill_pid(&mut self, _pid: u32) {}
        fn mouse_held_by_another(&self, _pid: u32) -> Option<Area> {
            None
        }
        fn release_cursor(&mut self, _others: Option<Area>) -> bool {
            false
        }
        fn put_mouse_acceleration_back(&mut self) {}
    }

    /// A game still listed when the wait runs out is reported as left
    /// running, so the batch can log it (#2148); one gone is not.
    #[test]
    fn the_wait_says_whether_the_game_went() {
        let game = GameProcess {
            pid: 4_000_003,
            started: 1,
        };
        let wait = std::time::Duration::from_millis(150);
        assert!(!wait_for_game_to_go(&mut Still(vec![game]), &game, wait));
        assert!(wait_for_game_to_go(&mut Still(Vec::new()), &game, wait));
    }

    /// The batch publishes the game it runs in from the start, and the first
    /// game it finds; dropping it takes the game back out.
    #[test]
    fn a_batch_game_is_published_while_the_batch_has_it() {
        let reused = BatchGame::new(Vec::new(), Some(4_000_001));
        assert_eq!(reused.published, 4_000_001);
        let mut started = BatchGame::new(Vec::new(), None);
        assert_eq!(started.published, 0);
        let game = GameProcess {
            pid: 4_000_002,
            started: 1,
        };
        started.find(&[game]);
        assert_eq!(started.published, 4_000_002);
    }
}
