//! Whether a finished video holds the whole take. FFmpeg ends the picture at
//! the first frame it can't read (a file missing, empty or on a drive that
//! dropped out) and exits with success, so a one-piece render is counted
//! against its take. Segments count themselves (`segment_runs`), and one that
//! comes out short sends the take here.

use std::collections::BTreeMap;
use std::path::Path;

use super::clip_frames::count_frames;
use super::segment_plan::{Segment, TakeFacts};
use super::segmented::take_facts;
use super::{RenderJob, RenderUpdate};
use crate::hlcr::scanner::bmp_frame_number;
use crate::hlcr::take_length::wav_promised_seconds;
use crate::hlcr::take_meta::StopsShort;

/// How many frames short of its take a video may be and still count as whole:
/// a wav's last part of a frame, the slack `segment_plan::plan` gives
/// `-shortest` too.
const SLACK_FRAMES: usize = 1;

/// Logs, with what FFmpeg printed (`log`), and sends that `job`'s finished
/// render `video` stops before its take does, and returns where. A whole one
/// only has what FFmpeg printed logged ([`log_complaints`]).
/// `last_frame` is FFmpeg's own count, for a container that can't be read.
pub(super) fn report(
    job: &RenderJob,
    video: &Path,
    last_frame: Option<usize>,
    log: Option<&str>,
) -> Option<StopsShort> {
    let Some(short) = check(job, video, last_frame) else {
        log_complaints(job, None, log);
        return None;
    };
    crate::log_markdown(&crate::messages::render::stops_short(
        &job.job_id,
        job.take_folder.display(),
        short,
        log,
    ));
    job.send(RenderUpdate::StopsShort(job.job_id.clone(), short));
    Some(short)
}

/// Logs what FFmpeg printed (`log`) while it wrote a video, or the `segment` of
/// one, that has all its frames: it shows the frame before in place of one it
/// can't decode and goes on. It runs at its `error` level, so a clean render
/// prints nothing.
pub(super) fn log_complaints(job: &RenderJob, segment: Option<Segment>, log: Option<&str>) {
    // Counted from one, as the job's own log counts them.
    let from = segment.map(|s| (s.index + 1, s.start_frame));
    if let Some(line) = log.and_then(|log| {
        crate::messages::render::ffmpeg_complained(
            &job.job_id,
            job.take_folder.display(),
            from,
            log,
        )
    }) {
        crate::log_markdown(&line);
    }
}

/// The frames `job`'s video holds when it is whole ([`expected_frames`]).
pub(super) fn frames_when_whole(job: &RenderJob) -> Option<usize> {
    let clip = &job.clip;
    let mut facts = take_facts(clip, job.config.target_codec, job.fps_used);
    // A wav cut off by the same drive ends the video early (`-shortest`), so
    // the sound counts as long as its header has it.
    facts.wav_seconds = clip
        .wav_file
        .as_deref()
        .and_then(|wav| wav_promised_seconds(&job.take_folder.join(wav)));
    expected_frames(&facts, clip.has_no_sound)
}

/// Where `video` stops, or `None` for a whole one and for one with nothing to
/// count against ([`expected_frames`]).
fn check(job: &RenderJob, video: &Path, last_frame: Option<usize>) -> Option<StopsShort> {
    let clip = &job.clip;
    let of = frames_when_whole(job)?;
    // Custom arguments may cut the video or change its rate, so the frames
    // FFmpeg could read are counted in its place. The HUD never uses them.
    let frames = if job.config.custom_args().is_some() && !job.is_hud {
        if clip.video_file.is_some() {
            return None;
        }
        readable_frames(&job.take_folder.join(&clip.img_folder))
    } else {
        let extension = video.extension()?.to_string_lossy();
        count_frames(video, &format!(".{extension}")).or(last_frame)?
    };
    (frames + SLACK_FRAMES < of).then_some(StopsShort { frames, of })
}

/// The frames FFmpeg reads of the BMP sequence in `folder`: from its first
/// number up to one that is missing or empty.
fn readable_frames(folder: &Path) -> usize {
    let there: BTreeMap<usize, u64> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|file| Some((bmp_frame_number(&file.path())?, file.metadata().ok()?.len())))
        .collect();
    let first = there.keys().next().copied().unwrap_or(0);
    (first..)
        .zip(&there)
        .take_while(|(next, (number, bytes))| next == *number && **bytes > 0)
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
