//! Errors of the trimmed copy cache (`patch/trimmed_copies.rs`).

use std::fmt::Display;

/// The trimmed copy could not be saved.
pub fn could_not_be_saved(path: impl Display, err: impl Display) -> String {
    format!("it could not be saved to {path}: {err}")
}

/// Why a demo with nothing in it isn't taken as one under the limit.
pub const NO_FRAMES: &str = "it has no frames in it";

/// Why a demo that isn't the file that was checked any more isn't played.
pub const CHANGED_WHILE_CHECKED: &str = "it changed while it was being checked";

/// Why a demo another program has open for writing isn't played.
pub const BEING_WRITTEN: &str = "another program is still writing it";

/// Why a damaged demo without a modified time isn't played.
pub const DAMAGED_WITHOUT_TIME: &str = "it is damaged partway, and its drive gives no modified time, so a damaged demo can't be told from one still being copied";

/// A damaged demo the game plays up to its damage. `read_up_to`: "read up to
/// 2:05".
pub fn damaged_demo_plays(
    demo: impl Display,
    read_up_to: impl Display,
    count: u32,
    limit: u32,
) -> String {
    format!(
        "⚠️ **Damaged demo** — `{demo}` is damaged partway ({read_up_to}). The part that can be read has up to {count} entities in one snapshot, \
         within the engine's {limit}, so it plays as it is; what comes after the damage wasn't counted."
    )
}

/// Why a damaged demo over the limit can't play: the trim needs a whole demo.
pub fn damaged_over(peak: u32, repairable: bool) -> String {
    let way_out = if repairable {
        "Repair it (Damaged · Repair on its row in the Master Demo Queue) and it can be trimmed"
    } else {
        "Repair can't fix this damage"
    };
    format!(
        "it is damaged partway, with up to {peak} entities in one snapshot before the damage, and a damaged demo can't be trimmed. {way_out}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_demos_lines_say_what_was_counted_and_name_repair_only_when_it_helps() {
        let plays = damaged_demo_plays("a.dem", "read up to 2:05", 94, 256);
        assert!(plays.contains("`a.dem` is damaged partway (read up to 2:05)"));
        assert!(plays.contains("The part that can be read has up to 94 entities"));
        assert!(plays.contains("what comes after the damage wasn't counted"));
        assert!(damaged_over(300, true).contains("Damaged · Repair"));
        assert!(damaged_over(300, false).ends_with("Repair can't fix this damage"));
    }
}
