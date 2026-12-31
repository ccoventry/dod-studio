//! Counting a take's frames again as its render starts: a scan can stage a
//! take the game is still writing, and the row's count from then would cut
//! the clip short.

use std::sync::mpsc;

use super::RenderUpdate;
use crate::hlcr::scanner::{ClipData, frames_now};

/// `clip` with the frames its take has now (`scanner::frames_now`), which
/// `tx` hears when the row had another count. Off the async worker: a take
/// can hold tens of thousands of frames, on a slow drive.
pub(super) async fn with_frames_now(
    mut clip: ClipData,
    job_id: &str,
    tx: &mpsc::Sender<RenderUpdate>,
) -> ClipData {
    let take = clip.clone();
    // A count that panicked leaves the row's own.
    let frames = tokio::task::spawn_blocking(move || frames_now(&take))
        .await
        .unwrap_or(clip.frame_count);
    if frames != clip.frame_count {
        clip.frame_count = frames;
        // The listener may be gone (the window closed).
        let _ = tx.send(RenderUpdate::Frames(job_id.to_string(), frames));
    }
    clip
}
