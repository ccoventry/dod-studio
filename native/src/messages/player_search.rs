//! Find by Player's text (#2061, `player_search/`): its errors and its
//! activity-log lines.

use std::fmt::Display;

/// A file a search found that does not start like a demo.
pub const NOT_A_DEMO: &str = "not a demo (it does not start with HLDEMO)";

/// A demo whose read the search's Cancel stopped.
pub const CANCELLED: &str = "the search was cancelled";

/// A second search while one runs.
pub const ALREADY_RUNNING: &str = "a Find by Player search is already running";

/// The cache file could not be written.
pub fn cache_not_saved(file: &impl Display, error: &impl Display) -> String {
    format!("[find by player] could not save the search cache {file}: {error}")
}

/// A search starts.
pub fn started_line(folders: usize, query_is_steam_id: bool) -> String {
    let by = if query_is_steam_id {
        "a SteamID"
    } else {
        "a name"
    };
    format!("[find by player] searching {folders} folder(s) for {by}")
}

/// What a search found and how long it took.
pub fn ended_line(outcome: &crate::player_search::SearchOutcome) -> String {
    let how = if outcome.cancelled {
        "cancelled"
    } else {
        "done"
    };
    let mut line = format!(
        "[find by player] {how} in {} ms: {} demo file(s) found, {} copies skipped, {} from the cache, {} read, {} match(es)",
        outcome.elapsed_ms,
        outcome.demos_found,
        outcome.copies_skipped,
        outcome.from_cache,
        outcome.read_now,
        outcome.matches.len(),
    );
    if outcome.in_cloud > 0 {
        line.push_str(&format!(", {} left in the cloud", outcome.in_cloud));
    }
    if outcome.unreadable > 0 {
        line.push_str(&format!(
            ", {} unreadable (first: {})",
            outcome.unreadable,
            outcome.unreadable_examples.join(", ")
        ));
    }
    line
}

/// A search that could not run at all.
pub fn failed_line(error: &impl Display) -> String {
    format!("[find by player] the search failed: {error}")
}
