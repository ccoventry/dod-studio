// messages/take_cleanup.rs
// Activity-log lines of the take cleanup (`take_cleanup_manager.rs`): what was
// removed after a finish, what stays and why, and the making-room outcomes
// (#237). Each function returns the line only; the caller still writes it to
// the log.

use native::utils::plural::plural;
use std::fmt::Display;

/// A take moved to the Recycle Bin.
pub fn take_cleanup_recycled(take_folder: impl Display, size: &str, because: &str) -> String {
    format!("[take-cleanup] Moved {take_folder} to the Recycle Bin ({size}): {because}.")
}

/// How many block folders went whole and how many records were kept (#1527).
pub fn take_cleanup_folders_tidied(folders: usize, sessions: usize, records: usize) -> String {
    format!(
        "[take-cleanup] Removed {folders} take {} whole and {sessions} emptied session {}; kept {records} take {} in app data.",
        plural(folders, "folder", "folders"),
        plural(sessions, "folder", "folders"),
        plural(records, "record", "records")
    )
}

/// A take deleted for good.
pub fn take_cleanup_deleted(take_folder: impl Display, size: &str, because: &str) -> String {
    format!("[take-cleanup] Deleted {take_folder} for good ({size}): {because}.")
}

/// A take whose removal failed; `error` is the removal's own text.
pub fn take_cleanup_failed(error: impl Display) -> String {
    format!("[take-cleanup] {error}")
}

/// A take left alone because the game may still be recording it.
pub fn take_cleanup_stays_recording(take_folder: impl Display) -> String {
    format!("[take-cleanup] {take_folder} stays: it is still being recorded.")
}

/// A take left alone because its render history doesn't show it finished.
pub fn take_cleanup_stays_unfinished(take_folder: impl Display) -> String {
    format!(
        "[take-cleanup] {take_folder} stays: its render history doesn't show every stream finished with the clip file still there."
    )
}

/// A take left alone because its video stops before it does.
pub fn take_cleanup_stays_stops_short(
    take_folder: impl Display,
    short: native::hlcr::take_meta::StopsShort,
) -> String {
    format!(
        "[take-cleanup] {take_folder} stays: its video stops at frame {} of {}, so it is only deleted by hand (Delete Take).",
        short.frames, short.of
    )
}

/// A take left alone because its video may stop before it does.
pub fn take_cleanup_stays_may_stop_short(take_folder: impl Display) -> String {
    format!(
        "[take-cleanup] {take_folder} stays: FFmpeg reported errors while it rendered and its video can't be checked against it, so it is only deleted by hand (Delete Take)."
    )
}

/// A partial take left alone after its clip finished (#2110): only the
/// user deletes it.
pub fn take_cleanup_stays_partial(
    take_folder: impl Display,
    partial: native::obs::take_state::PartialTake,
) -> String {
    use native::obs::take_state::PartialTake;
    let why = match partial {
        PartialTake::StartedLate { ms } => {
            format!("OBS started recording {ms} ms after the clip began")
        }
        PartialTake::CutByBatchEnd => "the batch ended while this clip recorded".to_string(),
        PartialTake::CutByDemoEnd => "its demo stopped while this clip recorded".to_string(),
        PartialTake::Salvaged => "OBS's stop failed at the clip's end".to_string(),
        PartialTake::NotStopped => "Studio never saw OBS stop this recording".to_string(),
        PartialTake::Unreadable => "its OBS state file can't be read".to_string(),
        PartialTake::SoundUnfinished => "its sound file was never finished".to_string(),
        PartialTake::Other => "not the whole clip".to_string(),
    };
    format!(
        "[take-cleanup] {take_folder} stays: a partial take ({why}), so it is only deleted by hand (Delete Take)."
    )
}

/// A take left alone for the reason in `why` (a refused deletion or a list
/// that wouldn't let go of it).
pub fn take_cleanup_stays(take_folder: impl Display, why: impl Display) -> String {
    format!("[take-cleanup] {take_folder} stays: {why}")
}

/// The Render tab's `passes` (thumbnail, contact sheet, take checks) were
/// reading a take when it was due to go: stopped, so FFmpeg doesn't hold its
/// files open (#1438, #2013).
pub fn take_cleanup_stopped_readers(take_folder: impl Display, passes: &str) -> String {
    format!(
        "[take-cleanup] Stopped the Render tab's {passes} of {take_folder} so it can be deleted"
    )
}

/// Some of those passes still read the take when the wait ran out: the delete
/// goes ahead and may fail with "file in use" (#2017 review).
pub fn take_cleanup_readers_still_reading(
    take_folder: impl Display,
    passes: &str,
    secs: u64,
) -> String {
    format!(
        "[take-cleanup] The Render tab's {passes} of {take_folder} still read it after {secs} s; deleting anyway"
    )
}

/// Making room found the free space unreadable.
pub fn take_cleanup_room_unknown(job: impl Display) -> String {
    format!(
        "[take-cleanup] Making room for {job}: the free space on its drives can't be read, so no takes were deleted."
    )
}

/// Making room can't reach the space even by deleting every finished take.
pub fn take_cleanup_room_short(
    job: impl Display,
    needed: impl Display,
    available: impl Display,
    moved_takes_note: impl Display,
) -> String {
    format!(
        "[take-cleanup] Making room for {job}: it needs {needed} free on one drive, and deleting every finished take on its drives would leave at most {available} on any one.{moved_takes_note} No takes were deleted."
    )
}

/// Making room stopped by the user part-way.
pub fn take_cleanup_room_cancelled(job: impl Display, done: usize, total: usize) -> String {
    format!(
        "[take-cleanup] Making room for {job} stopped: cancelled after {done} of {total} {}.",
        plural(total, "take", "takes")
    )
}

/// A take making room failed to delete, said once while it keeps failing
/// (#1988): for `secs` (`FAILED_TRIED_LAST_FOR`) the next plans try the takes
/// behind it first.
pub fn take_cleanup_tried_last(take_folder: impl Display, secs: u64) -> String {
    format!(
        "[take-cleanup] {take_folder} couldn't be deleted, so for the next {secs} s making room tries the other finished takes before it."
    )
}

/// A capture or render batch start's making room had `failed` takes that its
/// plan didn't put last fail to delete, and `kept` that stay after all, so it
/// plans once more straight away, with the first last and without the others
/// (#1988).
pub fn take_cleanup_room_again(job: impl Display, failed: usize, kept: usize) -> String {
    let takes = |n| format!("{n} {}", plural(n, "take", "takes"));
    let stay = plural(kept, "stays", "stay");
    let why = match (failed, kept) {
        (_, 0) => format!("{} couldn't be deleted", takes(failed)),
        (0, _) => format!("{} {stay} after all", takes(kept)),
        _ => format!(
            "{} couldn't be deleted and {kept} {stay} after all",
            takes(failed)
        ),
    };
    format!(
        "[take-cleanup] Making room for {job}: {why}, so the room is worked out once more with the other finished takes first."
    )
}

/// The "Making room" warning's note on finished takes kept because their clip
/// isn't where it was rendered, or nothing when there are none.
pub fn moved_takes_note(moved_takes: usize) -> String {
    match moved_takes {
        0 => String::new(),
        1 => " 1 finished take stays because its clip isn't where it was rendered (moved or renamed).".to_string(),
        n => format!(" {n} finished takes stay because their clips aren't where they were rendered (moved or renamed)."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_cleanup_lines_match_their_original_inline_text() {
        assert_eq!(
            take_cleanup_folders_tidied(3, 0, 2),
            "[take-cleanup] Removed 3 take folders whole and 0 emptied session folders; kept 2 take records in app data."
        );
        assert_eq!(
            take_cleanup_recycled("D:/takes/a", "1.5 GB", "the render finished"),
            "[take-cleanup] Moved D:/takes/a to the Recycle Bin (1.5 GB): the render finished."
        );
        assert_eq!(
            take_cleanup_stays("D:/takes/a", "outside Destinations"),
            "[take-cleanup] D:/takes/a stays: outside Destinations"
        );
        assert_eq!(
            take_cleanup_room_cancelled("a capture", 2, 5),
            "[take-cleanup] Making room for a capture stopped: cancelled after 2 of 5 takes."
        );
    }

    /// #1988 review: the line says how long the take is tried last from the
    /// value it is given, so it follows `FAILED_TRIED_LAST_FOR`.
    #[test]
    fn the_tried_last_line_says_how_long_from_the_value_it_is_given() {
        assert_eq!(
            take_cleanup_tried_last("E:/caps/s/b0/take0000", 60),
            "[take-cleanup] E:/caps/s/b0/take0000 couldn't be deleted, so for the next 60 s making room tries the other finished takes before it."
        );
        assert!(take_cleanup_tried_last("t", 90).contains("for the next 90 s"));
    }

    /// #1988 review: the batch start's second pass says how many takes
    /// failed, in the singular for one, and never calls one that stays failed.
    #[test]
    fn the_room_again_line_says_how_many_takes_failed_and_how_many_stay() {
        assert_eq!(
            take_cleanup_room_again("a capture", 1, 0),
            "[take-cleanup] Making room for a capture: 1 take couldn't be deleted, so the room is worked out once more with the other finished takes first."
        );
        assert!(take_cleanup_room_again("a capture", 2, 0).contains(": 2 takes couldn't"));
        assert!(
            take_cleanup_room_again("a capture", 0, 1)
                .contains(": 1 take stays after all, so the room")
        );
        assert!(
            take_cleanup_room_again("a capture", 1, 2)
                .contains(": 1 take couldn't be deleted and 2 stay after all, so the room")
        );
        assert!(
            take_cleanup_room_again("finishing clips", 1, 0)
                .starts_with("[take-cleanup] Making room for finishing clips: 1 take couldn't")
        );
    }

    #[test]
    fn a_partial_take_says_why_it_stays() {
        use native::obs::take_state::PartialTake;
        assert_eq!(
            take_cleanup_stays_partial("D:/takes/b0", PartialTake::StartedLate { ms: 605 }),
            "[take-cleanup] D:/takes/b0 stays: a partial take (OBS started recording 605 ms after the clip began), so it is only deleted by hand (Delete Take)."
        );
        assert!(
            take_cleanup_stays_partial("D:/takes/b0", PartialTake::Salvaged)
                .contains("(OBS's stop failed at the clip's end)")
        );
        assert!(
            take_cleanup_stays_partial("D:/takes/b0", PartialTake::CutByBatchEnd)
                .contains("(the batch ended while this clip recorded)")
        );
        assert!(
            take_cleanup_stays_partial("D:/takes/b0", PartialTake::NotStopped)
                .contains("(Studio never saw OBS stop this recording)")
        );
        assert!(
            take_cleanup_stays_partial("D:/takes/b0", PartialTake::Unreadable)
                .contains("(its OBS state file can't be read)")
        );
        assert!(
            take_cleanup_stays_partial("D:/takes/b0", PartialTake::SoundUnfinished)
                .contains("(its sound file was never finished)")
        );
    }

    #[test]
    fn the_moved_takes_note_counts_them() {
        assert_eq!(moved_takes_note(0), "");
        assert_eq!(
            moved_takes_note(1),
            " 1 finished take stays because its clip isn't where it was rendered (moved or renamed)."
        );
        assert_eq!(
            moved_takes_note(3),
            " 3 finished takes stay because their clips aren't where they were rendered (moved or renamed)."
        );
    }
}
