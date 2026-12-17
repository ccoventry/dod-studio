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
//! sound, and at the clip's end the demo keeps playing.
//!
//! None of it goes through the capture engine: there is no take, no Last
//! Batch row, no highlight marked, and none of the engine's watchdogs or
//! marker waits run, so a watch can't be taken for a failed capture. What a
//! watch shares with a capture is the game folder's helper cfg and the
//! running flag, which it holds while it plans so neither writes over the
//! other's files.
//!
//! The page hears each step as a `watch_progress` event, from the click to
//! the clip's pre-roll: planning, starting the game or sending to the open
//! one, loading the demo, seeking to the clip, and the pre-roll, read off the
//! batch's own markers on the game's events pipe. The activity log gets the
//! start and the end with the time from the click.

use lock_recover::lock_or_recover;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use native::log_markdown;
use native::patch::CaptureStreak;
use native::patch::settled_demo::CheckedDemos;
use native::patch::watch_batch::{self, WatchProgress, WatchStage};
use native::sys::game_remote::Sent;
use serde::Serialize;
use tauri::Emitter;

use crate::capture_manager::{CaptureManager, CapturePayload};
use crate::hand_over::{NotSent, send_checked};
use crate::messages::watch_in_game as text;

/// The page's event for each step.
const EVENT: &str = "watch_progress";
/// How long a game Studio starts for a watch gets to take commands.
const LAUNCH_WAIT: Duration = Duration::from_secs(120);
/// How long the markers are followed: past the hook's own three-minute load
/// timeout, which reports a problem first.
const FOLLOW_FOR: Duration = Duration::from_secs(240);
/// How often the follow looks for its markers and the game.
const POLL: Duration = Duration::from_millis(100);
/// How often the follow reads the process list.
const GAME_CHECK: Duration = Duration::from_millis(500);
/// Between sends to a game that is starting.
const RETRY: Duration = Duration::from_millis(500);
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

/// Holds the capture manager's running flag while a watch plans, so a capture
/// batch can't start on top of it (they share the game folder's helper cfg
/// and links), and lets it go however the planning ends.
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

/// The payload's highlight planned as a capture and written as a watch's
/// batch file. Its demo plays from a trimmed or converted copy when the game
/// needs one, made as Launch Preview makes it (#207, #1549).
fn plan(app: &tauri::AppHandle, payload: &CapturePayload) -> Result<Planned, String> {
    let mut config = crate::capture_manager::config_from_payload(payload);
    if config.goldsrc_hooks_dll().is_none() {
        return Err(text::NEEDS_HOOK_DLL.to_string());
    }
    // The hook plays the watch, whatever Seek Between Clips says.
    config.hook_runs_batch = true;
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
    if payload.streaks.len() != 1 {
        return Err(text::ONE_HIGHLIGHT.to_string());
    }
    let streaks: Vec<CaptureStreak> = payload
        .streaks
        .iter()
        .cloned()
        .map(CaptureStreak::from)
        .collect();
    native::patch::check_sources_unchanged(&streaks)
        .map_err(crate::messages::failed_to_check_demo_sources)?;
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
    let id = CURRENT.fetch_add(1, Ordering::SeqCst) + 1;
    let started = start(&app, &state, payload, clicked).await;
    match &started {
        Ok(watch) => {
            log_markdown(&text::sent(watch.pid, watch.launched, clicked.elapsed()));
            let app = app.clone();
            std::thread::spawn(move || follow(&app, id, clicked));
        }
        Err(why) => {
            log_markdown(&text::failed(why, clicked.elapsed()));
            emit(&app, Step::Failed { why: why.clone() });
        }
    }
    started
}

/// Everything from the click to the game having the batch.
async fn start(
    app: &tauri::AppHandle,
    state: &CaptureManager,
    payload: CapturePayload,
    clicked: Instant,
) -> Result<WatchStarted, String> {
    let flag = PlanningFlag::claim(&state.is_running)?;
    emit(app, Step::Planning);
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
    log_markdown(&text::watch_started(
        Path::new(&demo).display(),
        kills,
        watch_batch::recording_only(commands).len(),
    ));
    let planning = app.clone();
    let planned = crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let planned = plan(&planning, &payload)?;
        // Nothing records in a watch, so OBS mode needs no fresh game.
        let open = crate::game_process_manager::open_game_for_batch(
            &planned.config,
            native::patch::CaptureMode::DirectToVideo,
            true,
        );
        Ok((planned, open))
    }))
    .await;
    drop(flag);
    let (planned, open) = planned?;
    let hook = planned.config.goldsrc_hooks_dll().is_some();
    let lines = watch_batch::watch_lines(&planned.batch, planned.config.player_overrides, hook);
    let originals = Arc::new(planned.originals);
    match open {
        Ok(pid) => {
            emit(app, Step::Sending);
            let sent = {
                let originals = Arc::clone(&originals);
                crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
                    let sent = send(pid, &lines, &originals)?;
                    if sent {
                        log_markdown(&text::brought_forward(
                            native::sys::bring_forward::bring_open_game(pid),
                        ));
                    }
                    Ok(sent)
                }))
                .await?
            };
            if !sent {
                return Err(text::GAME_NOT_LISTENING.to_string());
            }
            emit(app, Step::Loading);
            Ok(WatchStarted {
                pid,
                launched: false,
            })
        }
        Err(why) if !native::sys::process::game_pids().is_empty() => {
            Err(text::open_game_cannot_watch(why))
        }
        Err(_) => {
            emit(app, Step::StartingGame);
            let watch = crate::game_process_manager::launch_game_watched(app.clone()).await?;
            let pid =
                crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
                    let since = Instant::now();
                    while since.elapsed() < LAUNCH_WAIT {
                        let gave_up = watch.failed();
                        for pid in native::sys::process::game_pids() {
                            if send(pid, &lines, &originals)? {
                                return Ok(pid);
                            }
                        }
                        if gave_up {
                            return Err(text::GAME_CLOSED_AT_START.to_string());
                        }
                        std::thread::sleep(RETRY);
                    }
                    Err(text::GAME_DID_NOT_TAKE_COMMANDS.to_string())
                }))
                .await?;
            log_markdown(&text::game_started(clicked.elapsed()));
            emit(app, Step::Loading);
            Ok(WatchStarted {
                pid,
                launched: true,
            })
        }
    }
}

/// How a follow ended.
#[derive(Debug, PartialEq)]
enum End {
    AtPreRoll,
    Problem(String),
    GaveUp,
    GameClosed,
    Superseded,
}

/// Reads the batch's markers off the game's events pipe until the clip's
/// pre-roll, a problem, the game closing, a newer watch, or [`FOLLOW_FOR`].
fn follow(app: &tauri::AppHandle, id: u64, clicked: Instant) {
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = std::sync::mpsc::channel();
    {
        let cancel = Arc::clone(&cancel);
        std::thread::spawn(move || {
            native::obs::PipeTailer::new(|_, _| {}).run(
                tx,
                cancel,
                Arc::new(native::obs::MarkerGate::default()),
            )
        });
    }
    let mut progress = WatchProgress::default();
    let mut checked_game = Instant::now();
    let end = loop {
        if CURRENT.load(Ordering::SeqCst) != id {
            break End::Superseded;
        }
        if clicked.elapsed() >= FOLLOW_FOR {
            break End::GaveUp;
        }
        if checked_game.elapsed() >= GAME_CHECK {
            checked_game = Instant::now();
            if native::sys::process::game_pids().is_empty() {
                break End::GameClosed;
            }
        }
        match rx.recv_timeout(POLL) {
            Ok(marker) => match progress.advance(watch_batch::stage_of(&marker)) {
                Some(WatchStage::Seeking) => {
                    log_markdown(&text::seeking(clicked.elapsed()));
                    emit(app, Step::Seeking);
                }
                Some(WatchStage::AtPreRoll) => break End::AtPreRoll,
                Some(WatchStage::Problem(why)) => break End::Problem(why),
                _ => {}
            },
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break End::GaveUp,
        }
    };
    cancel.store(true, Ordering::Relaxed);
    let took = clicked.elapsed();
    match end {
        End::AtPreRoll => {
            log_markdown(&text::at_pre_roll(took));
            emit(
                app,
                Step::AtPreRoll {
                    seconds: took.as_secs_f64(),
                },
            );
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_watch_is_refused_while_a_capture_runs_and_frees_the_flag_after_planning() {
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
}
