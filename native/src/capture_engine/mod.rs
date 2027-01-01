//! Runs one capture batch on its own thread, from the game folder's links
//! to the last event, and reports to Studio's listener over `EngineEvent`s.
//!
//! The stages, in order (`run_batch`), each returning at the first failure:
//! 1. `workspace`: clear what an earlier batch left, link the session and
//!    capture folders, copy the patched demos into `dod/`.
//! 2. `preflight`: the last free-space check.
//! 3. `obs_capture` (OBS mode) and `markers`: connect to OBS, start the
//!    marker readers.
//! 4. `launch`: the game's command line and start lines, the launcher.
//! 5. `watch`: the poll loop, until the batch ends, is cancelled or fails.
//! 6. The teardown here: late markers, OBS's stop, the batch's files, the
//!    last event.

pub mod clip_verdict;
mod game;
mod launch;
mod leftovers;
mod markers;
mod obs_capture;
mod patched_clips;
mod preflight;
mod processes;
mod stall;
mod stop;
mod watch;
mod workspace;

pub use game::batch_game_pid;
/// For the open game's sort, which lets the freeze lines through (#2404).
pub(crate) use markers::is_game_freeze;
/// For OBS mode's take folders, which move past a skipped demo's.
pub(crate) use markers::skipped_demo;
pub use markers::{BatchProblem, ClipSummary, GameFreeze};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, Sender},
};
pub use stop::{StopCause, StopReason};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CaptureJob {
    pub patched_demo_path: std::path::PathBuf,
}

#[derive(Clone, Debug)]
pub enum EngineEvent {
    Starting(usize),
    Launching(String),
    Finished(String),
    Error(String),
    AllCompleted,
    /// Posted when the cancellation token is raised mid-batch.
    /// Signals the GUI to reset the running flag and show a cancelled message.
    Cancelled,
    /// The batch was stopped for a reason of its own, not by the user's
    /// Cancel (#1685): kept apart so the log and toasts say what happened.
    StoppedFor(StopReason),
    /// A demo in the batch has started playing, read from its `DEMO_START`
    /// console marker: (job_idx, total_jobs, clip_count), 1-based job_idx.
    /// Read from the engine console log, which `-condebug` produces on every
    /// launch. See issue #98.
    DemoLoading(u32, u32, u32),
    /// Playback is about to fast-forward towards a specific clip, read from
    /// its `NEXT_CLIP` console marker: (job_idx, total_jobs, clip_idx,
    /// clip_count), all 1-based. Same console-log source as DemoLoading.
    /// See issue #98.
    FastForwardToClip(u32, u32, u32, u32),
    /// OBS mode: the frames OBS is losing, about once a second while a clip
    /// records and once more with its totals when it ends (#172).
    ObsDropRate(crate::obs::ObsDropReport),
    /// A clip's recording started (`START_RECORD`), with the demo tick the
    /// marker names: its block's `record_start_tick` (#861). The listener
    /// finds the block by it, since a skipped demo sends no markers for its
    /// clips and a plain count would fall behind the batch's order.
    ClipStarted(Option<i64>),
    /// A clip's recording stopped (`STOP_RECORD`), with its block's
    /// `record_stop_tick`. The take may still be flushing to disk.
    ClipRecorded(Option<i64>),
    /// The hook's batch stopped at a clip boundary after `hold` (#861).
    Held,
    /// The hook's batch went on after `go`.
    Going,
    /// What the kill feed's layout shows, from the hook (#1339): the
    /// warning to show while `ds_hud_deathmsg layout even` can't draw and
    /// the game's own layout shows, or `None` once nothing is wrong.
    KillfeedLayout(Option<String>),
    /// OBS mode: OBS started recording a clip after the clip's first frame
    /// (#1109), so its take is missing the opening and isn't captured.
    ObsStartedLate(crate::obs::LateStart),
    /// OBS mode: OBS's stop failed at a clip's end and its take, at this
    /// folder, was salvaged (#2066): cut off where OBS's recording ended, so
    /// it isn't captured. Sent before the clip's `ClipRecorded`.
    ObsSalvaged(std::path::PathBuf),
    /// OBS mode: the recording of the clip whose take folder this is did not
    /// start (#2271), so nothing was recorded for it and it isn't captured,
    /// whatever its folder holds. Sent at the clip's trigger, before its
    /// `ClipStarted`.
    ObsNotRecorded(std::path::PathBuf),
    /// OBS mode, a warning to show: as the batch starts, that some of the
    /// user's own sound isn't muted (`obs::own_sound`), and as it ends, that
    /// their OBS setup could not be put back yet (`obs::borrowed`).
    ObsWarning(String),
    /// hl.exe went away by itself mid-batch: closed (quit, ALT+F4, End
    /// Process) or crashed. Sent just before the `Error` that ends the batch,
    /// so the clip it cut short says the game closed.
    GameClosed,
    /// The hook's summary of one clip it recorded (#1221): whether its start
    /// and stop markers came and how many frames it wrote, for judging its
    /// take (#1401, `clip_verdict`).
    ClipReported(ClipSummary),
    /// Before the game starts: demos of the batch that won't play on the
    /// build of their map they were recorded on, and builds that couldn't be
    /// put in place (#1547), one plain line each, for a warning toast.
    MapBuildWarnings(Vec<String>),
    /// The hook's batch skipped a demo, and why (#2025): its clips have no
    /// takes. Also sent, with no demo, when the batch file could not be read.
    BatchProblem(BatchProblem),
    /// The hook saw the game draw no frame for its hang threshold (20 s by
    /// default), or frames come back after such a freeze (#2388). A warning
    /// only: the batch goes on waiting.
    GameFreeze(GameFreeze),
}

/// The hook batch command that asks for `hold` (true) or `go` (false), #861.
pub fn hold_command(hold: bool) -> String {
    format!(
        "{} {}",
        crate::patch::runtime_batch::BATCH_COMMAND,
        if hold { "hold" } else { "go" }
    )
}

/// The `Error` text a batch ends with, around what failed.
fn abort_text(msg: &str) -> String {
    crate::messages::capture_aborted(msg)
}

/// Ends the batch on a failure: the activity log gets `msg`, the listener an
/// `Error`.
fn abort(tx: &Sender<EngineEvent>, msg: &str) {
    crate::log_markdown(msg);
    let _ = tx.send(EngineEvent::Error(abort_text(msg)));
}

/// Everything a batch is given, for its stages to share.
struct Batch {
    jobs: Vec<CaptureJob>,
    hl_path: Arc<PathBuf>,
    tx: Sender<EngineEvent>,
    cancel_token: Arc<AtomicBool>,
    stop_cause: Arc<StopCause>,
    config: crate::patch::PatcherConfig,
    drive_headroom: Vec<crate::patch::DriveHeadroom>,
    obs_take_folders: crate::obs::TakeFolders,
    runtime_batch: Option<crate::patch::runtime_batch::RuntimeBatch>,
    batch_start: Arc<crate::game_handoff::BatchStart>,
    hold: Arc<AtomicBool>,
    map_demos: Vec<PathBuf>,
}

#[expect(
    clippy::too_many_arguments,
    reason = "one-call seam where every argument is independent; a params struct would exist only to satisfy the lint"
)]
pub fn spawn_capture_engine(
    jobs: Vec<CaptureJob>,
    hl_path: Arc<PathBuf>,
    tx: Sender<EngineEvent>,
    cancel_token: Arc<AtomicBool>,
    // Why the cancel flag was raised, when it wasn't the user (#1685).
    stop_cause: Arc<StopCause>,
    config: crate::patch::PatcherConfig,
    // Final per-drive headroom `build_batch_queue` already computed for every
    // drive this batch touches (see `native/src/patch/builder/alloc.rs`) — the
    // pre-launch check re-validates these same numbers instead of
    // re-querying disk space itself for just the primary export dir.
    drive_headroom: Vec<crate::patch::DriveHeadroom>,
    // Each planned block's take folder, by demo and in the order the batch
    // will record them.
    //
    // Only read in `CaptureMode::Obs`, where the engine has to know where a
    // block's output belongs *before* the recording starts, so OBS can be
    // pointed straight at it. In every other mode HLAE decides that from
    // `mirv_movie_filename` and this is empty.
    obs_take_folders: crate::obs::TakeFolders,
    // The hook's batch file (`patch::runtime_batch`), when this batch runs on
    // the original demos from the hook DLL instead of patched copies (#434).
    // `jobs` is then empty: nothing is patched into `dod/`, the game starts on
    // no demo, and the file is handed to it once it takes commands.
    runtime_batch: Option<crate::patch::runtime_batch::RuntimeBatch>,
    // Where the batch's start in the game stands, read by Studio's close
    // prompt (#545). Studio sets it to `Preparing` when the batch starts.
    batch_start: Arc<crate::game_handoff::BatchStart>,
    // Render While Capturing (#861): true asks the hook's batch to stop at the
    // next clip boundary, false lets it go on. Sent over the game's pipe when
    // it changes; a patched batch can't hold, so it is ignored there.
    hold: Arc<AtomicBool>,
    // The demos the batch plays, in order: the builds of their maps that
    // Studio's library holds are put in place before the game starts and
    // removed once it has closed (#1547, `maps::build_plan`).
    map_demos: Vec<PathBuf>,
) {
    let batch = Batch {
        jobs,
        hl_path,
        tx,
        cancel_token,
        stop_cause,
        config,
        drive_headroom,
        obs_take_folders,
        runtime_batch,
        batch_start,
        hold,
        map_demos,
    };
    let tx = batch.tx.clone();
    // Before the thread, so one that can't start leaves no demos either.
    let leftovers = batch
        .hl_path
        .parent()
        .map(|root| {
            leftovers::Leftovers::with_demos_in(&crate::shared::paths::mod_dir(root), &batch.jobs)
        })
        .unwrap_or_default();
    start_engine_thread(
        std::thread::Builder::new().name("capture_engine".into()),
        &tx,
        move || run_batch(batch, leftovers),
    );
}

/// Runs `body` on the batch's own thread. A thread that can't start (out of
/// memory or handles) ends the batch with an `Error` like any other failure,
/// rather than a panic, which aborts Studio in a release build.
fn start_engine_thread(
    builder: std::thread::Builder,
    tx: &Sender<EngineEvent>,
    body: impl FnOnce() + Send + 'static,
) {
    if let Err(e) = builder.spawn(body) {
        abort(tx, &crate::messages::capture_thread_failed(e));
    }
}

/// The batch's stages in order; each returns at the first failure, which it
/// has already reported.
///
/// `leftovers` outlives every local here, so each return before the launch
/// takes the copies, links and readers made so far with it (#1212).
fn run_batch(batch: Batch, mut leftovers: leftovers::Leftovers) {
    let tx = &batch.tx;
    if tx.send(EngineEvent::Starting(batch.jobs.len())).is_err() {
        return;
    }
    let Some(hl_exe_parent) = batch.hl_path.parent() else {
        abort(tx, crate::messages::HL_PATH_NO_PARENT);
        return;
    };
    let dod_dir = crate::shared::paths::mod_dir(hl_exe_parent);

    let Some(mut workspace) = workspace::Workspace::prepare(
        &batch.config,
        batch.runtime_batch.as_ref(),
        hl_exe_parent,
        tx,
        &mut leftovers,
    ) else {
        return;
    };
    if workspace::copy_demos_into_game(
        &batch.jobs,
        &dod_dir,
        batch.config.save_local_patched_copy,
        &batch.cancel_token,
        tx,
        &mut leftovers,
    )
    .is_none()
    {
        return;
    }
    if leftovers.demo_copies().is_empty() && batch.runtime_batch.is_none() {
        let _ = tx.send(EngineEvent::AllCompleted);
        return;
    }
    if tx
        .send(EngineEvent::Launching("Batch Queue".into()))
        .is_err()
    {
        abort(tx, crate::messages::LAUNCHING_EVENT_UNSENT);
        return;
    }
    if let Err(problem) = preflight::check_room(
        &batch.drive_headroom,
        &batch.jobs,
        batch.config.save_local_patched_copy,
        hl_exe_parent,
    ) {
        abort(tx, &problem);
        return;
    }

    let Some(mut feed) = start_marker_feed(&batch, &mut workspace.cleanup, hl_exe_parent) else {
        return;
    };
    leftovers.add_readers(&feed.tail_cancel);
    let start = if runs_in_open_game(&batch) {
        GameStart::OpenGame
    } else {
        GameStart::Fresh(crate::maps::build_plan::GameState::now())
    };
    let map_builds = place_map_builds(&batch.map_demos, hl_exe_parent, start);
    if !map_builds.warnings.is_empty() {
        let _ = tx.send(EngineEvent::MapBuildWarnings(map_builds.warnings));
    }
    let map_builds = map_builds.placement;
    let Some(game) = launch::start_game(&batch, &workspace.export_dir) else {
        map_builds.release_after_game(std::time::Duration::ZERO);
        return;
    };
    // The game is starting or running from here, which keeps the builds in
    // place; the mark that kept them while the launch ran is no longer needed.
    map_builds.game_seen();
    leftovers.launched();

    let drop_poller = feed.drop_poller.take();
    let obs_session = feed.obs_session.take();
    let mut watch = watch::BatchWatch::new(
        watch_inputs(
            &batch,
            &feed,
            game.reuse_game,
            &game.dummy_path,
            &workspace.exit_trigger,
        ),
        obs_session,
        game.child,
        game::BatchGame::new(game.games_before_launch, game.reuse_game),
        game.handoff,
        game.foreground_lock,
        game.foreground_locked_at,
    );
    watch.run();

    stop_markers(tx, &mut watch, &feed, drop_poller);
    let files = workspace::BatchFiles {
        demo_copies: leftovers.demo_copies(),
        dummy_path: &game.dummy_path,
        exit_trigger: &workspace.exit_trigger,
        session_junction: &workspace.session_junction,
        pool_junctions: &workspace.pool_junctions,
    };
    let cancelled = || batch.cancel_token.load(Ordering::Relaxed);
    send_batch_end(
        tx,
        batch_end(watch.failure_reason.take(), cancelled, watch.stop_reason()),
        &files,
    );
    // The game may still be closing, or kept open after the batch: the
    // builds stay until no game runs (`build_placement`).
    map_builds.release_after_game(std::time::Duration::ZERO);
}

/// What the poll loop is given of the batch and its markers.
fn watch_inputs<'a>(
    batch: &'a Batch,
    feed: &'a MarkerFeed,
    reuse_game: Option<u32>,
    done_marker: &'a std::path::Path,
    exit_trigger: &'a std::path::Path,
) -> watch::WatchInputs<'a> {
    watch::WatchInputs {
        tx: &batch.tx,
        cancel_token: &batch.cancel_token,
        stop_cause: &batch.stop_cause,
        hold: &batch.hold,
        batch_start: &batch.batch_start,
        obs_mode: feed.obs_mode,
        hook_runs_batch: batch.runtime_batch.is_some(),
        clip_waits: batch.runtime_batch.as_ref().map_or_else(
            || stall::ClipWaits::Each(patched_clips::clip_wait(&batch.config)),
            |b| stall::ClipWaits::Planned(&b.clip_lengths),
        ),
        reuse_game,
        keep_game_behind: batch.config.keep_game_behind,
        marker_rx: &feed.marker_rx,
        log_path: &feed.log_path,
        log_len_before_launch: feed.log_len_before_launch,
        done_marker,
        exit_trigger,
    }
}

/// Whether the batch runs in the game that is open already (#725).
fn runs_in_open_game(batch: &Batch) -> bool {
    batch
        .runtime_batch
        .as_ref()
        .is_some_and(|b| b.reuse_game.is_some())
}

/// How a batch's game starts, for its map builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GameStart {
    /// Studio starts a game, with other games running or not.
    Fresh(crate::maps::build_plan::GameState),
    /// The batch runs in the game that is open already (#725).
    OpenGame,
}

/// Puts the library builds the batch's `demos` need in place for its game
/// (#1547), with the warnings for the user. Nothing for a batch run in the
/// open game or with a game running: that game keeps the build of each map
/// it has loaded, and a second build of one is a fatal error in it; the
/// warnings then name the demos it won't play on their build.
fn place_map_builds(
    demos: &[PathBuf],
    game_root: &std::path::Path,
    start: GameStart,
) -> crate::maps::build_plan::LaunchOutcome {
    match start {
        GameStart::OpenGame => crate::maps::build_plan::LaunchOutcome {
            placement: crate::maps::build_placement::Placement::none(
                &crate::shared::paths::addon_dir(game_root),
            ),
            warnings: crate::maps::build_plan::open_game_warnings(demos, game_root),
        },
        GameStart::Fresh(games) => {
            crate::maps::build_plan::place_for_launch_when(demos, game_root, games)
        }
    }
}

/// Where a batch's markers come from: the readers' channel and stop flag,
/// the console log they read, and OBS's session when it drives one.
struct MarkerFeed {
    obs_mode: bool,
    obs_session: Option<crate::obs::ObsSession>,
    /// Stops when dropped, so an early return can't leave it polling.
    drop_poller: Option<crate::obs::DropPoller>,
    marker_rx: Receiver<crate::obs::Marker>,
    tail_cancel: Arc<AtomicBool>,
    log_path: PathBuf,
    log_len_before_launch: u64,
}

/// Connects to OBS in OBS mode (before the game starts, see
/// `obs_capture::start`), then starts the marker readers. `None` once a
/// failure has been reported.
fn start_marker_feed(
    batch: &Batch,
    cleanup: &mut workspace::CaptureCleanupGuard,
    hl_exe_parent: &std::path::Path,
) -> Option<MarkerFeed> {
    let tx = &batch.tx;
    let obs_mode = batch.config.capture_mode == crate::patch::CaptureMode::Obs;
    let mut obs_session: Option<crate::obs::ObsSession> = None;
    let mut drop_poller: Option<crate::obs::DropPoller> = None;
    let (marker_tx, marker_rx) = std::sync::mpsc::channel::<crate::obs::Marker>();
    let tail_cancel = Arc::new(AtomicBool::new(false));
    // The log feeds the markers until the game's events pipe
    // connects, then the pipe does (#434); see `MarkerGate`.
    let marker_gate = Arc::new(crate::obs::MarkerGate::default());

    if obs_mode {
        match obs_capture::start(
            &batch.config,
            &batch.obs_take_folders,
            &batch.cancel_token,
            tx,
            cleanup,
        ) {
            Ok((session, poller)) => {
                obs_session = Some(session);
                drop_poller = poller;
            }
            Err(obs_capture::StartFailed::Cancelled) => {
                let _ = tx.send(EngineEvent::Cancelled);
                return None;
            }
            Err(obs_capture::StartFailed::Problem(problem)) => {
                abort(tx, &problem);
                return None;
            }
        }
    }

    let log_path = hl_exe_parent.join("qconsole.log");
    let log_len_before_launch = markers::console_log_len(&log_path);
    let patched = batch.runtime_batch.is_none();
    if let Err(e) =
        markers::start_readers(&log_path, patched, marker_tx, &tail_cancel, &marker_gate)
    {
        abort(tx, &crate::messages::console_log_reader_failed(e));
        return None;
    }
    Some(MarkerFeed {
        obs_mode,
        obs_session,
        drop_poller,
        marker_rx,
        tail_cancel,
        log_path,
        log_len_before_launch,
    })
}

/// Markers the game ran before it closed or was ended, still on their way
/// when the loop stopped reading: a `STOP_RECORD` among them means the clip
/// finished, and must reach the listener before the Cancel or the failure
/// does (#1081). Then OBS stops recording and puts the scene back, before
/// the teardown starts removing junctions, and the readers stop.
fn stop_markers(
    tx: &Sender<EngineEvent>,
    watch: &mut watch::BatchWatch,
    feed: &MarkerFeed,
    drop_poller: Option<crate::obs::DropPoller>,
) {
    let session = send_this_batchs_late_markers(tx, watch, &feed.marker_rx);
    if watch.game_closed {
        let _ = tx.send(EngineEvent::GameClosed);
    }
    if let Some(session) = session {
        obs_capture::finish(session, &feed.marker_rx, &feed.tail_cancel, drop_poller, tx);
    }
    feed.tail_cancel.store(true, Ordering::Relaxed);
}

/// Reads the late markers and sends this batch's ([`send_late_markers`]),
/// leaving out what an open game's earlier batch left (#725). What a source
/// still holds inside its grace is not sent, only counted in the activity
/// log: the batch is over, and that soon after the first line the source
/// brought once the start went it recorded no clip whose end could be in
/// it. The freeze lines held among it are the game's word on this batch,
/// no earlier batch's lines, so they go on last
/// ([`crate::game_handoff::GameHandoff::take_held_freezes`]). Gives back
/// the OBS session.
fn send_this_batchs_late_markers(
    tx: &Sender<EngineEvent>,
    watch: &mut watch::BatchWatch,
    marker_rx: &std::sync::mpsc::Receiver<crate::obs::Marker>,
) -> Option<crate::obs::ObsSession> {
    let late = markers::late_markers(marker_rx, markers::LATE_MARKERS);
    let mut late = watch.leave_out_earlier(late);
    late.extend(watch.take_held_freezes());
    watch.log_held_lines_dropped();
    let mut session = watch.obs_session.take();
    send_late_markers(tx, session.as_mut(), &late);
    session
}

/// Sends each late marker's event, in order. In OBS mode the session is fed
/// each marker first, so a clip whose `STOP_RECORD` came late and whose
/// stop failed reports its salvage before its `ClipRecorded`: Render While
/// Capturing never starts settling a take it doesn't yet know is cut off
/// (#2066).
fn send_late_markers(
    tx: &Sender<EngineEvent>,
    mut session: Option<&mut crate::obs::ObsSession>,
    late: &[crate::obs::Marker],
) {
    for marker in late {
        if let Some(session) = session.as_deref_mut() {
            obs_capture::feed_marker(session, marker, tx);
        }
        if let Some(event) = markers::marker_event(marker) {
            let _ = tx.send(event);
        }
    }
}

/// Removes what the launched batch left and sends its last event: a failure
/// and a cancel also delete the demos copied into `dod/`.
fn send_batch_end(tx: &Sender<EngineEvent>, end: BatchEnd, files: &workspace::BatchFiles) {
    match end {
        BatchEnd::Failed(reason) => {
            abort(tx, &crate::messages::batch_failed_see_log(reason));
            files.remove_with_demo_copies();
        }
        BatchEnd::Cancelled => {
            files.remove_with_demo_copies();
            let _ = tx.send(EngineEvent::Cancelled);
        }
        BatchEnd::Stopped(reason) => {
            files.remove_with_demo_copies();
            let _ = tx.send(EngineEvent::StoppedFor(reason));
        }
        BatchEnd::Finished => {
            files.remove();
            let _ = tx.send(EngineEvent::Finished("Batch Queue".into()));
            let _ = tx.send(EngineEvent::AllCompleted);
        }
    }
}

/// How a launched batch ended, for its last event.
#[derive(Debug, PartialEq)]
enum BatchEnd {
    Failed(String),
    Cancelled,
    /// Stopped by the app for `reason`, not by the user (#1685).
    Stopped(StopReason),
    Finished,
}

/// A failure counts unless the batch was stopped: a stop ends the game, which
/// can look like a failure from out here. A stop with a reason of its own
/// (`stop`) is that, not the user's Cancel.
fn batch_end(
    failure_reason: Option<String>,
    stopped: impl Fn() -> bool,
    stop: Option<StopReason>,
) -> BatchEnd {
    match failure_reason.filter(|_| !stopped()) {
        Some(reason) => BatchEnd::Failed(reason),
        None if stopped() => match stop {
            Some(reason) => BatchEnd::Stopped(reason),
            None => BatchEnd::Cancelled,
        },
        None => BatchEnd::Finished,
    }
}

#[cfg(all(test, windows))]
mod batch_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// An install root whose `dod\maps\dod_x.bsp` is build 1 and whose map
    /// builds hold build 2, and a demo of `dod_x` recorded on build 2.
    fn install_with_old_demo(tag: &str) -> (crate::test_support::Scratch, PathBuf, PathBuf) {
        use crate::maps::build_library::{add_build, library_dir, test_map_bytes};
        let root = crate::test_support::Scratch::new(format_args!("engine_map_builds_{tag}"));
        let maps = crate::shared::paths::mod_dir(&root).join("maps");
        std::fs::create_dir_all(&maps).unwrap();
        std::fs::write(maps.join("dod_x.bsp"), test_map_bytes(1)).unwrap();
        let source = root.join("old.bsp");
        std::fs::write(&source, test_map_bytes(2)).unwrap();
        let added = add_build(&library_dir(&root), "dod_x", &source, &mut |_, _| {}).unwrap();
        let mut header = vec![0u8; crate::patch::DEMO_HEADER_SIZE];
        header[..8].copy_from_slice(b"HLDEMO\0\0");
        header[16..21].copy_from_slice(b"dod_x");
        header[536..540].copy_from_slice(&added.checksum.to_le_bytes());
        let demo = root.join("old.dem");
        std::fs::write(&demo, &header).unwrap();
        let slot = crate::maps::build_placement::slot_path(
            &crate::shared::paths::addon_dir(&root),
            "dod_x",
        );
        (root, demo, slot)
    }

    /// The poll loop hears how long each clip of a batch the hook runs
    /// records, without which a long OBS clip passes for a frozen game, and
    /// how long each clip of a patched batch may go without a word.
    #[test]
    fn the_poll_loop_is_given_the_batchs_clip_lengths() {
        use crate::patch::runtime_batch::RuntimeBatch;
        let text = "demo\ta.dem\n\
            at\t10.000\techo \"[dod-studio] START_RECORD - Tick 900\"\n\
            at\t430.000\techo \"[dod-studio] STOP_RECORD - Tick 42900\"\n";
        let mut batch = Batch {
            jobs: Vec::new(),
            hl_path: Arc::default(),
            tx: std::sync::mpsc::channel().0,
            cancel_token: Arc::default(),
            stop_cause: Arc::default(),
            config: crate::patch::PatcherConfig {
                capture_mode: crate::patch::CaptureMode::DirectToVideo,
                capture_fps: 120,
                ..Default::default()
            },
            drive_headroom: Vec::new(),
            obs_take_folders: crate::obs::TakeFolders::default(),
            runtime_batch: Some(RuntimeBatch::new("batch.txt".into(), text)),
            batch_start: Arc::default(),
            hold: Arc::default(),
            map_demos: Vec::new(),
        };
        let feed = MarkerFeed {
            obs_mode: true,
            obs_session: None,
            drop_poller: None,
            marker_rx: std::sync::mpsc::channel().1,
            tail_cancel: Arc::default(),
            log_path: PathBuf::new(),
            log_len_before_launch: 0,
        };
        let path = std::path::Path::new("");
        let inputs = watch_inputs(&batch, &feed, None, path, path);
        assert!(inputs.hook_runs_batch);
        let secs = std::time::Duration::from_secs;
        assert_eq!(inputs.clip_waits.of(Some(900)), secs(420));
        assert_eq!(inputs.clip_waits.of(Some(901)), secs(0));

        batch.runtime_batch = None;
        let inputs = watch_inputs(&batch, &feed, None, path, path);
        assert!(!inputs.hook_runs_batch);
        // A second of demo time at 120 fps, a frame every five seconds.
        assert_eq!(inputs.clip_waits.of(Some(900)), secs(600));
        assert_eq!(inputs.clip_waits.of(None), secs(600));
    }

    #[test]
    fn a_fresh_batch_game_gets_the_old_build_its_demo_needs() {
        let (root, demo, slot) = install_with_old_demo("fresh");
        let maps = place_map_builds(
            &[demo],
            &root,
            GameStart::Fresh(crate::maps::build_plan::GameState::NoneRunning),
        );
        assert!(maps.warnings.is_empty(), "{:?}", maps.warnings);
        assert!(slot.is_file());
        assert_eq!(maps.placement.release(), 1);
    }

    #[test]
    fn a_batch_in_the_open_game_places_nothing_and_says_which_demo_plays_wrong() {
        let (root, demo, slot) = install_with_old_demo("open");
        let maps = place_map_builds(&[demo], &root, GameStart::OpenGame);
        assert!(maps.placement.is_empty());
        assert!(!slot.exists());
        assert_eq!(
            maps.warnings,
            vec![crate::messages::map_builds::open_game_warning(
                "dod_x",
                &["old.dem".to_string()]
            )]
        );
    }

    #[test]
    fn hold_and_go_use_the_hooks_batch_command() {
        assert_eq!(hold_command(true), "ds_capture_batch hold");
        assert_eq!(hold_command(false), "ds_capture_batch go");
    }

    /// A batch whose thread can't start sends one `Error` and runs nothing.
    /// A stack no machine can reserve makes the spawn fail.
    #[cfg(windows)]
    #[test]
    fn a_thread_that_cant_start_is_reported_not_a_panic() {
        let (tx, rx) = std::sync::mpsc::channel();
        let ran = Arc::new(AtomicBool::new(false));
        let ran_in_thread = Arc::clone(&ran);
        start_engine_thread(
            std::thread::Builder::new().stack_size(usize::MAX / 2),
            &tx,
            move || ran_in_thread.store(true, Ordering::Relaxed),
        );
        drop(tx);
        let events: Vec<_> = rx.iter().collect();
        assert!(
            matches!(
                events.as_slice(),
                [EngineEvent::Error(msg)]
                    if msg.starts_with("Capture Engine Aborted — Could not start the capture thread: ")
            ),
            "{events:?}"
        );
        assert!(!ran.load(Ordering::Relaxed));
    }

    #[test]
    fn a_thread_that_starts_runs_the_batch_and_sends_nothing_itself() {
        let (tx, rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        start_engine_thread(std::thread::Builder::new(), &tx, move || {
            done_tx.send(()).unwrap()
        });
        done_rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the body ran");
        drop(tx);
        assert_eq!(rx.iter().count(), 0);
    }

    #[test]
    fn an_abort_names_what_failed_and_points_at_the_log() {
        assert_eq!(
            abort_text("OBS capture could not start — refused"),
            "Capture Engine Aborted — OBS capture could not start — refused (see View Logs for details)"
        );
    }

    #[test]
    fn a_cancel_outranks_a_failure_and_a_clean_end_finishes() {
        assert_eq!(
            batch_end(Some("hl.exe ended".into()), || false, None),
            BatchEnd::Failed("hl.exe ended".into())
        );
        assert_eq!(
            batch_end(Some("hl.exe ended".into()), || true, None),
            BatchEnd::Cancelled
        );
        assert_eq!(batch_end(None, || true, None), BatchEnd::Cancelled);
        assert_eq!(batch_end(None, || false, None), BatchEnd::Finished);
    }

    #[test]
    fn a_stop_for_room_ends_the_batch_as_that_not_as_a_cancel() {
        let reason = StopReason::Room {
            clip: 13,
            why: "clip 13 needs 1.0 GB more on G:".into(),
        };
        assert_eq!(
            batch_end(None, || true, Some(reason.clone())),
            BatchEnd::Stopped(reason.clone())
        );
        // The cancel flag must be up: a reason left from a batch that
        // finished does not turn its clean end into a stop.
        assert_eq!(batch_end(None, || false, Some(reason)), BatchEnd::Finished);
    }

    /// Review of #2109: a clip whose `STOP_RECORD` came late, after the
    /// batch's loop ended, and whose stop failed reports its salvage before
    /// its `ClipRecorded`, as a clip mid-batch does; the late markers' events
    /// still go out in order without a session.
    #[test]
    fn a_late_stop_marker_reports_its_salvage_before_the_clip_recorded() {
        let root = crate::test_support::Scratch::new("engine_late_salvage");
        let block = root.join("chain_01_b0");
        let dest = block.join("take0000").join("all");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("2026-12-17 05-00-00.mp4"), b"x").unwrap();
        let mut session =
            crate::obs::ObsSession::recording_for_test(&dest, std::time::Instant::now());
        let stop =
            crate::obs::log_tail::parse_marker("[dod-studio] STOP_RECORD - Tick 900").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        send_late_markers(&tx, Some(&mut session), std::slice::from_ref(&stop));
        let events: Vec<String> = rx.try_iter().map(|e| format!("{e:?}")).collect();
        assert_eq!(
            events,
            [
                format!("ObsSalvaged({block:?})"),
                "ClipRecorded(Some(900))".to_string()
            ]
        );

        send_late_markers(&tx, None, std::slice::from_ref(&stop));
        let events: Vec<String> = rx.try_iter().map(|e| format!("{e:?}")).collect();
        assert_eq!(events, ["ClipRecorded(Some(900))"]);
    }

    /// #2271: a clip whose recording did not start (here its take folder
    /// can't be made) is reported at its trigger, ahead of its
    /// `ClipStarted`, so the take check doesn't count it captured.
    #[test]
    fn a_clip_whose_recording_did_not_start_is_reported_not_recorded() {
        let root = crate::test_support::Scratch::new("engine_not_recorded");
        let block = root.join("chain_01_b0");
        std::fs::create_dir_all(&block).unwrap();
        std::fs::write(block.join("take0000"), b"x").unwrap();
        let mut session = crate::obs::ObsSession::planned_for_test(vec![vec![block.clone()]]);
        let parse = |line| crate::obs::log_tail::parse_marker(line).unwrap();
        let markers = [
            parse("[dod-studio] AUDIO_SYNC - Tick 800"),
            parse("[dod-studio] START_RECORD - Tick 900"),
        ];
        let (tx, rx) = std::sync::mpsc::channel();
        send_late_markers(&tx, Some(&mut session), &markers);
        let events: Vec<String> = rx.try_iter().map(|e| format!("{e:?}")).collect();
        assert_eq!(
            events,
            [
                format!("ObsNotRecorded({block:?})"),
                "ClipStarted(Some(900))".to_string()
            ]
        );
    }
}
