//! The activity-log lines of the demos Studio remembers (#1584, `known_demos.rs`).

use std::fmt::Display;

use crate::utils::plural::counted;

/// A scan's demos were written to the memory.
pub fn remembered(demos: usize) -> String {
    format!(
        "[known demos] remembered {} from the scan",
        counted(demos, "demo", "demos")
    )
}

/// The memory could not be written.
pub fn not_saved(file: &impl Display, error: &impl Display) -> String {
    format!("[known demos] could not save {file}: {error}")
}

/// Other copies of `asked` demos were looked for.
pub fn looked(asked: usize, with_copies: usize, forgotten: usize, ms: u128) -> String {
    let forgotten = if forgotten == 0 {
        String::new()
    } else {
        format!(
            "; {} gone or changed, forgotten",
            counted(forgotten, "file", "files")
        )
    };
    format!(
        "[known demos] looked for other copies of {}: {with_copies} with one{forgotten}, in {ms} ms",
        counted(asked, "demo", "demos")
    )
}

/// The other demos of an opened demo's match were looked for.
pub fn match_looked(is_hltv: bool, found: usize, ms: u128) -> String {
    let kind = if is_hltv { "POV" } else { "HLTV" };
    format!(
        "[known demos] looked for the {kind} demos of the open demo's match: {found} found, in {ms} ms"
    )
}
