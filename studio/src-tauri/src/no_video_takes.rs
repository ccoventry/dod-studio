//! Direct-to-video takes with no picture (#2082). HLAE writes a take's
//! `sound.wav` itself and hands the picture to the FFmpeg its `ffmpeg.ini`
//! names. When that FFmpeg never starts (the ini names a path that isn't
//! there), the game still plays the clip and the take folder still gets its
//! sound, so the loose "captured" check passed and the highlight was marked
//! Captured with nothing to render. The take check (`capture_manager`'s
//! `verify_capture_takes_settling`, for a watched batch and a caught-up one
//! alike) marks such a take here: not captured, not renderable, with why.

use std::path::Path;

use native::log_markdown;

use crate::capture_manager::{CaptureManifest, VerifiedBlock};

/// Marks each captured, unrendered take of a direct-to-video batch that
/// holds no picture (`scanner::holds_no_picture`) as having no video. Only
/// direct-to-video: a frame sequence's frames are HLAE's own, an OBS take's
/// picture is OBS's, and an AGR take has none by design. No second look
/// after a wait: FFmpeg creates the video when the clip starts recording,
/// long before the take check.
pub(crate) fn mark_no_video_takes(manifest: &CaptureManifest, verified: &mut [VerifiedBlock]) {
    if manifest.capture_mode != native::patch::CaptureMode::DirectToVideo.to_str_id() {
        return;
    }
    for v in verified.iter_mut().filter(|v| v.captured && !v.rendered) {
        if !native::hlcr::scanner::holds_no_picture(Path::new(&v.take_folder)) {
            continue;
        }
        v.no_video = true;
        v.captured = false;
        v.renderable = false;
        log_markdown(&crate::messages::capture::take_verify_no_video(
            &v.take_key,
            &v.take_folder,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture_manager::verify_capture_takes_settling;
    use crate::test_support::Scratch;
    use std::path::PathBuf;

    fn manifest(mode: &str, folders: &[PathBuf]) -> CaptureManifest {
        CaptureManifest {
            session_id: "session_1".into(),
            blocks: folders
                .iter()
                .enumerate()
                .map(|(block_index, folder)| native::patch::types::CaptureBlock {
                    demo_name: "d".into(),
                    block_index,
                    drive_index: 0,
                    take_folder: folder.clone(),
                    take_key: format!("session_1/d_b{block_index}"),
                    source_streak_indices: vec![block_index],
                    start_tick: 0,
                    end_tick: 1,
                    record_start_tick: 0,
                    record_stop_tick: 1,
                    ramped_gaps: 0,
                    plan: None,
                    planned_bytes: None,
                    route_link: None,
                })
                .collect(),
            capture_fps: 120,
            capture_mode: mode.into(),
            agr_fps: 0,
            streak_uids: vec![],
            streak_sources: vec![],
            project_path: None,
            settings: None,
        }
    }

    /// A take as HLAE leaves it: `sound.wav` in `take0000`, and the video
    /// in `take0000\all` when FFmpeg ran.
    fn take(block: &Path, with_video: bool) {
        let take = block.join("take0000");
        std::fs::create_dir_all(take.join("all")).unwrap();
        std::fs::write(take.join("sound.wav"), b"RIFF").unwrap();
        if with_video {
            std::fs::write(take.join("all").join("video.avi"), b"RIFF").unwrap();
        }
    }

    /// #2082: of two direct-to-video takes, the one whose FFmpeg never
    /// started (sound, no video) is not captured and says why; the one with
    /// its video stays captured.
    #[test]
    fn a_direct_to_video_take_with_sound_and_no_video_is_not_captured() {
        let scratch = Scratch::new("no_video_take");
        let whole = scratch.path().join("session_1").join("b0");
        let silent_ffmpeg = scratch.path().join("session_1").join("b1");
        take(&whole, true);
        take(&silent_ffmpeg, false);
        let manifest = manifest("direct_to_video", &[whole, silent_ffmpeg]);
        let verified = verify_capture_takes_settling(&manifest, None, &mut |_| {});
        assert!(
            verified[0].captured && !verified[0].no_video,
            "the take with its video"
        );
        assert!(
            !verified[1].captured && !verified[1].renderable && verified[1].no_video,
            "the take FFmpeg never wrote"
        );
        assert!(
            verified[1].bytes > 0,
            "its sound is still sized for Last Batch"
        );
    }

    /// Only direct-to-video is judged: an AGR take has no picture by design,
    /// and an OBS or frame-sequence take's picture isn't FFmpeg's.
    #[test]
    fn other_capture_modes_are_left_as_they_are() {
        for mode in ["agr", "obs", "frame_sequence"] {
            let scratch = Scratch::new(format!("no_video_take_{mode}"));
            let block = scratch.path().join("b0");
            take(&block, false);
            let verified =
                verify_capture_takes_settling(&manifest(mode, &[block]), None, &mut |_| {});
            assert!(verified[0].captured && !verified[0].no_video, "{mode}");
        }
    }

    /// A take with nothing on disk is missing, as before, not "no video".
    #[test]
    fn an_empty_take_folder_is_missing_not_no_video() {
        let scratch = Scratch::new("no_video_take_empty");
        let block = scratch.path().join("b0");
        std::fs::create_dir_all(block.join("take0000").join("all")).unwrap();
        let verified = verify_capture_takes_settling(
            &manifest("direct_to_video", &[block]),
            None,
            &mut |_| {},
        );
        assert!(!verified[0].captured && !verified[0].no_video);
    }
}
