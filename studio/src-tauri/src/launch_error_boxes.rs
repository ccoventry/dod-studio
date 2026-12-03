// launch_error_boxes.rs
// Watching a preview's or Launch Game's launch for the error boxes its game,
// the HLAE launcher or its injector shows (`native::sys::dialogs`). A capture
// batch watches its own launch (`native::capture_engine::watch`).
//
// Only the launch's own processes are looked at: the launcher, its injectors
// and the `hl.exe` the launcher started (its parent is the launcher), kept
// by pid and start time (`native::sys::launched_game`). Another game on the
// machine, started by hand or by another launch, is not this watcher's to
// end, nor a box of its to answer (#1627).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use native::log_markdown;
use native::sys::dialogs::ErrorDialog;
use native::sys::launched_game::LaunchedGame;
use native::sys::process::{GameAndParent, GameProcess};
use tauri::{Emitter, Manager};

/// How long a watcher goes on once its launcher, the injectors and its game
/// are all gone: a game HLAE is slow to start can still come up.
const LINGER: Duration = Duration::from_secs(5);

/// How long after the launch's game first shows an assert box can still be
/// the exit of a game without Steam (#1627). That exit follows the Steam box,
/// which comes up in the game's first seconds; later, an assert is the
/// game's own, whatever Steam is doing then.
const STEAM_EXIT_WINDOW: Duration = Duration::from_secs(30);

/// Who showed a box the watcher read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoxFrom {
    /// The game this launch started.
    Game,
    /// The HLAE launcher or one of its injectors.
    Launcher,
}

/// One box as the watcher's decision needs it.
#[derive(Debug, Clone, Copy)]
struct BoxSeen {
    window: isize,
    from: BoxFrom,
    /// The Steam "Failed to initalize authentication interface" box.
    steam_box: bool,
    /// A Visual C++ "Assertion failed!" box.
    assert_box: bool,
}

impl BoxSeen {
    /// `dialog`, read from the launch's game `game_pid` or its launcher.
    fn of(dialog: &ErrorDialog, game_pid: Option<u32>) -> Self {
        Self {
            window: dialog.window,
            from: if game_pid == Some(dialog.pid) {
                BoxFrom::Game
            } else {
                BoxFrom::Launcher
            },
            steam_box: dialog.is_steam_auth_failure(),
            assert_box: dialog.is_assertion_failure(),
        }
    }
}

/// What the watcher does with a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoxAction {
    /// Already handled: nothing more.
    Seen,
    /// A capture batch is running, in this game (#725): the batch's own
    /// watch handles the game's boxes. Looked at again once the batch ends.
    LeftToBatch,
    /// Logged and toasted; the box stays for the user, who is at the game.
    Report,
    /// The game's Steam box (#1598): reported, and the launch ended before
    /// the game's own exit raises the Anniversary engine's `!m_bMounted`
    /// assert box.
    ReportAndEndForSteam,
    /// An assert box from the launch's game in its first seconds while Steam
    /// isn't ready: the player closed the Steam box before the watcher read
    /// it, and this is the Anniversary assert of the game's exit (#1627).
    /// Reported as the Steam box, the launch ended, and the box answered
    /// Ignore so the exit finishes, as a capture batch does.
    ReportAsSteamEndAndAnswer,
    /// A box the launch's game raised after it was ended for Steam: answered
    /// Ignore, not reported.
    Answer,
}

/// One launch's error-box watcher: which processes and game are its
/// launch's, which boxes it has handled, and when it is done. Each watcher
/// reads only its own launch's boxes, so two launches close together (#726's
/// "close and start again", or Launch Game then a preview) never report one
/// box twice, and neither loses the other's.
struct ErrorBoxWatch {
    handled: Vec<isize>,
    game: LaunchedGame,
    /// The launcher and every injector it was seen to start: a game whose
    /// parent is one of them is this launch's.
    family: Vec<u32>,
    /// When the launch's game was first seen.
    game_first_seen: Option<Instant>,
    /// When the launcher side or the launch's game was last seen running.
    last_alive: Instant,
    /// The launch's game was ended for want of Steam.
    ended_for_steam: bool,
}

impl ErrorBoxWatch {
    /// `before_launch`: the games running before the launcher started, none
    /// of them the launch's.
    fn start(launcher_pid: u32, before_launch: Vec<GameProcess>, now: Instant) -> Self {
        Self {
            handled: Vec::new(),
            game: LaunchedGame::new(before_launch, None),
            family: vec![launcher_pid],
            game_first_seen: None,
            last_alive: now,
            ended_for_steam: false,
        }
    }

    /// Takes in one look at the process list: `games` with their parents,
    /// the launcher's `injectors` now, and whether the launcher or an
    /// injector still runs. Returns the launch's game's pid while it runs.
    fn look(
        &mut self,
        now: Instant,
        games: &[GameAndParent],
        injectors: &[u32],
        launcher_side_running: bool,
    ) -> Option<u32> {
        for &pid in injectors {
            if !self.family.contains(&pid) {
                self.family.push(pid);
            }
        }
        let started_by_launch: Vec<GameProcess> = games
            .iter()
            .filter(|g| g.parent.is_some_and(|p| self.family.contains(&p)))
            .map(|g| g.game)
            .collect();
        let game = self.game.find(&started_by_launch);
        if game.is_some() {
            self.game_first_seen.get_or_insert(now);
        }
        if game.is_some() || launcher_side_running {
            self.last_alive = now;
        }
        game.map(|g| g.pid)
    }

    /// True once the launcher side and the launch's game have been gone for
    /// `LINGER`.
    fn is_over(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.last_alive) > LINGER
    }

    /// The launch's game, once seen, whether or not it still runs.
    fn game_pid(&self) -> Option<u32> {
        self.game.seen().map(|g| g.pid)
    }

    /// What to do with `seen` at `now`. `batch_running` is read just before,
    /// so a batch starting in the game stops this watcher from acting on its
    /// next box at once. `steam_ready` is asked only for an assert box from
    /// the launch's game in its first seconds.
    fn decide(
        &mut self,
        seen: BoxSeen,
        now: Instant,
        batch_running: bool,
        steam_ready: impl FnOnce() -> bool,
    ) -> BoxAction {
        if self.handled.contains(&seen.window) {
            return BoxAction::Seen;
        }
        if seen.from == BoxFrom::Game && batch_running {
            return BoxAction::LeftToBatch;
        }
        self.handled.push(seen.window);
        if seen.from == BoxFrom::Launcher {
            return BoxAction::Report;
        }
        if self.ended_for_steam {
            return BoxAction::Answer;
        }
        if seen.steam_box {
            self.ended_for_steam = true;
            return BoxAction::ReportAndEndForSteam;
        }
        let early = self
            .game_first_seen
            .is_some_and(|first| now.saturating_duration_since(first) <= STEAM_EXIT_WINDOW);
        if seen.assert_box && early && !steam_ready() {
            self.ended_for_steam = true;
            return BoxAction::ReportAsSteamEndAndAnswer;
        }
        BoxAction::Report
    }
}

/// What a launch's error-box watcher tells whoever waits on that launch
/// (Review highlights waits for the game's pipe, #1598).
#[derive(Clone, Default)]
pub(crate) struct LaunchWatch {
    failed: Arc<AtomicBool>,
}

impl LaunchWatch {
    /// True once the launch has failed: an error box was read, or the
    /// launcher and the game are both gone.
    pub(crate) fn failed(&self) -> bool {
        self.failed.load(Ordering::SeqCst)
    }

    fn fail(&self) {
        self.failed.store(true, Ordering::SeqCst);
    }
}

/// The launch's launcher side as one look found it.
struct LauncherSide<'a> {
    launcher: &'a mut native::sys::launcher::Launcher,
    running: bool,
    /// The launcher, while it runs, and its injectors.
    pids: &'a [u32],
}

/// Ends a launch whose game exits for want of Steam (#1598): the HLAE
/// launcher and its injectors, then that game alone, `game_pid`, never
/// another `hl.exe`.
fn end_launch(side: &mut LauncherSide, game_pid: u32) {
    let launcher_pid = side.launcher.id();
    if side.running {
        side.launcher.kill();
    }
    for &pid in side.pids.iter().filter(|&&pid| pid != launcher_pid) {
        native::sys::process::kill_pid(pid);
    }
    native::sys::process::kill_pid(game_pid);
}

/// Logs and toasts a box, and marks the launch failed.
fn report(app: &tauri::AppHandle, told: &LaunchWatch, dialog: &ErrorDialog, summary: String) {
    log_markdown(&crate::messages::game_process::launch_error_box(
        dialog.pid,
        dialog.full_text(),
    ));
    let _ = app.emit("external_error", summary);
    told.fail();
}

/// Does what `decide` chose for `dialog`.
fn act_on_box(
    app: &tauri::AppHandle,
    told: &LaunchWatch,
    side: &mut LauncherSide,
    dialog: &ErrorDialog,
    action: BoxAction,
) {
    match action {
        BoxAction::Seen | BoxAction::LeftToBatch => {}
        BoxAction::Report => report(app, told, dialog, dialog.summary()),
        BoxAction::ReportAndEndForSteam => {
            report(app, told, dialog, dialog.summary());
            end_launch(side, dialog.pid);
            log_markdown(&crate::messages::game_process::ended_game_after_steam_box(
                dialog.pid,
            ));
        }
        BoxAction::ReportAsSteamEndAndAnswer => {
            let summary = native::sys::dialogs::STEAM_AUTH_FAILURE_SUMMARY.to_string();
            report(app, told, dialog, summary);
            end_launch(side, dialog.pid);
            log_markdown(&crate::messages::game_process::answered_assert_without_steam(dialog.pid));
            native::sys::dialogs::dismiss(dialog);
        }
        BoxAction::Answer => {
            log_markdown(&crate::messages::game_process::answered_box_after_steam(
                dialog.full_text(),
            ));
            native::sys::dialogs::dismiss(dialog);
        }
    }
}

/// Whether a capture batch is running: it watches its game's boxes itself.
fn batch_running(app: &tauri::AppHandle) -> bool {
    app.try_state::<crate::capture_manager::CaptureManager>()
        .is_some_and(|m| m.is_running())
}

/// After a preview or Launch Game: reports any error box the launch's game,
/// the HLAE launcher or its injector shows as an `external_error` event, each
/// box once. Report only, unlike a batch: the user is at the game, so the box
/// stays for them to close. The one exception is a game without Steam
/// (#1598, #1627): it exits once its Steam box is closed anyway, and on the
/// Anniversary engine that exit raises a second, "Assertion failed" box, so
/// the game is ended at once and any box its exit still raises is answered
/// Ignore. While a capture batch runs, the game's boxes are the batch's.
/// Stops once the launcher has exited and the launch's game has been gone
/// for 5 seconds.
///
/// `before_launch` is read before the launcher starts
/// (`native::sys::process::games`).
pub(crate) fn watch_for_error_dialogs(
    app: tauri::AppHandle,
    mut launcher: native::sys::launcher::Launcher,
    before_launch: Vec<GameProcess>,
) -> LaunchWatch {
    let launcher_pid = launcher.id();
    let mut watch = ErrorBoxWatch::start(launcher_pid, before_launch, Instant::now());
    let outcome = LaunchWatch::default();
    let told = outcome.clone();
    log_markdown(&crate::messages::game_process::error_box_watch_started(
        launcher_pid,
    ));
    std::thread::spawn(move || {
        let mut launcher_running = true;
        let mut sys = native::sys::process::snapshot();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            native::sys::process::refresh(&mut sys);
            if launcher_running && !matches!(launcher.exit_status(&sys), Ok(None)) {
                launcher_running = false;
            }
            let injectors = native::sys::process::injector_pids_in(&sys, launcher_pid);
            let mut launcher_pids = injectors.clone();
            if launcher_running {
                launcher_pids.push(launcher_pid);
            }
            let game_pid = watch.look(
                Instant::now(),
                &native::sys::process::games_and_parents_in(&sys),
                &injectors,
                !launcher_pids.is_empty(),
            );
            let game_pids: Vec<u32> = game_pid.into_iter().collect();
            let mut side = LauncherSide {
                launcher: &mut launcher,
                running: launcher_running,
                pids: &launcher_pids,
            };
            for dialog in native::sys::dialogs::error_dialogs(&game_pids, &launcher_pids) {
                let steam_ready =
                    || native::sys::steam::state() == native::sys::steam::SteamState::Ready;
                let action = watch.decide(
                    BoxSeen::of(&dialog, game_pid),
                    Instant::now(),
                    batch_running(&app),
                    steam_ready,
                );
                act_on_box(&app, &told, &mut side, &dialog, action);
            }
            if watch.is_over(Instant::now()) {
                log_markdown(&crate::messages::game_process::error_box_watch_ended(
                    launcher_pid,
                    watch.game_pid(),
                ));
                told.fail();
                break;
            }
        }
    });
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAUNCHER: u32 = 100;
    const OURS: GameProcess = GameProcess {
        pid: 12,
        started: 200,
    };
    /// A game started by hand: its parent is Steam or Explorer.
    const BY_HAND: GameAndParent = GameAndParent {
        game: GameProcess {
            pid: 30,
            started: 250,
        },
        parent: Some(7),
    };

    fn ours() -> GameAndParent {
        GameAndParent {
            game: OURS,
            parent: Some(LAUNCHER),
        }
    }

    fn game_box(window: isize) -> BoxSeen {
        BoxSeen {
            window,
            from: BoxFrom::Game,
            steam_box: false,
            assert_box: false,
        }
    }

    fn steam_box(window: isize) -> BoxSeen {
        BoxSeen {
            steam_box: true,
            ..game_box(window)
        }
    }

    fn assert_box(window: isize) -> BoxSeen {
        BoxSeen {
            assert_box: true,
            ..game_box(window)
        }
    }

    /// A watcher that has seen its game at `t0`.
    fn watching(t0: Instant) -> ErrorBoxWatch {
        let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
        assert_eq!(watch.look(t0, &[ours()], &[], true), Some(OURS.pid));
        watch
    }

    /// #726, #1627 (B3): two launches close together. Each watcher reads only
    /// the game its own launcher started, so a box is reported once and
    /// neither game goes unwatched.
    #[test]
    fn two_launches_each_watch_their_own_game() {
        let t0 = Instant::now();
        let mut first = ErrorBoxWatch::start(100, Vec::new(), t0);
        let mut second = ErrorBoxWatch::start(200, Vec::new(), t0);
        let first_game = GameAndParent {
            game: GameProcess {
                pid: 12,
                started: 200,
            },
            parent: Some(100),
        };
        let second_game = GameAndParent {
            game: GameProcess {
                pid: 16,
                started: 201,
            },
            parent: Some(200),
        };
        // The process list's order puts the second game first.
        let games = [second_game, first_game];
        assert_eq!(first.look(t0, &games, &[], true), Some(12));
        assert_eq!(second.look(t0, &games, &[], true), Some(16));
    }

    /// #1627 review (B1): a game started by hand while the launch is still
    /// starting, or while HLAE's own box keeps the watcher going, is never
    /// taken for the launch's, so its boxes are never read.
    #[test]
    fn a_game_started_by_hand_is_never_the_launchs() {
        let t0 = Instant::now();
        let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
        assert_eq!(watch.look(t0, &[BY_HAND], &[], true), None);
        assert_eq!(watch.look(t0, &[BY_HAND, ours()], &[], true), Some(12));
    }

    /// A game an injector of the launcher started is the launch's too.
    #[test]
    fn a_game_an_injector_started_is_the_launchs() {
        let t0 = Instant::now();
        let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
        let via_injector = GameAndParent {
            game: OURS,
            parent: Some(140),
        };
        assert_eq!(watch.look(t0, &[via_injector], &[], true), None);
        assert_eq!(watch.look(t0, &[via_injector], &[140], true), Some(12));
    }

    /// #1627 review: a game from before the launch whose start time read as
    /// 0 then and reads now is not adopted, even with the pid the same.
    #[test]
    fn a_game_from_before_with_an_unread_start_time_is_not_the_launchs() {
        let t0 = Instant::now();
        let before = GameProcess {
            pid: 30,
            started: 0,
        };
        let mut watch = ErrorBoxWatch::start(LAUNCHER, vec![before], t0);
        assert_eq!(watch.look(t0, &[BY_HAND], &[], true), None);
    }

    /// #1598: the Steam box ends the launch once; the assert the game's exit
    /// still raises is answered, not reported.
    #[test]
    fn the_steam_box_ends_the_launch_and_its_exits_box_is_answered() {
        let t0 = Instant::now();
        let mut watch = watching(t0);
        assert_eq!(
            watch.decide(steam_box(1), t0, false, || panic!(
                "not asked for the Steam box"
            )),
            BoxAction::ReportAndEndForSteam
        );
        assert_eq!(
            watch.decide(steam_box(1), t0, false, || true),
            BoxAction::Seen
        );
        assert_eq!(
            watch.decide(assert_box(2), t0, false, || true),
            BoxAction::Answer
        );
    }

    /// #1627 (1): the game ended for its Steam box is kept by pid and start
    /// time. A new game Windows gives the same pid is not the launch's, so
    /// the watcher never reads, let alone answers, its box.
    #[test]
    fn a_new_game_with_the_ended_games_pid_is_not_the_launchs() {
        let t0 = Instant::now();
        let mut watch = watching(t0);
        assert_eq!(
            watch.decide(steam_box(1), t0, false, || true),
            BoxAction::ReportAndEndForSteam
        );
        let same_pid = GameAndParent {
            game: GameProcess {
                pid: OURS.pid,
                started: 900,
            },
            parent: Some(LAUNCHER),
        };
        assert_eq!(watch.look(t0, &[same_pid], &[], false), None);
    }

    /// #1627 (2), review B4/B5: while a capture batch runs (in this game,
    /// #725), the game's boxes are the batch's; the watcher leaves them,
    /// unhandled, and takes them up again once the batch has ended. The
    /// launcher's boxes are never the batch's.
    #[test]
    fn a_running_batch_has_the_games_boxes() {
        let t0 = Instant::now();
        let mut watch = watching(t0);
        assert_eq!(
            watch.decide(steam_box(1), t0, true, || true),
            BoxAction::LeftToBatch
        );
        assert_eq!(
            watch.decide(game_box(2), t0, true, || true),
            BoxAction::LeftToBatch
        );
        let launcher_box = BoxSeen {
            from: BoxFrom::Launcher,
            ..game_box(3)
        };
        assert_eq!(
            watch.decide(launcher_box, t0, true, || true),
            BoxAction::Report
        );
        assert_eq!(
            watch.decide(game_box(2), t0, false, || true),
            BoxAction::Report
        );
    }

    /// #1627 (2): the watcher stops 5 s after its launcher and its own game
    /// are gone, whatever other game runs, so it can't live on into a later
    /// batch's or a game started by hand.
    #[test]
    fn the_watcher_is_over_once_its_launch_and_game_are_gone() {
        let t0 = Instant::now();
        let mut watch = watching(t0);
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        assert_eq!(watch.look(at(4000), &[ours()], &[], false), Some(12));
        assert_eq!(watch.look(at(8000), &[BY_HAND], &[], false), None);
        assert!(!watch.is_over(at(9000)), "own game seen 5 s ago");
        assert_eq!(watch.look(at(9500), &[BY_HAND], &[], false), None);
        assert!(
            watch.is_over(at(9500)),
            "another game doesn't keep it going"
        );
    }

    /// The launcher keeps a watcher going with no game yet.
    #[test]
    fn a_running_launcher_keeps_the_watcher_going() {
        let t0 = Instant::now();
        let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
        let later = t0 + Duration::from_secs(60);
        assert_eq!(watch.look(later, &[], &[], true), None);
        assert!(!watch.is_over(later + Duration::from_secs(1)));
        assert!(watch.is_over(later + LINGER + Duration::from_millis(1)));
    }

    /// #1627 (3): the player closed the Steam box before the watcher's poll
    /// read it. The Anniversary assert of the game's exit is then the first
    /// box from the launch's game, and with Steam not ready it is handled as
    /// the Steam box: reported, the launch ended, the box answered.
    #[test]
    fn an_assert_while_steam_isnt_ready_is_handled_as_the_steam_box() {
        let t0 = Instant::now();
        let mut watch = watching(t0);
        let soon = t0 + Duration::from_secs(3);
        assert_eq!(
            watch.decide(assert_box(2), soon, false, || false),
            BoxAction::ReportAsSteamEndAndAnswer
        );
        assert_eq!(
            watch.decide(game_box(3), soon, false, || false),
            BoxAction::Answer
        );
    }

    /// Review B2: an assert after the game's first seconds is the game's own,
    /// left for the user, even if Steam is restarting or signed out then.
    #[test]
    fn a_late_assert_while_steam_isnt_ready_is_only_reported() {
        let t0 = Instant::now();
        let mut watch = watching(t0);
        let later = t0 + STEAM_EXIT_WINDOW + Duration::from_secs(1);
        assert_eq!(
            watch.decide(assert_box(2), later, false, || false),
            BoxAction::Report
        );
    }

    /// With Steam ready an assert box is the game's own, left for the user.
    #[test]
    fn an_assert_with_steam_ready_is_only_reported() {
        let t0 = Instant::now();
        let mut watch = watching(t0);
        assert_eq!(
            watch.decide(assert_box(2), t0, false, || true),
            BoxAction::Report
        );
        assert_eq!(
            watch.decide(game_box(3), t0, false, || false),
            BoxAction::Report
        );
    }

    /// The launcher's boxes (HLAE's AfxHook error) are reported, never
    /// answered or taken for the game's, even after a Steam end.
    #[test]
    fn a_launcher_box_is_only_reported() {
        let t0 = Instant::now();
        let mut watch = watching(t0);
        let launcher_box = BoxSeen {
            from: BoxFrom::Launcher,
            steam_box: true,
            assert_box: true,
            ..game_box(5)
        };
        assert_eq!(
            watch.decide(launcher_box, t0, false, || panic!(
                "not asked for the launcher"
            )),
            BoxAction::Report
        );
        watch.decide(steam_box(6), t0, false, || true);
        assert_eq!(
            watch.decide(
                BoxSeen {
                    window: 7,
                    ..launcher_box
                },
                t0,
                false,
                || false
            ),
            BoxAction::Report
        );
    }
}
