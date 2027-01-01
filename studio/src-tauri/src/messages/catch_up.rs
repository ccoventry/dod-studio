// messages/catch_up.rs
// Activity-log lines of the catch-up for a batch that ran while Studio was
// closed (`batch_catch_up.rs`, `catch_up_takes.rs`, `catch_up_forget.rs`). Each
// function returns the line only; the caller still writes it to the log (#237).

use native::utils::plural::{counted, plural};
use std::fmt::Display;

// ── batch_marks.rs ───────────────────────────────────────────────────────

/// A batch that was dealt with, but whose marks never reached the project.
pub fn marks_never_saved(session: impl Display) -> String {
    format!(
        "[batch-marks] session {session}: the marks on what it captured were never saved in its project; making them again"
    )
}

/// The same, with its project on a drive that isn't there.
pub fn marks_wait_for_project(session: impl Display, folder: impl Display) -> String {
    format!(
        "[batch-marks] session {session}: its marks were never saved, and its project's folder {folder} is not there now; a later start makes them"
    )
}

/// Verdicts of another DoD Studio version.
pub fn verdicts_not_read(session: impl Display, clips: usize) -> String {
    format!(
        "[batch-marks] session {session}: this version can't read what was found of {}",
        counted(clips, "clip", "clips")
    )
}

/// The manifest that says a batch's marks are saved could not be written.
pub fn marks_saved_not_noted(session: impl Display, err: impl Display) -> String {
    format!(
        "[batch-marks] session {session}: could not note that its marks are saved, so the next start makes them again: {err}"
    )
}

// ── catch_up_takes.rs ────────────────────────────────────────────────────

/// The game's console log holds no run of the batch.
pub fn console_log_has_no_run(session: impl Display, log_path: impl Display) -> String {
    format!(
        "[batch-catch-up] session {session}: the game's console log at {log_path} has no run of this batch; \
         judging its takes by what they hold"
    )
}

/// A clip that was recording when the game closed.
pub fn recording_when_game_closed(take_key: impl Display, take_folder: impl Display) -> String {
    format!(
        "[batch-catch-up] {take_key} was recording when the game closed (its console log has no \
         STOP_RECORD for it): not counted as captured. Its partial take is left at {take_folder}"
    )
}

/// A take found unfinished on disk after the game closed.
pub fn cut_short_when_game_closed(take_key: impl Display, take_folder: impl Display) -> String {
    format!(
        "[batch-catch-up] {take_key} was cut short when the game closed: not counted as captured. Its partial take is left at {take_folder}"
    )
}

/// A take cut short for the reason in `why`.
pub fn cut_short_because(
    take_key: impl Display,
    why: impl Display,
    take_folder: impl Display,
) -> String {
    format!(
        "[batch-catch-up] {take_key} {why}: not counted as captured. The take is left at {take_folder}"
    )
}

// ── batch_catch_up.rs ────────────────────────────────────────────────────

/// Takes a session that ran while Studio was closed recorded on another
/// capture drive than its manifest file says: a clip sent there just before
/// Studio closed (#1489).
pub fn moved_takes_found(session: impl Display, count: usize) -> String {
    format!(
        "[batch-catch-up] session {session}: {} not where the manifest said; found {} on another capture drive of the batch",
        plural(count, "1 take was", &format!("{count} takes were")),
        plural(count, "it", "them")
    )
}

/// What a session that ran while Studio was closed left on disk.
pub fn session_ran_while_closed(session: impl Display, captured: usize, total: usize) -> String {
    format!(
        "[batch-catch-up] session {session} ran while Studio was closed: {captured}/{total} {} on disk",
        plural(total, "take", "takes")
    )
}

/// A batch left alone because another Studio window is running it, or checking
/// its takes itself.
pub fn another_studio_has_it(session: impl Display) -> String {
    format!(
        "[batch-catch-up] session {session}: another DoD Studio window has it in hand, so its takes are not checked here"
    )
}

/// Clips of a batch left for a later start: `folders`, theirs or the project's,
/// are on drives that aren't there.
pub fn clips_out_of_reach(session: impl Display, count: usize, folders: impl Display) -> String {
    format!(
        "[batch-catch-up] session {session}: {} not be checked, as {folders} can't be reached; a later start checks {}",
        plural(count, "1 clip could", &format!("{count} clips could")),
        plural(count, "it", "them")
    )
}

/// Running games that cannot be capturing a batch.
pub fn games_without_hlae(count: usize) -> String {
    format!(
        "[batch-catch-up] {}, so {} capturing a batch: not waiting for {}",
        plural(
            count,
            "1 running game has no HLAE in it",
            &format!("{count} running games have no HLAE in them")
        ),
        plural(count, "it can't be", "they can't be"),
        plural(count, "it", "them")
    )
}

/// Batches to check once the game closes.
pub fn checking_batches_once_game_closes(count: usize) -> String {
    format!(
        "[batch-catch-up] {} ran while Studio was closed; checking {} takes once the game closes",
        counted(count, "batch", "batches"),
        plural(count, "its", "their")
    )
}

/// The window could not be told the checks are over.
pub fn could_not_tell_window_checked(err: impl Display) -> String {
    format!("[batch-catch-up] Could not tell the window the batch's clips were checked: {err}")
}

/// Why a take OBS started late isn't counted, `ms` after its first frame.
pub fn recording_started_late(ms: impl Display) -> String {
    format!(
        "OBS started recording {ms} ms after the clip's first frame, so the take is missing its opening"
    )
}

/// Why a take whose OBS state file can't be read isn't counted.
pub const OBS_STATE_UNREADABLE: &str =
    "has an OBS state file that can't be read, so whether it is the whole clip can't be told";

/// Why a take that was still recording isn't counted; `how` says what became
/// of it.
pub fn nobody_stopped_the_recording(how: impl Display) -> String {
    format!("{how}, so nobody stopped the recording at the clip's end")
}

// ── catch_up_forget.rs ───────────────────────────────────────────────────

/// Clips that waited for a drive, given up at the user's word. `count` is 0
/// when the batch has been settled since the message about it.
pub fn clips_forgotten(session: impl Display, count: usize) -> String {
    if count == 0 {
        return format!(
            "[batch-catch-up] session {session}: asked to forget its clips, but none waits for a drive any more"
        );
    }
    format!(
        "[batch-catch-up] session {session}: forgot {} that waited for a drive, as asked; no start checks {} again, and no file was deleted",
        counted(count, "clip", "clips"),
        plural(count, "it", "them")
    )
}

/// The waiting clips could not be given up: they still wait.
pub fn clips_not_forgotten(session: impl Display, err: impl Display) -> String {
    format!("[batch-catch-up] session {session}: could not forget its clips: {err}")
}

/// Why the clips can't be given up now, for the user (the page adds that they
/// weren't).
pub const ANOTHER_STUDIO_CHECKS_THEM: &str = "another DoD Studio window is checking them right now";

/// Why the clips can't be given up now, for the user: the batch's file.
pub fn batch_file_not_updated(path: impl Display, err: impl Display) -> String {
    format!("{path} could not be updated: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catch_up_lines_match_their_original_inline_text() {
        assert_eq!(
            console_log_has_no_run("s1", "D:/hl/qconsole.log"),
            "[batch-catch-up] session s1: the game's console log at D:/hl/qconsole.log has no run of this batch; judging its takes by what they hold"
        );
        assert_eq!(
            recording_when_game_closed("k", "D:/t"),
            "[batch-catch-up] k was recording when the game closed (its console log has no STOP_RECORD for it): not counted as captured. Its partial take is left at D:/t"
        );
        assert_eq!(
            cut_short_when_game_closed("k", "D:/t"),
            "[batch-catch-up] k was cut short when the game closed: not counted as captured. Its partial take is left at D:/t"
        );
        assert_eq!(
            cut_short_because("k", "was cut short", "D:/t"),
            "[batch-catch-up] k was cut short: not counted as captured. The take is left at D:/t"
        );
        assert_eq!(
            session_ran_while_closed("s1", 2, 3),
            "[batch-catch-up] session s1 ran while Studio was closed: 2/3 takes on disk"
        );
        assert_eq!(
            clips_out_of_reach("s1", 1, "E:/caps"),
            "[batch-catch-up] session s1: 1 clip could not be checked, as E:/caps can't be reached; a later start checks it"
        );
        assert_eq!(
            clips_forgotten("s1", 1),
            "[batch-catch-up] session s1: forgot 1 clip that waited for a drive, as asked; no start checks it again, and no file was deleted"
        );
        assert_eq!(
            clips_forgotten("s1", 0),
            "[batch-catch-up] session s1: asked to forget its clips, but none waits for a drive any more"
        );
        assert_eq!(
            games_without_hlae(2),
            "[batch-catch-up] 2 running games have no HLAE in them, so they can't be capturing a batch: not waiting for them"
        );
        assert_eq!(
            checking_batches_once_game_closes(1),
            "[batch-catch-up] 1 batch ran while Studio was closed; checking its takes once the game closes"
        );
        assert_eq!(
            could_not_tell_window_checked("gone"),
            "[batch-catch-up] Could not tell the window the batch's clips were checked: gone"
        );
    }

    #[test]
    fn the_reasons_a_take_is_not_counted_keep_their_wording() {
        assert_eq!(
            recording_started_late(120),
            "OBS started recording 120 ms after the clip's first frame, so the take is missing its opening"
        );
        assert_eq!(
            cut_short_because("k", OBS_STATE_UNREADABLE, "D:/t"),
            "[batch-catch-up] k has an OBS state file that can't be read, so whether it is the whole clip can't be told: not counted as captured. The take is left at D:/t"
        );
        assert_eq!(
            nobody_stopped_the_recording("was still recording"),
            "was still recording, so nobody stopped the recording at the clip's end"
        );
    }
}
