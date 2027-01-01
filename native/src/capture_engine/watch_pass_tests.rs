//! `BatchWatch::pass` end to end, over a made-up process list (#1213): what
//! one pass checks, in which order, and which game it ends. No game is
//! started or ended: the list and the kills are [`FakeProcesses`]'. The pids
//! are odd, which Windows never gives a process, so the real error-box check
//! each pass makes can't find a window of theirs.

use super::*;
use crate::capture_engine::StopReason;
use crate::capture_engine::processes::GameProcess;
use crate::capture_engine::stall::FIRST_MARKER_DEADLINE;
use crate::obs::log_tail::parse_marker;
use crate::patch::runtime_batch::ClipLengths;
use crate::sys::cursor_clip::Area;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;

/// What the fake list holds and what was done to it.
#[derive(Default)]
struct Machine {
    games: Vec<GameProcess>,
    refreshes: u32,
    killed: Vec<u32>,
    cursor_released: u32,
    /// Where another program confines the mouse, while a game asked about is
    /// still running.
    others_mouse: Option<Area>,
    /// What each release was told to leave alone.
    left_to_others: Vec<Option<Area>>,
    acceleration_put_back: u32,
}

/// A process list the test sets, shared with the test through `Rc`.
#[derive(Clone, Default)]
struct FakeProcesses(Rc<RefCell<Machine>>);

impl Processes for FakeProcesses {
    fn refresh(&mut self) {
        self.0.borrow_mut().refreshes += 1;
    }
    fn games(&self) -> Vec<GameProcess> {
        self.0.borrow().games.clone()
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
    fn kill_pid(&mut self, pid: u32) {
        let mut m = self.0.borrow_mut();
        m.killed.push(pid);
        m.games.retain(|g| g.pid != pid);
    }
    fn mouse_held_by_another(&self, pid: u32) -> Option<Area> {
        let m = self.0.borrow();
        m.games
            .iter()
            .any(|g| g.pid == pid)
            .then_some(m.others_mouse)
            .flatten()
    }
    fn release_cursor(&mut self, others: Option<Area>) -> bool {
        let mut m = self.0.borrow_mut();
        m.cursor_released += 1;
        m.left_to_others.push(others);
        false
    }
    fn put_mouse_acceleration_back(&mut self) {
        self.0.borrow_mut().acceleration_put_back += 1;
    }
}

impl FakeProcesses {
    fn set(&self, games: &[GameProcess]) {
        self.0.borrow_mut().games = games.to_vec();
    }
    fn m(&self) -> std::cell::Ref<'_, Machine> {
        self.0.borrow()
    }
}

/// A game open before the launch: never the batch's.
const THEIRS: GameProcess = GameProcess {
    pid: 5,
    started: 100,
};
/// The batch's own game.
const OURS: GameProcess = GameProcess {
    pid: 7,
    started: 200,
};
/// A game opened after the batch's was found.
const LATER: GameProcess = GameProcess {
    pid: 11,
    started: 300,
};

/// What a `BatchWatch` borrows.
struct Rig {
    tx: mpsc::Sender<EngineEvent>,
    events: mpsc::Receiver<EngineEvent>,
    cancel: AtomicBool,
    stop_cause: crate::capture_engine::StopCause,
    hold: AtomicBool,
    start: BatchStart,
    markers: mpsc::Sender<crate::obs::Marker>,
    marker_rx: mpsc::Receiver<crate::obs::Marker>,
    log_path: std::path::PathBuf,
    done_marker: std::path::PathBuf,
    exit_trigger: std::path::PathBuf,
    no_lengths: ClipLengths,
    _dir: crate::test_support::Scratch,
}

impl Rig {
    fn new(tag: &str) -> Self {
        let (tx, events) = mpsc::channel();
        let (markers, marker_rx) = mpsc::channel();
        let dir = crate::test_support::Scratch::new(tag);
        Self {
            tx,
            events,
            cancel: AtomicBool::new(false),
            stop_cause: crate::capture_engine::StopCause::default(),
            hold: AtomicBool::new(false),
            start: BatchStart::default(),
            markers,
            marker_rx,
            log_path: dir.join("qconsole.log"),
            done_marker: dir.join("DOD_BATCH_DONE"),
            exit_trigger: dir.join("exit_trigger"),
            no_lengths: ClipLengths::new(),
            _dir: dir,
        }
    }

    /// A launched batch, not in an open game, with `THEIRS` running before
    /// the launch and `procs` as its process list.
    fn watch(&self, obs_mode: bool, procs: &FakeProcesses) -> BatchWatch<'_> {
        let mut watch = BatchWatch::new(
            WatchInputs {
                tx: &self.tx,
                cancel_token: &self.cancel,
                stop_cause: &self.stop_cause,
                hold: &self.hold,
                batch_start: &self.start,
                obs_mode,
                hook_runs_batch: false,
                clip_waits: ClipWaits::Planned(&self.no_lengths),
                reuse_game: None,
                marker_rx: &self.marker_rx,
                log_path: &self.log_path,
                log_len_before_launch: 0,
                done_marker: &self.done_marker,
                exit_trigger: &self.exit_trigger,
            },
            None,
            None,
            BatchGame::new(vec![THEIRS], None),
            None,
            crate::sys::foreground_lock::ForegroundLock::none(),
            Instant::now(),
        );
        watch.procs = Box::new(procs.clone());
        watch
    }
}

/// The process list is re-read once per `PROCESS_CHECK_EVERY`, not on every
/// pass: OBS mode passes every 16 ms (M8 of the #1210 review).
#[test]
fn the_process_list_is_re_read_only_once_its_interval_passed() {
    let rig = Rig::new("watch_pass_reread");
    let procs = FakeProcesses::default();
    procs.set(&[THEIRS, OURS]);
    let mut watch = rig.watch(true, &procs);
    assert!(watch.pass().is_continue());
    assert!(watch.pass().is_continue());
    assert_eq!(procs.m().refreshes, 1, "the second pass came too soon");
    watch.last_process_check = Some(Instant::now() - PROCESS_CHECK_EVERY);
    assert!(watch.pass().is_continue());
    assert_eq!(procs.m().refreshes, 2);
}

/// A direct-to-video batch whose game has been up past
/// `FIRST_MARKER_DEADLINE` with no marker at all ends, says the demo never
/// started, and closes its own game (#1214).
#[test]
fn a_direct_batch_whose_demo_never_starts_ends_with_a_message() {
    let rig = Rig::new("watch_pass_never_started");
    std::fs::write(&rig.log_path, b"the game's startup lines").unwrap();
    let procs = FakeProcesses::default();
    procs.set(&[THEIRS, OURS]);
    let mut watch = rig.watch(false, &procs);
    watch.hl_first_seen = Some(Instant::now() - FIRST_MARKER_DEADLINE + Duration::from_secs(5));
    assert!(watch.pass().is_continue(), "not yet past the deadline");
    watch.hl_first_seen = Some(Instant::now() - FIRST_MARKER_DEADLINE - Duration::from_secs(1));
    assert!(watch.pass().is_break());
    let reason = watch.failure_reason.clone().unwrap_or_default();
    assert!(reason.starts_with("the demo never started"), "{reason}");
    assert_eq!(procs.m().killed, [OURS.pid]);
    assert!(!watch.game_closed);
}

/// A marker, or a console log the game never wrote (so no marker could
/// reach Studio from it), keeps a direct-to-video batch going (#1214).
#[test]
fn a_direct_batch_with_a_marker_or_no_console_log_is_not_ended() {
    let rig = Rig::new("watch_pass_started");
    std::fs::write(&rig.log_path, b"the game's startup lines").unwrap();
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let long_ago = Instant::now() - FIRST_MARKER_DEADLINE * 2;
    let mut watch = rig.watch(false, &procs);
    watch.hl_first_seen = Some(long_ago);
    rig.markers
        .send(parse_marker("[dod-studio] DEMO_START 1 1 1").unwrap())
        .unwrap();
    assert!(watch.pass().is_continue());

    std::fs::remove_file(&rig.log_path).unwrap();
    let mut silent = rig.watch(false, &procs);
    silent.hl_first_seen = Some(long_ago);
    assert!(silent.pass().is_continue());
    assert!(procs.m().killed.is_empty());
}

/// A stalled batch in an open game it borrowed (#725) leaves that game open,
/// as Cancel does: it isn't the batch's to close (#1214).
#[test]
fn a_stalled_batch_in_a_borrowed_game_leaves_it_open() {
    let rig = Rig::new("watch_pass_stall_borrowed");
    std::fs::write(&rig.log_path, b"the game's startup lines").unwrap();
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = rig.watch(false, &procs);
    watch.io.reuse_game = Some(OURS.pid);
    watch.game = BatchGame::new(Vec::new(), Some(OURS.pid));
    watch.hl_first_seen = Some(Instant::now() - FIRST_MARKER_DEADLINE - Duration::from_secs(1));
    assert!(watch.pass().is_break());
    let reason = watch.failure_reason.clone().unwrap_or_default();
    assert!(reason.starts_with("the demo never started"), "{reason}");
    assert!(procs.m().killed.is_empty(), "the borrowed game was closed");
    assert_eq!(procs.m().games, [OURS]);
}

/// The game's echo of a console line, as the marker the batch reads.
fn echoed(line: &str) -> crate::obs::Marker {
    parse_marker(line).expect("a tagged line")
}

/// A batch in a game that was already open, which waits on that game's echo
/// (#2121). The game has no pipe, so the start itself is never sent.
fn waiting_on_echo<'a>(rig: &'a Rig, procs: &FakeProcesses) -> BatchWatch<'a> {
    let mut watch = rig.watch(false, procs);
    watch.io.reuse_game = Some(OURS.pid);
    watch.game = BatchGame::new(Vec::new(), Some(OURS.pid));
    watch.handoff = Some(GameHandoff::after_echo(
        vec!["disconnect".into()],
        vec!["ds_capture_batch start".into()],
    ));
    watch
}

/// Whether `watch`'s start still waits on the open game's echo.
fn still_waits(watch: &BatchWatch) -> bool {
    watch
        .handoff
        .as_ref()
        .is_some_and(GameHandoff::waits_on_echo)
}

/// The marker the events pipe brings for `line`.
fn piped(line: &str) -> crate::obs::Marker {
    crate::obs::Marker {
        via_pipe: true,
        ..echoed(line)
    }
}

/// #725: a game that froze during a Cancel sums up the cancelled clip only
/// after that batch's Studio has gone, and the hook sends it to the next
/// reader. The next batch leaves it out, with all else that came before its
/// own echo, so its clip 2, recorded whole, isn't failed by the old one's
/// summary; what comes after the echo is the batch's.
#[test]
fn an_earlier_batchs_clip_summary_is_not_this_batchs() {
    let rig = Rig::new("watch_pass_earlier_batch");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = waiting_on_echo(&rig, &procs);
    let own = watch
        .handoff
        .as_ref()
        .map(GameHandoff::echo_line_for_tests)
        .unwrap();
    for line in [
        "[dod-studio] CLIP_SUMMARY\tclip=2\tdemo=1/1\tdemo_clip=2/3\tstart=60.000\t\
         frames=510\tmarkers=AUDIO_SYNC,START_RECORD",
        "[dod-studio] STOP_RECORD - Tick 900",
        own.as_str(),
        "[dod-studio] DEMO_START 1 1 3",
        "[dod-studio] CLIP_SUMMARY\tclip=2\tdemo=1/1\tdemo_clip=2/3\tstart=60.000\t\
         stop=121.500\tframes=1846\tmarkers=AUDIO_SYNC,START_RECORD,STOP_RECORD",
    ] {
        rig.markers.send(piped(line)).unwrap();
    }
    assert!(watch.pass().is_continue());
    assert!(matches!(
        rig.events.try_recv(),
        Ok(EngineEvent::DemoLoading(1, 1, 3))
    ));
    match rig.events.try_recv() {
        Ok(EngineEvent::ClipReported(clip)) => {
            assert_eq!(clip.frames, Some(1846));
            assert!(clip.saw("STOP_RECORD"));
        }
        other => panic!("expected the batch's own clip 2, got {other:?}"),
    }
    assert!(rig.events.try_recv().is_err());
}

/// The start of `watch`'s batch went `ago`.
fn start_sent(watch: &mut BatchWatch, ago: Duration) {
    watch
        .handoff
        .as_mut()
        .expect("a batch in an open game")
        .sent_for_tests(ago);
}

/// Each source of `watch`'s open game still holding brought its first line
/// after the start `ago`.
fn first_lines_came(watch: &mut BatchWatch, ago: Duration) {
    watch
        .handoff
        .as_mut()
        .expect("a batch in an open game")
        .first_lines_for_tests(ago);
}

/// #2402's review, finding 1 (a): an open game that never echoes still gets
/// its batch after the settle (#2121), and the batch runs: once the grace
/// after the first line it brought is over, what the game sent goes on,
/// held lines first, without a new marker to bring them, and BATCH_COMPLETE
/// ends the batch.
#[test]
fn an_open_game_that_never_echoes_still_runs_its_batch() {
    let rig = Rig::new("watch_pass_never_echoed");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = waiting_on_echo(&rig, &procs);
    watch.start_time = Instant::now() - Duration::from_secs(20);
    start_sent(&mut watch, Duration::ZERO);
    rig.markers
        .send(piped("[dod-studio] DEMO_START 1 1 3"))
        .unwrap();
    assert!(watch.pass().is_continue());
    assert!(rig.events.try_recv().is_err(), "held inside the grace");

    first_lines_came(&mut watch, crate::game_handoff::ECHO_GRACE);
    assert!(watch.pass().is_continue());
    assert!(matches!(
        rig.events.try_recv(),
        Ok(EngineEvent::DemoLoading(1, 1, 3))
    ));
    assert!(watch.clock.last_marker_at.is_some());
    rig.markers
        .send(piped("[dod-studio] BATCH_COMPLETE"))
        .unwrap();
    assert!(watch.pass().is_break());
    assert_eq!(watch.failure_reason, None);
}

/// Finding 1 (b): the log brings the echo and the pipe never does (a
/// review's reader took the pipe's copy): the pipe's markers reach the
/// listener once the grace after the start is over.
#[test]
fn a_pipe_that_lost_the_echo_is_heard_after_the_grace() {
    let rig = Rig::new("watch_pass_pipe_lost_echo");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = waiting_on_echo(&rig, &procs);
    let own = watch
        .handoff
        .as_ref()
        .map(GameHandoff::echo_line_for_tests)
        .unwrap();
    rig.markers.send(echoed(&own)).unwrap();
    assert!(watch.pass().is_continue());
    assert!(!still_waits(&watch));
    start_sent(&mut watch, Duration::ZERO);
    rig.markers
        .send(piped("[dod-studio] DEMO_START 1 1 3"))
        .unwrap();
    assert!(watch.pass().is_continue());
    assert!(rig.events.try_recv().is_err(), "held inside the grace");

    first_lines_came(&mut watch, crate::game_handoff::ECHO_GRACE);
    rig.markers
        .send(piped("[dod-studio] NEXT_CLIP 1 1 1 3"))
        .unwrap();
    assert!(watch.pass().is_continue());
    assert!(matches!(
        rig.events.try_recv(),
        Ok(EngineEvent::DemoLoading(1, 1, 3))
    ));
    assert!(matches!(
        rig.events.try_recv(),
        Ok(EngineEvent::FastForwardToClip(1, 1, 1, 3))
    ));
    assert!(rig.events.try_recv().is_err());
}

/// #2402's re-check, finding 10: the next batch's start goes while the
/// game is still frozen, longer than the grace. When it runs again, its
/// queue brings the cancelled batch's summary, then this batch's echo and
/// own lines: the old summary is left out and the batch's clip 2 reaches
/// the listener as its own.
#[test]
fn a_game_frozen_past_the_start_leaves_out_the_cancelled_batchs_summary() {
    let rig = Rig::new("watch_pass_frozen_past_start");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = waiting_on_echo(&rig, &procs);
    watch.start_time = Instant::now() - Duration::from_secs(20);
    let own = watch
        .handoff
        .as_ref()
        .map(GameHandoff::echo_line_for_tests)
        .unwrap();
    start_sent(&mut watch, 2 * crate::game_handoff::ECHO_GRACE);
    assert!(watch.pass().is_continue());
    assert!(rig.events.try_recv().is_err());
    // The thawed queue can come over two passes: the old summary in the
    // first, the echo after it in the next (finding 15 of the second
    // re-check: in one pass a grace counted from the start passes too).
    rig.markers
        .send(piped(
            "[dod-studio] CLIP_SUMMARY\tclip=2\tdemo=1/1\tdemo_clip=2/3\tstart=60.000\t\
             frames=510\tmarkers=AUDIO_SYNC,START_RECORD",
        ))
        .unwrap();
    assert!(watch.pass().is_continue());
    assert!(rig.events.try_recv().is_err(), "the old summary is held");
    for line in [
        own.as_str(),
        "[dod-studio] DEMO_START 1 1 3",
        "[dod-studio] CLIP_SUMMARY\tclip=2\tdemo=1/1\tdemo_clip=2/3\tstart=60.000\t\
         stop=121.500\tframes=1846\tmarkers=AUDIO_SYNC,START_RECORD,STOP_RECORD",
    ] {
        rig.markers.send(piped(line)).unwrap();
    }
    assert!(watch.pass().is_continue());
    assert!(matches!(
        rig.events.try_recv(),
        Ok(EngineEvent::DemoLoading(1, 1, 3))
    ));
    match rig.events.try_recv() {
        Ok(EngineEvent::ClipReported(clip)) => assert_eq!(clip.frames, Some(1846)),
        other => panic!("expected the batch's own clip 2, got {other:?}"),
    }
    assert!(rig.events.try_recv().is_err());
}

/// #2402 with #2390: the hook's word that the game froze comes from its
/// watchdog thread, outside the command order, and only to the live reader.
/// An open game's batch still waiting on its echo passes it on at once,
/// rather than holding it with the earlier batch's lines and dropping it
/// with them when the echo comes.
#[test]
fn a_freeze_before_the_open_games_echo_reaches_the_listener() {
    let rig = Rig::new("watch_pass_freeze_before_echo");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = waiting_on_echo(&rig, &procs);
    let own = watch
        .handoff
        .as_ref()
        .map(GameHandoff::echo_line_for_tests)
        .unwrap();
    rig.markers
        .send(piped("[dod-studio] GAME_FROZEN\t20.0"))
        .unwrap();
    rig.markers.send(piped(&own)).unwrap();
    assert!(watch.pass().is_continue());
    assert!(!still_waits(&watch), "the echo went unseen");
    assert!(matches!(
        rig.events.try_recv(),
        Ok(EngineEvent::GameFreeze(
            crate::capture_engine::GameFreeze::Frozen(_)
        ))
    ));
    assert!(rig.events.try_recv().is_err());
}

/// The freeze lines keep their place among the pass's other lines, which
/// #2406's freeze mark reads to tell which clip a freeze fell in: a clip's
/// start, the game coming back and the clip's end, read in one pass, reach
/// the listener in that order, in a launched game and in an open game past
/// its echo. The freeze line sits between the two, so the test fails if
/// freeze lines go ahead of the pass's other lines or after them (finding
/// 17 of #2402's fourth re-check).
#[test]
fn a_freeze_line_keeps_its_place_among_the_passs_lines() {
    let rig = Rig::new("watch_pass_freeze_order");
    let procs = FakeProcesses::default();
    procs.set(&[THEIRS, OURS]);
    let launched = GameHandoff::with_early(
        vec!["disconnect".into()],
        vec!["ds_capture_batch start".into()],
    );
    let mut open = GameHandoff::after_echo(
        vec!["disconnect".into()],
        vec!["ds_capture_batch start".into()],
    );
    let own = open.echo_line_for_tests();
    let _ = open.sort([piped(&own)]);
    for handoff in [launched, open] {
        let mut watch = rig.watch(false, &procs);
        watch.handoff = Some(handoff);
        for line in [
            "[dod-studio] START_RECORD - Tick 900",
            "[dod-studio] GAME_RESUMED\t40.0",
            "[dod-studio] STOP_RECORD - Tick 1500",
        ] {
            rig.markers.send(piped(line)).unwrap();
        }
        assert!(watch.pass().is_continue());
        assert!(matches!(
            rig.events.try_recv(),
            Ok(EngineEvent::ClipStarted(Some(900)))
        ));
        assert!(matches!(
            rig.events.try_recv(),
            Ok(EngineEvent::GameFreeze(
                crate::capture_engine::GameFreeze::Resumed(_)
            ))
        ));
        assert!(matches!(
            rig.events.try_recv(),
            Ok(EngineEvent::ClipRecorded(Some(1500)))
        ));
        assert!(rig.events.try_recv().is_err());
    }
}

/// Step 17 of #2402's second re-check: a game frozen past the start whose
/// watchdog says so, and then nothing for longer than the grace, doesn't
/// give up: the freeze line is no first line of the pipe's, so its grace
/// never starts, and the thawed queue's old summary is still left out.
#[test]
fn a_freeze_line_while_frozen_past_the_start_starts_no_grace() {
    let rig = Rig::new("watch_pass_frozen_says_so");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = waiting_on_echo(&rig, &procs);
    watch.start_time = Instant::now() - Duration::from_secs(20);
    let own = watch
        .handoff
        .as_ref()
        .map(GameHandoff::echo_line_for_tests)
        .unwrap();
    start_sent(&mut watch, 2 * crate::game_handoff::ECHO_GRACE);
    rig.markers
        .send(piped("[dod-studio] GAME_FROZEN\t20.0"))
        .unwrap();
    assert!(watch.pass().is_continue());
    assert!(matches!(
        rig.events.try_recv(),
        Ok(EngineEvent::GameFreeze(
            crate::capture_engine::GameFreeze::Frozen(_)
        ))
    ));
    // Silence past the grace: a grace started by the freeze line runs out.
    first_lines_came(&mut watch, 2 * crate::game_handoff::ECHO_GRACE);
    assert!(watch.pass().is_continue());
    assert!(rig.events.try_recv().is_err());
    rig.markers
        .send(piped(
            "[dod-studio] CLIP_SUMMARY\tclip=2\tdemo=1/1\tdemo_clip=2/3\tstart=60.000\t\
             frames=510\tmarkers=AUDIO_SYNC,START_RECORD",
        ))
        .unwrap();
    rig.markers.send(piped(&own)).unwrap();
    rig.markers
        .send(piped(
            "[dod-studio] CLIP_SUMMARY\tclip=2\tdemo=1/1\tdemo_clip=2/3\tstart=60.000\t\
             stop=121.500\tframes=1846\tmarkers=AUDIO_SYNC,START_RECORD,STOP_RECORD",
        ))
        .unwrap();
    assert!(watch.pass().is_continue());
    match rig.events.try_recv() {
        Ok(EngineEvent::ClipReported(clip)) => assert_eq!(clip.frames, Some(1846)),
        other => panic!("expected the batch's own clip 2, got {other:?}"),
    }
    assert!(rig.events.try_recv().is_err());
}

/// Finding 3: a Cancel while the handoff waits on its echo reads the late
/// markers through the same sort, so an earlier batch's summary in them is
/// left out and the clip this batch finished still reaches the listener.
#[test]
fn the_late_markers_leave_out_an_earlier_batchs_summary() {
    let rig = Rig::new("watch_pass_late_earlier");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = waiting_on_echo(&rig, &procs);
    let own = watch
        .handoff
        .as_ref()
        .map(GameHandoff::echo_line_for_tests)
        .unwrap();
    for line in [
        "[dod-studio] CLIP_SUMMARY\tclip=2\tdemo=1/1\tdemo_clip=2/3\tstart=60.000\t\
         frames=510\tmarkers=AUDIO_SYNC,START_RECORD",
        own.as_str(),
        "[dod-studio] STOP_RECORD - Tick 900",
    ] {
        rig.markers.send(piped(line)).unwrap();
    }
    let session = super::super::send_this_batchs_late_markers(&rig.tx, &mut watch, &rig.marker_rx);
    assert!(session.is_none());
    assert!(matches!(
        rig.events.try_recv(),
        Ok(EngineEvent::ClipRecorded(Some(900)))
    ));
    assert!(rig.events.try_recv().is_err());
}

/// Finding 20 of #2402's fifth re-check: a stop inside a source's grace
/// drops the lines it holds, but the freeze line held behind them is the
/// game's word on this batch, so it still reaches the listener.
#[test]
fn a_stop_sends_a_freeze_line_held_behind_dropped_lines() {
    let rig = Rig::new("watch_pass_late_held_freeze");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = waiting_on_echo(&rig, &procs);
    start_sent(&mut watch, Duration::ZERO);
    for line in [
        "[dod-studio] DEMO_START 1 1 3",
        "[dod-studio] GAME_FROZEN\t20.0",
    ] {
        rig.markers.send(piped(line)).unwrap();
    }
    let session = super::super::send_this_batchs_late_markers(&rig.tx, &mut watch, &rig.marker_rx);
    assert!(session.is_none());
    assert!(matches!(
        rig.events.try_recv(),
        Ok(EngineEvent::GameFreeze(
            crate::capture_engine::GameFreeze::Frozen(_)
        ))
    ));
    assert!(rig.events.try_recv().is_err(), "DEMO_START was dropped");
    let handoff = watch.handoff.as_ref().unwrap();
    assert_eq!(handoff.still_held(), 1);
}

/// The open game's echo lets the start go and is no marker of the batch's: it
/// leaves the marker clock alone, and the marker after it still counts
/// (#2121).
#[test]
fn the_open_games_echo_is_dropped_and_the_next_marker_kept() {
    let rig = Rig::new("watch_pass_echo");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = waiting_on_echo(&rig, &procs);
    let own = watch
        .handoff
        .as_ref()
        .map(GameHandoff::echo_line_for_tests)
        .unwrap();
    rig.markers.send(echoed(&own)).unwrap();
    assert!(watch.pass().is_continue());
    assert!(!still_waits(&watch), "the echo went unseen");
    assert_eq!(watch.clock, MarkerClock::default());
    assert!(rig.events.try_recv().is_err());

    // The console log's copy of the echo, then the batch's first marker.
    rig.markers.send(echoed(&own)).unwrap();
    rig.markers
        .send(echoed("[dod-studio] DEMO_START 1 2 3"))
        .unwrap();
    assert!(watch.pass().is_continue());
    assert!(watch.clock.last_marker_at.is_some());
    assert!(matches!(
        rig.events.try_recv(),
        Ok(EngineEvent::DemoLoading(1, 2, 3))
    ));
    assert!(rig.events.try_recv().is_err());
}

/// An echo a cancelled batch left unread starts nothing and is not the next
/// batch's first marker, so a demo that never starts still ends the batch
/// (#1214, #2121).
#[test]
fn a_cancelled_batchs_echo_leaves_the_never_started_check_on() {
    let rig = Rig::new("watch_pass_echo_left");
    std::fs::write(&rig.log_path, b"the game's startup lines").unwrap();
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let cancelled = GameHandoff::after_echo(Vec::new(), Vec::new()).echo_line_for_tests();
    let mut watch = waiting_on_echo(&rig, &procs);
    rig.markers.send(echoed(&cancelled)).unwrap();
    assert!(watch.pass().is_continue());
    assert!(still_waits(&watch), "another batch's echo was taken");
    assert_eq!(watch.clock, MarkerClock::default());

    start_sent(&mut watch, FIRST_MARKER_DEADLINE + Duration::from_secs(1));
    assert!(watch.pass().is_break());
    let reason = watch.failure_reason.clone().unwrap_or_default();
    assert!(reason.starts_with("the demo never started"), "{reason}");
}

/// The hook's word that the game froze (#2388), arriving before the batch's
/// first marker (a first demo that loads past the hang threshold), still
/// reaches the listener but is no marker of the batch's: a demo that never
/// starts still ends the batch (#1214).
#[test]
fn a_freeze_before_the_first_marker_leaves_the_never_started_check_on() {
    let rig = Rig::new("watch_pass_freeze_first");
    std::fs::write(&rig.log_path, b"the game's startup lines").unwrap();
    let procs = FakeProcesses::default();
    procs.set(&[THEIRS, OURS]);
    let mut watch = rig.watch(false, &procs);
    rig.markers
        .send(echoed("[dod-studio] GAME_FROZEN\t20.0"))
        .unwrap();
    assert!(watch.pass().is_continue());
    assert_eq!(watch.clock, MarkerClock::default());
    assert!(matches!(
        rig.events.try_recv(),
        Ok(EngineEvent::GameFreeze(
            crate::capture_engine::GameFreeze::Frozen(_)
        ))
    ));

    watch.hl_first_seen = Some(Instant::now() - FIRST_MARKER_DEADLINE - Duration::from_secs(1));
    assert!(watch.pass().is_break());
    let reason = watch.failure_reason.clone().unwrap_or_default();
    assert!(reason.starts_with("the demo never started"), "{reason}");
}

/// In OBS mode a freeze and its end (#2388) leave the stall clock as it
/// was: the 5-minute deadline counts from the batch's last real marker, and
/// the gap to a freeze line doesn't widen it.
#[test]
fn a_freeze_in_obs_mode_leaves_the_stall_clock_alone() {
    let rig = Rig::new("watch_pass_freeze_obs");
    let procs = FakeProcesses::default();
    procs.set(&[THEIRS, OURS]);
    let mut watch = rig.watch(true, &procs);
    rig.markers
        .send(echoed("[dod-studio] DEMO_START 1 1 1"))
        .unwrap();
    assert!(watch.pass().is_continue());
    let before = watch.clock.clone();
    assert!(before.last_marker_at.is_some());

    std::thread::sleep(Duration::from_millis(5));
    rig.markers
        .send(echoed("[dod-studio] GAME_FROZEN\t20.0"))
        .unwrap();
    rig.markers
        .send(echoed("[dod-studio] GAME_RESUMED\t40.0"))
        .unwrap();
    assert!(watch.pass().is_continue());
    assert_eq!(watch.clock, before);
}

/// What the hook says of a batch file it can't use: no demo is named, since
/// it starts none.
const REFUSAL: &str = "[dod-studio] BATCH_PROBLEM\tline 4: the time must be 0 or more";

/// `watch` as a batch the hook runs in a game launched for it, its start
/// sent `ago`.
fn hook_batch_sent<'a>(
    rig: &'a Rig,
    procs: &FakeProcesses,
    obs_mode: bool,
    ago: Duration,
) -> BatchWatch<'a> {
    let mut watch = rig.watch(obs_mode, procs);
    watch.io.hook_runs_batch = true;
    watch.handoff = Some(GameHandoff::with_early(
        vec!["ds_capture_batch away".into()],
        vec!["ds_capture_batch start".into()],
    ));
    start_sent(&mut watch, ago);
    watch
}

/// A batch the hook refuses ends on the pass that reads the refusal, in
/// every mode, as a failure with the hook's words, and closes its game:
/// nothing would ever follow, and the game would sit at its menu.
#[test]
fn a_batch_the_hook_refuses_ends_at_once_with_the_hooks_words() {
    for obs_mode in [false, true] {
        let rig = Rig::new("watch_pass_refused");
        let procs = FakeProcesses::default();
        procs.set(&[THEIRS, OURS]);
        let mut watch = hook_batch_sent(&rig, &procs, obs_mode, Duration::from_secs(1));
        assert!(watch.pass().is_continue());
        rig.markers.send(piped(REFUSAL)).unwrap();
        assert!(watch.pass().is_break(), "OBS mode {obs_mode}: goes on");
        let reason = watch.failure_reason.clone().unwrap_or_default();
        assert!(
            reason.contains("line 4: the time must be 0 or more"),
            "{reason}"
        );
        assert_eq!(procs.m().killed, [OURS.pid]);
        assert!(!watch.game_closed);
        // The failure says it; the page's list of skipped demos doesn't too.
        assert!(rig.events.try_recv().is_err());
    }
}

/// In a game that was already open, the refusal after the echo ends the
/// batch and leaves that game open; one from before the echo is an earlier
/// batch's and ends nothing.
#[test]
fn a_refusal_in_an_open_game_ends_only_its_own_batch() {
    let rig = Rig::new("watch_pass_refused_open");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = waiting_on_echo(&rig, &procs);
    watch.io.hook_runs_batch = true;
    let own = watch
        .handoff
        .as_ref()
        .map(GameHandoff::echo_line_for_tests)
        .unwrap();
    rig.markers.send(piped(REFUSAL)).unwrap();
    rig.markers.send(piped(&own)).unwrap();
    start_sent(&mut watch, Duration::ZERO);
    assert!(watch.pass().is_continue(), "an earlier batch's refusal");
    assert_eq!(watch.clock, MarkerClock::default());

    rig.markers.send(piped(REFUSAL)).unwrap();
    assert!(watch.pass().is_break());
    let reason = watch.failure_reason.clone().unwrap_or_default();
    assert!(reason.contains("line 4: the time must be 0"), "{reason}");
    assert!(procs.m().killed.is_empty(), "the borrowed game was closed");
}

/// An open game that never echoes lets go of what it held as this batch's
/// (#725): a refusal among it that was read before this batch's start went is
/// still an earlier one's, and one read after it is this batch's.
#[test]
fn a_refusal_read_before_the_start_went_ends_nothing() {
    let rig = Rig::new("watch_pass_refused_before_start");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = waiting_on_echo(&rig, &procs);
    watch.io.hook_runs_batch = true;
    rig.markers.send(piped(REFUSAL)).unwrap();
    assert!(watch.pass().is_continue());
    start_sent(&mut watch, Duration::ZERO);
    rig.markers
        .send(piped("[dod-studio] KILLFEED_LAYOUT\teven"))
        .unwrap();
    assert!(watch.pass().is_continue());
    first_lines_came(&mut watch, crate::game_handoff::ECHO_GRACE);
    assert!(watch.pass().is_continue(), "an earlier batch's refusal");
    assert_eq!(watch.clock, MarkerClock::default());

    rig.markers.send(piped(REFUSAL)).unwrap();
    assert!(watch.pass().is_break());
}

/// Once the batch's own markers came it runs, whatever file someone then
/// asks the hook to start from the console: the hook refuses that one and
/// goes on with the batch. A demo it skips ends nothing either.
#[test]
fn a_refusal_or_a_skipped_demo_while_the_batch_runs_ends_nothing() {
    let rig = Rig::new("watch_pass_refused_running");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = hook_batch_sent(&rig, &procs, false, Duration::ZERO);
    rig.markers
        .send(piped(
            "[dod-studio] BATCH_PROBLEM\tdemo 1 of 2 skipped: the demo stopped playing",
        ))
        .unwrap();
    assert!(watch.pass().is_continue());
    assert!(watch.clock.last_marker_at.is_some(), "the batch moves on");
    rig.markers
        .send(piped("[dod-studio] DEMO_START 2 2 1"))
        .unwrap();
    rig.markers.send(piped(REFUSAL)).unwrap();
    assert!(watch.pass().is_continue());
    assert!(watch.pass().is_continue());
    assert_eq!(watch.failure_reason, None);
}

/// A patched batch isn't the hook's to refuse: a refusal in its game is
/// about something else, and leaves the check for a demo that never starts on.
#[test]
fn a_refusal_in_a_patched_batchs_game_ends_nothing() {
    let rig = Rig::new("watch_pass_refused_patched");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = hook_batch_sent(&rig, &procs, false, Duration::ZERO);
    watch.io.hook_runs_batch = false;
    rig.markers.send(piped(REFUSAL)).unwrap();
    assert!(watch.pass().is_continue());
    assert_eq!(watch.clock, MarkerClock::default());
}

/// What the hook says of the demo's data, the kill feed's layout or a review
/// that was open, before the batch's own first marker, is no sign that the
/// batch moves: a demo that never starts still ends it (#1214).
#[test]
fn news_before_the_first_marker_leaves_the_never_started_check_on() {
    for news in [
        "[dod-studio] KILLFEED_LAYOUT\teven",
        "[dod-studio] DEMO_DAMAGED\t\tmessage_too_big",
        "[dod-studio] DEMO_ENTITY_LIMIT\t12.00\tentity_limit\tC:\\x y\\a.dem",
        "[dod-studio] DEMO_FORCED_HLTV\t336.53\tillegible_message\tC:\\x y\\a.dem",
        "[dod-studio] REVIEW_END\tstopped",
        "[dod-studio] REVIEW\tC:/d/a.dem\t4\tyes\t1\t2",
    ] {
        let rig = Rig::new("watch_pass_news_first");
        std::fs::write(&rig.log_path, b"the game's startup lines").unwrap();
        let procs = FakeProcesses::default();
        procs.set(&[THEIRS, OURS]);
        let mut watch = rig.watch(false, &procs);
        rig.markers.send(piped(news)).unwrap();
        assert!(watch.pass().is_continue());
        assert_eq!(watch.clock, MarkerClock::default(), "{news}");
        watch.hl_first_seen = Some(Instant::now() - FIRST_MARKER_DEADLINE - Duration::from_secs(1));
        assert!(watch.pass().is_break(), "{news}");
        let reason = watch.failure_reason.clone().unwrap_or_default();
        assert!(reason.starts_with("the demo never started"), "{reason}");
    }
}

/// A review the batch's early lines stopped says so in the same game: read
/// ahead of the hook's refusal, it doesn't pass for a batch that runs.
#[test]
fn a_reviews_last_word_does_not_hide_the_refusal_after_it() {
    let rig = Rig::new("watch_pass_review_then_refused");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = hook_batch_sent(&rig, &procs, false, Duration::ZERO);
    for line in [
        "[dod-studio] REVIEW_END\tstopped",
        "[dod-studio] REVIEW_REFUSED\tviewdemo",
        REFUSAL,
    ] {
        rig.markers.send(piped(line)).unwrap();
    }
    assert!(watch.pass().is_break());
}

/// The time a game takes to come up is not the demo's: with no marker yet the
/// count starts when the batch was sent to the game, so the hook's own three
/// minutes for a load always run out first. Until it was sent there is
/// nothing to count: the handoff has a limit of its own.
#[test]
fn a_slow_start_and_a_slow_load_are_not_a_demo_that_never_started() {
    for (obs_mode, deadline) in [(false, 240), (true, 300)] {
        let rig = Rig::new("watch_pass_slow_start");
        std::fs::write(&rig.log_path, b"the game's startup lines").unwrap();
        let procs = FakeProcesses::default();
        procs.set(&[THEIRS, OURS]);
        let mut watch = hook_batch_sent(&rig, &procs, obs_mode, Duration::from_secs(170));
        watch.hl_first_seen = Some(Instant::now() - Duration::from_secs(deadline + 1));
        rig.markers
            .send(piped("[dod-studio] KILLFEED_LAYOUT\teven"))
            .unwrap();
        assert!(watch.pass().is_continue(), "OBS mode {obs_mode}: ended");

        start_sent(&mut watch, Duration::from_secs(deadline + 1));
        assert!(watch.pass().is_break(), "OBS mode {obs_mode}: goes on");
        let reason = watch.failure_reason.clone().unwrap_or_default();
        assert!(reason.starts_with("the demo never started"), "{reason}");
    }

    let rig = Rig::new("watch_pass_start_not_sent");
    std::fs::write(&rig.log_path, b"the game's startup lines").unwrap();
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = waiting_on_echo(&rig, &procs);
    watch.hl_first_seen = Some(Instant::now() - FIRST_MARKER_DEADLINE * 2);
    assert!(watch.pass().is_continue(), "ended before the start went");
}

/// OBS mode, a clip planned to record for 7 minutes: the hook echoes nothing
/// until its stop, so the stall check waits the clip out and then its usual
/// 5 minutes. Once the clip has stopped, or for a clip of unknown length,
/// the 5 minutes are all there is.
#[test]
fn a_long_obs_clip_is_not_called_a_stall_while_it_records() {
    let rig = Rig::new("watch_pass_long_clip");
    let procs = FakeProcesses::default();
    procs.set(&[THEIRS, OURS]);
    let lengths = [
        (900, Duration::from_secs(420)),
        (90_000, Duration::from_secs(8)),
    ]
    .into();
    let silent_for = |watch: &mut BatchWatch, secs: u64| {
        watch.clock.last_marker_at = Some(Instant::now() - Duration::from_secs(secs));
    };
    let send = |line: &str| rig.markers.send(piped(line)).unwrap();
    let mut watch = rig.watch(true, &procs);
    watch.io.clip_waits = ClipWaits::Planned(&lengths);
    send("[dod-studio] START_RECORD - Tick 900");
    assert!(watch.pass().is_continue());
    for secs in [715, 301, 419] {
        silent_for(&mut watch, secs);
        assert!(watch.pass().is_continue(), "ended {secs} s into the clip");
    }
    // A Scheduled Command's echo inside the clip leaves the rest of it.
    send("[dod-studio] CUSTOM_CMD1_BEFORE - Tick 950");
    assert!(watch.pass().is_continue());
    silent_for(&mut watch, 418);
    assert!(watch.pass().is_continue());
    // The clip's own silence doesn't widen the deadline after it.
    send("[dod-studio] STOP_RECORD - Tick 43000");
    assert!(watch.pass().is_continue());
    assert!(watch.clock.longest_gap < Duration::from_secs(1));
    silent_for(&mut watch, 301);
    assert!(watch.pass().is_break(), "nothing records any more");

    // Neither does a clip whose demo stopped: the hook skips the demo and
    // sends no STOP_RECORD.
    procs.set(&[THEIRS, OURS]);
    let mut watch = rig.watch(true, &procs);
    watch.io.clip_waits = ClipWaits::Planned(&lengths);
    send("[dod-studio] START_RECORD - Tick 900");
    send("[dod-studio] BATCH_PROBLEM\tdemo 1 of 2 skipped: the demo stopped playing");
    assert!(watch.pass().is_continue());
    silent_for(&mut watch, 301);
    assert!(watch.pass().is_break(), "the skipped demo's clip is over");

    for tick in [900, 90_000, 5] {
        procs.set(&[THEIRS, OURS]);
        let mut watch = rig.watch(true, &procs);
        watch.io.clip_waits = ClipWaits::Planned(&lengths);
        send(&format!("[dod-studio] START_RECORD - Tick {tick}"));
        assert!(watch.pass().is_continue());
        silent_for(&mut watch, 721);
        assert!(watch.pass().is_break(), "tick {tick}: a stall in the clip");
        let reason = watch.failure_reason.clone().unwrap_or_default();
        assert!(
            reason.starts_with("the batch stopped progressing"),
            "{reason}"
        );
    }
}

/// A patched demo that stops before its end never starts the next one, so the
/// batch ends with an error in every capture mode. Outside OBS mode a batch
/// the hook runs goes on to the next demo by itself and is left to it.
#[test]
fn a_patched_demo_that_stops_half_way_ends_the_batch_in_every_mode() {
    let rig = Rig::new("watch_pass_patched_stop");
    // A game whose console log was being written, as every patched batch's.
    std::fs::write(&rig.log_path, b"startup and markers").unwrap();
    for obs_mode in [true, false] {
        let procs = FakeProcesses::default();
        procs.set(&[THEIRS, OURS]);
        let mut watch = rig.watch(obs_mode, &procs);
        rig.markers
            .send(echoed("[dod-studio] BREADCRUMB - Tick 5000"))
            .unwrap();
        assert!(watch.pass().is_continue());
        watch.clock.last_marker_at = Some(Instant::now() - Duration::from_secs(290));
        assert!(watch.pass().is_continue(), "obs {obs_mode}: too soon");
        watch.clock.last_marker_at = Some(Instant::now() - Duration::from_secs(301));
        assert!(watch.pass().is_break(), "obs {obs_mode}");
        let reason = watch.failure_reason.clone().unwrap_or_default();
        assert!(
            reason.starts_with("the batch stopped progressing"),
            "{reason}"
        );
        assert_eq!(procs.m().killed, [OURS.pid]);
    }

    let procs = FakeProcesses::default();
    procs.set(&[THEIRS, OURS]);
    let mut watch = rig.watch(false, &procs);
    watch.io.hook_runs_batch = true;
    watch.clock.last_marker_at = Some(Instant::now() - Duration::from_secs(3600));
    assert!(watch.pass().is_continue(), "the hook's own batch was ended");
}

/// A patched clip that writes a frame every five seconds is left to finish:
/// each breadcrumb gives it as long again. The markers can come over the
/// hook's pipe alone, with no console log written.
#[test]
fn a_slow_patched_clip_is_waited_for() {
    let rig = Rig::new("watch_pass_slow_clip");
    let procs = FakeProcesses::default();
    procs.set(&[THEIRS, OURS]);
    let mut watch = rig.watch(false, &procs);
    // A second of demo time at 300 fps.
    watch.io.clip_waits = ClipWaits::Each(Duration::from_secs(1500));
    for line in [
        "START_RECORD - Tick 900",
        "BREADCRUMB - Tick 950",
        "BREADCRUMB - Tick 1000",
    ] {
        rig.markers
            .send(piped(&format!("[dod-studio] {line}")))
            .unwrap();
        assert!(watch.pass().is_continue(), "{line}");
        watch.clock.last_marker_at = Some(Instant::now() - Duration::from_secs(1500));
        assert!(watch.pass().is_continue(), "ended after {line}");
        watch.clock.longest_gap = Duration::ZERO;
    }
    watch.clock.last_marker_at = Some(Instant::now() - Duration::from_secs(1801));
    assert!(watch.pass().is_break());
}

/// The game says that a patched demo stopped inside a clip: the clip's own
/// wait is over, the ordinary five minutes are not, and the batch's end names
/// the cause. The hook's word stands over the engine's line for the same end.
#[test]
fn a_patched_demo_reported_ended_inside_a_clip_is_not_waited_for() {
    let rig = Rig::new("watch_pass_demo_end");
    let engine = || {
        let line = "Host_EndGame: Demo message > MAX_POSSIBLE_MSG";
        crate::obs::Marker {
            label: line.into(),
            ..echoed("[dod-studio] x")
        }
    };
    let damaged = || piped("[dod-studio] DEMO_DAMAGED\t61.50\tmessage_too_big\ta.dem");
    let forced = || piped("[dod-studio] DEMO_FORCED_HLTV\t336.53\tillegible_message\ta.dem");
    let hour = ClipWaits::Each(Duration::from_secs(3600));
    for (ends, says) in [
        (vec![engine(), forced()], "couldn't read the recording"),
        (vec![damaged()], "a demo is damaged"),
        (vec![engine(), damaged()], "a demo is damaged"),
        (vec![damaged(), engine()], "a demo is damaged"),
        (vec![engine()], "The game said: Host_EndGame: Demo message"),
    ] {
        for obs_mode in [true, false] {
            let procs = FakeProcesses::default();
            procs.set(&[THEIRS, OURS]);
            let mut watch = rig.watch(obs_mode, &procs);
            watch.io.clip_waits = hour;
            let start = piped("[dod-studio] START_RECORD - Tick 900");
            for marker in [vec![start], ends.clone()].concat() {
                rig.markers.send(marker).unwrap();
            }
            assert!(watch.pass().is_continue());
            watch.clock.last_marker_at = Some(Instant::now() - Duration::from_secs(290));
            assert!(watch.pass().is_continue(), "{says}: too soon");
            watch.clock.last_marker_at = Some(Instant::now() - Duration::from_secs(301));
            assert!(watch.pass().is_break(), "{says}: still waited for");
            let reason = watch.failure_reason.clone().unwrap_or_default();
            assert!(reason.contains(says), "{reason}");
        }
    }

    // A demo that plays on after it is waited for again.
    let procs = FakeProcesses::default();
    procs.set(&[THEIRS, OURS]);
    let mut watch = rig.watch(false, &procs);
    watch.io.clip_waits = hour;
    for marker in [
        piped("[dod-studio] START_RECORD - Tick 900"),
        engine(),
        piped("[dod-studio] BREADCRUMB - Tick 950"),
    ] {
        rig.markers.send(marker).unwrap();
    }
    assert!(watch.pass().is_continue());
    assert_eq!(watch.clock.demo_end, None);
    watch.clock.last_marker_at = Some(Instant::now() - Duration::from_secs(3000));
    assert!(watch.pass().is_continue(), "a clip that goes on was ended");

    // The hook's own batch reports damage as a demo loads, and plays on.
    let lengths = [(900, Duration::from_secs(420))].into();
    let mut watch = rig.watch(true, &procs);
    watch.io.hook_runs_batch = true;
    watch.io.clip_waits = ClipWaits::Planned(&lengths);
    for marker in [piped("[dod-studio] START_RECORD - Tick 900"), damaged()] {
        rig.markers.send(marker).unwrap();
    }
    assert!(watch.pass().is_continue());
    watch.clock.last_marker_at = Some(Instant::now() - Duration::from_secs(700));
    assert!(watch.pass().is_continue(), "the hook's clip was cut short");
}

/// The PC slept: the first pass after it says nothing about the game, whether
/// a clip was recording or the first demo still loading.
#[test]
fn the_time_the_pc_slept_does_not_end_the_batch() {
    let rig = Rig::new("watch_pass_slept");
    std::fs::write(&rig.log_path, b"startup and markers").unwrap();
    let ago = |secs| Some(Instant::now() - Duration::from_secs(secs));
    for obs_mode in [true, false] {
        let procs = FakeProcesses::default();
        procs.set(&[THEIRS, OURS]);
        let mut watch = rig.watch(obs_mode, &procs);
        rig.markers
            .send(piped("[dod-studio] BREADCRUMB - Tick 5000"))
            .unwrap();
        assert!(watch.pass().is_continue());
        watch.clock.last_marker_at = ago(3610);
        watch.last_pass = ago(3600).unwrap();
        assert!(
            watch.pass().is_continue(),
            "obs {obs_mode}: ended on waking"
        );
        // Awake again, silence counts as before: 10 s of it came before.
        let quiet = watch.clock.last_marker_at.unwrap().elapsed();
        assert!((9..12).contains(&quiet.as_secs()), "{quiet:?}");
        watch.clock.last_marker_at = ago(301);
        assert!(watch.pass().is_break(), "obs {obs_mode}");

        let mut watch = rig.watch(obs_mode, &procs);
        procs.set(&[THEIRS, OURS]);
        assert!(watch.pass().is_continue());
        watch.hl_first_seen = ago(3700);
        watch.last_pass = ago(3600).unwrap();
        assert!(watch.pass().is_continue(), "obs {obs_mode}: while loading");
        watch.hl_first_seen = ago(3600 + 301);
        assert!(watch.pass().is_break(), "obs {obs_mode}: never started");
    }
}

/// Cancel is checked on every pass, and ends only the batch's own game: the
/// one open before the launch and one opened since are left (M1).
#[test]
fn a_cancel_ends_the_batch_and_only_its_own_game() {
    let rig = Rig::new("watch_pass_cancel");
    let procs = FakeProcesses::default();
    procs.set(&[THEIRS, OURS]);
    let mut watch = rig.watch(false, &procs);
    assert!(watch.pass().is_continue());
    procs.set(&[THEIRS, OURS, LATER]);
    rig.cancel.store(true, Ordering::Relaxed);
    assert!(watch.pass().is_break());
    assert_eq!(procs.m().killed, [OURS.pid]);
    assert_eq!(procs.m().games, [THEIRS, LATER]);
    assert_eq!(procs.m().cursor_released, 0, "games are still open");
    assert_eq!(procs.m().acceleration_put_back, 0, "games are still open");
    assert_eq!(watch.failure_reason, None);
    assert!(!watch.game_closed);
}

/// The killed game can neither free the mouse nor put its acceleration back.
#[test]
fn a_cancel_that_ends_the_only_game_frees_the_mouse_and_its_acceleration() {
    let rig = Rig::new("watch_pass_cancel_mouse");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = rig.watch(false, &procs);
    rig.cancel.store(true, Ordering::Relaxed);
    assert!(watch.pass().is_break());
    assert_eq!(procs.m().left_to_others, [None]);
    assert_eq!(procs.m().acceleration_put_back, 1);
}

/// Another program's game in front keeps the mouse, which is asked while the
/// batch's own game is still there to tell the two apart. The acceleration is
/// put back all the same: the ended game may have set it, and nothing else
/// would before the next sign-in.
#[test]
fn a_cancel_leaves_the_mouse_to_another_program_that_has_it() {
    let rig = Rig::new("watch_pass_cancel_others_mouse");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let theirs = Area {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    procs.0.borrow_mut().others_mouse = Some(theirs);
    let mut watch = rig.watch(false, &procs);
    rig.cancel.store(true, Ordering::Relaxed);
    assert!(watch.pass().is_break());
    assert_eq!(procs.m().killed, [OURS.pid]);
    assert_eq!(procs.m().left_to_others, [Some(theirs)]);
    assert_eq!(procs.m().acceleration_put_back, 1);
}

/// #1685: the engine reads the stop reason once, when it first sees the
/// flag. A reason that lands after that (a room stop that lost to the user's
/// Cancel by a pass) is never read, so the log and the batch's end agree.
#[test]
fn a_reason_set_after_the_cancel_was_seen_is_ignored() {
    let rig = Rig::new("watch_pass_cancel_then_room");
    let procs = FakeProcesses::default();
    procs.set(&[THEIRS, OURS]);
    let mut watch = rig.watch(false, &procs);
    assert!(watch.pass().is_continue());
    rig.cancel.store(true, Ordering::Relaxed);
    assert!(watch.pass().is_break());
    rig.stop_cause.set(StopReason::Room {
        clip: 3,
        why: "late".into(),
    });
    assert_eq!(watch.stop_reason(), None);
}

/// A room stop ends the batch with its reason.
#[test]
fn a_room_stop_is_read_when_the_cancel_is_seen() {
    let rig = Rig::new("watch_pass_room_stop");
    let procs = FakeProcesses::default();
    procs.set(&[THEIRS, OURS]);
    let mut watch = rig.watch(false, &procs);
    let reason = StopReason::Room {
        clip: 3,
        why: "no room".into(),
    };
    rig.stop_cause.set(reason.clone());
    rig.cancel.store(true, Ordering::Relaxed);
    assert!(watch.pass().is_break());
    assert_eq!(watch.stop_reason(), Some(reason));
}

/// The log line names a stop for room, and a Cancel as the user's.
#[test]
fn the_cancel_line_tells_a_room_stop_from_the_users_cancel() {
    let room = StopReason::Room {
        clip: 13,
        why: "x".into(),
    };
    assert_eq!(
        cancel_line(Some(&room), "6 min"),
        "[HLAE] Stopped for lack of room before clip 13 after 6 min"
    );
    assert_eq!(
        cancel_line(None, "6 min"),
        "[HLAE] Cancelled by user after 6 min"
    );
    assert_eq!(
        cancel_line(Some(&StopReason::AfterClip), "6 min"),
        "[HLAE] Stopped after a clip, as asked, after 6 min"
    );
}

/// "Stop after this clip" asks the game to hold only once the clip it names is
/// recording: the hook also holds at the end of a run-up, before that clip.
#[test]
fn a_stop_after_the_clip_asks_for_a_hold_once_that_clip_records() {
    let rig = Rig::new("watch_pass_after_clip");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = rig.watch(false, &procs);
    watch.io.hook_runs_batch = true;
    let says = |watch: &mut BatchWatch<'_>, line: &str| {
        rig.markers.send(parse_marker(line).unwrap()).unwrap();
        assert!(watch.pass().is_continue());
    };
    says(&mut watch, "[dod-studio] DEMO_START 1 1 2");
    says(&mut watch, "[dod-studio] NEXT_CLIP 1 1 1 2");
    rig.stop_cause.ask_after_clip();
    assert!(watch.pass().is_continue());
    assert!(watch.hold_retry_at.is_none(), "no hold on the way to it");
    says(&mut watch, "[dod-studio] START_RECORD - Tick 900");
    // There is no game here to take it, so the send is tried and fails.
    assert!(watch.hold_retry_at.is_some(), "a hold while it records");
}

/// A batch that waits for room is ended where it holds: with a full drive the
/// next clip can be tens of GB more.
#[test]
fn a_stop_asked_while_the_batch_waits_for_room_records_no_other_clip() {
    let rig = Rig::new("watch_pass_stop_while_held");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = rig.watch(false, &procs);
    watch.io.hook_runs_batch = true;
    let says = |watch: &mut BatchWatch<'_>, line: &str| {
        rig.markers.send(parse_marker(line).unwrap()).unwrap();
        assert!(watch.pass().is_continue());
    };
    says(&mut watch, "[dod-studio] START_RECORD - Tick 900");
    says(&mut watch, "[dod-studio] STOP_RECORD - Tick 1900");
    says(&mut watch, "[dod-studio] NEXT_CLIP 1 1 2 2");
    // Render While Capturing's hold is on, and its room opens up as the user
    // presses Stop: the game is not told to go on.
    watch.hold_sent = true;
    rig.hold.store(true, Ordering::Relaxed);
    says(&mut watch, "[dod-studio] BATCH_HELD");
    assert!(rig.stop_cause.ask_after_clip());
    rig.hold.store(false, Ordering::Relaxed);
    assert!(watch.pass().is_continue());
    assert!(watch.hold_sent && watch.hold_retry_at.is_none());
}

/// What the game says of the hold is what a stop goes by. The word to go on
/// that never reached it changes nothing.
#[test]
fn a_stop_knows_a_batch_that_holds_from_one_that_went_on() {
    let rig = Rig::new("watch_pass_held_or_going");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = rig.watch(false, &procs);
    watch.io.hook_runs_batch = true;
    watch.hold_sent = true;
    rig.hold.store(true, Ordering::Relaxed);
    let mut asked_after = |label: &str| {
        rig.stop_cause.clear();
        for line in ["[dod-studio] BATCH_HELD", label] {
            rig.markers.send(parse_marker(line).unwrap()).unwrap();
        }
        assert!(watch.pass().is_continue());
        rig.stop_cause.ask_after_clip()
    };
    assert!(asked_after("[dod-studio] BATCH_HELD"));
    assert!(!asked_after("[dod-studio] BATCH_GOING"));
    rig.stop_cause.clear();
    rig.stop_cause.batch_held(true);
    rig.hold.store(false, Ordering::Relaxed);
    // There is no game here to take it, so the send fails.
    assert!(watch.pass().is_continue());
    assert!(watch.hold_retry_at.is_some());
    assert!(rig.stop_cause.ask_after_clip());
}

/// The hook's word that it holds goes over the events pipe only: without one
/// the batch would hold for good.
#[test]
fn a_hold_nobody_reports_still_ends_the_batch_after_the_clip() {
    let rig = Rig::new("watch_pass_unheard_hold");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = rig.watch(false, &procs);
    let holds = || {
        rig.events
            .try_iter()
            .filter(|e| matches!(e, EngineEvent::Held))
            .count()
    };
    rig.markers
        .send(parse_marker("[dod-studio] START_RECORD - Tick 900").unwrap())
        .unwrap();
    rig.markers
        .send(parse_marker("[dod-studio] STOP_RECORD - Tick 1900").unwrap())
        .unwrap();
    rig.stop_cause.ask_after_clip();
    watch.hold_sent = true;
    assert!(watch.pass().is_continue());
    assert_eq!(holds(), 0, "its own word may still come");
    watch.clip_ended_at = Instant::now().checked_sub(HELD_UNHEARD);
    assert!(watch.pass().is_continue());
    assert!(watch.pass().is_continue());
    assert_eq!(holds(), 1, "said once");
}

/// A stop due on the batch's last clip has nothing to stop. Held there, the
/// batch would never write what says it is done.
#[test]
fn a_complete_batch_is_not_held_for_a_stop() {
    let rig = Rig::new("watch_pass_stop_at_the_end");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = rig.watch(false, &procs);
    let says = |line: &str| rig.markers.send(parse_marker(line).unwrap()).unwrap();
    says("[dod-studio] START_RECORD - Tick 900");
    assert!(watch.pass().is_continue());
    rig.stop_cause.ask_after_clip();
    assert!(rig.stop_cause.after_clip_due());
    says("[dod-studio] STOP_RECORD - Tick 1900");
    says("[dod-studio] BATCH_COMPLETE");
    assert!(watch.pass().is_continue());
    assert!(!rig.stop_cause.after_clip_due());
}

/// A demo that stops while it records sends no `STOP_RECORD`: the next demo's
/// start is what the fallback counts from.
#[test]
fn a_clip_whose_end_never_came_still_has_its_fallback() {
    let rig = Rig::new("watch_pass_stop_without_end");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = rig.watch(false, &procs);
    let says = |line: &str| rig.markers.send(parse_marker(line).unwrap()).unwrap();
    says("[dod-studio] START_RECORD - Tick 900");
    assert!(watch.pass().is_continue());
    rig.stop_cause.ask_after_clip();
    assert!(watch.clip_ended_at.is_none());
    says("[dod-studio] DEMO_START 2 2 1");
    assert!(watch.pass().is_continue());
    assert!(watch.clip_ended_at.is_some());
}

/// A batch that never saw its game (cancelled while HLAE was starting it)
/// ends nothing: every game in the list was open before the launch, so none
/// is the batch's (#1212).
#[test]
fn a_cancel_before_the_game_was_seen_ends_no_game() {
    let rig = Rig::new("watch_pass_cancel_unseen");
    let procs = FakeProcesses::default();
    procs.set(&[THEIRS]);
    let mut watch = rig.watch(false, &procs);
    rig.cancel.store(true, Ordering::Relaxed);
    assert!(watch.pass().is_break());
    assert!(procs.m().killed.is_empty());
    assert_eq!(procs.m().games, [THEIRS]);
    assert_eq!(procs.m().cursor_released, 0, "a game is still open");
}

/// The batch's end is checked before its game going away: an OBS-mode
/// BATCH_COMPLETE with the game already gone is a finished batch, not a
/// closed or crashed game (M2).
#[test]
fn a_complete_batch_whose_game_is_gone_is_finished_not_closed() {
    let rig = Rig::new("watch_pass_complete_order");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = rig.watch(true, &procs);
    watch.start_time = Instant::now() - Duration::from_secs(20);
    assert!(watch.pass().is_continue());
    rig.markers
        .send(parse_marker("[dod-studio] BATCH_COMPLETE").unwrap())
        .unwrap();
    procs.set(&[]);
    watch.last_process_check = None;
    assert!(watch.pass().is_break());
    assert!(!watch.game_closed);
    assert_eq!(watch.failure_reason, None);
    assert!(procs.m().killed.is_empty(), "nothing left to end");
}

/// A finished batch closes its own game by pid and leaves the other one.
#[test]
fn a_finished_batch_closes_only_its_own_game() {
    let rig = Rig::new("watch_pass_complete");
    let procs = FakeProcesses::default();
    procs.set(&[THEIRS, OURS]);
    let mut watch = rig.watch(false, &procs);
    watch.start_time = Instant::now() - Duration::from_secs(20);
    assert!(watch.pass().is_continue());
    std::fs::create_dir_all(&rig.done_marker).unwrap();
    assert!(watch.pass().is_break());
    assert_eq!(procs.m().killed, [OURS.pid]);
    assert_eq!(procs.m().games, [THEIRS]);
    assert!(!watch.game_closed);
}

/// Another game still open doesn't keep the batch's alive: the batch's
/// going away is noticed, and nothing is ended.
#[test]
fn the_batchs_game_going_away_is_noticed_with_another_game_open() {
    let rig = Rig::new("watch_pass_went_away");
    let procs = FakeProcesses::default();
    procs.set(&[THEIRS, OURS]);
    let mut watch = rig.watch(false, &procs);
    assert!(watch.pass().is_continue());
    procs.set(&[THEIRS, LATER]);
    watch.last_process_check = None;
    assert!(watch.pass().is_break());
    assert!(watch.game_closed);
    assert!(watch.failure_reason.is_some());
    assert!(procs.m().killed.is_empty());
}

/// OBS going away for good ends the batch, and a game the player had open
/// (#725) is left open at its menu, as on Cancel: only the batch's own
/// launched game is closed (#1231).
#[test]
fn obs_gone_leaves_a_borrowed_game_open_and_closes_a_launched_one() {
    let rig = Rig::new("watch_pass_obs_gone_borrowed");
    let procs = FakeProcesses::default();
    procs.set(&[OURS]);
    let mut watch = rig.watch(true, &procs);
    watch.io.reuse_game = Some(OURS.pid);
    watch.game = BatchGame::new(Vec::new(), Some(OURS.pid));
    watch.obs_session = Some(crate::obs::ObsSession::lost_for_tests());
    assert!(watch.pass().is_break());
    let reason = watch.failure_reason.clone().unwrap_or_default();
    assert!(reason.contains("lost contact with OBS"), "{reason}");
    assert!(procs.m().killed.is_empty(), "the borrowed game was closed");
    assert_eq!(procs.m().games, [OURS]);
    assert!(!watch.game_closed);

    let rig = Rig::new("watch_pass_obs_gone_launched");
    let procs = FakeProcesses::default();
    procs.set(&[THEIRS, OURS]);
    let mut watch = rig.watch(true, &procs);
    watch.obs_session = Some(crate::obs::ObsSession::lost_for_tests());
    assert!(watch.pass().is_break());
    assert_eq!(procs.m().killed, [OURS.pid]);
    assert_eq!(procs.m().games, [THEIRS]);
}
