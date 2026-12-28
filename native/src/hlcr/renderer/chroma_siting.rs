//! Keeps a render's colour the same whichever capture codec made the take,
//! on every FFmpeg (#1680).
//!
//! Where a video's half-size colour planes sit against its picture is a tag
//! on each frame, its chroma location. FFmpeg's H.264 decoder sets one
//! (`left`), even on lossless RGB; Ut Video and FFV1 frames and BMP files
//! carry none. FFmpeg 9.1 follows the tag when it makes a 4:2:2 or 4:2:0
//! picture, and 7.1 and 8.1 ignore it, so an x264 take rendered with slightly
//! different colour than the same frames from any other codec, on 9.1 only.
//! [`UNTAG`] takes the tag off before the conversion: what every FFmpeg does
//! with a frame that has none is what 7.1 and 8.1 do with all of them.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use super::RenderJob;
use crate::hlcr::config::{RenderCodec, RenderConfig};
use crate::hlcr::scanner::{ClipData, ClipType};

/// The filter that takes the tag off a frame and changes nothing else in it.
const UNTAG: &str = "setparams=chroma_location=unspecified";

/// How long FFmpeg may take to describe one filter. It takes well under a
/// second; a busy PC gets more, and one that never answers is not waited on.
const ASK_LIMIT: Duration = Duration::from_secs(10);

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

/// The filter `job`'s main picture goes through before it is encoded:
/// [`UNTAG`], or `None` when the render needs none ([`can_need_untag`]) or
/// its FFmpeg can't do it. Starts FFmpeg once to ask, for a take that is a
/// video.
pub(super) async fn filter_for(job: &RenderJob) -> Option<&'static str> {
    if !can_need_untag(&job.clip, &job.config) {
        return None;
    }
    match setparams_help(Path::new(&job.config.ffmpeg_path)).await {
        Ok(help) => untag_from_help(&help),
        Err(why) => {
            crate::log_markdown(&crate::messages::render::chroma_tag_not_checked(
                &job.job_id,
                why,
            ));
            None
        }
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
/// half-size planes, and not a Custom render that brings a filter of its own
/// or copies the picture ([`has_no_place_for_a_filter`]).
fn can_need_untag(clip: &ClipData, config: &RenderConfig) -> bool {
    clip.video_file.is_some()
        && clip.clip_type != ClipType::HudOnly
        && config.target_codec != RenderCodec::SourceCopy
        && !config.custom_args().is_some_and(has_no_place_for_a_filter)
}

/// Whether a Custom render's own FFmpeg arguments leave no place for a `-vf`
/// of ours: FFmpeg refuses one beside a copied picture or a
/// `-filter_complex`, and of two `-vf`s it runs only the last, the user's.
/// An option for the sound (`-c:a copy`, `-filter:a`) leaves the place free.
fn has_no_place_for_a_filter(custom_args: &str) -> bool {
    let is_for_picture = |word: &str, options: &[&str]| {
        let (option, stream) = word.split_once(':').unwrap_or((word, ""));
        options.contains(&option) && !stream.starts_with('a')
    };
    let words: Vec<&str> = custom_args.split_whitespace().collect();
    words.iter().any(|w| is_for_picture(w, FILTER_OPTIONS))
        || words
            .windows(2)
            .any(|pair| pair[1] == "copy" && is_for_picture(pair[0], CODEC_OPTIONS))
}

/// What `ffmpeg` says about its `setparams` filter, its options included.
async fn setparams_help(ffmpeg: &Path) -> Result<String, String> {
    let mut cmd = Command::new(ffmpeg);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(crate::sys::CREATE_NO_WINDOW);
    cmd.args(["-hide_banner", "-h", "filter=setparams"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    match tokio::time::timeout(ASK_LIMIT, cmd.output()).await {
        Ok(Ok(out)) => Ok(String::from_utf8_lossy(&out.stdout).into_owned()),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err(crate::messages::render::ffmpeg_did_not_answer(ASK_LIMIT)),
    }
}

#[cfg(test)]
#[path = "chroma_siting_tests.rs"]
mod tests;
