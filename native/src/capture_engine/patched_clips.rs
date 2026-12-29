//! How long a clip of a patched batch may record in silence, for the stall
//! check (`stall.rs`). A batch the hook runs echoes nothing while a clip
//! plays, so it goes by each clip's length (`runtime_batch::clip_lengths`); a
//! patched demo echoes a breadcrumb all through its clips
//! (`patch::CLIP_BREADCRUMB_SECS`), so one wait covers every clip of a batch.
//!
//! A clip OBS records plays in real time. In every other mode the game plays a
//! recorded second only as fast as it writes that second's frames, which at a
//! high capture fps to a slow drive is many times slower.

use crate::patch::{CLIP_BREADCRUMB_SECS, CaptureMode, PatcherConfig};
use std::time::Duration;

/// The fewest frames a second a game that still records is taken to write.
/// Three 1080p pictures a frame to a hard disk is about five, and three 4K
/// ones under two; something else may use the same disk at the same time (a
/// render, a backup), so this leaves several times that. Calling a slow clip
/// stopped costs the batch; one that did stop only costs this wait, and mostly
/// not even that, since the game says so (`markers::demo_end`).
const SLOWEST_FRAMES_PER_SEC: f64 = 0.2;

/// The most demo time taken to pass between two breadcrumbs inside a clip.
/// They are placed by the demo's average frame rate, so a stretch recorded at
/// half that rate has them twice as far apart.
const LONGEST_SILENT_DEMO_SECS: f64 = 2.0 * CLIP_BREADCRUMB_SECS as f64;

/// The longest silence inside a clip of a patched batch, at the slowest pace
/// `config`'s capture mode records at.
pub(super) fn clip_wait(config: &PatcherConfig) -> Duration {
    let wall_secs_per_demo_sec = match config.capture_mode {
        CaptureMode::Obs => 1.0,
        CaptureMode::Agr => f64::from(config.effective_agr_fps()) / SLOWEST_FRAMES_PER_SEC,
        CaptureMode::FrameSequence | CaptureMode::DirectToVideo => {
            f64::from(config.capture_fps) / SLOWEST_FRAMES_PER_SEC
        }
    };
    Duration::from_secs_f64(LONGEST_SILENT_DEMO_SECS * wall_secs_per_demo_sec)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second of demo time is 300 frames at 300 fps: 25 minutes at one
    /// frame every five seconds.
    #[test]
    fn a_clip_waits_for_a_seconds_frames_and_in_obs_mode_for_the_second() {
        for (capture_mode, secs) in [
            (CaptureMode::Obs, 1),
            (CaptureMode::DirectToVideo, 1500),
            (CaptureMode::FrameSequence, 1500),
            (CaptureMode::Agr, 300),
        ] {
            let config = PatcherConfig {
                capture_mode,
                capture_fps: 300,
                agr_fps: 60,
                ..PatcherConfig::default()
            };
            assert_eq!(clip_wait(&config), Duration::from_secs(secs));
        }
    }
}
