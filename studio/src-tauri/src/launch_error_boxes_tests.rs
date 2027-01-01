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
        injection_question: false,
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

/// One look, the launcher running, at `games`.
fn look_at(watch: &mut ErrorBoxWatch, now: Instant, games: &[GameAndParent]) -> Option<u32> {
    watch.take_in_launcher_side(&[], true);
    watch.find_game(now, games)
}

/// A watcher that has seen its game at `t0`.
fn watching(t0: Instant) -> ErrorBoxWatch {
    let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    assert_eq!(look_at(&mut watch, t0, &[ours()]), Some(OURS.pid));
    watch.note_alive(t0, true, true);
    watch
}

/// #726, #1627 (B3): two launches close together. Each watcher reads only
/// the game its own launcher started, so a box is reported once and neither
/// game goes unwatched.
#[test]
fn two_launches_each_watch_their_own_game() {
    let t0 = Instant::now();
    let mut first = ErrorBoxWatch::start(100, Vec::new(), t0);
    let mut second = ErrorBoxWatch::start(200, Vec::new(), t0);
    let first_game = GameAndParent {
        game: OURS,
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
    assert_eq!(look_at(&mut first, t0, &games), Some(12));
    assert_eq!(look_at(&mut second, t0, &games), Some(16));
}

/// Review B1: a game started by hand while the launch is still starting, or
/// while HLAE's own box keeps the watcher going, is never taken for the
/// launch's, so its boxes are never read.
#[test]
fn a_game_started_by_hand_is_never_the_launchs() {
    let t0 = Instant::now();
    let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    assert_eq!(look_at(&mut watch, t0, &[BY_HAND]), None);
    assert_eq!(look_at(&mut watch, t0, &[BY_HAND, ours()]), Some(12));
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
    assert_eq!(look_at(&mut watch, t0, &[via_injector]), None);
    watch.take_in_launcher_side(&[140], true);
    assert_eq!(watch.find_game(t0, &[via_injector]), Some(12));
}

/// Round 2 T4: a game from before the launch, whose start time read as 0
/// then and reads now, is not adopted, even with the launcher as its parent
/// (a launcher pid Windows gave out again).
#[test]
fn a_game_from_before_with_an_unread_start_time_is_not_the_launchs() {
    let t0 = Instant::now();
    let before = GameProcess {
        pid: OURS.pid,
        started: 0,
    };
    let mut watch = ErrorBoxWatch::start(LAUNCHER, vec![before], t0);
    assert_eq!(look_at(&mut watch, t0, &[ours()]), None);
}

/// Round 2 B2: once a look has found the launcher side gone and the next
/// one too, a game not seen yet is no longer adopted: a dead launcher
/// started nothing, and a process that got its pid isn't it. The look that
/// first finds it gone can still adopt the game it started just before.
#[test]
fn a_game_is_adopted_only_while_the_launcher_side_can_have_started_it() {
    let t0 = Instant::now();
    let mut late = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    late.take_in_launcher_side(&[], false);
    assert_eq!(late.find_game(t0, &[ours()]), Some(12), "same look");

    let mut later = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    later.take_in_launcher_side(&[], false);
    assert_eq!(later.find_game(t0, &[]), None);
    later.take_in_launcher_side(&[], false);
    assert_eq!(later.find_game(t0, &[ours()]), None, "a look later");

    // A game already seen stays the launch's.
    let mut seen = watching(t0);
    for _ in 0..3 {
        seen.take_in_launcher_side(&[], false);
    }
    assert_eq!(seen.find_game(t0, &[ours()]), Some(12));
}

/// #1598: the Steam box ends the launch once; the assert the game's exit
/// still raises is answered, not reported.
#[test]
fn the_steam_box_ends_the_launch_and_its_exits_box_is_answered() {
    let t0 = Instant::now();
    let mut watch = watching(t0);
    assert_eq!(
        watch.decide(steam_box(1), t0, None, None),
        BoxAction::ReportAndEndForSteam
    );
    assert_eq!(watch.decide(steam_box(1), t0, None, None), BoxAction::Seen);
    assert_eq!(
        watch.decide(assert_box(2), t0, None, Some(true)),
        BoxAction::Answer
    );
}

/// #1624: marking the launch failed re-enables the Review button; a launch
/// ended for Steam is ended first, so a click never meets the old game still
/// running. The box is in the log before the launch is ended, so a slow
/// `taskkill` can't leave it out, and told before the wait on it ends.
#[test]
fn a_steam_box_is_logged_then_the_launch_ended_then_told_and_failed() {
    let position = |action: BoxAction, step: Step| action.steps().iter().position(|s| *s == step);
    for (action, tell) in [
        (BoxAction::ReportAndEndForSteam, Step::Tell),
        (BoxAction::ReportAsSteamEndAndAnswer, Step::TellAsSteam),
    ] {
        let logged = position(action, Step::LogBox).expect("the box is logged");
        let ended = position(action, Step::EndLaunch).expect("the launch is ended");
        let told = position(action, tell).expect("the box is told");
        let failed = position(action, Step::FailLaunch).expect("the launch has failed");
        assert!(
            logged < ended && ended < told && told < failed,
            "{action:?}: {:?}",
            action.steps()
        );
    }
    // Every other action ends nothing; a plain report logs, then tells.
    assert_eq!(BoxAction::Report.steps(), [Step::LogBox, Step::Tell]);
    let question = BoxAction::ReportQuestion.steps();
    assert_eq!(question, [Step::LogBox, Step::TellItWaits]);
    assert!(
        BoxAction::Answer
            .steps()
            .iter()
            .all(|s| *s != Step::EndLaunch)
    );
    assert!(BoxAction::Seen.steps().is_empty() && BoxAction::LeftToBatch.steps().is_empty());
}

/// #1624: the same order, from a whole pass over a Steam box.
#[test]
fn a_pass_over_a_steam_box_runs_its_steps_in_order() {
    let t0 = Instant::now();
    let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    let mut env = FakeEnv {
        games: vec![ours()],
        launcher_running: true,
        shown: vec![dialog(
            1,
            OURS.pid,
            "Failed to initalize authentication interface",
        )],
        ..Default::default()
    };
    pass(&mut watch, &mut env, t0);
    assert_eq!(env.acted, vec![(1, BoxAction::ReportAndEndForSteam)]);
    assert_eq!(
        env.steps_run,
        vec![vec![
            Step::LogBox,
            Step::EndLaunch,
            Step::Tell,
            Step::FailLaunch,
            Step::LogEndedForSteam
        ]]
    );
}

/// #1627 (1): the game ended for its Steam box is kept by pid and start
/// time. A new game Windows gives the same pid is not the launch's, so the
/// watcher never reads, let alone answers, its box.
#[test]
fn a_new_game_with_the_ended_games_pid_is_not_the_launchs() {
    let t0 = Instant::now();
    let mut watch = watching(t0);
    assert_eq!(
        watch.decide(steam_box(1), t0, None, None),
        BoxAction::ReportAndEndForSteam
    );
    let same_pid = GameAndParent {
        game: GameProcess {
            pid: OURS.pid,
            started: 900,
        },
        parent: Some(LAUNCHER),
    };
    assert_eq!(look_at(&mut watch, t0, &[same_pid]), None);
}

/// #1627 (2), round 1 B4/B5: while a capture batch runs in this game (#725)
/// its boxes are the batch's; the watcher leaves them unhandled and takes
/// them up once the batch lets go. The launcher's boxes are never the
/// batch's.
#[test]
fn a_batch_in_this_game_has_its_boxes() {
    let t0 = Instant::now();
    let mut watch = watching(t0);
    let batch = Some(OURS.pid);
    assert_eq!(
        watch.decide(steam_box(1), t0, batch, None),
        BoxAction::LeftToBatch
    );
    assert_eq!(
        watch.decide(game_box(2), t0, batch, None),
        BoxAction::LeftToBatch
    );
    let launcher_box = BoxSeen {
        from: BoxFrom::Launcher,
        ..game_box(3)
    };
    assert_eq!(
        watch.decide(launcher_box, t0, batch, None),
        BoxAction::ReportAndFail
    );
    assert_eq!(watch.decide(game_box(2), t0, None, None), BoxAction::Report);
}

/// Round 2 B1: a batch in another game (one it launched while this launch
/// started) does not silence this game's boxes.
#[test]
fn a_batch_in_another_game_does_not_have_this_games_boxes() {
    let t0 = Instant::now();
    let mut watch = watching(t0);
    assert_eq!(
        watch.decide(steam_box(1), t0, Some(99), None),
        BoxAction::ReportAndEndForSteam
    );
    let mut unseen = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    let launcher_box = BoxSeen {
        from: BoxFrom::Launcher,
        ..game_box(3)
    };
    assert_eq!(
        unseen.decide(launcher_box, t0, Some(99), None),
        BoxAction::ReportAndFail
    );
}

/// #1627 (2): the watcher stops 5 s after its launcher and its own game are
/// gone, whatever other game runs, so it can't live on into a later batch's
/// or a game started by hand.
#[test]
fn the_watcher_is_over_once_its_launch_and_game_are_gone() {
    let t0 = Instant::now();
    let mut watch = watching(t0);
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    watch.take_in_launcher_side(&[], false);
    assert_eq!(watch.find_game(at(4000), &[ours()]), Some(12));
    watch.note_alive(at(4000), true, false);
    assert_eq!(watch.find_game(at(8000), &[BY_HAND]), None);
    watch.note_alive(at(8000), false, false);
    assert!(!watch.is_over(at(9000)), "own game seen 5 s ago");
    assert!(
        watch.is_over(at(9500)),
        "another game doesn't keep it going"
    );
}

/// The launcher keeps a watcher going with no game yet, and once it has run
/// a while with no game the watcher looks less often.
#[test]
fn a_running_launcher_keeps_the_watcher_going_and_slows_it() {
    let t0 = Instant::now();
    let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    let later = t0 + Duration::from_secs(60);
    watch.note_alive(later, false, true);
    assert!(!watch.is_over(later + Duration::from_secs(1)));
    assert!(watch.is_over(later + LINGER + Duration::from_millis(1)));
    assert_eq!(watch.poll_interval(t0 + Duration::from_secs(5)), POLL);
    assert_eq!(watch.poll_interval(later), SLOW_POLL);
    let with_game = watching(t0);
    assert_eq!(with_game.poll_interval(later), POLL);
}

/// #1627 (3): the player closed the Steam box before the watcher's poll read
/// it. The Anniversary assert of the game's exit is then the first box from
/// the launch's game, and with Steam not ready it is handled as the Steam
/// box: reported, the launch ended, the box answered.
#[test]
fn an_assert_while_steam_isnt_ready_is_handled_as_the_steam_box() {
    let t0 = Instant::now();
    let mut watch = watching(t0);
    let soon = t0 + Duration::from_secs(3);
    assert!(watch.needs_steam(assert_box(2), soon));
    assert_eq!(
        watch.decide(assert_box(2), soon, None, Some(false)),
        BoxAction::ReportAsSteamEndAndAnswer
    );
    assert_eq!(
        watch.decide(game_box(3), soon, None, None),
        BoxAction::Answer
    );
}

/// Round 1 B2: an assert after the game's first seconds is the game's own,
/// left for the user, even if Steam is restarting or signed out then.
#[test]
fn a_late_assert_while_steam_isnt_ready_is_only_reported() {
    let t0 = Instant::now();
    let mut watch = watching(t0);
    let later = t0 + STEAM_EXIT_WINDOW + Duration::from_secs(1);
    assert!(!watch.needs_steam(assert_box(2), later));
    assert_eq!(
        watch.decide(assert_box(2), later, None, Some(false)),
        BoxAction::Report
    );
}

/// Round 2 T1: the 30 s count from the first time the game was seen, not
/// from the latest look.
#[test]
fn the_steam_window_counts_from_the_first_sighting() {
    let t0 = Instant::now();
    let mut watch = watching(t0);
    let later = t0 + Duration::from_secs(40);
    assert_eq!(look_at(&mut watch, later, &[ours()]), Some(12));
    assert!(!watch.needs_steam(assert_box(2), later));
    assert_eq!(
        watch.decide(assert_box(2), later, None, Some(false)),
        BoxAction::Report
    );
}

/// With Steam ready an assert box is the game's own, left for the user.
#[test]
fn an_assert_with_steam_ready_is_only_reported() {
    let t0 = Instant::now();
    let mut watch = watching(t0);
    assert_eq!(
        watch.decide(assert_box(2), t0, None, Some(true)),
        BoxAction::Report
    );
    assert_eq!(watch.decide(game_box(3), t0, None, None), BoxAction::Report);
}

/// The launcher's boxes (HLAE's AfxHook error) are reported and fail the
/// launch, never answered or taken for the game's, even after a Steam end.
#[test]
fn a_launcher_box_is_reported_and_never_answered() {
    let t0 = Instant::now();
    let mut watch = watching(t0);
    let launcher_box = BoxSeen {
        from: BoxFrom::Launcher,
        steam_box: true,
        assert_box: true,
        ..game_box(5)
    };
    assert!(!watch.needs_steam(launcher_box, t0));
    assert_eq!(
        watch.decide(launcher_box, t0, None, None),
        BoxAction::ReportAndFail
    );
    watch.decide(steam_box(6), t0, None, None);
    assert_eq!(
        watch.decide(
            BoxSeen {
                window: 7,
                ..launcher_box
            },
            t0,
            None,
            Some(false)
        ),
        BoxAction::ReportAndFail
    );
}

// ── One whole pass, with the machine faked ──────────────────────────────────

/// A machine for `pass`: what it shows, and what the watcher asked and did.
#[derive(Default)]
struct FakeEnv {
    games: Vec<GameAndParent>,
    injectors: Vec<u32>,
    launcher_running: bool,
    /// The boxes shown, by the pid that owns each.
    shown: Vec<ErrorDialog>,
    /// What `batch_game` answers, one per call, then `None`.
    batch_games: std::cell::RefCell<std::collections::VecDeque<Option<u32>>>,
    steam_ready: bool,
    /// The reads in the order they came, for the read-order test.
    reads: std::cell::RefCell<Vec<&'static str>>,
    asked_for: std::cell::RefCell<Vec<(Vec<u32>, Vec<u32>)>>,
    acted: Vec<(isize, BoxAction)>,
    /// The steps each action stands for, in order (#1624).
    steps_run: Vec<Vec<Step>>,
    /// The launch was marked failed, by a box's steps or by the pass.
    launch_failed: bool,
    logged: Vec<String>,
}

impl LaunchEnv for FakeEnv {
    fn look(&mut self) -> Look {
        Look {
            games: self.games.clone(),
            injectors: self.injectors.clone(),
            launcher_running: self.launcher_running,
        }
    }

    fn boxes(&self, game_pids: &[u32], launcher_pids: &[u32]) -> Vec<ErrorDialog> {
        self.asked_for
            .borrow_mut()
            .push((game_pids.to_vec(), launcher_pids.to_vec()));
        self.shown
            .iter()
            .filter(|d| game_pids.contains(&d.pid) || launcher_pids.contains(&d.pid))
            .cloned()
            .collect()
    }

    fn batch_game(&self) -> Option<u32> {
        self.reads.borrow_mut().push("batch");
        self.batch_games.borrow_mut().pop_front().flatten()
    }

    fn steam_ready(&self) -> bool {
        self.reads.borrow_mut().push("steam");
        self.steam_ready
    }

    fn act(&mut self, dialog: &ErrorDialog, action: BoxAction, _launcher_pids: &[u32]) {
        self.acted.push((dialog.window, action));
        self.steps_run.push(action.steps().to_vec());
        self.launch_failed |= action.steps().contains(&Step::FailLaunch);
    }

    fn fail_launch(&mut self) {
        self.launch_failed = true;
    }

    fn log(&mut self, line: String) {
        self.logged.push(line);
    }
}

fn dialog(window: isize, pid: u32, line: &str) -> ErrorDialog {
    ErrorDialog {
        window,
        pid,
        from_launcher: pid == LAUNCHER,
        title: "Error".to_string(),
        lines: vec![line.to_string()],
    }
}

/// Round 2 T2: a pass asks for the boxes of its own game and launcher only,
/// never another game's.
#[test]
fn a_pass_reads_only_its_own_launchs_boxes() {
    let t0 = Instant::now();
    let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    let mut env = FakeEnv {
        games: vec![BY_HAND, ours()],
        launcher_running: true,
        shown: vec![
            dialog(1, BY_HAND.game.pid, "theirs"),
            dialog(2, OURS.pid, "ours"),
        ],
        ..Default::default()
    };
    assert!(!pass(&mut watch, &mut env, t0));
    assert_eq!(
        env.asked_for.borrow().as_slice(),
        &[(vec![OURS.pid], vec![LAUNCHER])]
    );
    assert_eq!(env.acted, vec![(2, BoxAction::Report)]);
}

/// Round 2 T2: the batch's game is read again for every box, so a batch
/// that takes the game over mid-pass has the next box at once.
#[test]
fn a_pass_reads_the_batchs_game_for_every_box() {
    let t0 = Instant::now();
    let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    let mut env = FakeEnv {
        games: vec![ours()],
        launcher_running: true,
        shown: vec![dialog(1, OURS.pid, "one"), dialog(2, OURS.pid, "two")],
        batch_games: std::cell::RefCell::new([None, Some(OURS.pid)].into()),
        ..Default::default()
    };
    pass(&mut watch, &mut env, t0);
    assert_eq!(
        env.acted,
        vec![(1, BoxAction::Report), (2, BoxAction::LeftToBatch)]
    );
}

/// Round 2 B4: for an early assert box, Steam's state is read before the
/// batch's game, so the batch read is the last thing before acting.
#[test]
fn a_pass_reads_steam_before_the_batchs_game() {
    let t0 = Instant::now();
    let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    let mut env = FakeEnv {
        games: vec![ours()],
        launcher_running: true,
        shown: vec![dialog(
            1,
            OURS.pid,
            "Assertion failed! Expression: !m_bMounted",
        )],
        steam_ready: false,
        ..Default::default()
    };
    pass(&mut watch, &mut env, t0);
    assert_eq!(env.reads.borrow().as_slice(), &["steam", "batch"]);
    assert_eq!(env.acted, vec![(1, BoxAction::ReportAsSteamEndAndAnswer)]);
}

/// Round 2 V1: a new game whose parent isn't the launcher, seen while the
/// launch starts, is logged once with both pids, so a silent watcher shows
/// in the log; a game from before the launch is not.
#[test]
fn a_pass_logs_a_new_game_the_launcher_did_not_start_once() {
    let t0 = Instant::now();
    let from_before = GameAndParent {
        game: GameProcess {
            pid: 40,
            started: 50,
        },
        parent: Some(3),
    };
    let mut watch = ErrorBoxWatch::start(LAUNCHER, vec![from_before.game], t0);
    let mut env = FakeEnv {
        games: vec![from_before, BY_HAND],
        launcher_running: true,
        ..Default::default()
    };
    pass(&mut watch, &mut env, t0);
    pass(&mut watch, &mut env, t0);
    assert_eq!(env.logged.len(), 1, "{:?}", env.logged);
    assert!(env.logged[0].contains("PID 30"), "{}", env.logged[0]);
    assert!(env.logged[0].contains("PID 7"), "{}", env.logged[0]);
}

/// Round 1 test gap: the loop's stop comes from the pass, and another game
/// doesn't keep it going.
#[test]
fn a_pass_ends_the_watch_5_s_after_its_launch_is_gone() {
    let t0 = Instant::now();
    let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    let mut env = FakeEnv {
        games: vec![ours()],
        launcher_running: true,
        ..Default::default()
    };
    assert!(!pass(&mut watch, &mut env, t0));
    env.games = vec![BY_HAND];
    env.launcher_running = false;
    assert!(!pass(&mut watch, &mut env, t0 + Duration::from_secs(5)));
    assert!(pass(&mut watch, &mut env, t0 + Duration::from_secs(6)));
}

/// #1726: a box the game survives (`hl.exe`'s own about OpenGL) is logged and
/// toasted, and whoever waits on the launch goes on waiting: the game opens
/// once the box is answered.
#[test]
fn a_box_the_game_survives_is_told_and_does_not_fail_the_launch() {
    let t0 = Instant::now();
    let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    let mut env = FakeEnv {
        games: vec![ours()],
        launcher_running: true,
        shown: vec![dialog(
            1,
            OURS.pid,
            "The previous attempt to start in OpenGL video mode failed.",
        )],
        ..Default::default()
    };
    pass(&mut watch, &mut env, t0);
    assert_eq!(env.steps_run, vec![vec![Step::LogBox, Step::Tell]]);
    env.shown.clear();
    env.launcher_running = false;
    assert!(!pass(&mut watch, &mut env, t0 + Duration::from_secs(60)));
    assert!(!env.launch_failed);
}

/// #1726: the same with a box that Windows really shows, so reading one off
/// the screen is covered too. The test's own process stands in for the game.
/// The box is on screen for a moment, and the test fails if someone answers
/// it first.
#[cfg(windows)]
#[test]
fn a_real_ok_cancel_box_is_told_and_does_not_fail_the_launch() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDOK, MB_OKCANCEL, MessageBoxW, PostMessageW, WM_COMMAND,
    };
    const TITLE: &str = "Video mode change failure";
    const TEXT: &str = "The previous attempt to start in OpenGL video mode failed.";
    let _alone = lock_recover::lock_or_recover(&crate::test_support::DIALOG_ON_SCREEN);
    let answer = std::thread::spawn(|| {
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (title, text) = (wide(TITLE), wide(TEXT));
        // SAFETY: both strings end in 0 and outlive the call.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_OKCANCEL,
            )
        }
    });
    let pid = std::process::id();
    let on_screen = || {
        native::sys::dialogs::error_dialogs(&[pid], &[])
            .into_iter()
            .find(|d| d.title == TITLE && d.lines.iter().any(|l| l == TEXT))
    };
    let give_up = Instant::now() + Duration::from_secs(20);
    let shown = loop {
        if let Some(shown) = on_screen() {
            break shown;
        }
        assert!(Instant::now() < give_up, "the box never came up");
        std::thread::sleep(Duration::from_millis(50));
    };

    let t0 = Instant::now();
    let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    let mut env = FakeEnv {
        games: vec![GameAndParent {
            game: GameProcess { pid, started: 200 },
            parent: Some(LAUNCHER),
        }],
        launcher_running: true,
        shown: vec![shown.clone()],
        ..Default::default()
    };
    pass(&mut watch, &mut env, t0);
    assert_eq!(env.steps_run, vec![vec![Step::LogBox, Step::Tell]]);
    assert!(!env.launch_failed);

    // SAFETY: posting to a window handle; a stale one just fails.
    let posted = unsafe { PostMessageW(shown.window as _, WM_COMMAND, IDOK as usize, 0) };
    // Without its answer the box, and so the join, would wait for ever.
    assert_ne!(posted, 0, "the answer didn't reach the box");
    assert_eq!(answer.join().expect("the box's thread"), IDOK);
    assert!(on_screen().is_none());
}

/// #1726: a box that did end the game fails the launch once the game is gone.
#[test]
fn a_game_that_closes_after_its_box_fails_the_launch() {
    let t0 = Instant::now();
    let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    let mut env = FakeEnv {
        games: vec![ours()],
        shown: vec![dialog(1, OURS.pid, "Assertion failed!")],
        steam_ready: true,
        ..Default::default()
    };
    assert!(!pass(&mut watch, &mut env, t0));
    assert!(!env.launch_failed);
    env.games.clear();
    assert!(pass(&mut watch, &mut env, t0 + Duration::from_secs(6)));
    assert!(env.launch_failed);
}

/// HLAE's question while the game waits, suspended, to be started.
const INJECTION_QUESTION: &str = "Image injection problem.\nContinue waiting?";

/// #1726: HLAE's question left open keeps the watch going after its game
/// closed. The launch has failed all the same, logged once.
#[test]
fn a_closed_game_fails_the_launch_while_hlaes_question_is_still_up() {
    let t0 = Instant::now();
    let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    let mut env = FakeEnv {
        games: vec![ours()],
        launcher_running: true,
        shown: vec![dialog(1, LAUNCHER, INJECTION_QUESTION)],
        ..Default::default()
    };
    let at = |secs: u64| t0 + Duration::from_secs(secs);
    pass(&mut watch, &mut env, t0);
    assert_eq!(env.acted, vec![(1, BoxAction::ReportQuestion)]);
    assert!(!env.launch_failed, "Yes goes on with the game");
    env.games.clear();
    assert!(!pass(&mut watch, &mut env, at(5)));
    assert!(!env.launch_failed, "the process list can lag a look behind");
    assert!(!pass(&mut watch, &mut env, at(6)));
    assert!(env.launch_failed);
    assert!(!pass(&mut watch, &mut env, at(7)));
    assert_eq!(env.logged.len(), 1, "{:?}", env.logged);
    assert!(env.logged[0].contains("PID 12"), "{}", env.logged[0]);
}

/// #1726's review: HLAE says that it couldn't hook the game after it let the
/// game go on, so the game runs and can never take a review.
#[test]
fn an_hlae_error_fails_the_launch_though_its_game_runs() {
    let t0 = Instant::now();
    let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    let mut env = FakeEnv {
        games: vec![ours()],
        launcher_running: true,
        shown: vec![dialog(1, LAUNCHER, "AfxHook error")],
        ..Default::default()
    };
    pass(&mut watch, &mut env, t0);
    assert_eq!(env.acted, vec![(1, BoxAction::ReportAndFail)]);
    assert!(env.launch_failed);
}

/// #1726: with no game of the launch's there, HLAE's question has nothing to
/// wait for either.
#[test]
fn hlaes_question_with_no_game_fails_the_launch() {
    let t0 = Instant::now();
    let mut watch = ErrorBoxWatch::start(LAUNCHER, Vec::new(), t0);
    let mut env = FakeEnv {
        games: vec![BY_HAND],
        launcher_running: true,
        shown: vec![dialog(1, LAUNCHER, INJECTION_QUESTION)],
        ..Default::default()
    };
    pass(&mut watch, &mut env, t0);
    assert_eq!(env.acted, vec![(1, BoxAction::ReportAndFail)]);
    assert!(env.launch_failed);
}
