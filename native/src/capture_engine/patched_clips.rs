//! How long each clip of a patched batch may record in silence, for the stall
//! check (`stall.rs`). A batch the hook runs reads its clips' lengths off its
//! own file (`runtime_batch::clip_lengths`); a patched one has none.
//!
//! A clip OBS records plays in real time. In every other mode the game plays a
//! recorded second only as fast as it writes that second's frames, which at a
//! high capture fps to a slow drive is many times slower.

use crate::patch::runtime_batch::ClipLengths;
use crate::patch::{BREADCRUMB_INTERVAL_TICKS, CaptureBlock, CaptureMode, PatcherConfig};
use std::time::Duration;

/// The fewest frames a second a game that still records is taken to write.
/// Three 1080p pictures a frame to a hard disk is about five, and a 4K one
/// under two. A clip cut off by a demo that stopped waits this long for
/// nothing, which costs time; calling a slow clip stopped costs the batch.
const SLOWEST_FRAMES_PER_SEC: f64 = 1.0;

/// The demo frames in a second when a clip has no plan to say: fewer than any
/// recorder's, so its length comes out too long rather than too short.
const FEWEST_DEMO_FPS: f64 = 20.0;

/// The longest silence inside each of `blocks`' clips, by the tick its
/// `START_RECORD` names: the clip's length, or the stretch between two
/// breadcrumbs when that is shorter, at the slowest pace `config`'s capture
/// mode records at. Two demos' clips can start on one tick; the longer stands.
pub fn clip_waits(blocks: &[CaptureBlock], config: &PatcherConfig) -> ClipLengths {
    let wall_secs_per_demo_sec = match config.capture_mode {
        CaptureMode::Obs => 1.0,
        CaptureMode::Agr => f64::from(config.effective_agr_fps()) / SLOWEST_FRAMES_PER_SEC,
        CaptureMode::FrameSequence | CaptureMode::DirectToVideo => {
            f64::from(config.capture_fps) / SLOWEST_FRAMES_PER_SEC
        }
    };
    let mut waits = ClipLengths::new();
    for block in blocks {
        let ticks = f64::from((block.record_stop_tick - block.record_start_tick).max(1));
        let secs = block
            .plan
            .as_ref()
            .map_or(ticks / FEWEST_DEMO_FPS, |plan| plan.length_secs);
        let silent = secs * (f64::from(BREADCRUMB_INTERVAL_TICKS) / ticks).min(1.0);
        let Ok(wait) = Duration::try_from_secs_f64(silent * wall_secs_per_demo_sec) else {
            continue;
        };
        let longest = waits.entry(i64::from(block.record_start_tick)).or_default();
        *longest = wait.max(*longest);
    }
    waits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hlcr::take_plan::TakePlan;

    fn block(start: i32, stop: i32, length_secs: Option<f64>) -> CaptureBlock {
        CaptureBlock {
            demo_name: "dodstudio_chain_01".into(),
            block_index: 0,
            drive_index: 0,
            take_folder: "raw/b0".into(),
            take_key: String::new(),
            source_streak_indices: vec![0],
            start_tick: start,
            end_tick: stop,
            record_start_tick: start,
            record_stop_tick: stop,
            ramped_gaps: 0,
            plan: length_secs.map(|length_secs| TakePlan {
                length_secs,
                kill_offsets_secs: Vec::new(),
                sped_up: Vec::new(),
                lead_secs: None,
                kills: Vec::new(),
            }),
            planned_bytes: None,
            route_link: None,
        }
    }

    fn waits(mode: CaptureMode, blocks: &[CaptureBlock]) -> ClipLengths {
        clip_waits(
            blocks,
            &PatcherConfig {
                capture_mode: mode,
                capture_fps: 300,
                agr_fps: 60,
                ..PatcherConfig::default()
            },
        )
    }

    const fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    /// A 10 s clip is 3,000 frames at 300 fps: 50 minutes at one a second.
    #[test]
    fn a_clip_waits_for_its_frames_and_in_obs_mode_for_its_length() {
        let clip = [block(900, 1900, Some(10.0))];
        for (mode, wait) in [
            (CaptureMode::Obs, secs(10)),
            (CaptureMode::DirectToVideo, secs(3000)),
            (CaptureMode::FrameSequence, secs(3000)),
            (CaptureMode::Agr, secs(600)),
        ] {
            assert_eq!(waits(mode, &clip), ClipLengths::from([(900, wait)]));
        }
    }

    /// A breadcrumb comes every 5,000 ticks inside a clip too, so a longer
    /// clip is never silent for all of its length.
    #[test]
    fn a_long_clip_waits_no_longer_than_to_its_next_breadcrumb() {
        let clip = [block(0, 20_000, Some(200.0))];
        assert_eq!(waits(CaptureMode::Obs, &clip)[&0], secs(50));
    }

    #[test]
    fn a_clip_with_no_plan_goes_by_its_ticks_and_the_longer_of_two_stands() {
        let clips = [
            block(900, 1100, None),
            block(900, 1300, None),
            block(900, 950, None),
        ];
        assert_eq!(waits(CaptureMode::Obs, &clips)[&900], secs(20));
        // An empty or broken window never makes a wait of nothing or a panic.
        assert!(waits(CaptureMode::Obs, &[block(5, 5, Some(f64::NAN))]).is_empty());
    }
}
