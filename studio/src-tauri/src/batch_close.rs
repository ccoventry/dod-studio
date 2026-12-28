// batch_close.rs
// What Studio's close prompt needs to know about a running batch (#545).
//
// After Start, Studio launches the game, waits for the hook's pipe and sends
// the batch's start about 5 s later, or sooner in a game that was already open
// (`native::game_handoff`). Closed in that window, Studio would leave the game at its main menu with no batch. So on
// close, `batch_close_prompt.js` waits here, a bounded time, for the start to
// reach the game: then the batch runs without Studio and the next start's
// catch-up marks it. If it never gets there, the prompt says the batch has not
// started and closing cancels it. An OBS batch never runs without Studio, which
// starts and stops OBS for each clip (#1981), so its close is asked at once and
// cancels it too.

use lock_recover::lock_or_recover;
use native::game_handoff::{BatchStart, StartState};
use native::patch::CaptureMode;
use serde::Serialize;
use std::time::{Duration, Instant};

use crate::capture_manager::CaptureManager;

/// How often the wait looks again: the user is waiting on a closing window.
const POLL: Duration = Duration::from_millis(100);
/// The longest a close waits, whatever the frontend asks for.
const MAX_WAIT: Duration = Duration::from_secs(60);

/// Waits while the start is still on its way to the game (`Pending`), up to
/// `timeout`, and returns where it stands then. Stops early once `running`
/// says the batch is over (it ended or was cancelled).
fn wait_for_start(
    start: &BatchStart,
    timeout: Duration,
    poll: Duration,
    running: impl Fn() -> bool,
) -> StartState {
    let began = Instant::now();
    loop {
        let state = start.get();
        if state != StartState::Pending || !running() || began.elapsed() >= timeout {
            return state;
        }
        std::thread::sleep(poll);
    }
}

/// What the close prompt (`batch_close_prompt.js`) is told of the running
/// batch, by the snake_case names it compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseState {
    Preparing,
    Pending,
    Sent,
    NotNeeded,
    /// An OBS batch, which can't go on without Studio (#1981).
    NeedsStudio,
    Failed,
    /// No batch runs.
    NotRunning,
}

impl From<StartState> for CloseState {
    fn from(start: StartState) -> Self {
        match start {
            StartState::Preparing => Self::Preparing,
            StartState::Pending => Self::Pending,
            StartState::Sent => Self::Sent,
            StartState::NotNeeded => Self::NotNeeded,
            StartState::Failed => Self::Failed,
        }
    }
}

/// What the close prompt is told of a batch whose start stands at `start`:
/// where it stands, except that an OBS batch (`obs`) is `NeedsStudio` unless
/// its start failed. Without Studio nothing starts or stops OBS, and the game
/// ends the batch once Studio is gone, so whether its start reached the game
/// changes nothing (#1981).
fn close_state(start: StartState, obs: bool) -> CloseState {
    if obs && start != StartState::Failed {
        CloseState::NeedsStudio
    } else {
        start.into()
    }
}

/// The running batch's start, once it is no longer on its way or
/// `timeout_ms` has passed, or `NeedsStudio` for an OBS batch at once
/// (#1981), or `NotRunning` when no batch runs.
#[tauri::command]
pub async fn wait_for_batch_start(
    state: tauri::State<'_, CaptureManager>,
    timeout_ms: u64,
) -> Result<CloseState, String> {
    if !state.is_running() {
        return Ok(CloseState::NotRunning);
    }
    let obs = lock_or_recover(&state.last_config)
        .as_ref()
        .is_some_and(|config| config.capture_mode == CaptureMode::Obs);
    // Waiting for an OBS batch's start buys nothing: it needs Studio either
    // way (#1981 review).
    if obs {
        return Ok(close_state(state.batch_start.get(), true));
    }
    let start = std::sync::Arc::clone(&state.batch_start);
    let is_running = std::sync::Arc::clone(&state.is_running);
    let cancel = std::sync::Arc::clone(&state.cancel_token);
    let timeout = Duration::from_millis(timeout_ms).min(MAX_WAIT);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let running =
            || *lock_or_recover(&is_running) && !cancel.load(std::sync::atomic::Ordering::Relaxed);
        let state = wait_for_start(&start, timeout, POLL, running);
        if state == StartState::Pending {
            native::log_markdown(&crate::messages::batch::start_not_reached_on_close(
                timeout.as_secs(),
            ));
        }
        Ok(close_state(state, false))
    }))
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const FAST: Duration = Duration::from_millis(5);

    #[test]
    fn a_start_already_sent_or_not_needed_answers_at_once() {
        for state in [
            StartState::Sent,
            StartState::NotNeeded,
            StartState::Preparing,
        ] {
            let start = BatchStart::default();
            start.set(state);
            let began = Instant::now();
            assert_eq!(
                wait_for_start(&start, Duration::from_secs(10), FAST, || true),
                state
            );
            assert!(began.elapsed() < Duration::from_secs(1));
        }
    }

    /// #1981: an OBS batch can't go on without Studio, so the prompt never
    /// offers to leave it capturing, and its start is not waited for: before
    /// the start reaches the game it needs Studio too (review). Only a start
    /// that failed is told as it stands, as for any batch.
    #[test]
    fn an_obs_batch_that_runs_in_the_game_still_needs_studio() {
        for state in [
            StartState::Preparing,
            StartState::Pending,
            StartState::Sent,
            StartState::NotNeeded,
        ] {
            assert_eq!(close_state(state, true), CloseState::NeedsStudio);
            assert_eq!(close_state(state, false), CloseState::from(state));
        }
        assert_eq!(close_state(StartState::Failed, true), CloseState::Failed);
    }

    /// #1981 review: the close states reach the prompt by the names it
    /// compares, a start's own name included.
    #[test]
    fn the_close_states_reach_the_prompt_by_their_snake_case_names() {
        let wire = |state: CloseState| serde_json::to_value(state).unwrap();
        for state in [
            StartState::Preparing,
            StartState::Pending,
            StartState::Sent,
            StartState::NotNeeded,
            StartState::Failed,
        ] {
            assert_eq!(wire(state.into()), state.as_str());
        }
        assert_eq!(wire(CloseState::NeedsStudio), "needs_studio");
        assert_eq!(wire(CloseState::NotRunning), "not_running");
    }

    #[test]
    fn a_pending_start_is_waited_for_until_it_is_sent() {
        let start = Arc::new(BatchStart::default());
        start.set(StartState::Pending);
        let sender = Arc::clone(&start);
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            sender.set(StartState::Sent);
        });
        assert_eq!(
            wait_for_start(&start, Duration::from_secs(10), FAST, || true),
            StartState::Sent
        );
        handle.join().unwrap();
    }

    #[test]
    fn a_start_that_never_comes_gives_up_at_the_timeout() {
        let start = BatchStart::default();
        start.set(StartState::Pending);
        let began = Instant::now();
        assert_eq!(
            wait_for_start(&start, Duration::from_millis(40), FAST, || true),
            StartState::Pending
        );
        assert!(began.elapsed() >= Duration::from_millis(40));
    }

    #[test]
    fn a_batch_that_ends_stops_the_wait() {
        let start = BatchStart::default();
        start.set(StartState::Pending);
        let began = Instant::now();
        assert_eq!(
            wait_for_start(&start, Duration::from_secs(10), FAST, || false),
            StartState::Pending
        );
        assert!(began.elapsed() < Duration::from_secs(1));
    }
}
