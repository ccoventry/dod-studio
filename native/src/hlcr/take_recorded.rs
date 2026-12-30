//! When a take was recorded, as its files tell, and the renders that can be
//! its own by that (#2365).
//!
//! A take's render history is found by its folder's path (`take_meta`), so a
//! new recording that lands where a rendered and cleaned-up take was (the
//! same `X/take0000` recorded by hand again, its record kept in app data,
//! #1527), or another take moved there by hand, reads the old take's finished
//! render as its own. Each render stores the time its take was recorded
//! (`RenderAttempt::take_recorded_unix_ms`) as it starts, and counts for a
//! take only while the take's files still tell that time, within FAT's 2 s
//! step: not for automatic take cleanup, and not for the scan's Finished
//! status. The take's rows still list it, as the history of that path. Both
//! times are read from the same files on the same drive, so a drive whose
//! clock differs from the PC's (a network share stamps files with its own)
//! doesn't matter. On FAT32, which keeps local time, a time-zone or DST
//! change moves every file's time by the offset, and its renders stop
//! counting until it changes back, which keeps the takes.
//!
//! An attempt from an older build has no stored time. It counts when it
//! started once the take was recorded, since a render can't start before its
//! take's first file was written. That check can't tell a different take
//! recorded earlier and moved into the folder by hand, and misses a real
//! render on a drive whose clock runs ahead of the PC's, or on FAT32 after
//! a DST change that moved the file later.
//!
//! The oldest file, not the newest: Render While Capturing can start a render
//! while later files are still being written. File times, not the folder's:
//! a copy made in Explorer keeps its files' modified times, so a copy still
//! reads its source's renders.

use std::path::Path;
use std::time::UNIX_EPOCH;

use super::scanner::{FIRST_FRAME, collect_image_folders, collect_wav_files, stream_video_path};
use super::take_meta::RenderAttempt;

/// The modified time, ms since 1970, of the oldest file a take was recorded
/// into: each stream's first frame (`00000.bmp`) or video, and its wavs.
/// `None` when it holds none of them, or none whose time can be read.
pub fn recorded_unix_ms(take_folder: &Path) -> Option<u64> {
    let streams = collect_image_folders(take_folder)
        .into_iter()
        .filter_map(|stream| {
            let first_frame = stream.join(FIRST_FRAME);
            if first_frame.is_file() {
                Some(first_frame)
            } else {
                stream_video_path(&stream)
            }
        });
    let wavs = collect_wav_files(take_folder)
        .into_iter()
        .map(|wav| take_folder.join(wav));
    streams
        .chain(wavs)
        .filter_map(|file| modified_unix_ms(&file))
        .min()
}

fn modified_unix_ms(file: &Path) -> Option<u64> {
    let modified = std::fs::metadata(file).ok()?.modified().ok()?;
    let since = modified.duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(since.as_millis()).ok()
}

/// How far apart a take's recorded time, read twice, can be and still be the
/// same take: FAT keeps write times to 2 s.
const SAME_TAKE_MS: u64 = 2_000;

/// Whether `attempt` can be a render of the take recorded at
/// `recorded_unix_ms` (`recorded_unix_ms`): the time it stored matches within
/// `SAME_TAKE_MS`, or, for an attempt with none (an older build's), it
/// started then or later. Every attempt can when the take's time isn't known.
pub fn may_be_its_render(attempt: &RenderAttempt, recorded_unix_ms: Option<u64>) -> bool {
    recorded_unix_ms.is_none_or(|recorded| match attempt.take_recorded_unix_ms {
        Some(stored) => stored.abs_diff(recorded) <= SAME_TAKE_MS,
        None => attempt.started_unix_ms >= recorded,
    })
}

/// [`may_be_its_render`] for a take that has only its sound left, written at
/// `sound_unix_ms`: the time an attempt stored can be a first frame's that is
/// gone since, written as the recording began, so an attempt that started
/// once the sound was written counts too. One from before that can be of
/// another recording, made where this one is now, or this one's on a drive
/// whose clock is ahead of the PC's.
pub(super) fn may_have_rendered_what_is_gone(
    attempt: &RenderAttempt,
    sound_unix_ms: Option<u64>,
) -> bool {
    may_be_its_render(attempt, sound_unix_ms)
        || sound_unix_ms
            .is_some_and(|sound| attempt.started_unix_ms.saturating_add(SAME_TAKE_MS) >= sound)
}

/// `history` without the attempts that can't be renders of the take at
/// `take_folder` as it is now (`may_be_its_render`), and attempts started
/// before the newest one that can't be this take's go too: a stream's newest
/// attempt decides (`take_cleanup::finished_at`), so an older render, stored
/// time or not, never stands in for a newer one that was turned down. What
/// is left is every attempt after a point in time, so a stream keeps its real
/// newest attempt or drops out, and its take is kept. The scan's Finished
/// status (`render_manager::last_finished_output`) uses `may_be_its_render`
/// alone, keeping #70's newest finished render, so a take whose newest
/// attempt was turned down can scan Finished from an older render and still
/// be kept here.
pub fn renders_since_recorded(
    take_folder: &Path,
    mut history: Vec<RenderAttempt>,
) -> Vec<RenderAttempt> {
    let recorded = recorded_unix_ms(take_folder);
    let newest_turned_down = history
        .iter()
        .filter(|attempt| !may_be_its_render(attempt, recorded))
        .map(|attempt| attempt.started_unix_ms)
        .max();
    history
        .retain(|attempt| newest_turned_down.is_none_or(|newest| attempt.started_unix_ms > newest));
    history
}

#[cfg(test)]
#[path = "take_recorded_tests.rs"]
mod tests;
