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
///
/// Left as they are: a take whose `sound.wav` HLAE never finished (the
/// recording was ended mid-clip, by a Cancel, the game closing or the
/// drive going, before FFmpeg made the video; the batch's end or the
/// catch-up names that cause), and a take Render While Capturing already
/// rendered (its history shows a finished render, whatever else its block
/// still holds).
pub(crate) fn mark_no_video_takes(manifest: &CaptureManifest, verified: &mut [VerifiedBlock]) {
    if manifest.capture_mode != native::patch::CaptureMode::DirectToVideo.to_str_id() {
        return;
    }
    for v in verified.iter_mut().filter(|v| v.captured && !v.rendered) {
        let folder = Path::new(&v.take_folder);
        if !native::hlcr::scanner::holds_no_picture(folder)
            || native::hlcr::take_length::is_unfinished_take(folder)
            || crate::capture_manager::rendered_while_capturing(folder)
        {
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
            one_alone: false,
            streak_sources: vec![],
            project_path: None,
            settings: None,
        }
    }

    /// A take as HLAE leaves it: a finished `sound.wav` in `take0000`, and
    /// the video in `take0000\all` when FFmpeg ran. A wav that ends inside
    /// its header is one HLAE never finished (#2014), which this leaves to
    /// the batch's end or the take check to name.
    fn take(block: &Path, with_video: bool) {
        let take = block.join("take0000");
        std::fs::create_dir_all(take.join("all")).unwrap();
        std::fs::write(take.join("sound.wav"), wav(88200, 88200)).unwrap();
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

    /// A PCM wav header whose `data` size is `data_size`, followed by
    /// `after` bytes of sound.
    fn wav(data_size: u32, after: usize) -> Vec<u8> {
        let mut w = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&2u16.to_le_bytes());
        w.extend_from_slice(&22050u32.to_le_bytes());
        w.extend_from_slice(&(22050u32 * 4).to_le_bytes());
        w.extend_from_slice(&4u16.to_le_bytes());
        w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&data_size.to_le_bytes());
        w.resize(w.len() + after, 0);
        w
    }

    /// A take with no video whose sound is `sound`.
    fn take_with_sound(block: &Path, sound: &[u8]) {
        let take = block.join("take0000");
        std::fs::create_dir_all(take.join("all")).unwrap();
        std::fs::write(take.join("sound.wav"), sound).unwrap();
    }

    /// One clip still recording when the batch ended.
    fn one_recording() -> crate::capture_manager::Records {
        let mut records = crate::capture_manager::Records::default();
        records.clip_started(None);
        records
    }

    /// Review of #2089: a Cancel in the first moment of a clip, before its
    /// FFmpeg made the video, leaves sound HLAE never finished and no video.
    /// That clip was cut short by the Cancel; its FFmpeg was fine.
    #[test]
    fn a_clip_cancelled_before_its_video_appeared_is_cut_short_not_no_video() {
        let scratch = Scratch::new("no_video_take_cancelled");
        let block = scratch.path().join("b0");
        take_with_sound(&block, &wav(0, 88200));
        let manifest = manifest("direct_to_video", &[block]);
        let mut verified = verify_capture_takes_settling(&manifest, None, &mut |_| {});
        assert!(!verified[0].no_video, "unfinished sound: not judged");
        crate::clip_verdicts::mark_cut_short(
            &manifest,
            &mut verified,
            one_recording(),
            crate::capture_manager::CutBy::Cancel,
        );
        let v = &verified[0];
        assert!(v.cut_short && !v.captured && !v.no_video);
        assert_eq!(v.cut_by, Some(crate::capture_manager::CutBy::Cancel));
    }

    /// A clip the end cut with a sound file that holds no sound yet (not
    /// "unfinished": nothing follows its header) reads as no video at first;
    /// the batch's end is still the reason it gives.
    #[test]
    fn a_clip_the_end_cut_with_empty_sound_is_cut_short_not_no_video() {
        let scratch = Scratch::new("no_video_take_cut_empty_wav");
        let block = scratch.path().join("b0");
        take_with_sound(&block, &wav(0, 0));
        let manifest = manifest("direct_to_video", &[block]);
        let mut verified = verify_capture_takes_settling(&manifest, None, &mut |_| {});
        assert!(verified[0].no_video, "judged before the end is known");
        crate::clip_verdicts::mark_cut_short(
            &manifest,
            &mut verified,
            one_recording(),
            crate::capture_manager::CutBy::GameClosed,
        );
        let v = &verified[0];
        assert!(v.cut_short && !v.captured && !v.no_video);
        assert_eq!(v.cut_by, Some(crate::capture_manager::CutBy::GameClosed));
    }

    /// The same take in a batch caught up after a restart: the catch-up
    /// names it cut short when the game closed, not "no video".
    #[test]
    fn a_caught_up_take_the_game_closed_on_before_its_video_is_cut_short() {
        let scratch = Scratch::new("no_video_take_catch_up");
        let block = scratch.path().join("b0");
        take_with_sound(&block, &wav(0, 88200));
        let manifest = manifest("direct_to_video", &[block]);
        let mut verified = verify_capture_takes_settling(&manifest, None, &mut |_| {});
        crate::catch_up_takes::apply_unfinished_takes(&manifest, &mut verified);
        let v = &verified[0];
        assert!(v.cut_short && !v.captured && !v.no_video);
        assert_eq!(v.cut_by, Some(crate::capture_manager::CutBy::GameClosed));
    }

    /// Where #2082 meets #2014: a direct-to-video take with no video whose
    /// sound file ends inside its header (HLAE never finished it), and not
    /// the clip the batch's end cut, is named cut off by its own files
    /// (`partial_takes`), not "no video".
    #[test]
    fn a_take_whose_sound_ends_in_its_header_is_cut_off_not_no_video() {
        let scratch = Scratch::new("no_video_take_header_fragment");
        let block = scratch.path().join("b0");
        take_with_sound(&block, b"RIFF");
        let manifest = manifest("direct_to_video", &[block]);
        let mut verified = verify_capture_takes_settling(&manifest, None, &mut |_| {});
        crate::partial_takes::mark_ended_batch_takes(
            &manifest,
            &mut verified,
            None,
            crate::capture_manager::Records::default(),
            crate::capture_manager::CutBy::Cancel,
            None,
        );
        let v = &verified[0];
        assert!(!v.no_video && !v.captured);
        assert_eq!(
            v.short_take.map(|p| p.cause),
            Some(native::hlcr::take_length::PartialCause::CutOff)
        );
    }

    /// Review of #2089: a take Render While Capturing rendered and deleted
    /// while its block keeps another file (here its sound) is captured, not
    /// "no video".
    #[test]
    fn a_take_rendered_while_capturing_is_not_no_video_when_its_block_keeps_another_file() {
        use native::hlcr::take_meta::{self, RenderAttempt, RenderOutcome, SessionMeta};
        let scratch = Scratch::new("no_video_take_rendered");
        let block = scratch.path().join("b0");
        take_with_sound(&block, &wav(88200, 88200));
        let meta = SessionMeta {
            renders: vec![RenderAttempt {
                started_unix_ms: 1,
                stream: "all".into(),
                codec: "prores".into(),
                custom_codec_args: String::new(),
                fps: 60,
                outcome: RenderOutcome::Finished,
                output_path: "D:/clips/a.mov".into(),
                output_size_bytes: Some(10),
                stops_short: None,
                error: None,
                take: None,
                take_recorded_unix_ms: None,
            }],
            ..SessionMeta::new(String::new(), 0)
        };
        take_meta::write(&block, &meta).unwrap();
        let verified = verify_capture_takes_settling(
            &manifest("direct_to_video", &[block]),
            None,
            &mut |_| {},
        );
        assert!(verified[0].captured && !verified[0].no_video);
    }
}
