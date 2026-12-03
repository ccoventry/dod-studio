// launch_error_boxes.rs
// Watching a preview's or Launch Game's launch for the error boxes its game,
// the HLAE launcher or its injector shows (`native::sys::dialogs`). A capture
// batch watches its own launch (`native::capture_engine::watch`).
//
// Only the launch's own processes are looked at: the launcher, its injectors
// and the `hl.exe` the launch started, found by pid and start time
// (`native::sys::launched_game`). Another game on the machine is not
// Studio's to end, nor a box of its to answer (#1627).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use native::log_markdown;
use native::sys::dialogs::ErrorDialog;
use native::sys::launched_game::LaunchedGame;
use native::sys::process::GameProcess;
use tauri::Emitter;

/// The newest launch's error-box watcher; every launch Studio makes bumps it
/// (#726, #1627).
static CURRENT_ERROR_BOX_WATCH: AtomicU64 = AtomicU64::new(0);

/// How long a watcher goes on once its launcher, the injectors and its game
/// are all gone: a game HLAE is slow to start can still come up.
const LINGER: Duration = Duration::from_secs(5);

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
    /// Logged and toasted; the box stays for the user, who is at the game.
    Report,
    /// The game's Steam box (#1598): reported, and the launch ended before
    /// the game's own exit raises the Anniversary engine's `!m_bMounted`
    /// assert box.
    ReportAndEndForSteam,
    /// An assert box from the launch's game while Steam isn't ready: the
    /// player closed the Steam box before the watcher read it, and this is
    /// the Anniversary assert of the game's exit (#1627). Reported as the
    /// Steam box, the launch ended, and the box answered Ignore so the exit
    /// finishes, as a capture batch does.
    ReportAsSteamEndAndAnswer,
    /// A box the launch's game raised after it was ended for Steam: answered
    /// Ignore, not reported.
    Answer,
}

/// One launch's error-box watcher: which boxes it has handled, which game is
/// its launch's, and whether a newer launch has taken over. Only the newest
/// watcher acts: a game closed and started again within 5 seconds (#666's
/// "close and start again") kept the first launch's watcher alive beside the
/// new one's, and each box was logged and toasted twice (#726); a capture
/// batch, which watches its own game, takes over too (#1627).
struct ErrorBoxWatch {
    generation: u64,
    handled: Vec<isize>,
    game: LaunchedGame,
    /// The launch's game was ended for want of Steam.
    ended_for_steam: bool,
}

impl ErrorBoxWatch {
    /// `before_launch`: the games running before the launcher started, none
    /// of them the launch's.
    fn start(current: &AtomicU64, before_launch: Vec<GameProcess>) -> Self {
        Self {
            generation: current.fetch_add(1, Ordering::SeqCst) + 1,
            handled: Vec::new(),
            game: LaunchedGame::new(before_launch, None),
            ended_for_steam: false,
        }
    }

    /// False once a newer launch has started.
    fn is_current(&self, current: &AtomicU64) -> bool {
        current.load(Ordering::SeqCst) == self.generation
    }

    /// The launch's game among `games`, while it runs. A process Windows
    /// later gives its pid is not it.
    fn game_in(&mut self, games: &[GameProcess]) -> Option<GameProcess> {
        self.game.find(games)
    }

    /// What to do with `seen`. `steam_ready` is asked only for an assert box
    /// from the launch's game.
    fn decide(&mut self, seen: BoxSeen, steam_ready: impl FnOnce() -> bool) -> BoxAction {
        if self.handled.contains(&seen.window) {
            return BoxAction::Seen;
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
        if seen.assert_box && !steam_ready() {
            self.ended_for_steam = true;
            return BoxAction::ReportAsSteamEndAndAnswer;
        }
        BoxAction::Report
    }
}

/// Retires every launch's error-box watcher: `current` moves past them all.
fn retire_all(current: &AtomicU64) {
    current.fetch_add(1, Ordering::SeqCst);
}

/// Called as a capture batch starts: the batch watches its own game, and a
/// watcher left from an earlier Launch Game or preview must not act on the
/// same game beside it (a batch can run in that game, #725) (#1627).
pub(crate) fn retire_error_box_watchers() {
    retire_all(&CURRENT_ERROR_BOX_WATCH);
}

/// Whether a watcher is done: its launcher and injectors are gone and its
/// game hasn't been seen for `LINGER`.
fn watch_is_over(launcher_side_running: bool, game_last_seen: Duration) -> bool {
    !launcher_side_running && game_last_seen > LINGER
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

/// Ends a launch whose game exits for want of Steam (#1598): the HLAE
/// launcher and its injectors, then that game alone, `game_pid`, never
/// another `hl.exe`.
fn end_launch(
    launcher: &mut native::sys::launcher::Launcher,
    launcher_running: bool,
    launcher_pids: &[u32],
    game_pid: u32,
) {
    let launcher_pid = launcher.id();
    if launcher_running {
        launcher.kill();
    }
    for &pid in launcher_pids.iter().filter(|&&pid| pid != launcher_pid) {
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

/// After a preview or Launch Game: reports any error box the launch's game,
/// the HLAE launcher or its injector shows as an `external_error` event, each
/// box once. Report only, unlike a batch: the user is at the game, so the box
/// stays for them to close. The one exception is a game without Steam
/// (#1598, #1627): it exits once its Steam box is closed anyway, and on the
/// Anniversary engine that exit raises a second, "Assertion failed" box, so
/// the game is ended at once and any box its exit still raises is answered
/// Ignore. Stops once the launcher has exited and the launch's game has been
/// gone for 5 seconds, or when a newer launch takes over.
///
/// `before_launch` is read before the launcher starts
/// (`native::sys::process::games`).
pub(crate) fn watch_for_error_dialogs(
    app: tauri::AppHandle,
    mut launcher: native::sys::launcher::Launcher,
    before_launch: Vec<GameProcess>,
) -> LaunchWatch {
    let mut watch = ErrorBoxWatch::start(&CURRENT_ERROR_BOX_WATCH, before_launch);
    let outcome = LaunchWatch::default();
    let told = outcome.clone();
    std::thread::spawn(move || {
        let launcher_pid = launcher.id();
        let mut launcher_running = true;
        let mut game_last_seen = Instant::now();
        let mut sys = native::sys::process::snapshot();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            if !watch.is_current(&CURRENT_ERROR_BOX_WATCH) {
                break;
            }
            native::sys::process::refresh(&mut sys);
            if launcher_running && !matches!(launcher.exit_status(&sys), Ok(None)) {
                launcher_running = false;
            }
            let game_pid = watch
                .game_in(&native::sys::process::games_in(&sys))
                .map(|g| g.pid);
            let mut launcher_pids = native::sys::process::injector_pids_in(&sys, launcher_pid);
            if launcher_running {
                launcher_pids.push(launcher_pid);
            }
            if game_pid.is_some() {
                game_last_seen = Instant::now();
            }
            let game_pids: Vec<u32> = game_pid.into_iter().collect();
            for dialog in native::sys::dialogs::error_dialogs(&game_pids, &launcher_pids) {
                let steam_ready =
                    || native::sys::steam::state() == native::sys::steam::SteamState::Ready;
                match watch.decide(BoxSeen::of(&dialog, game_pid), steam_ready) {
                    BoxAction::Seen => {}
                    BoxAction::Report => report(&app, &told, &dialog, dialog.summary()),
                    BoxAction::ReportAndEndForSteam => {
                        report(&app, &told, &dialog, dialog.summary());
                        end_launch(&mut launcher, launcher_running, &launcher_pids, dialog.pid);
                        log_markdown(&crate::messages::game_process::ended_game_after_steam_box(
                            dialog.pid,
                        ));
                    }
                    BoxAction::ReportAsSteamEndAndAnswer => {
                        let summary = native::sys::dialogs::STEAM_AUTH_FAILURE_SUMMARY.to_string();
                        report(&app, &told, &dialog, summary);
                        end_launch(&mut launcher, launcher_running, &launcher_pids, dialog.pid);
                        log_markdown(
                            &crate::messages::game_process::answered_assert_without_steam(
                                dialog.pid,
                            ),
                        );
                        native::sys::dialogs::dismiss(&dialog);
                    }
                    BoxAction::Answer => {
                        log_markdown(&crate::messages::game_process::answered_box_after_steam(
                            dialog.full_text(),
                        ));
                        native::sys::dialogs::dismiss(&dialog);
                    }
                }
            }
            if watch_is_over(
                launcher_running || !launcher_pids.is_empty(),
                game_last_seen.elapsed(),
            ) {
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

    const OURS: GameProcess = GameProcess {
        pid: 12,
        started: 200,
    };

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

    fn watch_on(current: &AtomicU64) -> ErrorBoxWatch {
        ErrorBoxWatch::start(current, Vec::new())
    }

    /// #726: a game closed and started again within 5 s left the first
    /// launch's watcher running beside the new one's; both saw the new
    /// game's box and it was logged and toasted twice. One box, one report.
    #[test]
    fn a_box_is_reported_once_when_a_relaunch_starts_a_second_watcher() {
        let current = AtomicU64::new(0);
        let mut first_launch = watch_on(&current);
        let mut relaunch = watch_on(&current);
        let new_games_box = game_box(0x1234);
        let mut reports = 0;
        for watch in [&mut first_launch, &mut relaunch] {
            if watch.is_current(&current) && watch.decide(new_games_box, || true) != BoxAction::Seen
            {
                reports += 1;
            }
        }
        assert_eq!(reports, 1);
        assert!(relaunch.is_current(&current));
        assert_eq!(relaunch.decide(new_games_box, || true), BoxAction::Seen);
    }

    /// #1598: the Steam box ends the launch once; the assert the game's exit
    /// still raises is answered, not reported.
    #[test]
    fn the_steam_box_ends_the_launch_and_its_exits_box_is_answered() {
        let current = AtomicU64::new(0);
        let mut watch = watch_on(&current);
        assert_eq!(
            watch.decide(steam_box(1), || panic!("not asked for the Steam box")),
            BoxAction::ReportAndEndForSteam
        );
        assert_eq!(watch.decide(steam_box(1), || true), BoxAction::Seen);
        assert_eq!(watch.decide(assert_box(2), || true), BoxAction::Answer);
    }

    /// #1627 (1): the game ended for its Steam box is kept by pid and start
    /// time. A new game Windows gives the same pid is not the launch's, so
    /// the watcher never reads, let alone answers, its box.
    #[test]
    fn a_new_game_with_the_ended_games_pid_is_not_the_launchs() {
        let theirs = GameProcess {
            pid: 8,
            started: 100,
        };
        let current = AtomicU64::new(0);
        let mut watch = ErrorBoxWatch::start(&current, vec![theirs]);
        assert_eq!(watch.game_in(&[theirs]), None, "a game from before");
        assert_eq!(watch.game_in(&[theirs, OURS]), Some(OURS));
        assert_eq!(
            watch.decide(steam_box(1), || true),
            BoxAction::ReportAndEndForSteam
        );
        let same_pid = GameProcess {
            pid: OURS.pid,
            started: 900,
        };
        assert_eq!(watch.game_in(&[theirs, same_pid]), None);
    }

    /// #1627 (2): a capture batch retires every earlier watcher, so one left
    /// from Launch Game no longer acts on the game the batch runs in.
    #[test]
    fn a_capture_batch_retires_an_earlier_launchs_watcher() {
        let current = AtomicU64::new(0);
        let launch_game = watch_on(&current);
        assert!(launch_game.is_current(&current));
        retire_all(&current);
        assert!(!launch_game.is_current(&current));
    }

    /// #1627 (2): a watcher stops once its own game is gone, whatever game
    /// runs after it, so it can't outlive its game into a later batch's.
    #[test]
    fn a_watcher_is_over_once_its_launch_and_game_are_gone() {
        assert!(!watch_is_over(true, Duration::from_secs(60)), "launcher up");
        assert!(
            !watch_is_over(false, Duration::from_secs(1)),
            "game just seen"
        );
        assert!(watch_is_over(false, LINGER + Duration::from_millis(1)));
    }

    /// #1627 (3): the player closed the Steam box before the watcher's poll
    /// read it. The Anniversary assert of the game's exit is then the first
    /// box from the launch's game, and with Steam not ready it is handled as
    /// the Steam box: reported, the launch ended, the box answered.
    #[test]
    fn an_assert_while_steam_isnt_ready_is_handled_as_the_steam_box() {
        let current = AtomicU64::new(0);
        let mut watch = watch_on(&current);
        assert_eq!(
            watch.decide(assert_box(2), || false),
            BoxAction::ReportAsSteamEndAndAnswer
        );
        assert_eq!(watch.decide(game_box(3), || false), BoxAction::Answer);
    }

    /// With Steam ready an assert box is the game's own, left for the user.
    #[test]
    fn an_assert_with_steam_ready_is_only_reported() {
        let current = AtomicU64::new(0);
        let mut watch = watch_on(&current);
        assert_eq!(watch.decide(assert_box(2), || true), BoxAction::Report);
        assert_eq!(watch.decide(game_box(3), || false), BoxAction::Report);
    }

    /// The launcher's boxes (HLAE's AfxHook error) are reported, never
    /// answered or taken for the game's, even after a Steam end.
    #[test]
    fn a_launcher_box_is_only_reported() {
        let current = AtomicU64::new(0);
        let mut watch = watch_on(&current);
        let launcher_box = BoxSeen {
            from: BoxFrom::Launcher,
            steam_box: true,
            assert_box: true,
            ..game_box(5)
        };
        assert_eq!(
            watch.decide(launcher_box, || panic!("not asked for the launcher")),
            BoxAction::Report
        );
        watch.decide(steam_box(6), || true);
        assert_eq!(
            watch.decide(
                BoxSeen {
                    window: 7,
                    ..launcher_box
                },
                || false
            ),
            BoxAction::Report
        );
    }
}
