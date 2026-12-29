//! Find by Player's text (#2061, `player_search/`): its errors and its
//! activity-log lines.

use std::fmt::Display;

use crate::utils::plural::{counted, plural};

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
    format!(
        "[find by player] searching {} for {by}",
        counted(folders, "folder", "folders")
    )
}

/// What a search found and how long it took.
pub fn ended_line(outcome: &crate::player_search::SearchOutcome) -> String {
    let how = if outcome.cancelled {
        "cancelled"
    } else {
        "done"
    };
    let mut line = format!(
        "[find by player] {how} in {} ms: {} found, {} skipped, {} from the cache, {} read, {}",
        outcome.elapsed_ms,
        counted(outcome.demos_found, "demo file", "demo files"),
        counted(outcome.copies_skipped, "copy", "copies"),
        outcome.from_cache,
        outcome.read_now,
        counted(outcome.matches.len(), "match", "matches"),
    );
    if outcome.test_demos > 0 {
        line.push_str(&format!(
            ", {} left out",
            counted(outcome.test_demos, "test demo", "test demos")
        ));
    }
    if outcome.starts_read > 0 {
        line.push_str(&format!(
            ", {} read for the new grouping",
            counted(outcome.starts_read, "start", "starts")
        ));
    }
    if outcome.starts_unread > 0 {
        line.push_str(&format!(
            ", {} could not be read, tried again next search",
            counted(outcome.starts_unread, "start", "starts")
        ));
        if let Some(error) = &outcome.first_start_error {
            line.push_str(&format!(" (first: {error})"));
        }
    }
    let other_lengths: usize = outcome.matches.iter().map(|m| m.other_lengths.len()).sum();
    if other_lengths > 0 {
        line.push_str(&format!(
            ", {other_lengths} other {} of a listed recording folded into its row",
            plural(other_lengths, "length", "lengths")
        ));
    }
    let same_matches = outcome
        .matches
        .iter()
        .filter_map(|m| m.same_match)
        .collect::<std::collections::HashSet<_>>()
        .len();
    if same_matches > 0 {
        line.push_str(&format!(
            ", {} with more than one recording listed together",
            counted(same_matches, "match", "matches")
        ));
    }
    if outcome.in_cloud > 0 {
        line.push_str(&format!(
            ", {} left in the cloud",
            counted(outcome.in_cloud, "demo file", "demo files")
        ));
    }
    if outcome.unreadable > 0 {
        line.push_str(&format!(
            ", {} unreadable (first: {})",
            outcome.unreadable,
            outcome.unreadable_examples.join(", ")
        ));
    }
    if !outcome.folders_not_found.is_empty() {
        line.push_str(&format!(
            ", {} not found or could not be opened: {}",
            plural(outcome.folders_not_found.len(), "folder", "folders"),
            outcome.folders_not_found.join(", ")
        ));
    }
    line
}

/// A search that could not run at all.
pub fn failed_line(error: &impl Display) -> String {
    format!("[find by player] the search failed: {error}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_line_names_a_folder_that_was_not_there() {
        let outcome = crate::player_search::SearchOutcome {
            folders_not_found: vec![r"H:\demos".to_string()],
            ..Default::default()
        };

        assert!(
            ended_line(&outcome).ends_with(r", folder not found or could not be opened: H:\demos")
        );
    }

    #[test]
    fn the_end_line_counts_the_test_demos_left_out() {
        let mut outcome = crate::player_search::SearchOutcome::default();
        assert!(!ended_line(&outcome).contains("left out"));
        outcome.test_demos = 2;
        assert!(ended_line(&outcome).contains(", 2 test demos left out"));
    }

    #[test]
    fn the_end_line_counts_the_matches_listed_together() {
        let row = |n: Option<usize>| crate::player_search::DemoMatch {
            path: String::new(),
            copies: Vec::new(),
            key: String::new(),
            end: None,
            kind: crate::player_search::matching::MatchKind::Recorded,
            demo_type: crate::player_search::roster::DemoType::Pov,
            map: String::new(),
            maps: Vec::new(),
            length_secs: None,
            recorder_name: None,
            recorder_id: None,
            recorder_names: Vec::new(),
            hltv_name: None,
            player_name: String::new(),
            other_lengths: Vec::new(),
            same_match: n,
        };
        let outcome = crate::player_search::SearchOutcome {
            matches: vec![
                row(Some(1)),
                row(Some(1)),
                row(None),
                row(Some(2)),
                row(Some(2)),
            ],
            ..Default::default()
        };

        assert!(
            ended_line(&outcome)
                .contains(", 2 matches with more than one recording listed together"),
            "{}",
            ended_line(&outcome)
        );
        let alone = crate::player_search::SearchOutcome {
            matches: vec![row(None)],
            ..Default::default()
        };
        assert!(!ended_line(&alone).contains("listed together"));
    }
}
