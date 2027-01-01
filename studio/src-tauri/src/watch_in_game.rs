//! Watch in Game (#2113), the backend half: plays one highlight in the game
//! as its capture would look, without capturing it, so a look can be tuned
//! without a capture and a render (#2096's spike).
//!
//! The highlight is planned as a one-clip capture batch from the page's
//! capture settings (`build_watch_queue`, the same Initial and Scheduled
//! Commands), its batch file loses the lines that record
//! (`native::patch::watch_batch`), and the hook DLL plays it: in the game that
//! is open when it can take a batch (#725, `open_game_for_batch`), else in one
//! started as Launch Game starts it. The game comes to the front with its
//! sound, and at the clip's end the demo pauses (`watch_batch`'s
//! `pause_at_clip_end`); the demo bar's play button plays on.
//!
//! None of it goes through the capture engine: there is no take, no Last
//! Batch row, no highlight marked, and none of the engine's watchdogs or
//! marker waits run, so a watch can't be taken for a failed capture. What a
//! watch shares with a capture is the game folder's helper cfg and the
//! running flag, which it holds until the game has its batch, so neither
//! writes over the other's files or sends into the other's game.
//!
//! A watch's plan is written like a capture's, so a demo copy made for a
//! hook DLL from before #779 stays beside the game until the next batch's
//! own clean-up of stale copies (`hook_batch.rs`, `remove_stale`).
//!
//! The page hears each step as a `watch_progress` event, from the click to
//! the clip's pre-roll: planning, starting the game or sending to the open
//! one, loading the demo, seeking to the clip, and the pre-roll, read off the
//! batch's own markers on the game's events pipe. The activity log gets the
//! start and the end with the time from the click, and the follow goes on
//! past the pre-roll, quietly, to log the pause at the clip's end.

use lock_recover::lock_or_recover;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use native::log_markdown;
use native::patch::CaptureStreak;
use native::patch::settled_demo::CheckedDemos;
use native::patch::watch_batch::{self, WatchProgress, WatchStage};
use native::sys::game_remote::Sent;
use serde::Serialize;
use tauri::Emitter;

use crate::capture_manager::{CaptureManager, CapturePayload, SerializedStreak};
use crate::hand_over::{NotSent, send_checked};
use crate::messages::watch_in_game as text;

/// The page's event for each step.
const EVENT: &str = "watch_progress";
/// How long a game Studio starts for a watch gets to take commands.
const LAUNCH_WAIT: Duration = Duration::from_secs(120);
/// How long the markers are followed: past the hook's own three-minute load
/// timeout, which reports a problem first.
const FOLLOW_FOR: Duration = Duration::from_secs(240);
/// How long after the pre-roll the follow waits for the pause at the clip's
/// end: longer than any highlight plays.
const FOLLOW_CLIP_FOR: Duration = Duration::from_secs(600);
/// How often the follow looks for its markers and the game.
const POLL: Duration = Duration::from_millis(100);
/// How often the follow reads the process list.
const GAME_CHECK: Duration = Duration::from_millis(500);
/// Between sends to a game that is starting.
const RETRY: Duration = Duration::from_millis(500);
/// How long a reader of an open game's events pipe waits to be connected
/// before a watch sends anyway.
const CONNECT_WAIT: Duration = Duration::from_secs(1);
/// A line still queued on the pipe arrives at once on connect; once none has
/// for this long, the backlog is gone.
const BACKLOG_QUIET: Duration = Duration::from_millis(250);
/// Stops a review running in the game, sent ahead of a watch's batch.
const REVIEW_STOP: &str = "ds_demo_review stop";
/// How long a review gets to end once told to stop: a frame, but a frame
/// during a demo load can take seconds.
const REVIEW_STOP_LIMIT: Duration = Duration::from_secs(2);
/// How often the review's end is looked for.
const REVIEW_STOP_POLL: Duration = Duration::from_millis(50);
/// The session id a watch is planned under, in its own scratch folder.
const SESSION: &str = "watch";

/// The newest watch: every watch, and every capture or review that needs
/// the game's events pipe, bumps it, and an older watch's follow lets go.
static CURRENT: AtomicU64 = AtomicU64::new(0);

/// What the page gets back once the game has the batch.
#[derive(Debug, Serialize)]
pub struct WatchStarted {
    pub pid: u32,
    /// Studio started the game for this watch.
    pub launched: bool,
}

/// One step, for the page.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "stage", rename_all = "snake_case")]
enum Step {
    Planning,
    StartingGame,
    Sending,
    Loading,
    Seeking,
    AtPreRoll {
        seconds: f64,
    },
    Problem {
        why: String,
    },
    Failed {
        why: String,
    },
    GaveUp,
    GameClosed,
    /// A capture, a review or a newer watch took the game's events pipe.
    Stopped,
}

fn emit(app: &tauri::AppHandle, step: Step) {
    let _ = app.emit(EVENT, step);
}

/// Stops following any watch: a capture or review is about to read the
/// game's events pipe, which takes one reader at a time.
pub fn let_go_of_the_game() {
    CURRENT.fetch_add(1, Ordering::SeqCst);
}

/// How long a watch's reader gets to let the events pipe go: its follow looks
/// every [`POLL`].
const LET_GO_LIMIT: Duration = Duration::from_secs(1);
/// How often it is looked for.
const LET_GO_POLL: Duration = Duration::from_millis(5);

/// The readers of the game's events pipe that watches opened and that run.
static READERS: AtomicUsize = AtomicUsize::new(0);

/// One of [`READERS`], until dropped.
struct Reading;

impl Reading {
    fn start() -> Self {
        READERS.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        READERS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// [`let_go_of_the_game`], and waits until no watch reads the pipe: whoever
/// sends next finds the game's answer still on it. `false` when one still
/// reads after [`LET_GO_LIMIT`], and may take that answer.
pub fn let_go_and_wait() -> bool {
    let_go_of_the_game();
    let since = Instant::now();
    while READERS.load(Ordering::SeqCst) > 0 {
        if since.elapsed() >= LET_GO_LIMIT {
            return false;
        }
        std::thread::sleep(LET_GO_POLL);
    }
    true
}

/// Holds the capture manager's running flag while a watch plans and sends,
/// so a capture batch can't start on top of it (they share the game folder's
/// helper cfg and links, and the game), and lets it go however that ends.
struct PlanningFlag(Arc<Mutex<bool>>);

impl PlanningFlag {
    fn claim(running: &Arc<Mutex<bool>>) -> Result<Self, String> {
        let mut flag = lock_or_recover(running);
        if *flag {
            return Err(text::CAPTURE_RUNNING.to_string());
        }
        *flag = true;
        Ok(Self(Arc::clone(running)))
    }
}

impl Drop for PlanningFlag {
    fn drop(&mut self) {
        *lock_or_recover(&self.0) = false;
    }
}

/// Where a watch's plan puts the folders a capture would record into: its
/// own, never the user's capture folders. Nothing is recorded there.
fn scratch_dir() -> PathBuf {
    native::shared::paths::get_appdata_dir().join("watch_scratch")
}

/// What was planned: the batch, and the demo checks the send makes.
struct Planned {
    batch: native::patch::runtime_batch::RuntimeBatch,
    originals: CheckedDemos,
    config: native::patch::PatcherConfig,
}

/// The hook runs a watch's batch, so a watch without the hook DLL is
/// refused, naming the file, the folder and the fix as Start Capture Batch
/// does (`capture_guards::hook_dll_missing_for`).
fn needs_hook_dll(config: &native::patch::PatcherConfig) -> Result<(), String> {
    if config.goldsrc_hooks_dll().is_some() {
        return Ok(());
    }
    Err(crate::capture_guards::hook_dll_missing_for(
        config,
        text::needs_hook_dll,
    ))
}

/// Watch in Game's first check (`hook_dll_check.js`), ahead of its Google
/// Drive question and copy, which a watch refused for its hook DLL never
/// needed: the refusal `plan` would give for a watch with these two paths,
/// logged as a refused watch is but with no time, or nothing when the hook
/// DLL is found.
/// `needs_hook_dll` in the plan stays the guard.
#[tauri::command(async)]
pub fn watch_hook_dll_missing(
    hlae_path: String,
    goldsrc_hooks_dll_path: Option<String>,
) -> Option<String> {
    let config = crate::capture_guards::hook_dll_config(hlae_path, goldsrc_hooks_dll_path);
    let why = needs_hook_dll(&config).err()?;
    log_markdown(&text::refused(&why));
    Some(why)
}

/// The payload's highlight planned as a capture and written as a watch's
/// batch file. Its demo plays from a trimmed or converted copy when the game
/// needs one, made as Launch Preview makes it (#207, #1549).
fn plan(app: &tauri::AppHandle, payload: &CapturePayload) -> Result<Planned, String> {
    let mut config = crate::capture_manager::config_from_payload(payload);
    needs_hook_dll(&config)?;
    config.render_while_capturing = false;
    config.session_id = SESSION.to_string();
    let scratch = scratch_dir();
    config.capture_directories = vec![scratch.clone()];
    config.primary_media_dir = Some(scratch.clone());
    config.player_overrides = Some(
        crate::game_process_manager::saved_settings(app)
            .players
            .use_in_game,
    );
    let streaks = watch_streaks(&payload.streaks)?;
    let jobs =
        native::patch::build_watch_queue(streaks.clone(), &config).map_err(|e| e.to_string());
    let _ = std::fs::remove_dir_all(&scratch);
    let jobs = jobs?;
    // One highlight, so one demo: what it plays from, as Launch Preview's.
    let demo = &streaks[0].source_demo;
    let source = crate::trimmed_demos::for_preview(app, Path::new(demo), &config.game_path)?;
    let base = source
        .trimmed
        .clone()
        .unwrap_or_else(|| PathBuf::from(demo));
    let playing = crate::protocol48_demos::for_preview(app, &base)?;
    if playing.is_copy {
        crate::protocol48_demos::preview_plays_copy(app, &playing.file);
    }
    let mut plays: HashMap<String, PathBuf> = HashMap::new();
    if playing.file != Path::new(demo) {
        plays.insert(demo.clone(), playing.file);
    }
    let batch = crate::hook_batch::prepare_watch(&jobs, &streaks, &config, &plays)?;
    Ok(Planned {
        batch,
        originals: source.originals,
        config,
    })
}

/// The one highlight of `asked`, its demo checked to be the file that
/// was scanned. The hook places the watch by the kills' demo-player times: a
/// highlight from an old project lacks them, and its demo is read again for
/// them (#2273), with no status line, which the Capture footer would show as
/// a batch's.
fn watch_streaks(asked: &[SerializedStreak]) -> Result<Vec<CaptureStreak>, String> {
    if asked.len() != 1 {
        return Err(text::ONE_HIGHLIGHT.to_string());
    }
    let mut streaks: Vec<CaptureStreak> = asked.iter().cloned().map(CaptureStreak::from).collect();
    native::patch::check_sources_unchanged(&streaks)
        .map_err(crate::messages::failed_to_check_demo_sources)?;
    crate::hook_batch::fill_viewdemo_times(&mut streaks, |_, _, _| {});
    Ok(streaks)
}

/// Sends `lines` to game `pid`. `Ok(false)` when it takes no commands.
fn send(pid: u32, lines: &[String], originals: &CheckedDemos) -> Result<bool, String> {
    match send_checked(pid, lines, originals) {
        Ok(Sent::Delivered) => Ok(true),
        Ok(Sent::NotListening) => Ok(false),
        Err(NotSent::Refused(line)) => Err(line),
        Err(NotSent::Failed(e)) => Err(text::send_failed(e)),
    }
}

/// Plays the payload's highlight in the game ([module docs](self)). Resolves
/// once the game has the batch; the steps after that come as events.
#[tauri::command]
pub async fn watch_in_game(
    app: tauri::AppHandle,
    state: tauri::State<'_, CaptureManager>,
    payload: CapturePayload,
) -> Result<WatchStarted, String> {
    let clicked = Instant::now();
    match start(&app, &state, payload, clicked).await {
        Ok((watch, tail, id)) => {
            log_markdown(&text::sent(watch.pid, watch.launched, clicked.elapsed()));
            let app = app.clone();
            std::thread::spawn(move || follow(&app, tail, id, clicked));
            Ok(watch)
        }
        Err(why) => {
            log_markdown(&text::failed(&why, clicked.elapsed()));
            emit(&app, Step::Failed { why: why.clone() });
            Err(why)
        }
    }
}

/// A reader of the game's events pipe, let go of when dropped.
struct Tail {
    rx: std::sync::mpsc::Receiver<native::obs::Marker>,
    cancel: Arc<AtomicBool>,
    connected: Arc<AtomicBool>,
}

impl Tail {
    /// Reads for watch `id`, unless a newer user of the game came first.
    fn open(id: u64) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let connected = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        {
            let cancel = Arc::clone(&cancel);
            let connected = Arc::clone(&connected);
            let reading = Reading::start();
            std::thread::spawn(move || {
                let _reading = reading;
                if !is_newest(id) {
                    return;
                }
                native::obs::PipeTailer::new(move |_, _| connected.store(true, Ordering::SeqCst))
                    .run(tx, cancel, Arc::new(native::obs::MarkerGate::default()))
            });
        }
        Self {
            rx,
            cancel,
            connected,
        }
    }

    /// Drops what an earlier batch left queued on the pipe, which the game
    /// sends on connect: read before this watch's batch is sent, none of it
    /// can be taken for this watch's markers. Returns how many were dropped.
    fn drop_backlog(&self) -> usize {
        let since = Instant::now();
        while !self.connected.load(Ordering::SeqCst) && since.elapsed() < CONNECT_WAIT {
            std::thread::sleep(Duration::from_millis(10));
        }
        drain_quiet(&self.rx, BACKLOG_QUIET)
    }
}

impl Drop for Tail {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Takes what `rx` holds until nothing has come for `quiet`.
fn drain_quiet<T>(rx: &std::sync::mpsc::Receiver<T>, quiet: Duration) -> usize {
    let mut dropped = 0;
    while rx.recv_timeout(quiet).is_ok() {
        dropped += 1;
    }
    dropped
}

/// Everything from the click to the game having the batch. The running
/// flag stays claimed until then, so a capture batch can't start while a
/// watch plans, sends or waits for the game it launched, and send its own
/// batch into the same game (#2113's review).
async fn start(
    app: &tauri::AppHandle,
    state: &CaptureManager,
    payload: CapturePayload,
    clicked: Instant,
) -> Result<(WatchStarted, Tail, u64), String> {
    let _flag = PlanningFlag::claim(&state.is_running)?;
    // Only once the flag is held: a watch refused here leaves the one
    // already running the newest user of the game (#2113's review).
    let id = CURRENT.fetch_add(1, Ordering::SeqCst) + 1;
    emit(app, Step::Planning);
    log_markdown(&started_line(&payload));
    let planning = app.clone();
    let (planned, open) =
        crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
            let planned = plan(&planning, &payload)?;
            // Nothing records in a watch, so OBS mode needs no fresh game.
            let open = crate::game_process_manager::open_game_for_batch(
                &planned.config,
                native::patch::CaptureMode::DirectToVideo,
            );
            Ok((planned, open))
        }))
        .await?;
    let hook = planned.config.goldsrc_hooks_dll().is_some();
    let lines = watch_batch::watch_lines(&planned.batch, planned.config.player_overrides, hook);
    let send_to = SendTo {
        lines,
        originals: planned.originals,
        id,
    };
    let (watch, tail) = match open {
        Ok(pid) => send_to_open_game(app, send_to, pid).await,
        Err(why) if !native::sys::process::game_pids().is_empty() => {
            Err(text::open_game_cannot_watch(why))
        }
        Err(_) => launch_and_send(app, send_to, clicked).await,
    }?;
    Ok((watch, tail, id))
}

/// The activity log's line for a watch's start.
fn started_line(payload: &CapturePayload) -> String {
    let demo = payload
        .streaks
        .first()
        .map(|s| s.source_demo.clone())
        .unwrap_or_default();
    let kills = payload.streaks.first().map_or(0, |s| s.kill_count);
    let commands = payload
        .init_commands
        .iter()
        .map(String::as_str)
        .chain(payload.custom_commands.iter().map(|c| c.command.as_str()));
    text::watch_started(
        Path::new(&demo).display(),
        kills,
        watch_batch::recording_only(commands).len(),
    )
}

/// A watch's batch, ready to send, and which watch it is.
struct SendTo {
    lines: Vec<String>,
    originals: CheckedDemos,
    id: u64,
}

impl SendTo {
    /// Sends to `pid` unless a review or a newer watch has taken the game
    /// since this watch was clicked; `Ok(false)` when the game takes no
    /// commands yet.
    fn send(&self, pid: u32) -> Result<bool, String> {
        send_if_newest(
            self.id,
            || {
                // A running review's lock refuses `disconnect` until the
                // review has ended, a frame after its stop line, unless that
                // stop came earlier in the same frame (#2129): stop it on its
                // own first and wait, so the batch never meets the lock and
                // the review never warns that it refused a command.
                let ended = stop_review_first(
                    || crate::review_manager::review_running_in(pid),
                    || {
                        native::sys::game_remote::send_console_commands(
                            pid,
                            &[REVIEW_STOP.to_string()],
                        ) == Ok(Sent::Delivered)
                    },
                    REVIEW_STOP_LIMIT,
                );
                if !ended {
                    log_markdown(text::REVIEW_STILL_RUNNING);
                }
            },
            || send(pid, &self.lines, &self.originals),
        )
    }
}

/// Runs `before`, then `send`, only while watch `id` is the newest user of
/// the game: a review or a newer watch that took the game since the click,
/// or during `before` (which can wait up to [`REVIEW_STOP_LIMIT`] for a
/// review to end), wins.
fn send_if_newest(
    id: u64,
    before: impl FnOnce(),
    send: impl FnOnce() -> Result<bool, String>,
) -> Result<bool, String> {
    if !is_newest(id) {
        return Err(text::TAKEN_BEFORE_SENT.to_string());
    }
    before();
    if !is_newest(id) {
        return Err(text::TAKEN_BEFORE_SENT.to_string());
    }
    send()
}

/// Ends a review `running` in the game before a watch's batch: `stop` it and
/// wait until it has ended, at most `limit`. Nothing is sent when none runs.
/// Returns whether no review runs any more.
fn stop_review_first(
    running: impl Fn() -> bool,
    stop: impl FnOnce() -> bool,
    limit: Duration,
) -> bool {
    if !running() {
        return true;
    }
    if !stop() {
        return false;
    }
    let since = Instant::now();
    while running() {
        if since.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(REVIEW_STOP_POLL);
    }
    true
}

/// Whether watch `id` is still the newest user of the game.
fn is_newest(id: u64) -> bool {
    CURRENT.load(Ordering::SeqCst) == id
}

/// Sends the batch to the open game and brings it forward.
async fn send_to_open_game(
    app: &tauri::AppHandle,
    send_to: SendTo,
    pid: u32,
) -> Result<(WatchStarted, Tail), String> {
    emit(app, Step::Sending);
    let (sent, tail) =
        crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
            // Read the pipe first, so an earlier batch's lines are gone
            // before this watch's own can come (#2113's review).
            let tail = Tail::open(send_to.id);
            let dropped = tail.drop_backlog();
            if dropped > 0 {
                log_markdown(&text::backlog_dropped(dropped));
            }
            let sent = send_to.send(pid)?;
            if sent {
                log_markdown(&text::brought_forward(
                    native::sys::bring_forward::bring_open_game(pid),
                ));
            }
            Ok((sent, tail))
        }))
        .await?;
    if !sent {
        return Err(text::GAME_NOT_LISTENING.to_string());
    }
    emit(app, Step::Loading);
    Ok((
        WatchStarted {
            pid,
            launched: false,
        },
        tail,
    ))
}

/// Starts the game as Launch Game does and sends the batch once it takes
/// commands, checking every [`RETRY`] that the launch is alive and this
/// watch is still the newest.
async fn launch_and_send(
    app: &tauri::AppHandle,
    send_to: SendTo,
    clicked: Instant,
) -> Result<(WatchStarted, Tail), String> {
    let id = send_to.id;
    emit(app, Step::StartingGame);
    let watch = crate::game_process_manager::launch_game_watched(app.clone()).await?;
    let pid = crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        wait_and_send(
            || watch.failed(),
            native::sys::process::game_pids,
            |pid| send_to.send(pid),
            LAUNCH_WAIT,
        )
    }))
    .await?;
    log_markdown(&text::game_started(clicked.elapsed()));
    emit(app, Step::Loading);
    // A game started for this watch holds no earlier batch's lines.
    Ok((
        WatchStarted {
            pid,
            launched: true,
        },
        Tail::open(id),
    ))
}

/// Tries `send` on each game until one takes the batch, the launch fails,
/// `send` refuses (a newer user of the game), or `wait` runs out.
fn wait_and_send(
    failed: impl Fn() -> bool,
    games: impl Fn() -> Vec<u32>,
    send: impl Fn(u32) -> Result<bool, String>,
    wait: Duration,
) -> Result<u32, String> {
    let since = Instant::now();
    while since.elapsed() < wait {
        let gave_up = failed();
        for pid in games() {
            if send(pid)? {
                return Ok(pid);
            }
        }
        if gave_up {
            return Err(text::GAME_CLOSED_AT_START.to_string());
        }
        std::thread::sleep(RETRY);
    }
    Err(text::GAME_DID_NOT_TAKE_COMMANDS.to_string())
}

/// How a follow ended.
#[derive(Debug, PartialEq)]
enum End {
    /// The clip ended and the demo paused, at this time on its clock.
    Paused(String),
    Problem(String),
    GaveUp,
    GameClosed,
    Superseded,
}

/// Reads the batch's markers off the game's events pipe until the pause at
/// the clip's end, a problem, the game closing, a newer watch, or the time
/// allowed ([`FOLLOW_FOR`] to the pre-roll, [`FOLLOW_CLIP_FOR`] after it).
/// The page hears each step up to the pre-roll, where its watch ends; past
/// it, only the activity log hears how the clip ended.
fn follow(app: &tauri::AppHandle, tail: Tail, id: u64, clicked: Instant) {
    let mut progress = WatchProgress::default();
    let mut checked_game = Instant::now();
    let mut pre_roll: Option<Instant> = None;
    let end = loop {
        if CURRENT.load(Ordering::SeqCst) != id {
            break End::Superseded;
        }
        let timed_out = match pre_roll {
            None => clicked.elapsed() >= FOLLOW_FOR,
            Some(at) => at.elapsed() >= FOLLOW_CLIP_FOR,
        };
        if timed_out {
            break End::GaveUp;
        }
        if checked_game.elapsed() >= GAME_CHECK {
            checked_game = Instant::now();
            if native::sys::process::game_pids().is_empty() {
                break End::GameClosed;
            }
        }
        match tail.rx.recv_timeout(POLL) {
            Ok(marker) => match progress.advance(watch_batch::stage_of(&marker)) {
                Some(WatchStage::Seeking) => {
                    log_markdown(&text::seeking(clicked.elapsed()));
                    emit(app, Step::Seeking);
                }
                Some(WatchStage::AtPreRoll) if pre_roll.is_none() => {
                    let took = clicked.elapsed();
                    log_markdown(&text::at_pre_roll(took));
                    emit(
                        app,
                        Step::AtPreRoll {
                            seconds: took.as_secs_f64(),
                        },
                    );
                    pre_roll = Some(Instant::now());
                }
                Some(WatchStage::Paused(at)) => break End::Paused(at),
                Some(WatchStage::Problem(why)) => break End::Problem(why),
                _ => {}
            },
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            // The pipe's reader stopped: past the pre-roll, with the game.
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) if pre_roll.is_some() => {
                break End::GameClosed;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break End::GaveUp,
        }
    };
    drop(tail);
    let took = clicked.elapsed();
    if pre_roll.is_some() {
        log_markdown(&after_pre_roll_line(&end, took));
        return;
    }
    match end {
        // A pre-roll marker lost on the pipe: the clip still played.
        End::Paused(at) => log_markdown(&text::paused(&at, took)),
        End::Problem(why) => {
            log_markdown(&text::problem(&why, took));
            emit(app, Step::Problem { why });
        }
        End::GaveUp => {
            log_markdown(&text::gave_up(took));
            emit(app, Step::GaveUp);
        }
        End::GameClosed => {
            log_markdown(&text::game_closed(took));
            emit(app, Step::GameClosed);
        }
        End::Superseded => {
            log_markdown(text::SUPERSEDED);
            emit(app, Step::Stopped);
        }
    }
}

/// The activity log's line for how a follow past the pre-roll ended. The
/// page's watch ended at the pre-roll, so it hears none of these.
fn after_pre_roll_line(end: &End, took: Duration) -> String {
    match end {
        End::Paused(at) => text::paused(at, took),
        End::Problem(why) => text::problem(why, took),
        End::GaveUp => text::no_pause_seen(text::NO_PAUSE_TIMED_OUT, took),
        End::GameClosed => text::no_pause_seen(text::NO_PAUSE_GAME_CLOSED, took),
        End::Superseded => text::no_pause_seen(text::NO_PAUSE_TAKEN, took),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests that move [`CURRENT`] run one at a time.
    static CURRENT_TESTS: Mutex<()> = Mutex::new(());

    /// No hook DLL: the watch is refused, naming the file and the folder it
    /// was looked for in (#2409's review), and goes ahead once it's there.
    #[test]
    fn a_watch_without_the_hook_dll_names_the_file_and_folder() {
        let dir = crate::test_support::Scratch::new("watch_no_hook_dll");
        let dll = dir.path().join(native::patch::batch_reuse::HOOK_DLL_NAME);
        let config = native::patch::PatcherConfig {
            hlae_path: dir.path().join("HLAE.exe").display().to_string(),
            goldsrc_hooks_dll_path: Some(dll.display().to_string()),
            ..native::patch::PatcherConfig::default()
        };
        let err = needs_hook_dll(&config).unwrap_err();
        assert!(
            err.starts_with("DoD Studio's hook DLL, dodstudio_goldsrc_hooks.dll, isn't in "),
            "{err}"
        );
        assert!(err.contains(&dir.path().display().to_string()), "{err}");
        assert!(err.contains("Watch in Game needs it"), "{err}");
        std::fs::write(&dll, b"dll").unwrap();
        assert!(needs_hook_dll(&config).is_ok());
    }

    /// The early check Watch in Game makes gives the plan's own text, and
    /// nothing once the file is there (#2409's review).
    #[test]
    fn the_early_check_gives_the_plans_text() {
        let dir = crate::test_support::Scratch::new("watch_early_hook_dll");
        let hlae = dir.path().join("HLAE.exe").display().to_string();
        let dll = dir.path().join(native::patch::batch_reuse::HOOK_DLL_NAME);
        let dll = dll.display().to_string();
        let config = crate::capture_guards::hook_dll_config(hlae.clone(), Some(dll.clone()));
        let early = watch_hook_dll_missing(hlae.clone(), Some(dll.clone()));
        assert_eq!(early, needs_hook_dll(&config).err());
        assert!(early.unwrap().contains("Watch in Game needs it"));
        std::fs::write(&dll, b"dll").unwrap();
        assert_eq!(watch_hook_dll_missing(hlae, Some(dll)), None);
    }

    /// #2273: a highlight from a project saved before the demo-player times
    /// was refused.
    #[test]
    fn a_watch_of_a_highlight_from_an_old_project_has_its_demo_player_times() {
        let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-fixtures/ci_fixture.dem");
        let (_, mut scanned, ..) = native::patch::scan_demo_for_highlights(&demo).unwrap();
        let new = SerializedStreak::from(scanned.swap_remove(0));
        assert!(!new.viewdemo_times.is_empty());
        let old = SerializedStreak {
            viewdemo_times: Vec::new(),
            ..new.clone()
        };
        let watched = watch_streaks(std::slice::from_ref(&old)).unwrap();
        assert_eq!(watched[0].viewdemo_times, new.viewdemo_times);
        assert_eq!(watch_streaks(&[old, new]).unwrap_err(), text::ONE_HIGHLIGHT);
    }

    #[test]
    fn a_capture_or_review_start_ends_a_watch() {
        let _one = lock_or_recover(&CURRENT_TESTS);
        let id = CURRENT.fetch_add(1, Ordering::SeqCst) + 1;
        assert!(is_newest(id));
        let_go_of_the_game();
        assert!(!is_newest(id), "its send and its follow both stop");
    }

    /// A review's first line came back to the watch still reading the pipe.
    #[test]
    fn a_review_waits_until_the_watch_has_let_the_pipe_go() {
        let _one = lock_or_recover(&CURRENT_TESTS);
        let id = CURRENT.fetch_add(1, Ordering::SeqCst) + 1;
        let reading = Reading::start();
        let follow = std::thread::spawn(move || {
            while is_newest(id) {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(50));
            drop(reading);
        });
        assert!(let_go_and_wait());
        assert_eq!(READERS.load(Ordering::SeqCst), 0);
        follow.join().unwrap();
        let _stuck = Reading::start();
        assert!(!let_go_and_wait(), "gives up, and says so");
    }

    #[test]
    fn a_watch_is_refused_while_a_capture_runs_and_frees_the_flag_once_sent() {
        let running = Arc::new(Mutex::new(true));
        assert_eq!(
            PlanningFlag::claim(&running).err().as_deref(),
            Some(text::CAPTURE_RUNNING)
        );
        *lock_or_recover(&running) = false;
        {
            let _flag = PlanningFlag::claim(&running).unwrap();
            assert!(
                *lock_or_recover(&running),
                "a capture can't start meanwhile"
            );
            assert!(PlanningFlag::claim(&running).is_err());
        }
        assert!(!*lock_or_recover(&running));
    }

    #[test]
    fn a_launch_wait_stops_once_a_review_or_newer_watch_takes_the_game() {
        let _one = lock_or_recover(&CURRENT_TESTS);
        let id = CURRENT.fetch_add(1, Ordering::SeqCst) + 1;
        let sends = std::sync::atomic::AtomicU32::new(0);
        let send = |_pid: u32| {
            send_if_newest(
                id,
                || {},
                || {
                    sends.fetch_add(1, Ordering::SeqCst);
                    // The game takes no commands yet; then a review starts.
                    let_go_of_the_game();
                    Ok(false)
                },
            )
        };
        let ended = wait_and_send(|| false, || vec![1], send, Duration::from_secs(5));
        assert_eq!(ended.err().as_deref(), Some(text::TAKEN_BEFORE_SENT));
        assert_eq!(
            sends.load(Ordering::SeqCst),
            1,
            "nothing reaches the game after the hand-over"
        );
    }

    #[test]
    fn a_review_or_newer_watch_taking_the_game_during_the_review_wait_wins() {
        let _one = lock_or_recover(&CURRENT_TESTS);
        let id = CURRENT.fetch_add(1, Ordering::SeqCst) + 1;
        let sent = std::cell::Cell::new(false);
        let ended = send_if_newest(
            id,
            // A newer watch or a review starts while the old review ends.
            || {
                CURRENT.fetch_add(1, Ordering::SeqCst);
            },
            || {
                sent.set(true);
                Ok(true)
            },
        );
        assert_eq!(ended.err().as_deref(), Some(text::TAKEN_BEFORE_SENT));
        assert!(!sent.get(), "the older watch's batch is not sent over it");
        // Nobody else took it: the batch goes out.
        let id = CURRENT.fetch_add(1, Ordering::SeqCst) + 1;
        assert_eq!(send_if_newest(id, || {}, || Ok(true)), Ok(true));
    }

    #[test]
    fn a_watch_refused_at_the_flag_leaves_the_running_one_the_newest() {
        let _one = lock_or_recover(&CURRENT_TESTS);
        let running = Arc::new(Mutex::new(false));
        let first = CURRENT.fetch_add(1, Ordering::SeqCst) + 1;
        let _held = PlanningFlag::claim(&running).unwrap();
        // The second watch's start, up to its claim.
        assert!(PlanningFlag::claim(&running).is_err());
        assert!(is_newest(first));
    }

    #[test]
    fn a_running_review_is_stopped_and_waited_for_before_the_batch() {
        // None running: nothing is sent and nothing waits.
        let stops = std::cell::Cell::new(0);
        assert!(stop_review_first(
            || false,
            || {
                stops.set(stops.get() + 1);
                true
            },
            Duration::from_secs(2)
        ));
        assert_eq!(stops.get(), 0);
        // One that ends a few polls after its stop.
        let looks = std::cell::Cell::new(0);
        let since = Instant::now();
        let ended = stop_review_first(
            || {
                looks.set(looks.get() + 1);
                looks.get() < 4
            },
            || true,
            Duration::from_secs(2),
        );
        assert!(ended);
        assert!(since.elapsed() < Duration::from_secs(1));
        // One that never ends: given up at the limit.
        let since = Instant::now();
        assert!(!stop_review_first(
            || true,
            || true,
            Duration::from_millis(200)
        ));
        assert!(since.elapsed() >= Duration::from_millis(200));
        // A stop that never reached the game waits for nothing.
        assert!(!stop_review_first(
            || true,
            || false,
            Duration::from_secs(2)
        ));
    }

    #[test]
    fn a_launch_wait_sends_to_the_game_that_takes_commands() {
        let ended = wait_and_send(
            || false,
            || vec![7, 9],
            |pid| Ok(pid == 9),
            Duration::from_secs(5),
        );
        assert_eq!(ended, Ok(9));
        let failed = wait_and_send(|| true, Vec::new, |_| Ok(false), Duration::from_secs(5));
        assert_eq!(failed.err().as_deref(), Some(text::GAME_CLOSED_AT_START));
    }

    #[test]
    fn an_earlier_batchs_queued_lines_are_dropped_until_the_pipe_is_quiet() {
        let (tx, rx) = std::sync::mpsc::channel();
        for n in 0..3 {
            tx.send(n).unwrap();
        }
        assert_eq!(drain_quiet(&rx, Duration::from_millis(50)), 3);
        assert_eq!(drain_quiet(&rx, Duration::from_millis(50)), 0);
    }

    #[test]
    fn the_page_reads_each_step_by_its_stage() {
        let json = |s: Step| serde_json::to_value(s).unwrap();
        assert_eq!(
            json(Step::Planning),
            serde_json::json!({"stage": "planning"})
        );
        assert_eq!(
            json(Step::AtPreRoll { seconds: 12.5 }),
            serde_json::json!({"stage": "at_pre_roll", "seconds": 12.5})
        );
        assert_eq!(
            json(Step::Problem { why: "x".into() }),
            serde_json::json!({"stage": "problem", "why": "x"})
        );
        assert_eq!(
            json(Step::GameClosed),
            serde_json::json!({"stage": "game_closed"})
        );
    }

    /// Past the pre-roll only the activity log hears how the clip ended: the
    /// pause with its time on the demo's clock, or why none was seen.
    #[test]
    fn the_log_says_where_the_clip_paused_or_why_no_pause_was_seen() {
        let took = Duration::from_millis(31_250);
        let paused = after_pre_roll_line(&End::Paused("214.000".into()), took);
        assert!(paused.contains("paused at 214.000 s"), "{paused}");
        assert!(paused.contains("31.2 s after the click"), "{paused}");
        for (end, why) in [
            (End::Superseded, text::NO_PAUSE_TAKEN),
            (End::GameClosed, text::NO_PAUSE_GAME_CLOSED),
            (End::GaveUp, text::NO_PAUSE_TIMED_OUT),
        ] {
            let line = after_pre_roll_line(&end, took);
            assert!(
                line.contains("before its end") && line.contains(why),
                "{line}"
            );
        }
        assert!(after_pre_roll_line(&End::Problem("x".into()), took).ends_with(": x"));
    }
}
