//! Whether a finished video holds the whole take. FFmpeg ends the picture at
//! the first frame it can't read (a file missing, empty or on a drive that
//! dropped out) and exits with success, so a one-piece render is counted
//! against its take. Segments count themselves (`segment_runs`), and one that
//! comes out short sends the take here.
//!
//! A HUD video's length says nothing: its merge holds the last frame of the
//! HUD's colour or alpha while the other goes on. So its streams' own frames
//! are counted too, for a joined HUD video as well.

use std::collections::HashSet;
use std::path::Path;

use super::clip_frames::count_frames;
use super::segment_plan::TakeFacts;
use super::segmented::take_facts;
use super::{RenderJob, RenderUpdate};
use crate::hlcr::take_meta::StopsShort;

/// How many frames short of its take a video may be and still count as whole:
/// a wav's last part of a frame, the slack `segment_plan::plan` gives
/// `-shortest` too.
const SLACK_FRAMES: usize = 1;

/// Logs, with what FFmpeg printed (`log`), and sends that `job`'s finished
/// render `video` stops before its take does; nothing for a whole one.
/// `last_frame` is FFmpeg's own count, for a container that can't be read.
pub(super) fn report(job: &RenderJob, video: &Path, last_frame: Option<usize>, log: Option<&str>) {
    let Some(short) = check(job, video, last_frame) else {
        return;
    };
    crate::log_markdown(&crate::messages::render::stops_short(
        &job.job_id,
        job.take_folder.display(),
        job.clip.clip_type,
        short,
        log,
    ));
    job.send(RenderUpdate::StopsShort(job.job_id.clone(), short));
}

/// Where `video` stops, or `None` for a whole one and for one with nothing to
/// count against ([`expected_frames`]).
fn check(job: &RenderJob, video: &Path, last_frame: Option<usize>) -> Option<StopsShort> {
    // Custom arguments may cut the video or change its rate.
    if job.config.custom_args().is_some() && !job.is_hud {
        return None;
    }
    let facts = take_facts(&job.clip, job.config.target_codec, job.fps_used);
    let of = expected_frames(&facts, job.clip.has_no_sound)?;
    let extension = video.extension()?.to_string_lossy();
    let mut frames = count_frames(video, &format!(".{extension}")).or(last_frame)?;
    if job.is_hud {
        frames = frames.min(hud_frames(job).unwrap_or(usize::MAX));
    }
    (frames + SLACK_FRAMES < of).then_some(StopsShort { frames, of })
}

/// The frames of a HUD pair that both its colour and its alpha have. `None`
/// for a video that doesn't say: not an AVI, or one never finalised.
fn hud_frames(job: &RenderJob) -> Option<usize> {
    let clip = &job.clip;
    // Older autosaves predate the field; see `ffmpeg_args::input_args`.
    let alpha = clip.alpha_folder.as_deref().unwrap_or("hudalpha");
    let frames_of = |stream: &str| {
        let folder = job.take_folder.join(stream);
        match clip.video_file.as_deref() {
            Some(video) => crate::hlcr::scanner::avi_video_frames(&folder.join(video))
                .filter(|&frames| frames > 0),
            None => Some(sequence_frames(&folder)),
        }
    };
    Some(frames_of(&clip.img_folder)?.min(frames_of(alpha)?))
}

/// The frames FFmpeg reads of the BMP sequence in `folder`: up to the first
/// file missing or empty.
fn sequence_frames(folder: &Path) -> usize {
    let there: HashSet<String> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|file| file.metadata().is_ok_and(|meta| meta.len() > 0))
        .map(|file| file.file_name().to_string_lossy().to_lowercase())
        .collect();
    (0..there.len())
        .take_while(|frame| there.contains(&format!("{frame:05}.bmp")))
        .count()
}

/// The frames a one-piece render of the take holds when all of it can be
/// read: the take's, or as many as its sound covers at the rate they are read
/// at where that is fewer (`-shortest`). `None` when the take's frames, its
/// rate or its sound's length isn't known (an OBS take). The silent track of
/// a take with no sound always outlasts the picture.
fn expected_frames(facts: &TakeFacts, has_no_sound: bool) -> Option<usize> {
    if facts.frame_count == 0 {
        return None;
    }
    if has_no_sound {
        return Some(facts.frame_count);
    }
    let (_, rate) = facts.pictures?;
    let sound_frames = facts.wav_seconds? * f64::from(rate.num) / f64::from(rate.den);
    Some(facts.frame_count.min(sound_frames as usize))
}

#[cfg(test)]
mod tests {
    use super::super::segment_plan::{FrameRate, Pictures};
    use super::*;
    use crate::hlcr::config::RenderCodec;

    fn facts(frame_count: usize, num: u32, wav_seconds: Option<f64>) -> TakeFacts {
        TakeFacts {
            codec: RenderCodec::H264Software,
            is_hud: false,
            frame_count,
            pictures: Some((Pictures::Sequence, FrameRate { num, den: 1 })),
            wav_seconds,
        }
    }

    #[test]
    fn a_video_is_as_long_as_the_take_or_its_sound_whichever_ends_first() {
        assert_eq!(
            expected_frames(&facts(600, 300, Some(2.5)), false),
            Some(600)
        );
        assert_eq!(
            expected_frames(&facts(600, 300, Some(1.0)), false),
            Some(300)
        );
        // 120 fps frames read at 60 last twice as long as their sound.
        assert_eq!(
            expected_frames(&facts(1200, 60, Some(10.0)), false),
            Some(600)
        );
        // Read at 300, they end first.
        assert_eq!(
            expected_frames(&facts(1200, 300, Some(10.0)), false),
            Some(1200)
        );
        assert_eq!(expected_frames(&facts(600, 300, None), true), Some(600));
    }

    #[test]
    fn a_take_whose_length_is_not_known_has_nothing_to_count_against() {
        assert_eq!(expected_frames(&facts(0, 300, Some(2.0)), false), None);
        assert_eq!(expected_frames(&facts(600, 300, None), false), None);
        let no_rate = TakeFacts {
            pictures: None,
            ..facts(600, 300, Some(2.0))
        };
        assert_eq!(expected_frames(&no_rate, false), None);
    }
}
