// messages/review.rs
// Activity-log and status lines of a review from the game (`review_manager.rs`) (#237).

use native::utils::plural::{counted, plural};
use std::fmt::Display;

pub fn game_closed(pid: u32) -> String {
    format!("[review] game {pid} has closed; no more answers to read")
}

pub fn reading_answers(pid: u32) -> String {
    format!("[review] reading answers from game {pid}")
}

/// One answer line the game sent, trimmed.
pub fn answer_line(line: impl Display) -> String {
    format!("[review] {line}")
}

/// The game ended the review because `demo` did not load in three minutes
/// and stopped that load (#1994).
pub fn load_timed_out(demo: &str) -> String {
    format!(
        "[review] the game stopped loading {demo} after three minutes and ended the review; a demo on a cloud drive loads slowly in the game (#1993): copy it to a local disk and review again"
    )
}

pub fn highlights_sent(count: impl Display, pid: u32, launched: bool) -> String {
    format!(
        "[review] {} sent to game {pid} (launched: {launched})",
        counted(count, "highlight", "highlights")
    )
}

/// A review starts making the copies its demos play from (`review_copies`).
pub fn checking_demos(demos: usize, engine: &str, limit: u32) -> String {
    format!(
        "[review] checking {} for the copies the game plays: trimmed over the {engine} engine's {limit} entities, converted if protocol 47",
        counted(demos, "demo", "demos")
    )
}

/// A review with no hook DLL to run it (#2273). Where it was looked for and
/// the fix are Start Capture Batch's (`hook_dll_missing_for`).
pub fn needs_hook_dll(file: impl Display, folder: impl Display, dev_build: bool) -> String {
    super::capture::hook_dll_missing_for(
        "Review needs it to play the highlights in the game",
        file,
        folder,
        dev_build,
    )
}

/// The page's line while the queue goes to a running game.
pub const SENDING_TO_GAME: &str = "Sending the review to the game…";

/// The page's line while the review waits for the game it started.
pub const STARTING_GAME: &str = "Starting the game for the review…";

/// `read`: the demos read through to count their entities or trim them; the
/// others' counts (or copies) were kept from an earlier read.
pub fn demos_checked(
    demos: usize,
    read: usize,
    with_copy: usize,
    took: std::time::Duration,
) -> String {
    let took = native::utils::duration_text::duration_text(took.as_secs_f64());
    format!(
        "[review] {} checked in {took}: {read} read through for their entities, {} known from an earlier read, {with_copy} {} a copy",
        counted(demos, "demo", "demos"),
        demos.saturating_sub(read),
        plural(with_copy, "plays", "play")
    )
}

/// A review that didn't start because a demo can't play: `line` says which
/// and why.
pub fn not_started(line: impl Display, took: std::time::Duration) -> String {
    let took = native::utils::duration_text::duration_text(took.as_secs_f64());
    format!("[review] not started after {took}: {line}")
}

/// A review whose demos were all checked, not sent to the game because one
/// changed since: `line` says which.
pub fn not_sent(line: &str) -> String {
    format!("[review] not sent to the game: {line}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_lines_keep_their_wording() {
        assert_eq!(
            game_closed(4),
            "[review] game 4 has closed; no more answers to read"
        );
        assert_eq!(reading_answers(4), "[review] reading answers from game 4");
        assert_eq!(answer_line("ended"), "[review] ended");
        assert_eq!(
            highlights_sent(2, 4, true),
            "[review] 2 highlights sent to game 4 (launched: true)"
        );
        assert_eq!(
            checking_demos(3, "pre-Anniversary", 256),
            "[review] checking 3 demos for the copies the game plays: trimmed over the pre-Anniversary engine's 256 entities, converted if protocol 47"
        );
        let took = std::time::Duration::from_millis(2500);
        assert!(
            demos_checked(3, 2, 1, took).starts_with("[review] 3 demos checked in "),
            "{}",
            demos_checked(3, 2, 1, took)
        );
        assert!(demos_checked(3, 2, 1, took).ends_with(
            ": 2 read through for their entities, 1 known from an earlier read, 1 plays a copy"
        ));
        assert!(not_sent("a.dem changed").ends_with(": a.dem changed"));
        assert!(not_started("a.dem can't play", took).ends_with(": a.dem can't play"));
    }
}
