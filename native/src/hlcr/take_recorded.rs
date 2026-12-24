//! When a take was recorded, as its files tell, and the renders that can be
//! its own by that (#2365).
//!
//! A take's render history is found by its folder's path (`take_meta`), so a
//! new recording that lands where a rendered and cleaned-up take was (the
//! same `X/take0000` recorded by hand again, its record kept in app data,
//! #1527) reads the old take's finished render as its own. A render can't
//! start before its take's first file was written, so an attempt that started
//! earlier is never counted for the take: not by automatic take cleanup, and
//! not for the scan's Finished status. The take's rows still list it, as the
//! history of that path.
//!
//! The oldest file, not the newest: Render While Capturing can start a render
//! while later files are still being written. File times, not the folder's:
//! a copy made in Explorer keeps its files' modified times, so a copy still
//! reads its source's renders. A coarse file clock (FAT rounds to 2 s) can at
//! worst leave a render just after the take's first file uncounted, which
//! keeps the take.

use std::path::Path;
use std::time::UNIX_EPOCH;

use super::scanner::{collect_image_folders, collect_wav_files, stream_video_path};
use super::take_meta::RenderAttempt;

/// The modified time, ms since 1970, of the oldest file a take was recorded
/// into: each stream's first frame (`00000.bmp`) or video, and its wavs.
/// `None` when it holds none of them, or none whose time can be read.
pub fn recorded_unix_ms(take_folder: &Path) -> Option<u64> {
    let streams = collect_image_folders(take_folder)
        .into_iter()
        .filter_map(|stream| {
            let first_frame = stream.join("00000.bmp");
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

/// Whether `attempt` can be a render of the take recorded at
/// `recorded_unix_ms` (`recorded_unix_ms`): it started then or later. Every
/// attempt can when the time isn't known.
pub fn may_be_its_render(attempt: &RenderAttempt, recorded_unix_ms: Option<u64>) -> bool {
    recorded_unix_ms.is_none_or(|recorded| attempt.started_unix_ms >= recorded)
}

/// `history` without the attempts that started before the take at
/// `take_folder` was recorded (`may_be_its_render`).
pub fn renders_since_recorded(
    take_folder: &Path,
    mut history: Vec<RenderAttempt>,
) -> Vec<RenderAttempt> {
    let recorded = recorded_unix_ms(take_folder);
    history.retain(|attempt| may_be_its_render(attempt, recorded));
    history
}

#[cfg(test)]
#[path = "take_recorded_tests.rs"]
mod tests;
