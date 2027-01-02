// studio/src-tauri/src/capture_room_settle.rs
//
// When a clip Render While Capturing just captured is done being written: the
// wait between its stop and its render. A child module of
// `capture_room_manager`.

use super::folder_bytes;
use std::path::Path;
use std::time::{Duration, Instant};

/// The pause between two looks at a settling take.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// Waits for a take to stop changing (HLAE's FFmpeg closes the video a
/// moment after the stop) and returns what it holds. `None` when it holds
/// nothing or was still changing after `limit`: a take that may still be
/// written is never handed over. The limit is for the take, not for the looks
/// at it: reading the size of thousands of frames on a slow drive can take
/// longer, so a take that stands still is looked at until that is certain. The
/// batch ending or being cancelled meanwhile stops no wait: the clip was
/// recorded whole before that, and nothing after the batch would render it.
pub(super) fn settle(folder: &Path, limit: Duration) -> Option<u64> {
    /// The looks that may differ past the limit too: the video is closed
    /// after the first.
    const MAY_DIFFER: u32 = 2;
    let started = Instant::now();
    let mut last = None;
    // How often in a row, and since when, it holds what it held before.
    let mut same = 0;
    let mut same_since = started;
    let mut looks = 0;
    loop {
        looks += 1;
        let looked_at = Instant::now();
        let bytes = folder_bytes(folder);
        if bytes > 0 && Some(bytes) == last {
            same += 1;
        } else {
            same = 0;
            same_since = Instant::now();
        }
        // Looks in a row with nothing written, or, when looks are slow, that
        // many seconds without a change, and a take the Render tab would admit.
        let secs = looked_at.saturating_duration_since(same_since).as_secs();
        let steady = same.max(u32::try_from(secs).unwrap_or(u32::MAX));
        if same > 0
            && native::hlcr::take_writing::is_settled(folder, steady)
            && take_renderable(folder)
        {
            return Some(bytes);
        }
        let changing = same == 0 && looks > MAY_DIFFER;
        if started.elapsed() >= limit && (changing || !take_renderable(folder)) {
            return None;
        }
        last = Some(bytes);
        std::thread::sleep(LOOK_EVERY);
    }
}

/// HLAE writes the take into a numbered folder inside the block's.
pub(super) fn take_renderable(folder: &Path) -> bool {
    native::hlcr::scanner::is_renderable_take(folder)
        || std::fs::read_dir(folder)
            .map(|entries| {
                entries
                    .flatten()
                    .any(|e| native::hlcr::scanner::is_renderable_take(&e.path()))
            })
            .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::super::SETTLE_LIMIT;
    use super::*;
    use crate::test_support::Scratch;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn a_take_that_never_settles_is_not_handed_over() {
        let dir = Scratch::new("rwc_settle_never");
        std::fs::write(dir.path().join("video.avi"), b"frames").unwrap();
        assert_eq!(settle(dir.path(), Duration::from_millis(1)), None);
    }

    /// A whole take in `dir`: one frame and its sound.
    fn write_whole_take(dir: &Scratch) -> PathBuf {
        let take = dir.path().join("take0000");
        std::fs::create_dir_all(take.join("all")).unwrap();
        std::fs::write(take.join("all").join("00000.bmp"), b"frame").unwrap();
        std::fs::write(take.join("sound.wav"), b"sound").unwrap();
        take
    }

    /// A clip recorded just before Cancel: its take settles within the usual
    /// seconds and is handed over, since nothing after the batch renders it.
    /// `settle` is given no cancel flag to stop at.
    #[test]
    fn a_whole_take_settles_with_what_it_holds() {
        let dir = Scratch::new("rwc_settle_whole");
        write_whole_take(&dir);
        assert_eq!(settle(dir.path(), SETTLE_LIMIT), Some(10));
    }

    /// A take of thousands of frames on a slow drive: the looks alone outlast the
    /// limit (here there is none), and the take that never changed is handed over
    /// all the same (#2273).
    #[test]
    fn a_take_whose_looks_outlast_the_limit_settles() {
        let dir = Scratch::new("rwc_settle_slow");
        write_whole_take(&dir);
        assert_eq!(settle(dir.path(), Duration::ZERO), Some(10));
    }

    /// One still written after the limit is not handed over, whole as it looks.
    #[test]
    fn a_take_still_written_after_the_limit_is_not_handed_over() {
        let dir = Scratch::new("rwc_settle_written");
        let frames = write_whole_take(&dir).join("all");
        let done = std::sync::Arc::new(AtomicBool::new(false));
        let game = std::thread::spawn({
            let done = done.clone();
            move || {
                for frame in 1.. {
                    if done.load(Ordering::SeqCst) {
                        return;
                    }
                    std::fs::write(frames.join(format!("{frame:05}.bmp")), b"frame").unwrap();
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
        let settled = settle(dir.path(), Duration::ZERO);
        done.store(true, Ordering::SeqCst);
        game.join().unwrap();
        assert_eq!(settled, None);
    }
}
