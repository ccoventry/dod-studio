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
use tauri::Emitter;

/// How long a watcher goes on once its launcher, the injectors and its game
/// are all gone. A dead process starts nothing, so this only covers the
/// process list lagging a look behind.
const LINGER: Duration = Duration::from_secs(5);

/// How often a watcher looks.
const POLL: Duration = Duration::from_secs(1);

/// How often a watcher looks once its launch has run `SLOW_AFTER` with no
/// game: a failed launch whose HLAE box is left open keeps its watcher until
/// the box is closed, and several of them shouldn't each read every process
/// every second (#1627 review).
const SLOW_POLL: Duration = Duration::from_secs(3);
const SLOW_AFTER: Duration = Duration::from_secs(10);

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
    /// HLAE's question whether to go on waiting for its injection.
    injection_question: bool,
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
            injection_question: dialog.is_injection_question(),
        }
    }
}

/// What the watcher does with a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoxAction {
    /// Already handled: nothing more.
    Seen,
    /// A capture batch runs in this game (#725): the batch's own watch
    /// handles its boxes. Looked at again once the batch lets go of it.
    LeftToBatch,
    /// Logged and toasted; the box stays for the user, who is at the game.
    /// The launch goes on: a game can survive a box, such as `hl.exe`'s own
    /// about OpenGL (#1726), and fails the launch by closing.
    Report,
    /// The same for a box of the launcher's, and the launch is marked failed:
    /// HLAE lets the game go on without a hook DLL and then says so, and such
    /// a game never takes a review.
    ReportAndFail,
    /// HLAE's question whether to go on waiting, while the game is there to
    /// wait for: a `Report` that says the game waits for the answer.
    ReportQuestion,
    /// The game's Steam box (#1598): logged, the launch ended before the
    /// game's own exit raises the Anniversary engine's `!m_bMounted` assert
    /// box, then toasted and the launch marked failed.
    ReportAndEndForSteam,
    /// An assert box from the launch's game in its first seconds while Steam
    /// isn't ready: the player closed the Steam box before the watcher read
    /// it, and this is the Anniversary assert of the game's exit (#1627).
    /// Logged, the launch ended, toasted as the Steam box and the launch
    /// marked failed, and the box answered Ignore so the exit finishes, as a
    /// capture batch does.
    ReportAsSteamEndAndAnswer,
    /// A box the launch's game raised after it was ended for Steam: answered
    /// Ignore, not reported.
    Answer,
}

/// One thing `LiveEnv::act` does for a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Writes the box's text to the activity log.
    LogBox,
    /// Toasts the box as it reads.
    Tell,
    /// The same, and that the game waits until the box is answered.
    TellItWaits,
    /// The same as `Tell`, with the Steam box's summary, whatever the box
    /// reads.
    TellAsSteam,
    /// Marks the launch failed for whoever waits on it.
    FailLaunch,
    /// Ends the launcher, its injectors and the box's game, and waits for
    /// the game to leave the process list.
    EndLaunch,
    /// Logs that the game was ended for its Steam box.
    LogEndedForSteam,
    /// Logs that an assert box of a game without Steam was answered.
    LogAnsweredAssert,
    /// Logs that a box of a game already ended was answered.
    LogAnswered,
    /// Presses Ignore on the box.
    Dismiss,
}

impl BoxAction {
    /// What `LiveEnv::act` does for this action, in order. The box is logged
    /// first, so the log has it however long ending the launch takes. A
    /// launch that ends for want of Steam is ended before it is marked
    /// failed: that re-enables the Review button, and a click then must not
    /// meet the old game still running ("DoD Studio didn't start it", #1624).
    fn steps(self) -> &'static [Step] {
        match self {
            Self::Seen | Self::LeftToBatch => &[],
            Self::Report => &[Step::LogBox, Step::Tell],
            Self::ReportAndFail => &[Step::LogBox, Step::Tell, Step::FailLaunch],
            Self::ReportQuestion => &[Step::LogBox, Step::TellItWaits],
            Self::ReportAndEndForSteam => &[
                Step::LogBox,
                Step::EndLaunch,
                Step::Tell,
                Step::FailLaunch,
                Step::LogEndedForSteam,
            ],
            Self::ReportAsSteamEndAndAnswer => &[
                Step::LogBox,
                Step::EndLaunch,
                Step::TellAsSteam,
                Step::FailLaunch,
                Step::LogAnsweredAssert,
                Step::Dismiss,
            ],
            Self::Answer => &[Step::LogAnswered, Step::Dismiss],
        }
    }
}

/// One launch's error-box watcher: which processes and game are its
/// launch's, which boxes it has handled, and when it is done. Each watcher
/// reads only its own launch's boxes, so two launches close together (#726's
/// "close and start again", or Launch Game then a preview) never report one
/// box twice, and neither loses the other's.
struct ErrorBoxWatch {
    launcher_pid: u32,
    handled: Vec<isize>,
    game: LaunchedGame,
    /// The launcher and every injector it was seen to start: a game whose
    /// parent is one of them is this launch's.
    family: Vec<u32>,
    /// Looks in a row that found the launcher side gone.
    launcher_gone_looks: u32,
    started: Instant,
    /// When the launch's game was first seen.
    game_first_seen: Option<Instant>,
    /// When the launcher side or the launch's game was last seen running.
    last_alive: Instant,
    /// Whether the last look found the launch's game running.
    game_running: bool,
    /// When the launch's game was last seen running.
    game_last_alive: Option<Instant>,
    /// The launch was marked failed because its game closed.
    game_close_noted: bool,
    /// New games with a parent outside the family, already logged.
    strangers_noted: Vec<GameProcess>,
    /// The launch's game was ended for want of Steam.
    ended_for_steam: bool,
}

impl ErrorBoxWatch {
    /// `before_launch`: the games running before the launcher started, none
    /// of them the launch's.
    fn start(launcher_pid: u32, before_launch: Vec<GameProcess>, now: Instant) -> Self {
        Self {
            launcher_pid,
            handled: Vec::new(),
            game: LaunchedGame::new(before_launch, None),
            family: vec![launcher_pid],
            launcher_gone_looks: 0,
            started: now,
            game_first_seen: None,
            last_alive: now,
            game_running: false,
            game_last_alive: None,
            game_close_noted: false,
            strangers_noted: Vec::new(),
            ended_for_steam: false,
        }
    }

    /// Adds the launcher's `injectors` now running to the family, and counts
    /// the looks in a row that found the launcher side gone.
    fn take_in_launcher_side(&mut self, injectors: &[u32], launcher_side_running: bool) {
        for &pid in injectors {
            if !self.family.contains(&pid) {
                self.family.push(pid);
            }
        }
        if launcher_side_running {
            self.launcher_gone_looks = 0;
        } else {
            self.launcher_gone_looks = self.launcher_gone_looks.saturating_add(1);
        }
    }

    /// Whether a game not seen yet can still be taken for the launch's: up
    /// to the first look that finds the launcher side gone (the game it
    /// started may show in that same look). After that a dead process started
    /// nothing, and a process that got one of its pids isn't it.
    fn may_adopt(&self) -> bool {
        self.launcher_gone_looks <= 1
    }

    /// The launch's game among `games`, while it runs: a child of the
    /// family's, from before nothing.
    fn find_game(&mut self, now: Instant, games: &[GameAndParent]) -> Option<u32> {
        let may_adopt = self.game.seen().is_some() || self.may_adopt();
        let started_by_launch: Vec<GameProcess> = games
            .iter()
            .filter(|g| may_adopt && g.parent.is_some_and(|p| self.family.contains(&p)))
            .map(|g| g.game)
            .collect();
        let game = self.game.find(&started_by_launch);
        if game.is_some() {
            self.game_first_seen.get_or_insert(now);
        }
        game.map(|g| g.pid)
    }

    /// New games that appeared while the launch is starting but that the
    /// launch didn't start, each once. Nothing of theirs is handled, and the
    /// log says so, so a launch whose HLAE starts its game some other way
    /// shows why its boxes went unreported (#1627 review).
    fn new_strangers(&mut self, games: &[GameAndParent]) -> Vec<GameAndParent> {
        if self.game.seen().is_some() || !self.may_adopt() {
            return Vec::new();
        }
        let strangers: Vec<GameAndParent> = games
            .iter()
            .filter(|g| {
                !g.parent.is_some_and(|p| self.family.contains(&p))
                    && !self.game.was_running_before(&g.game)
                    && !self.strangers_noted.contains(&g.game)
            })
            .copied()
            .collect();
        self.strangers_noted
            .extend(strangers.iter().map(|g| g.game));
        strangers
    }

    /// Notes that the launch's game or its launcher side ran at `now`.
    fn note_alive(&mut self, now: Instant, game_running: bool, launcher_side_running: bool) {
        self.game_running = game_running;
        if game_running {
            self.game_last_alive = Some(now);
        }
        if game_running || launcher_side_running {
            self.last_alive = now;
        }
    }

    /// The launch's game, the one time it is found to have been gone for
    /// `LINGER`. The launcher can still be up then: HLAE's question left
    /// open keeps it, and with it the watch, going (#1726).
    fn take_closed_game(&mut self, now: Instant) -> Option<u32> {
        let last_alive = self.game_last_alive?;
        let closed = !self.game_close_noted
            && !self.game_running
            && now.saturating_duration_since(last_alive) > LINGER;
        self.game_close_noted |= closed;
        self.game_pid().filter(|_| closed)
    }

    /// True once the launcher side and the launch's game have been gone for
    /// `LINGER`.
    fn is_over(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.last_alive) > LINGER
    }

    /// How long to wait before the next look.
    fn poll_interval(&self, now: Instant) -> Duration {
        if self.game.seen().is_none() && now.saturating_duration_since(self.started) > SLOW_AFTER {
            SLOW_POLL
        } else {
            POLL
        }
    }

    /// The launch's game, once seen, whether or not it still runs.
    fn game_pid(&self) -> Option<u32> {
        self.game.seen().map(|g| g.pid)
    }

    /// Whether deciding on `seen` at `now` needs Steam's state: a new assert
    /// box from the launch's game in its first seconds.
    fn needs_steam(&self, seen: BoxSeen, now: Instant) -> bool {
        seen.from == BoxFrom::Game
            && seen.assert_box
            && !self.ended_for_steam
            && !self.handled.contains(&seen.window)
            && self
                .game_first_seen
                .is_some_and(|first| now.saturating_duration_since(first) <= STEAM_EXIT_WINDOW)
    }

    /// What to do with `seen` at `now`. `batch_game` is the game a running
    /// capture batch is in, read just before. `steam_ready` is Steam's state
    /// when `needs_steam` asked for it.
    fn decide(
        &mut self,
        seen: BoxSeen,
        now: Instant,
        batch_game: Option<u32>,
        steam_ready: Option<bool>,
    ) -> BoxAction {
        if self.handled.contains(&seen.window) {
            return BoxAction::Seen;
        }
        if seen.from == BoxFrom::Game && batch_game.is_some() && batch_game == self.game_pid() {
            return BoxAction::LeftToBatch;
        }
        let steam_exit = self.needs_steam(seen, now) && steam_ready == Some(false);
        self.handled.push(seen.window);
        if seen.from == BoxFrom::Launcher {
            return if seen.injection_question && self.game_running {
                BoxAction::ReportQuestion
            } else {
                BoxAction::ReportAndFail
            };
        }
        if self.ended_for_steam {
            return BoxAction::Answer;
        }
        if seen.steam_box {
            self.ended_for_steam = true;
            return BoxAction::ReportAndEndForSteam;
        }
        if steam_exit {
            self.ended_for_steam = true;
            return BoxAction::ReportAsSteamEndAndAnswer;
        }
        BoxAction::Report
    }
}

/// One look at the processes a watcher follows.
struct Look {
    games: Vec<GameAndParent>,
    /// The launcher's injectors now running.
    injectors: Vec<u32>,
    launcher_running: bool,
}

/// What a watcher reads from and does to the machine, apart from its
/// decisions, so a whole pass can be tested.
trait LaunchEnv {
    fn look(&mut self) -> Look;
    /// The visible error boxes of `game_pids` and `launcher_pids`.
    fn boxes(&self, game_pids: &[u32], launcher_pids: &[u32]) -> Vec<ErrorDialog>;
    /// The game a running capture batch is in.
    fn batch_game(&self) -> Option<u32>;
    fn steam_ready(&self) -> bool;
    fn act(&mut self, dialog: &ErrorDialog, action: BoxAction, launcher_pids: &[u32]);
    /// Marks the launch failed for whoever waits on it.
    fn fail_launch(&mut self);
    fn log(&mut self, line: String);
}

/// One pass of the watcher: look, take in what it found, then decide and act
/// on each box. The launch has failed once its game closes. True once the
/// watch is over.
fn pass(watch: &mut ErrorBoxWatch, env: &mut impl LaunchEnv, now: Instant) -> bool {
    let look = env.look();
    let launcher_side_running = look.launcher_running || !look.injectors.is_empty();
    watch.take_in_launcher_side(&look.injectors, launcher_side_running);
    let game_pid = watch.find_game(now, &look.games);
    for stranger in watch.new_strangers(&look.games) {
        env.log(crate::messages::game_process::game_not_the_launchs(
            stranger.game.pid,
            stranger.parent,
            watch.launcher_pid,
        ));
    }
    watch.note_alive(now, game_pid.is_some(), launcher_side_running);
    let mut launcher_pids = look.injectors;
    if look.launcher_running {
        launcher_pids.push(watch.launcher_pid);
    }
    let game_pids: Vec<u32> = game_pid.into_iter().collect();
    for dialog in env.boxes(&game_pids, &launcher_pids) {
        let seen = BoxSeen::of(&dialog, game_pid);
        // Steam first: reading it takes a while, and the batch's game is
        // read after it, as close to acting as it gets.
        let steam_ready = watch.needs_steam(seen, now).then(|| env.steam_ready());
        let batch_game = env.batch_game();
        let action = watch.decide(seen, now, batch_game, steam_ready);
        env.act(&dialog, action, &launcher_pids);
    }
    if watch.is_over(now) {
        env.fail_launch();
        return true;
    }
    if let Some(pid) = watch.take_closed_game(now) {
        env.log(crate::messages::game_process::launchs_game_closed(pid));
        env.fail_launch();
    }
    false
}

/// What a launch's error-box watcher tells whoever waits on that launch
/// (Review highlights waits for the game's pipe, #1598).
#[derive(Clone, Default)]
pub(crate) struct LaunchWatch {
    failed: Arc<AtomicBool>,
}

impl LaunchWatch {
    /// True once the launch has failed: its game closed or never came, or an
    /// error box that ends it was read, Steam's or HLAE's. A box the game may
    /// survive doesn't fail it (#1726).
    pub(crate) fn failed(&self) -> bool {
        self.failed.load(Ordering::SeqCst)
    }

    fn fail(&self) {
        self.failed.store(true, Ordering::SeqCst);
    }
}

/// The machine as a live watcher sees it.
struct LiveEnv {
    app: tauri::AppHandle,
    told: LaunchWatch,
    launcher: native::sys::launcher::Launcher,
    launcher_running: bool,
    sys: sysinfo::System,
}

impl LiveEnv {
    /// Toasts a box.
    fn tell(&self, summary: String) {
        let _ = self.app.emit("external_error", summary);
    }

    /// Ends a launch whose game exits for want of Steam (#1598): the HLAE
    /// launcher and its injectors, then that game alone, `game_pid`, never
    /// another `hl.exe`.
    fn end_launch(&mut self, launcher_pids: &[u32], game_pid: u32) {
        let launcher_pid = self.launcher.id();
        if self.launcher_running {
            self.launcher.kill();
        }
        for &pid in launcher_pids.iter().filter(|&&pid| pid != launcher_pid) {
            native::sys::process::kill_pid(pid);
        }
        let wait = native::sys::process::KILL_WAIT;
        if !native::sys::process::kill_pid_and_wait(game_pid, wait) {
            log_markdown(&crate::messages::game_process::ended_game_still_running(
                game_pid,
                wait.as_secs(),
            ));
        }
    }
}

impl LaunchEnv for LiveEnv {
    fn look(&mut self) -> Look {
        native::sys::process::refresh(&mut self.sys);
        if self.launcher_running && !matches!(self.launcher.exit_status(&self.sys), Ok(None)) {
            self.launcher_running = false;
        }
        Look {
            games: native::sys::process::games_and_parents_in(&self.sys),
            injectors: native::sys::process::injector_pids_in(&self.sys, self.launcher.id()),
            launcher_running: self.launcher_running,
        }
    }

    fn boxes(&self, game_pids: &[u32], launcher_pids: &[u32]) -> Vec<ErrorDialog> {
        native::sys::dialogs::error_dialogs(game_pids, launcher_pids)
    }

    fn batch_game(&self) -> Option<u32> {
        native::capture_engine::batch_game_pid()
    }

    fn steam_ready(&self) -> bool {
        native::sys::steam::state() == native::sys::steam::SteamState::Ready
    }

    fn act(&mut self, dialog: &ErrorDialog, action: BoxAction, launcher_pids: &[u32]) {
        for step in action.steps() {
            match step {
                Step::LogBox => log_markdown(&crate::messages::game_process::launch_error_box(
                    dialog.pid,
                    dialog.full_text(),
                )),
                Step::Tell => self.tell(dialog.summary()),
                Step::TellItWaits => self.tell(format!(
                    "{} {}",
                    dialog.summary(),
                    native::messages::error_boxes::INJECTION_QUESTION_WAITS
                )),
                Step::TellAsSteam => {
                    self.tell(native::messages::error_boxes::STEAM_AUTH_FAILURE.to_string());
                }
                Step::FailLaunch => self.fail_launch(),
                Step::EndLaunch => self.end_launch(launcher_pids, dialog.pid),
                Step::LogEndedForSteam => log_markdown(
                    &crate::messages::game_process::ended_game_after_steam_box(dialog.pid),
                ),
                Step::LogAnsweredAssert => log_markdown(
                    &crate::messages::game_process::answered_assert_without_steam(dialog.pid),
                ),
                Step::LogAnswered => log_markdown(
                    &crate::messages::game_process::answered_box_after_steam(dialog.full_text()),
                ),
                Step::Dismiss => native::sys::dialogs::dismiss(dialog),
            }
        }
    }

    fn fail_launch(&mut self) {
        self.told.fail();
    }

    fn log(&mut self, line: String) {
        log_markdown(&line);
    }
}

/// After a preview or Launch Game: reports any error box the launch's game,
/// the HLAE launcher or its injector shows as an `external_error` event, each
/// box once. Report only, unlike a batch: the user is at the game, so the box
/// stays for them to close. The one exception is a game without Steam
/// (#1598, #1627): it exits once its Steam box is closed anyway, and on the
/// Anniversary engine that exit raises a second, "Assertion failed" box, so
/// the game is ended at once and any box its exit still raises is answered
/// Ignore. While a capture batch runs in the game, its boxes are the
/// batch's. Stops once the launcher has exited and the launch's game has
/// been gone for 5 seconds.
///
/// `before_launch` is read before the launcher starts
/// (`native::sys::process::games`).
pub(crate) fn watch_for_error_dialogs(
    app: tauri::AppHandle,
    launcher: native::sys::launcher::Launcher,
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
        let mut env = LiveEnv {
            app,
            told,
            launcher,
            launcher_running: true,
            sys: native::sys::process::snapshot(),
        };
        loop {
            std::thread::sleep(watch.poll_interval(Instant::now()));
            if pass(&mut watch, &mut env, Instant::now()) {
                log_markdown(&crate::messages::game_process::error_box_watch_ended(
                    launcher_pid,
                    watch.game_pid(),
                ));
                break;
            }
        }
    });
    outcome
}

#[cfg(test)]
#[path = "launch_error_boxes_tests.rs"]
mod tests;
