//! Which `hl.exe` a launch of Studio's is: the game a capture batch ends and
//! the game a Launch Game or preview watcher may end for its Steam box
//! (#1213, #1627). HLAE starts the game, so Studio has no handle to it and
//! finds it in the process list instead; any other `hl.exe` there is not
//! Studio's to end or to answer a box of.

use crate::sys::process::GameProcess;

/// The open game a launch runs in instead of starting one (#725), or the
/// first game to appear that wasn't running before the launch. Kept by pid
/// and start time, so a pid Windows later gives another process is not taken
/// for the game, the way `Launcher` tracks a launcher it doesn't own (#1198).
#[derive(Debug, Default, Clone)]
pub struct LaunchedGame {
    /// The games running before the launch: not the launch's.
    before_launch: Vec<GameProcess>,
    /// The open game the launch runs in instead of starting one.
    reuse: Option<u32>,
    /// The launch's game, from the first time it was found.
    seen: Option<GameProcess>,
}

impl LaunchedGame {
    /// `before_launch` is read before the launcher starts: read after, the
    /// launch's own game could already be in it.
    pub fn new(before_launch: Vec<GameProcess>, reuse: Option<u32>) -> Self {
        Self {
            before_launch,
            reuse,
            seen: None,
        }
    }

    /// The launch's game among `games`, when it is there. The first one
    /// found is the launch's from then on.
    pub fn find(&mut self, games: &[GameProcess]) -> Option<GameProcess> {
        if let Some(seen) = self.seen {
            return games.iter().any(|g| same_game(g, &seen)).then_some(seen);
        }
        self.seen = games.iter().copied().find(|g| match self.reuse {
            Some(pid) => g.pid == pid,
            None => !self.before_launch.iter().any(|b| same_game(b, g)),
        });
        self.seen
    }

    /// Whether `game` was running before the launch.
    pub fn was_running_before(&self, game: &GameProcess) -> bool {
        self.before_launch.iter().any(|b| same_game(b, game))
    }

    /// The launch's game as first found, whether or not it still runs.
    pub fn seen(&self) -> Option<GameProcess> {
        self.seen
    }
}

/// Whether `a` and `b` are one process: the same pid, and the same start
/// time when both were read. A start time of 0 couldn't be read in that
/// look, and the next look can read it, so it settles nothing either way.
pub(crate) fn same_game(a: &GameProcess, b: &GameProcess) -> bool {
    a.pid == b.pid && (a.started == b.started || a.started == 0 || b.started == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(pid: u32, started: u64) -> GameProcess {
        GameProcess { pid, started }
    }

    /// The launch's game is the first one not running before the launch,
    /// and stays that one: a later game is not taken for it, nor a new
    /// process with its pid.
    #[test]
    fn the_launchs_game_is_the_first_new_one_and_stays_it() {
        let theirs = game(8, 100);
        let mut own = LaunchedGame::new(vec![theirs], None);
        assert_eq!(own.find(&[theirs]), None, "only a game from before");
        let ours = game(12, 200);
        assert_eq!(own.find(&[theirs, ours]), Some(ours));
        assert_eq!(own.find(&[game(16, 300), ours, theirs]), Some(ours));
        assert_eq!(own.find(&[theirs, game(16, 300)]), None, "ours is gone");
        assert_eq!(own.find(&[game(12, 400)]), None, "its pid, reused");
        assert_eq!(own.seen(), Some(ours));
    }

    /// A launch in the open game (#725) has that game, by pid.
    #[test]
    fn a_launch_in_the_open_game_has_that_game() {
        let open = game(20, 100);
        let mut own = LaunchedGame::new(vec![open, game(24, 50)], Some(20));
        assert_eq!(own.find(&[game(24, 50), open]), Some(open));
    }

    /// A game whose start time couldn't be read in one look and could in
    /// the next is still the one game (#1627 review): a game from before the
    /// launch is not taken for the launch's, and the launch's own is not
    /// lost.
    #[test]
    fn an_unread_start_time_still_matches_its_game() {
        let mut own = LaunchedGame::new(vec![game(8, 0)], None);
        assert_eq!(own.find(&[game(8, 100)]), None, "the game from before");
        let ours = game(12, 0);
        assert_eq!(own.find(&[game(8, 100), ours]), Some(ours));
        assert_eq!(own.find(&[game(12, 200)]), Some(ours), "read at last");
    }
}
