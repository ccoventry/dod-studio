//! Keeps a render's colour the same whichever capture codec made the take,
//! on every FFmpeg (#1680).
//!
//! Where a video's half-size colour planes sit against its picture is a tag
//! on each frame, its chroma location. FFmpeg's H.264 decoder sets one
//! (`left`), even on lossless RGB, and so does its HEVC one, for a take
//! recorded with HEVC (NVENC); Ut Video and FFV1 frames and BMP files
//! carry none. FFmpeg 9.1 follows the tag when it makes a 4:2:2 or 4:2:0
//! picture, and 7.1 and 8.1 ignore it, so an x264 take rendered with slightly
//! different colour than the same frames from any other codec, on 9.1 only.
//! [`UNTAG`] takes the tag off before the conversion: what every FFmpeg does
//! with a frame that has none is what 7.1 and 8.1 do with all of them.

use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::process::Command;

use super::{RenderJob, is_exiting};
use crate::hlcr::config::{RenderCodec, RenderConfig};
use crate::hlcr::scanner::{ClipData, ClipType};
use crate::sys::child_job::output_ending_with_studio;

/// The filter that takes the tag off a frame and changes nothing else in it.
const UNTAG: &str = "setparams=chroma_location=unspecified";

/// How long FFmpeg may take to describe one filter. It takes well under a
/// second; a busy PC gets more, and one that never answers is not waited on.
const ASK_LIMIT: Duration = Duration::from_secs(10);
/// How often a waiting job looks at its cancel flag, as `ffmpeg_run` does.
const CANCEL_POLL: Duration = Duration::from_millis(200);

/// The options that give a picture its filters; with a `/`, from a file.
const FILTER_OPTIONS: &[&str] = &[
    "-vf",
    "-filter",
    "-filter_complex",
    "-lavfi",
    "-filter_script",
    "-filter_complex_script",
    "-/vf",
    "-/filter",
    "-/filter_complex",
    "-/lavfi",
];
/// The options that name a picture's encoder, or `copy`.
const CODEC_OPTIONS: &[&str] = &["-c", "-codec", "-vcodec"];

/// The question to FFmpeg was given up: the job was cancelled, or Studio is
/// closing. Not "no filter", which would read as other settings and clear
/// the segments a stopped render left to resume.
pub(super) struct GivenUp;

/// The filter `job`'s main picture goes through before it is encoded:
/// [`UNTAG`], or `None` when the render needs none ([`can_need_untag`]), is
/// a Custom one with a filter of its own, or has an FFmpeg that can't do it.
/// Starts FFmpeg once to ask, for a take that is a video.
pub(super) async fn filter_for(job: &RenderJob) -> Result<Option<&'static str>, GivenUp> {
    if !can_need_untag(&job.clip, &job.config) {
        return Ok(None);
    }
    if job.config.custom_args().is_some_and(has_own_filter) {
        crate::log_markdown(&crate::messages::render::chroma_tag_left_to_own_filter(
            &job.job_id,
        ));
        return Ok(None);
    }
    let help = tokio::select! {
        help = setparams_help(Path::new(&job.config.ffmpeg_path)) => help,
        // Giving the question up ends its FFmpeg.
        () = cancelled(&job.cancel) => return Err(GivenUp),
    };
    // The way out ends the FFmpeg that was asked, too.
    if is_exiting() {
        return Err(GivenUp);
    }
    Ok(match help {
        Ok(help) => untag_from_help(&help),
        Err(why) => {
            crate::log_markdown(&crate::messages::render::chroma_tag_not_checked(
                &job.job_id,
                why,
            ));
            None
        }
    })
}

/// Returns once `cancel` is set.
async fn cancelled(cancel: &AtomicBool) {
    while !cancel.load(Ordering::Relaxed) {
        tokio::time::sleep(CANCEL_POLL).await;
    }
}

/// [`UNTAG`] when `help`, FFmpeg's own list of `setparams` options, has the
/// one it sets. An FFmpeg without it (7.0 and older) would refuse the filter
/// and fail the render, and has no use for it: the option is older than the
/// scaler that follows the tag.
fn untag_from_help(help: &str) -> Option<&'static str> {
    help.contains("chroma_location").then_some(UNTAG)
}

/// Whether a render of `clip` with `config` can meet the tag: its picture is
/// a video, converted by FFmpeg. Not the HUD pass, which is 4:4:4 and has no
/// half-size planes, and not a render that copies the picture, which FFmpeg
/// refuses to filter.
fn can_need_untag(clip: &ClipData, config: &RenderConfig) -> bool {
    clip.video_file.is_some()
        && clip.clip_type != ClipType::HudOnly
        && config.target_codec != RenderCodec::SourceCopy
        && !config.custom_args().is_some_and(copies_picture)
}

/// Whether `word` is one of `options`, given for the picture or for every
/// stream: `-c`, `-c:v:0`, `-c:0`, but not the sound's `-c:a`, nor
/// subtitles', data's or attachments'.
fn is_for_picture(word: &str, options: &[&str]) -> bool {
    let (option, stream) = word.split_once(':').unwrap_or((word, ""));
    options.contains(&option) && !stream.starts_with(['a', 's', 'd', 't'])
}

/// Whether a Custom render's own FFmpeg arguments copy the picture.
fn copies_picture(custom_args: &str) -> bool {
    let words: Vec<&str> = custom_args.split_whitespace().collect();
    words
        .windows(2)
        .any(|pair| pair[1] == "copy" && is_for_picture(pair[0], CODEC_OPTIONS))
}

/// Whether a Custom render's own FFmpeg arguments bring a filter that can be
/// the picture's. Studio adds none beside it: of two `-vf`s FFmpeg runs only
/// the last, the user's, and it refuses a `-vf` for a picture that comes out
/// of a `-filter_complex`. Some graphs are only for the sound and would leave
/// the place free; telling them apart takes reading the graph, and a wrong
/// guess would fail the render.
fn has_own_filter(custom_args: &str) -> bool {
    custom_args
        .split_whitespace()
        .any(|word| is_for_picture(word, FILTER_OPTIONS))
}

/// What `ffmpeg` says about its `setparams` filter, its options included.
async fn setparams_help(ffmpeg: &Path) -> Result<String, String> {
    let mut cmd = Command::new(ffmpeg);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(crate::sys::CREATE_NO_WINDOW);
    cmd.args(["-hide_banner", "-h", "filter=setparams"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let answer = output_ending_with_studio(&mut cmd, crate::messages::FFMPEG_RENDER);
    match tokio::time::timeout(ASK_LIMIT, answer).await {
        Ok(Ok(out)) if out.status.success() => {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        }
        Ok(Ok(out)) => Err(out.status.to_string()),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err(crate::messages::render::ffmpeg_did_not_answer(ASK_LIMIT)),
    }
}

#[cfg(test)]
#[path = "chroma_siting_tests.rs"]
mod tests;
