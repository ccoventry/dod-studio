//! Skip on a take recorded as its finished picture (#1863,
//! `CaptureCodec::records_finished_picture`): FFmpeg copies the picture as it
//! is and adds the take's sound. Nothing is encoded, so it takes seconds.

use std::path::{Path, PathBuf};

use super::ffmpeg_args::{self, Encode};
use super::work::Work;
use super::{RenderJob, clip_frames};
use crate::hlcr::scanner::ClipData;

/// What such a render writes: the picture copied and the wav as it is, in a
/// MOV. Not an MP4: its PCM sound plays as static in VEGAS
/// (`ffmpeg_args::audio_codec_args`).
///
/// The sound is padded without end, so `-shortest` ends the clip with its
/// picture: a wav a few samples short can't take the last frames with it, and
/// a longer one is trimmed as any render trims it.
fn settings() -> Encode<'static> {
    Encode {
        video_args: vec![
            "-map", "0:v:0", "-map", "1:a:0", "-c:v", "copy", "-af", "apad",
        ],
        file_ext: ".mov",
    }
}

/// `job`'s encode: [`settings`] when it only adds the sound, else its codec's.
pub(super) fn encode_for(job: &RenderJob) -> Result<Encode<'_>, String> {
    if job.work != Work::AddSound {
        return ffmpeg_args::encode_settings(job.is_hud, &job.config);
    }
    crate::log_markdown(&crate::messages::render::adding_sound_only(&job.job_id));
    Ok(settings())
}

/// The size on disk of what Skip puts in the clip: the recorded video, and
/// the sound a finished picture gets beside it. `None` when the video can't be
/// measured.
pub(super) fn skipped_clip_bytes(clip: &ClipData, fps: u32) -> Option<u64> {
    let take_folder = PathBuf::from(&clip.take_folder);
    let size = |file: &Path| std::fs::metadata(file).map(|m| m.len()).ok();
    let video = clip.video_file.as_deref().unwrap_or_default();
    let sound = match &clip.wav_file {
        Some(wav) => size(&take_folder.join(wav)).unwrap_or(0),
        None if clip.has_no_sound => ffmpeg_args::silent_track_bytes(clip.frame_count, fps),
        None => 0,
    };
    Some(size(&take_folder.join(&clip.img_folder).join(video))? + sound)
}

/// Whether the clip at `written` kept every frame of the recording: the take
/// can be deleted next, and it is the only picture there is. Any other render
/// passes.
pub(super) fn check(job: &RenderJob, written: &Path) -> Result<(), String> {
    if job.work != Work::AddSound {
        return Ok(());
    }
    let video = job.clip.video_file.as_deref().unwrap_or_default();
    let recorded = job.take_folder.join(&job.clip.img_folder).join(video);
    let (before, after) = (
        clip_frames::count_frames(&recorded, ".mp4"),
        clip_frames::count_frames(written, ".mov"),
    );
    if before.is_some() && before == after {
        return Ok(());
    }
    Err(crate::messages::render::frames_lost_adding_sound(
        before.unwrap_or(0),
        after.unwrap_or(0),
    ))
}
