//! Whether a finished video holds the whole take. FFmpeg ends the picture at
//! the first frame it can't read (a file missing, empty or on a drive that
//! dropped out) and exits with success, so a one-piece render is counted
//! against its take. Segments count themselves (`segment_runs`), and one that
//! comes out short sends the take here.
//!
//! A take whose video is an MP4 or MOV (an OBS take) is compared in seconds,
//! not frames: OBS drops frames, which FFmpeg repeats in the video it writes.
//! Where neither can be told (an MKV, a fragmented MP4, custom arguments), a
//! render FFmpeg printed an error for may be short ([`Count::Unknown`]).

use std::collections::BTreeMap;
use std::path::Path;

use super::clip_frames::{TrackLengths, count_frames, picture_secs, track_lengths};
use super::segment_plan::{Segment, TakeFacts};
use super::segmented::take_facts;
use super::{RenderJob, RenderUpdate};
use crate::hlcr::clip_id::mov_tags::is_mov_family;
use crate::hlcr::scanner::bmp_frame_number;
use crate::hlcr::take_length::{SHORT_MIN_SECONDS, wav_promised_seconds};
use crate::hlcr::take_meta::StopsShort;

/// How many frames short of its take a video may be and still count as whole:
/// a wav's last part of a frame, the slack `segment_plan::plan` gives
/// `-shortest` too.
const SLACK_FRAMES: usize = 1;

/// How far short of its take a whole video may be where the two are compared
/// in seconds: a frame or two, and the last sound packet. Between this and
/// [`SHORT_MIN_SECONDS`] a picture that began after its sound comes out short
/// too, so that much says nothing.
const SLACK_SECS: f64 = 0.05;

/// What a video's length says of how far its take was read.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Count {
    Whole,
    Short(StopsShort),
    /// It can't be counted, or is short by too little to say.
    Unknown,
}

/// Logs, with what FFmpeg printed (`log`), and sends that `job`'s finished
/// render `video` stops before its take does, and returns where, or that it
/// may: it can't be counted and FFmpeg printed an error. A whole one
/// only has what FFmpeg printed logged ([`log_complaints`]).
/// `last_frame` is FFmpeg's own count, for a container that can't be read.
pub(super) fn report(
    job: &RenderJob,
    video: &Path,
    last_frame: Option<usize>,
    log: Option<&str>,
) -> Option<StopsShort> {
    let short = match check(job, video, last_frame) {
        Count::Short(short) => short,
        Count::Whole => {
            log_complaints(job, None, log);
            return None;
        }
        Count::Unknown => {
            report_may_stop_short(job, log);
            return None;
        }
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

/// Logs and sends that `job`'s video, which nobody can count, may stop before
/// its take does: FFmpeg printed an error (`log`), and it ends a video at what
/// it can't read. Nothing for a clean render.
fn report_may_stop_short(job: &RenderJob, log: Option<&str>) {
    let Some(line) = log.and_then(|log| {
        crate::messages::render::may_stop_short(&job.job_id, job.take_folder.display(), log)
    }) else {
        return;
    };
    crate::log_markdown(&line);
    job.send(RenderUpdate::MayStopShort(job.job_id.clone()));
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

/// Whether `video` holds all of `job`'s take ([`expected_frames`],
/// [`count_seconds`]).
fn check(job: &RenderJob, video: &Path, last_frame: Option<usize>) -> Count {
    let clip = &job.clip;
    // Custom arguments may cut the video or change its rate, so the frames
    // FFmpeg could read are counted in its place. The HUD never uses them.
    let is_custom = job.config.custom_args().is_some() && !job.is_hud;
    if let Some(source) = clip.video_file.as_deref() {
        let source = job.take_folder.join(&clip.img_folder).join(source);
        if is_custom {
            return Count::Unknown;
        }
        if is_mov_family(&source) {
            return check_seconds(job, &source, video).unwrap_or(Count::Unknown);
        }
    }
    let Some(of) = frames_when_whole(job) else {
        return Count::Unknown;
    };
    let frames = if is_custom {
        Some(readable_frames(&job.take_folder.join(&clip.img_folder)))
    } else {
        video.extension().and_then(|extension| {
            count_frames(video, &format!(".{}", extension.to_string_lossy())).or(last_frame)
        })
    };
    match frames {
        Some(frames) if frames + SLACK_FRAMES < of => Count::Short(StopsShort { frames, of }),
        Some(_) => Count::Whole,
        None => Count::Unknown,
    }
}

/// [`count_seconds`] of `video` against the take's MP4 or MOV `source`, and the
/// take's wav where its sound is in one; `None` when a length can't be read.
/// The silent track of a take with no sound always outlasts the picture.
fn check_seconds(job: &RenderJob, source: &Path, video: &Path) -> Option<Count> {
    let mut take = track_lengths(source)?;
    if let Some(wav) = job.clip.wav_file.as_deref() {
        take.sound_secs = Some(wav_promised_seconds(&job.take_folder.join(wav))?);
    } else if job.clip.has_no_sound {
        take.sound_secs = None;
    }
    Some(count_seconds(&take, picture_secs(video)?))
}

/// Whether `video_secs` of video hold all of `take`: its picture, or as much as
/// its sound covers where that is shorter (`-shortest`). Where the video stops
/// is given in the take's frames.
fn count_seconds(take: &TrackLengths, video_secs: f64) -> Count {
    let whole_secs = take
        .sound_secs
        .map_or(take.picture_secs, |sound| sound.min(take.picture_secs));
    if video_secs + SLACK_SECS >= whole_secs && whole_secs > 0.0 {
        return Count::Whole;
    }
    if video_secs + SHORT_MIN_SECONDS >= whole_secs {
        return Count::Unknown;
    }
    let frame_at = |secs: f64| (take.frames as f64 * secs / take.picture_secs).round() as usize;
    Count::Short(StopsShort {
        frames: frame_at(video_secs),
        of: frame_at(whole_secs),
    })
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
/// rate or its sound's length isn't known (an OBS take, for which see
/// [`check_seconds`]). The silent track of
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
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, mpsc};

    use super::super::clip_frames::tests::obs_mp4;
    use super::super::segment_plan::{FrameRate, Pictures};
    use super::*;
    use crate::hlcr::config::{RenderCodec, RenderConfig};
    use crate::hlcr::scanner::{ClipData, ClipType};
    use crate::test_support::Scratch;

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
    fn obs_take(frames: usize, picture_secs: f64, sound_secs: f64) -> TrackLengths {
        TrackLengths {
            frames,
            picture_secs,
            sound_secs: Some(sound_secs),
        }
    }

    #[test]
    fn an_obs_video_well_short_of_its_take_says_where_in_the_takes_frames() {
        assert_eq!(
            count_seconds(&obs_take(600, 10.0, 10.0), 4.0),
            Count::Short(StopsShort {
                frames: 240,
                of: 600
            })
        );
        // The sound ends first: that is how much a whole one holds.
        assert_eq!(
            count_seconds(&obs_take(600, 10.0, 8.0), 4.0),
            Count::Short(StopsShort {
                frames: 240,
                of: 480
            })
        );
    }

    #[test]
    fn an_obs_video_as_long_as_its_take_is_whole_whatever_its_frames() {
        // OBS dropped a third of them, which FFmpeg's video repeats.
        assert_eq!(
            count_seconds(&obs_take(400, 10.0, 10.02), 10.0),
            Count::Whole
        );
        assert_eq!(count_seconds(&obs_take(600, 10.0, 9.8), 9.78), Count::Whole);
        let no_sound = TrackLengths {
            sound_secs: None,
            ..obs_take(600, 10.0, 0.0)
        };
        assert_eq!(count_seconds(&no_sound, 10.0), Count::Whole);
    }

    #[test]
    fn an_obs_video_short_by_less_than_half_a_second_says_nothing() {
        assert_eq!(
            count_seconds(&obs_take(600, 10.0, 10.0), 9.7),
            Count::Unknown
        );
        // A sound track with nothing in it says nothing of the picture.
        assert_eq!(
            count_seconds(&obs_take(600, 10.0, 0.0), 0.0),
            Count::Unknown
        );
    }

    /// What `report` sends, in scratch folder `tag`, for a take of OBS's `name` whose render is a MOV of
    /// `video_frames` at 60 fps, as FFmpeg printed `log`.
    fn sent_for(
        tag: &'static str,
        name: &str,
        source: &[u8],
        video_frames: u32,
        codec: RenderCodec,
        log: Option<&str>,
    ) -> Vec<String> {
        let root = Scratch::new(tag);
        let take = root.join("take0000");
        std::fs::create_dir_all(take.join("all")).unwrap();
        std::fs::write(take.join("all").join(name), source).unwrap();
        let video = root.join("clip.partial.mov");
        std::fs::write(&video, obs_mp4(video_frames, 60)).unwrap();
        let clip = ClipData {
            clip_name: None,
            take_folder: take.to_string_lossy().into_owned(),
            clip_type: ClipType::Single,
            img_folder: "all".to_string(),
            wav_file: None,
            base_name: "t".to_string(),
            frame_count: 0,
            width: 0,
            height: 0,
            date: "-".to_string(),
            video_file: Some(name.to_string()),
            alpha_folder: None,
            partial: None,
            has_no_sound: false,
        };
        let config = RenderConfig {
            target_codec: codec,
            custom_codec_args: "-c:v ffv1".to_string(),
            ..RenderConfig::default()
        };
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let job = RenderJob::new("7".to_string(), clip, config, tx, cancel);
        report(&job, &video, None, log);
        rx.try_iter().map(|update| format!("{update:?}")).collect()
    }

    const READ_ERROR: Option<&str> = Some("Error during demuxing: Input/output error");

    #[test]
    fn an_obs_mp4_render_is_held_to_the_takes_own_length() {
        let take = obs_mp4(600, 10);
        let sent = |video_frames| {
            let prores = RenderCodec::ProRes422;
            sent_for(
                "stops_short_obs_mp4",
                "video.mp4",
                &take,
                video_frames,
                prores,
                READ_ERROR,
            )
        };
        assert_eq!(
            sent(240),
            [r#"StopsShort("7", StopsShort { frames: 240, of: 600 })"#]
        );
        // A whole video with an error on the way is whole, like any take's.
        assert!(sent(600).is_empty());
    }

    /// An MKV, an MP4 that can't be read (its drive is gone), and one rendered
    /// with custom arguments: no count, so only FFmpeg's own error says
    /// anything.
    #[test]
    fn a_take_nobody_can_count_may_be_short_only_where_ffmpeg_printed_an_error() {
        let mkv = b"\x1a\x45\xdf\xa3".as_slice();
        let mp4 = obs_mp4(600, 10);
        for (name, source, codec) in [
            ("video.mkv", mkv, RenderCodec::ProRes422),
            ("video.mp4", b"", RenderCodec::ProRes422),
            ("video.mp4", &mp4, RenderCodec::Custom),
        ] {
            let sent = |log| sent_for("may_stop_short_obs", name, source, 240, codec, log);
            assert_eq!(sent(READ_ERROR), [r#"MayStopShort("7")"#], "{name}");
            assert!(sent(None).is_empty(), "{name}");
        }
    }
}
