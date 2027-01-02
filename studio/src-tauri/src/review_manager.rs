//! Review highlights (#623): hands the game a queue of highlights to play one
//! after another, and passes each answer it sends back to the frontend.
//!
//! The queue goes in a file (`review_queue.tsv` in the app data folder); the
//! game is told to read it with `ds_demo_review start "<file>"` over its
//! command pipe (#413). When no game is running, DoD Studio starts one as the
//! Launch Game button does and waits for its pipe; a running game started
//! with other launch settings is not reused (#666). The answers come back as
//! `[dod-studio] REVIEW` lines on the game's events pipe (#434): a thread
//! per game reads them for as long as that game runs and emits each one as a
//! `review_event`.

use lock_recover::lock_or_recover;
use std::io::{BufRead, BufReader};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use native::patch::launch_settings::{RunningGameCheck, check_running_game};
use native::patch::settled_demo::CheckedDemos;
use native::review_queue::{
    ReviewEvent, ReviewHighlight, format_queue, parse_event, read_review, with_id,
};
use native::sys::game_remote::{self, Sent};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::copy_progress::{CopiesFor, emit_waiting};
use crate::hand_over::{NotSent, send_checked_after};

const QUEUE_FILE: &str = "review_queue.tsv";
/// The event each review line becomes.
const EVENT: &str = "review_event";
/// How long a game DoD Studio just started gets to open its pipe.
const LAUNCH_WAIT: Duration = Duration::from_secs(120);
const RETRY: Duration = Duration::from_millis(500);

/// The game whose events pipe a thread is reading, if any.
static LISTENING: Mutex<Option<u32>> = Mutex::new(None);
/// The newest review a game was sent, by the id its lines say (`with_id`).
static REVIEW_ID: Mutex<Option<u64>> = Mutex::new(None);

#[derive(Debug, Serialize)]
pub struct ReviewStarted {
    pub pid: u32,
    /// DoD Studio started the game for this review.
    pub launched: bool,
    pub count: usize,
}

/// The console line that starts a review of `queue`.
fn start_line(queue: &std::path::Path) -> String {
    format!(
        "ds_demo_review start \"{}\"",
        queue.to_string_lossy().replace('\\', "/")
    )
}

/// What a review sends: Configuration > Players' "Use in the game" box as
/// `ds_player_overrides` (#428), then the line that starts `queue`.
fn review_lines(queue: &std::path::Path, player_overrides: bool) -> Vec<String> {
    vec![
        native::player_overrides::cvar_line(player_overrides),
        start_line(queue),
    ]
}

/// Sends `lines` to game `pid`, with `before` run as they go (`send_checked_after`).
/// `Ok(None)` when it doesn't take commands.
/// `Err` when it can't be sent to, or (logged) when one of `originals` isn't
/// the file that was checked any more.
fn try_send(
    pid: u32,
    lines: &[String],
    originals: &CheckedDemos,
    before: impl FnOnce(),
) -> Result<Option<u32>, String> {
    match send_checked_after(pid, lines, originals, before) {
        Ok(Sent::Delivered) => Ok(Some(pid)),
        Ok(Sent::NotListening) => Ok(None),
        Err(NotSent::Refused(line)) => {
            native::log_markdown(&crate::messages::review::not_sent(&line));
            Err(line)
        }
        Err(NotSent::Failed(e)) => Err(crate::messages::failed_to_send_review(e)),
    }
}

/// Sends `lines` to the running game `pid`, which must take commands: one
/// that doesn't wasn't started by DoD Studio. Watch in Game's follow lets go of
/// its events pipe first, which takes one reader (#2113): the review reads it.
fn send_to_game(
    pid: u32,
    lines: &[String],
    originals: &CheckedDemos,
) -> Result<Option<u32>, String> {
    try_send(pid, lines, originals, || {
        crate::watch_in_game::let_go_and_wait();
    })?
    .map(Some)
    .ok_or_else(|| crate::messages::REVIEW_GAME_NOT_FROM_STUDIO.to_string())
}

/// Sends `lines` to the first of the running games `pids` that takes commands,
/// and says which. `Ok(None)` when none does. For the game DoD Studio just
/// started.
fn send_to_any_game(
    pids: Vec<u32>,
    lines: &[String],
    originals: &CheckedDemos,
) -> Result<Option<u32>, String> {
    for pid in pids {
        if let Some(pid) = try_send(pid, lines, originals, || {})? {
            return Ok(Some(pid));
        }
    }
    Ok(None)
}

/// Sends `lines` to the game DoD Studio just started once it takes commands.
/// Gives up when `failed()` says the launch has failed (the game gone, or
/// Steam's or HLAE's box, #1598), so the button doesn't stay disabled for the whole
/// `wait`, or once `wait` has passed. An error box the game may survive is no
/// reason to give up (#1726). A last send follows a failure, for a game that
/// took commands just before its box was read.
fn wait_and_send(
    lines: &[String],
    wait: Duration,
    failed: impl Fn() -> bool,
    send: impl Fn(&[String]) -> Result<Option<u32>, String>,
) -> Result<u32, String> {
    let since = Instant::now();
    while since.elapsed() < wait {
        let gave_up = failed();
        if let Some(pid) = send(lines)? {
            return Ok(pid);
        }
        if gave_up {
            return Err(crate::messages::REVIEW_GAME_CLOSED_AT_START.to_string());
        }
        std::thread::sleep(RETRY);
    }
    Err(crate::messages::REVIEW_GAME_DID_NOT_START.to_string())
}

/// Starts reading `pid`'s answers, unless a thread already is.
fn ensure_listener(app: AppHandle, pid: u32) {
    {
        let mut listening = lock_or_recover(&LISTENING);
        if *listening == Some(pid) {
            return;
        }
        *listening = Some(pid);
    }
    std::thread::spawn(move || {
        listen(&app, pid);
        let mut listening = lock_or_recover(&LISTENING);
        if *listening == Some(pid) {
            *listening = None;
        }
    });
}

/// Whether a review runs in game `pid`: its answers are being read until it
/// ends (a watch stops it before sending its own batch, #2113).
pub fn review_running_in(pid: u32) -> bool {
    *lock_or_recover(&LISTENING) == Some(pid)
}

/// Reads `pid`'s events pipe until the review ends or the game is gone,
/// emitting each review line. The pipe keeps lines written while nobody read
/// it, so an answer given during a reconnect still arrives. It takes one
/// reader at a time, so the listener lets go once the review has ended: a
/// capture batch run in the same game (#725) reads its markers from it next.
fn listen(app: &AppHandle, pid: u32) {
    let name = game_remote::events_pipe_name(pid);
    // The pipe reopens after every reader disconnect: one line says the
    // listener found the game, not one per reconnect.
    let mut said_reading = false;
    // Another process serving the name (#1959) is logged once, not per retry.
    let mut said_refused = false;
    loop {
        if !native::sys::process::game_pids().contains(&pid) {
            native::log_markdown(&crate::messages::review::game_closed(pid));
            // The review ended with its game: its copies are let go as for a
            // REVIEW_END line, else they stay pinned until the next review.
            crate::review_copies::ended();
            let _ = app.emit(
                EVENT,
                ReviewEvent::Ended {
                    reason: "closed".to_string(),
                    demo: None,
                    id: None,
                },
            );
            return;
        }
        let pipe = match game_remote::open_events_pipe(pid) {
            Ok(pipe) => pipe,
            Err(not_opened) => {
                if let game_remote::EventsNotOpened::NotTheGame(why) = not_opened
                    && !std::mem::replace(&mut said_refused, true)
                {
                    native::log_markdown(&why.line(&name, pid));
                }
                std::thread::sleep(RETRY);
                continue;
            }
        };
        if !std::mem::replace(&mut said_reading, true) {
            native::log_markdown(&crate::messages::review::reading_answers(pid));
        }
        let lines = BufReader::new(pipe)
            .split(b'\n')
            .map_while(Result::ok)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .inspect(|line| {
                if parse_event(line).is_some() {
                    native::log_markdown(&crate::messages::review::answer_line(line.trim()));
                }
            });
        let current = || *lock_or_recover(&REVIEW_ID);
        if read_review(lines, current, |event| tell_page(app, event)) {
            return;
        }
    }
}

/// Passes `event` of the review on to the page. A copy's answer goes to its
/// original's row (#1549, #207).
fn tell_page(app: &AppHandle, event: ReviewEvent) {
    let event = crate::review_copies::answered(event);
    log_load_timeout(&event);
    if matches!(event, ReviewEvent::Ended { .. }) {
        crate::review_copies::ended();
    }
    let _ = app.emit(EVENT, event);
}

/// Takes the review lines that a capture batch or Watch in Game meets on the
/// events pipe: answers given while DoD Studio was closed.
pub fn serve_waiting_answers(app: AppHandle) {
    native::review_queue::set_listener(move |line, event| {
        native::log_markdown(&crate::messages::review::answer_line(line.trim()));
        tell_page(&app, event);
    });
}

/// Says in the activity log, in plain words, why the game ended a review
/// whose demo took too long to load (#1994); the raw line is logged too.
fn log_load_timeout(event: &ReviewEvent) {
    if let ReviewEvent::Ended {
        reason,
        demo: Some(demo),
        ..
    } = event
        && reason == native::review_queue::LOAD_TIMEOUT_REASON
    {
        native::log_markdown(&crate::messages::review::load_timed_out(demo));
    }
}

/// Review's first check when it has to start the game (`hook_dll_check.js`,
/// #2273): why a game started now couldn't run the review, logged, or nothing
/// when the hook DLL is found. Without the DLL the game starts, takes no
/// commands, and the review gave up only after [`LAUNCH_WAIT`].
#[tauri::command(async)]
pub fn review_hook_dll_missing(
    hlae_path: String,
    goldsrc_hooks_dll_path: Option<String>,
) -> Option<String> {
    let config = crate::capture_guards::hook_dll_config(hlae_path, goldsrc_hooks_dll_path);
    if config.goldsrc_hooks_dll().is_some() {
        return None;
    }
    let why = crate::capture_guards::hook_dll_missing_for(
        &config,
        crate::messages::review::needs_hook_dll,
    );
    native::log_markdown(&crate::messages::review::not_sent(&why));
    Some(why)
}

/// Starts reviewing `highlights` in the running game, or in one DoD Studio
/// starts for it. `fast_forward_gap` (#665) and `start_from` (#1142): see
/// [`format_queue`]. `review_id`: the page's own number for this review, which
/// its `started` event says back.
#[tauri::command]
pub async fn start_highlight_review(
    app: AppHandle,
    highlights: Vec<ReviewHighlight>,
    fast_forward_gap: Option<f64>,
    start_from: Option<f64>,
    review_id: u64,
) -> Result<ReviewStarted, String> {
    let count = highlights.len();
    let settings = crate::game_process_manager::saved_settings(&app);
    let launch = crate::game_process_manager::launch_config(
        &settings,
        &crate::game_process_manager::LaunchRequest::default(),
    );
    // A demo over the engine's entity limit plays a trimmed copy (#207), and
    // a protocol-47 one, which viewdemo refuses, a converted copy (#1549):
    // the latest review's once the game has the queue.
    let preparing = app.clone();
    let game_path = launch.game_path.clone();
    let (highlights, copies, originals) =
        crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
            crate::review_copies::prepare(&preparing, highlights, &game_path)
        }))
        .await?;
    emit_waiting(
        &app,
        CopiesFor::Review,
        crate::messages::review::SENDING_TO_GAME,
    );
    let queue = crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let queue = native::shared::paths::get_appdata_dir().join(QUEUE_FILE);
        let text = format_queue(&highlights, fast_forward_gap, start_from);
        let text = with_id(&text, review_id);
        // With each demo's file as it is now: a long review opens the last
        // ones hours from here (#1978).
        let text = native::patch::handed_demos::review_with_checks(&text);
        std::fs::write(&queue, text).map_err(crate::messages::could_not_write_review_queue)?;
        Ok(queue)
    }))
    .await?;
    let line = review_lines(&queue, settings.players.use_in_game);
    let originals = std::sync::Arc::new(originals);
    let sent = {
        let line = line.clone();
        let originals = std::sync::Arc::clone(&originals);
        crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
            // Only a game started with the settings Launch Game would use now
            // (#666). The frontend asks about any other before calling this,
            // so a mismatch here means it changed in between.
            match check_running_game(&launch.launch_settings()) {
                RunningGameCheck::None => Ok(None),
                RunningGameCheck::Match { pid } => send_to_game(pid, &line, &originals),
                RunningGameCheck::Mismatch { .. } => {
                    Err(crate::messages::REVIEW_GAME_LAUNCH_SETTINGS_DIFFER.to_string())
                }
            }
        }))
        .await?
    };
    let (pid, launched) = match sent {
        Some(pid) => (pid, false),
        None => {
            if !native::sys::process::game_pids().is_empty() {
                return Err(crate::messages::REVIEW_GAME_NOT_FROM_STUDIO.to_string());
            }
            emit_waiting(
                &app,
                CopiesFor::Review,
                crate::messages::review::STARTING_GAME,
            );
            let watch = crate::game_process_manager::launch_game_watched(app.clone()).await?;
            let pid =
                crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
                    wait_and_send(
                        &line,
                        LAUNCH_WAIT,
                        || watch.failed(),
                        |lines| {
                            send_to_any_game(native::sys::process::game_pids(), lines, &originals)
                        },
                    )
                }))
                .await?;
            (pid, true)
        }
    };
    crate::review_copies::sent(copies);
    // A watch that came in meanwhile lets go of the events pipe too.
    crate::watch_in_game::let_go_of_the_game();
    native::log_markdown(&crate::messages::review::highlights_sent(
        count, pid, launched,
    ));
    *lock_or_recover(&REVIEW_ID) = Some(review_id);
    ensure_listener(app, pid);
    Ok(ReviewStarted {
        pid,
        launched,
        count,
    })
}

/// The page's event for a review the game asked for (#1142): a
/// `game_review_requests::ReviewRequest`, which the page answers through
/// [`game_review_progress`] and [`game_review_finished`].
const GAME_REQUEST_EVENT: &str = "game_review_request";

/// Hands every review the in-game Review tab asks for to the page, which
/// starts it as its Review highlights button would (#1142).
pub fn serve_game_requests(app: AppHandle) {
    use native::sys::game_review_requests::{ReviewUpdate, report, set_review_handler};
    set_review_handler(move |request| {
        let id = request.id;
        if let Err(e) = app.emit(GAME_REQUEST_EVENT, request) {
            report(
                id,
                ReviewUpdate::Failed(crate::messages::game_review_not_handed_on(e)),
            );
        }
    });
}

/// Tells the game what DoD Studio is doing about its review request `id`.
/// Cheap (a channel send), so it runs on the main thread.
#[tauri::command]
pub fn game_review_progress(id: u64, text: String) {
    native::sys::game_review_requests::report(
        id,
        native::sys::game_review_requests::ReviewUpdate::Progress(text),
    );
}

/// Tells the game its review request `id` has started (`error` none) or
/// why it couldn't.
#[tauri::command]
pub fn game_review_finished(id: u64, error: Option<String>) {
    use native::sys::game_review_requests::{ReviewUpdate, report};
    report(id, error.map_or(ReviewUpdate::Done, ReviewUpdate::Failed));
}

/// Ends the review in the game being read; its answers so far are already in.
#[tauri::command]
pub async fn stop_highlight_review() -> Result<(), String> {
    let pid = *lock_or_recover(&LISTENING);
    let Some(pid) = pid else { return Ok(()) };
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        game_remote::send_console_commands(pid, &["ds_demo_review stop".to_string()])
            .map(|_| ())
            .map_err(crate::messages::failed_to_send_review)
    }))
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use crate::test_support::{CheckedDemo, FakeGame};

    /// No hook DLL: the review is refused, naming the file and the folder it
    /// was looked for in, and goes ahead once it's there (#2273).
    #[test]
    fn a_review_without_the_hook_dll_names_the_file_and_folder() {
        let dir = crate::test_support::Scratch::new("review_no_hook_dll");
        let hlae = dir.path().join("HLAE.exe").display().to_string();
        let dll = dir.path().join(native::patch::batch_reuse::HOOK_DLL_NAME);
        let check = || review_hook_dll_missing(hlae.clone(), Some(dll.display().to_string()));
        let why = check().expect("there is none");
        assert!(why.contains("dodstudio_goldsrc_hooks.dll"), "{why}");
        assert!(why.contains(&dir.path().display().to_string()), "{why}");
        assert!(why.contains("Review needs it"), "{why}");
        std::fs::write(&dll, b"dll").unwrap();
        assert_eq!(check(), None);
    }

    #[test]
    fn the_start_line_quotes_the_queue_with_forward_slashes() {
        let line = start_line(std::path::Path::new(
            r"C:\Users\me\AppData\Roaming\dod-studio\review_queue.tsv",
        ));
        assert_eq!(
            line,
            "ds_demo_review start \"C:/Users/me/AppData/Roaming/dod-studio/review_queue.tsv\""
        );
        assert!(game_remote::check_command(&line).is_ok());
    }

    /// The Players tab's box goes first, so the review's first highlight
    /// already plays with it (#428).
    #[test]
    fn a_review_sends_the_players_box_before_it_starts() {
        let queue = std::path::Path::new("C:/q.tsv");
        assert_eq!(
            review_lines(queue, true),
            ["ds_player_overrides 1", "ds_demo_review start \"C:/q.tsv\""]
        );
        assert_eq!(review_lines(queue, false)[0], "ds_player_overrides 0");
        for line in review_lines(queue, true) {
            assert!(game_remote::check_command(&line).is_ok(), "{line}");
        }
    }

    /// A launch that failed (Steam's box, the game gone) ends the wait at
    /// once instead of after two minutes (#1598).
    #[test]
    fn the_wait_ends_as_soon_as_the_launch_has_failed() {
        let started = Instant::now();
        let result = wait_and_send(&[], LAUNCH_WAIT, || true, |_| Ok(None));
        assert_eq!(
            result,
            Err(crate::messages::REVIEW_GAME_CLOSED_AT_START.to_string())
        );
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    /// Waits for a game that takes commands from the third try on;
    /// `meanwhile` runs just before that try.
    #[cfg(windows)]
    fn send_to_starting_game(
        originals: &CheckedDemos,
        meanwhile: impl Fn(),
    ) -> (Result<u32, String>, FakeGame) {
        let pid = FakeGame::unused_pid();
        let tries = std::cell::Cell::new(0);
        let game = std::cell::OnceCell::new();
        let sent = wait_and_send(
            &["echo a".to_string()],
            LAUNCH_WAIT,
            || false,
            |lines| {
                tries.set(tries.get() + 1);
                if tries.get() == 3 {
                    meanwhile();
                    game.get_or_init(|| FakeGame::start_as(pid));
                }
                send_to_any_game(vec![pid], lines, originals)
            },
        );
        (sent, game.into_inner().expect("the game started"))
    }

    /// #1962: the game takes a while to start, and a demo replaced meanwhile
    /// is another file than the one checked.
    #[cfg(windows)]
    #[test]
    fn a_demo_replaced_while_the_game_starts_stops_the_review() {
        let demo = CheckedDemo::new("review_replaced");
        let (sent, game) = send_to_starting_game(&demo.originals, || demo.replace());
        let line = sent.unwrap_err();
        assert!(line.starts_with("a.dem could not be read"), "{line}");
        assert_eq!(game.received(), "");
    }

    /// The demos are looked at once, when the game takes commands, not at each
    /// try: a writer that is done by then is no reason to refuse.
    #[cfg(windows)]
    #[test]
    fn a_demo_open_for_writing_only_while_the_game_starts_does_not_stop_the_review() {
        let demo = CheckedDemo::new("review_writer_done");
        let writer = std::fs::File::options().append(true).open(&demo.path);
        let writer = std::cell::Cell::new(Some(writer.unwrap()));
        let (sent, game) = send_to_starting_game(&demo.originals, || drop(writer.take()));
        assert_eq!(sent, Ok(game.pid));
        assert_eq!(game.received(), "echo a\n");
    }

    #[cfg(windows)]
    #[test]
    fn a_demo_replaced_before_it_goes_to_the_open_game_stops_the_review() {
        let demo = CheckedDemo::new("review_open_game");
        let game = FakeGame::start();
        demo.replace();
        let sent = send_to_game(game.pid, &["echo a".to_string()], &demo.originals);
        let line = sent.unwrap_err();
        assert!(line.starts_with("a.dem could not be read"), "{line}");
        assert_eq!(game.received(), "");
    }

    /// A game that took commands as its launch was marked failed still gets
    /// the review.
    #[test]
    fn the_wait_sends_to_a_game_that_listens_though_its_launch_failed() {
        assert_eq!(
            wait_and_send(&[], LAUNCH_WAIT, || true, |_| Ok(Some(7))),
            Ok(7)
        );
    }

    /// A healthy launch keeps waiting until the game listens.
    #[test]
    fn the_wait_keeps_trying_until_a_healthy_game_listens() {
        let tries = std::cell::Cell::new(0);
        let result = wait_and_send(
            &[],
            LAUNCH_WAIT,
            || false,
            |_| {
                tries.set(tries.get() + 1);
                Ok((tries.get() == 2).then_some(9))
            },
        );
        assert_eq!(result, Ok(9));
    }

    #[test]
    fn the_wait_gives_up_after_its_time() {
        let result = wait_and_send(&[], Duration::ZERO, || false, |_| Ok(None));
        assert_eq!(
            result,
            Err(crate::messages::REVIEW_GAME_DID_NOT_START.to_string())
        );
    }
}
