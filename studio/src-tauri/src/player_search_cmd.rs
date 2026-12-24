//! Find by Player's two commands (#2061): run a search
//! (`native::player_search`) with `player_search_progress` events, and stop
//! it. One search at a time.

use lock_recover::lock_or_recover;
use native::player_search::{SearchOutcome, SearchRequest, matching::PlayerQuery};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::Emitter;

static RUNNING: AtomicBool = AtomicBool::new(false);
static CANCEL: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

/// Clears [`RUNNING`] however the search ends, a panic included.
struct RunningGuard;

impl Drop for RunningGuard {
    fn drop(&mut self) {
        RUNNING.store(false, Ordering::Release);
    }
}

/// Marks a search as running; `None` when one already is.
fn try_start() -> Option<RunningGuard> {
    (!RUNNING.swap(true, Ordering::AcqRel)).then_some(RunningGuard)
}

/// Searches `request.folders` for demos the player is in; resolves with the
/// outcome (a cancelled one too). Progress arrives as `player_search_progress`
/// events, at most every 33 ms. Logs its start and end to the activity log.
/// Fails when a search is already running.
#[tauri::command]
pub async fn find_demos_by_player(
    app: tauri::AppHandle,
    request: SearchRequest,
) -> Result<SearchOutcome, String> {
    let Some(guard) = try_start() else {
        return Err(native::messages::player_search::ALREADY_RUNNING.to_string());
    };
    let cancel = Arc::new(AtomicBool::new(false));
    *lock_or_recover(&CANCEL) = Some(cancel.clone());
    native::log_markdown(&native::messages::player_search::started_line(
        request.folders.len(),
        matches!(request.query, PlayerQuery::SteamId(_)),
    ));
    let result = crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        let _guard = guard;
        native::player_search::search(
            &request,
            &native::player_search::roster_cache::cache_file(),
            &cancel,
            &|progress| {
                let _ = app.emit("player_search_progress", progress);
            },
        )
    }))
    .await;
    match &result {
        Ok(outcome) => native::log_markdown(&native::messages::player_search::ended_line(outcome)),
        Err(e) => native::log_markdown(&native::messages::player_search::failed_line(e)),
    }
    result
}

/// Stops the running search after the demos it is on.
#[tauri::command]
pub fn cancel_player_search() {
    if let Some(cancel) = lock_or_recover(&CANCEL).as_ref() {
        cancel.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_search_is_refused_until_the_first_ends() {
        let first = try_start().expect("nothing running yet");

        assert!(try_start().is_none(), "one search at a time");
        drop(first);
        assert!(try_start().is_some(), "free again once the first ends");
    }
}
