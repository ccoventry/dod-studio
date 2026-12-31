//! The FFmpeg command line a render job runs: its inputs for each take
//! shape, the encoder settings and container for each codec, and the output
//! options every render shares. Pure: nothing here reads the disk or spawns.

use std::path::Path;

use super::{bottom_up_rows, colour_matrix};
use crate::hlcr::config::{RenderCodec, RenderConfig};
use crate::hlcr::scanner::{ClipData, ClipType};
use crate::hlcr::take_frames::sequence_pattern;

/// The HUD pass's merge: the HUD's colour (input 0) with the matte HLAE
/// writes into the red channel of `hudalpha` (input 1).
///
/// `format=gbrp` first, because `extractplanes=r` has no red plane to take
/// from a YUV picture and FFmpeg stops the render. Takes captured with the
/// old "x264 lossless" option have a `yuv444p` `hudalpha` (#1662); for RGB
/// input (BMP, Ut Video, FFV1, x264 RGB) the conversion changes no pixel.
///
/// `shortest=1`, because the merge otherwise holds the last frame of whichever
/// input ends first: a HUD that stands still in a video of full length, which
/// no frame count shows (`stops_short`).
const HUD_ALPHA_MERGE: &str =
    "[1:v]format=gbrp,extractplanes=r[alpha];[0:v][alpha]alphamerge=shortest=1";

/// The HUD pass's merge followed by the picture's `filter`, if it has one:
/// the graph a label or more filters go straight after.
pub(super) fn hud_graph(filter: Option<&str>) -> String {
    match filter {
        Some(filter) => format!("{HUD_ALPHA_MERGE},{filter}"),
        None => HUD_ALPHA_MERGE.to_string(),
    }
}

/// The picture encoder's arguments and the container they go in.
///
/// Decided in the same match, not looked up separately, so the two can't
/// silently drift apart the way the old string-keyed get_codec_preset()
/// already had (it matched "h264" for .mp4, but RenderCodec::NvencH264 has
/// always mapped to the distinct "h264_nvenc" id — dead code, removed, never
/// actually wired to a render).
#[derive(Debug, PartialEq)]
pub(super) struct Encode<'a> {
    /// Not `'static`: the Custom arm borrows from `config.custom_codec_args`.
    pub(super) video_args: Vec<&'a str>,
    /// With its dot: `.mp4`, `.mov`, `.avi`, `.mkv`.
    pub(super) file_ext: &'static str,
}

/// Both NVENC choices' rate control (#1853): a constant QP of 15. NVENC's
/// default VBR mode with `-cq 15` stops at the level's bitrate ceiling
/// (about 120 Mb/s for H.264 and 95 for HEVC at 1440p 300 fps) whatever
/// `-cq` says; constant QP has no ceiling, so 15 means 15 at any size and
/// frame rate (`docs/intermediate_codec_comparison.md`). A busy clip makes
/// a bigger file in exchange.
const NVENC_CONSTANT_QP: &[&str] = &[
    "-preset", "p6", "-tune", "hq", "-rc", "constqp", "-qp", "15", "-pix_fmt", "yuv420p",
];

/// The encoder and container for a job, or why it can't be rendered.
/// Alpha/HUD output always needs a MOV container regardless of the selected
/// codec (QuickTime-style alpha), matching dev's own behaviour and the
/// dropdown's "MP4" label applying only to the non-alpha H.264 variants.
pub(super) fn encode_settings(is_hud: bool, config: &RenderConfig) -> Result<Encode<'_>, String> {
    let mut codec_args: Vec<&str> = Vec::new();
    let file_ext = if is_hud {
        // Still `prores_ks` where the main picture moved to `prores_aw`
        // (#1854): whether VEGAS reads `prores_aw`'s alpha is not measured.
        codec_args.extend_from_slice(&[
            "-c:v",
            "prores_ks",
            "-profile:v",
            "4444",
            "-pix_fmt",
            "yuva444p10le",
        ]);
        ".mov"
    } else {
        match config.target_codec {
            RenderCodec::NvencH264 => {
                codec_args.extend_from_slice(&["-c:v", "h264_nvenc"]);
                codec_args.extend_from_slice(NVENC_CONSTANT_QP);
                ".mp4"
            }
            // `hvc1`, not FFmpeg's default `hev1`: the tag Apple's players
            // and editors read HEVC in an MP4 by.
            RenderCodec::NvencHevc => {
                codec_args.extend_from_slice(&["-c:v", "hevc_nvenc"]);
                codec_args.extend_from_slice(NVENC_CONSTANT_QP);
                codec_args.extend_from_slice(&["-tag:v", "hvc1"]);
                ".mp4"
            }
            RenderCodec::H264Software => {
                codec_args.extend_from_slice(&[
                    "-c:v", "libx264", "-preset", "fast", "-crf", "16", "-pix_fmt", "yuv420p",
                ]);
                ".mp4"
            }
            codec @ (RenderCodec::ProRes
            | RenderCodec::ProRes422
            | RenderCodec::ProResLt
            | RenderCodec::ProRes4444) => {
                codec_args.extend(prores_args(codec));
                ".mov"
            }
            RenderCodec::DnxHr => {
                codec_args.extend_from_slice(&[
                    "-c:v",
                    "dnxhd",
                    "-profile:v",
                    "dnxhr_hq",
                    "-pix_fmt",
                    "yuv422p",
                ]);
                ".mov"
            }
            RenderCodec::HuffYuv => {
                codec_args.extend_from_slice(&["-c:v", "huffyuv", "-pix_fmt", "yuv422p"]);
                ".avi"
            }
            // Packed 4:2:2 (FourCC YUY2), not planar yuv422p: FFmpeg tags
            // planar 4:2:2 as Y42B, which VEGAS 14 and 21 refuse (#1739).
            // Same size and colour.
            RenderCodec::Uncompressed => {
                codec_args.extend_from_slice(&["-c:v", "rawvideo", "-pix_fmt", "yuyv422"]);
                ".avi"
            }
            RenderCodec::UncompressedRgb => {
                codec_args.extend_from_slice(&["-c:v", "rawvideo", "-pix_fmt", "bgr24"]);
                codec_args.extend_from_slice(&bottom_up_rows::STORED);
                ".avi"
            }
            // No allow-list, no parsing beyond the whitespace split --
            // FFmpeg itself is what validates this, exactly as it would a
            // codec typed directly at a terminal.
            RenderCodec::Custom => {
                if config.custom_codec_args.trim().is_empty() {
                    return Err(crate::messages::render::custom_codec_needs_arguments());
                }
                codec_args.extend(config.custom_codec_args.split_whitespace());
                ".mkv"
            }
            // A Skip job returns before it gets here — it has its own
            // extension and never runs an FFmpeg encode at all. Not
            // `unreachable!()`: release builds run with `panic = "abort"`
            // (see `obs::session::ObsSession::stop_handle`'s doc comment), so
            // a panic here would kill the whole render batch, not just this
            // job, if some future edit ever broke that invariant. Failing
            // loudly through the normal update channel costs nothing today
            // and is safe if it ever turns out to be reachable.
            RenderCodec::SourceCopy => {
                return Err(crate::messages::render::source_copy_reached_codec_path());
            }
        }
    };
    Ok(Encode {
        video_args: codec_args,
        file_ext,
    })
}

/// The main picture's `-c:v` args for a ProRes choice; empty for any other
/// codec. `prores_aw`, which threads by frame, not `prores_ks`, which
/// threads by slice and took about 3x as long (#1854). The HUD stream never
/// comes here: it is always 4444 with alpha, still from `prores_ks`.
pub(super) fn prores_args(codec: RenderCodec) -> Vec<&'static str> {
    match codec.prores_profile() {
        Some((profile, pix_fmt, _)) => vec![
            "-c:v",
            "prores_aw",
            "-profile:v",
            profile,
            "-pix_fmt",
            pix_fmt,
        ],
        None => Vec::new(),
    }
}

/// The audio encoder for a container.
///
/// MP4 has never had solid cross-player support for raw PCM audio — ffmpeg's
/// MP4 muxer boxes it as `ipcm`, which FFmpeg/VLC read fine but which Vegas
/// Pro (and likely other strict NLEs) can't decode, producing garbled/static
/// audio despite the samples themselves being intact (confirmed: the exact
/// same PCM bytes remuxed into a .mov container instead, where ffmpeg uses
/// the older/broadly-supported `sowt` tag, play back correctly everywhere).
/// AAC sidesteps the whole box-tag mess and is the standard choice for MP4
/// audio; every other codec here (ProRes/DNxHD's .mov, HuffYUV/rawvideo's
/// .avi) stays lossless PCM since none of them are .mp4.
pub(super) fn audio_codec_args(file_ext: &str) -> &'static [&'static str] {
    if file_ext == ".mp4" {
        &["-c:a", "aac", "-b:a", "192k"]
    } else {
        &["-c:a", "pcm_s16le"]
    }
}

/// FFmpeg's `-threads` for one job: the machine's threads shared between
/// the renders allowed at once, at least 1; 2 when the machine won't say.
pub(super) fn threads_per_process(available: Option<usize>, max_concurrent: usize) -> usize {
    match available {
        Some(val) => std::cmp::max(1, val / max_concurrent),
        None => 2,
    }
}

/// The silent track a take with no sound renders with (#2300): FFmpeg's
/// `anullsrc` as an input, at the format of HLAE's own `sound.wav`, 22,050 Hz
/// stereo (`docs/hlae_protocols.md`), so the clip's sound track reads like
/// every other take's. The source never ends by itself: the render's
/// `-shortest` ends it with the picture, and [`silent_track_secs`] bounds it
/// too where the picture's length is known, so an FFmpeg whose `-shortest`
/// missed the picture's end could not write sound until the drive fills.
pub(super) const SILENT_TRACK: [&str; 4] = ["-f", "lavfi", "-i", "anullsrc=r=22050:cl=stereo"];

/// The bytes of [`SILENT_TRACK`] in an uncompressed render: 16-bit PCM at
/// 22,050 Hz stereo, for as long as `frame_count` frames at `fps` (#2300).
pub(super) fn silent_track_bytes(frame_count: usize, fps: u32) -> u64 {
    const BYTES_PER_SECOND: u64 = 22_050 * 2 * 2;
    if fps == 0 {
        return 0;
    }
    (frame_count as u64 * BYTES_PER_SECOND).div_ceil(u64::from(fps))
}

/// How long a take with no sound's silent track may run: its picture's
/// length plus a second, which `-shortest` then trims to the picture.
/// The length is the frames it has now (`scanner::frames_now`). The
/// picture's rate is the one a frame sequence is read at, or a video's own
/// from its AVI header (HLAE writes a video take as an AVI). `None` where
/// either is unknown: no frames counted (an autosave-recovered stub whose
/// take is gone) or an unreadable header, and `-shortest` alone ends the
/// track.
fn silent_track_secs(clip: &ClipData, fps: u32) -> Option<f64> {
    let stream = Path::new(&clip.take_folder).join(&clip.img_folder);
    let frames = crate::hlcr::scanner::frames_now(clip);
    if frames == 0 {
        return None;
    }
    let rate = match clip.video_file.as_deref() {
        None => f64::from(fps),
        Some(video) => {
            let (rate, scale) = crate::hlcr::scanner::avi_frame_rate(&stream.join(video))?;
            f64::from(rate) / f64::from(scale)
        }
    };
    (rate > 0.0).then(|| frames as f64 / rate + 1.0)
}

/// The input that gives a render its sound: the take's wav, or
/// [`SILENT_TRACK`] for a take with no sound, bounded by
/// [`silent_track_secs`]. `None` for an OBS take, whose sound is in its
/// video.
fn sound_input(clip: &ClipData, fps: u32) -> Option<Vec<String>> {
    match clip.wav_file.as_deref() {
        Some(wav) => Some(vec!["-i".to_string(), wav.to_string()]),
        None if clip.has_no_sound => {
            let mut args = Vec::new();
            if let Some(secs) = silent_track_secs(clip, fps) {
                args.extend(["-t".to_string(), format!("{secs:.3}")]);
            }
            args.extend(SILENT_TRACK.map(str::to_string));
            Some(args)
        }
        None => None,
    }
}

/// The input arguments for a take's shape: a BMP sequence or a video per
/// stream folder, one picture or the HUD's colour and alpha pair, with its
/// wav, a silent track (a take with no sound, #2300) or (an OBS take) the
/// audio already in the video. Paths are relative: FFmpeg runs in the take
/// folder.
///
/// `-framerate` is given only for a BMP sequence. It tells FFmpeg how to
/// interpret an untimed image sequence; a video carries its own timing, and
/// forcing a rate onto it would re-time the clip. That also means a video
/// take cannot suffer the FPS mismatch that BMP takes can — there is no
/// second number to disagree with.
///
/// The sound `expect`s hold because `check_inputs` refuses a HUD take
/// without a wav unless it has no sound at all, and the scanner admits a
/// BMP take only on the same terms (`take_shape_is_renderable`).
///
/// `picture_filter` goes into the HUD pair's graph, the only filter FFmpeg
/// takes there; any other take gets it as a `-vf` ([`FfmpegArgs::to_args`]).
pub(super) fn input_args(clip: &ClipData, fps: u32, picture_filter: Option<&str>) -> Vec<String> {
    // The alpha half of a HUD pair, as the scanner recorded it. Older autosaves
    // predate the field, so fall back to the literal the renderer used to
    // hardcode — that is exactly what those takes were scanned as.
    let alpha_folder = clip.alpha_folder.as_deref().unwrap_or("hudalpha");
    let is_hud = clip.clip_type == ClipType::HudOnly;
    let sound_args = sound_input(clip, fps);
    let sound: Option<Vec<&str>> = sound_args
        .as_ref()
        .map(|args| args.iter().map(String::as_str).collect());
    let fps = &fps.to_string();
    let hud_graph = format!("{}[hud]", hud_graph(picture_filter));
    let mut args: Vec<String> = Vec::new();
    let mut push = |items: &[&str]| args.extend(items.iter().map(|s| s.to_string()));

    if let Some(video) = clip.video_file.as_deref() {
        if is_hud {
            #[expect(
                clippy::expect_used,
                reason = "the clip was checked for a wav file or no sound earlier in this build"
            )]
            let sound = sound.expect("validated by check_inputs: HUD clips require a wav or none");
            let hud_color_input = format!("{}/{}", clip.img_folder, video);
            let hud_alpha_input = format!("{}/{}", alpha_folder, video);
            push(&["-i", &hud_color_input, "-i", &hud_alpha_input]);
            push(&sound);
            push(&[
                "-filter_complex",
                &hud_graph,
                "-map",
                "[hud]",
                "-map",
                "2:a",
            ]);
        } else if let Some(sound) = sound {
            let video_input = format!("{}/{}", clip.img_folder, video);
            push(&["-i", &video_input]);
            push(&sound);
        } else {
            // An OBS take: the video already carries its own audio stream, so
            // there is nothing to mux against. A single input with no `-map`
            // needed — FFmpeg's default stream selection already picks one
            // video and one audio stream out of it.
            let video_input = format!("{}/{}", clip.img_folder, video);
            push(&["-i", &video_input]);
        }
    } else if is_hud {
        #[expect(
            clippy::expect_used,
            reason = "the clip was checked for a wav file or no sound earlier in this build"
        )]
        let sound = sound.expect("validated by check_inputs: HUD clips require a wav or none");
        let hud_color_input = sequence_pattern(&clip.img_folder, 5, "bmp");
        let hud_alpha_input = sequence_pattern(alpha_folder, 5, "bmp");
        push(&[
            // Skip probe/analyze on known BMP sequences. No input
            // `-thread_queue_size`: FFmpeg 9 refuses it on an input.
            "-probesize",
            "32",
            "-analyzeduration",
            "0",
            "-framerate",
            fps,
            "-i",
            &hud_color_input,
            "-probesize",
            "32",
            "-analyzeduration",
            "0",
            "-framerate",
            fps,
            "-i",
            &hud_alpha_input,
        ]);
        push(&sound);
        push(&[
            "-filter_complex",
            &hud_graph,
            "-map",
            "[hud]",
            "-map",
            "2:a",
        ]);
    } else {
        #[expect(
            clippy::expect_used,
            reason = "the scanner admits a BMP take only with a wav or no sound at all"
        )]
        let sound =
            sound.expect("admitted by take_shape_is_renderable: BMP takes have a wav or no sound");
        let img_input = sequence_pattern(&clip.img_folder, 5, "bmp");
        push(&[
            // Skip probe/analyze on known BMP sequences.
            "-probesize",
            "32",
            "-analyzeduration",
            "0",
            "-framerate",
            fps,
            "-i",
            &img_input,
        ]);
        push(&sound);
    }
    args
}

/// Everything one FFmpeg render is told, in order: overwrite and quiet
/// banner, the inputs, the picture encoder, threads, the audio encoder, and
/// the output options with the output file last.
pub(super) struct FfmpegArgs<'a> {
    pub(super) clip: &'a ClipData,
    /// The rate the BMP frames are read at (`take_meta::render_fps`).
    pub(super) fps: u32,
    /// The picture's filter, before its encoder (`picture_filter::for_job`).
    pub(super) picture_filter: Option<&'a str>,
    pub(super) encode: &'a Encode<'a>,
    pub(super) threads: usize,
    pub(super) out_file: &'a Path,
    pub(super) tags: FileTags<'a>,
}

impl FfmpegArgs<'_> {
    pub(super) fn to_args(&self) -> Vec<String> {
        let mut args: Vec<String> = vec!["-y".to_string(), "-hide_banner".to_string()];
        args.extend(input_args(self.clip, self.fps, self.picture_filter));
        let is_hud = self.clip.clip_type == ClipType::HudOnly;
        if let Some(filter) = self.picture_filter.filter(|_| !is_hud) {
            args.extend(["-vf", filter].map(str::to_string));
        }
        args.extend(self.encode.video_args.iter().map(|s| s.to_string()));
        args.extend(["-threads".to_string(), self.threads.to_string()]);
        args.extend(
            audio_codec_args(self.encode.file_ext)
                .iter()
                .map(|s| s.to_string()),
        );
        args.extend(
            [
                "-shortest",
                // +faststart is only needed for HTTP streaming; omitting it avoids the
                // post-render moov-atom rewrite pass on what can be multi-GB files.
                "-progress",
                "pipe:1",
                "-loglevel",
                "error",
            ]
            .map(str::to_string),
        );
        args.extend(tag_args(self.tags, self.encode.file_ext));
        args.push(self.out_file.to_string_lossy().into_owned());
        args
    }
}

/// What Studio writes about a render inside its video.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct FileTags<'a> {
    /// The render's DoD Studio tag, when the job has one (#1442).
    pub(super) clip: Option<&'a str>,
    /// Where the kills are in the video (`kill_times`), when the take says.
    pub(super) kills: Option<&'a str>,
    /// The mark of BT.709 colours, for an AVI (`colour_matrix::avi_mark`).
    pub(super) colours: Option<&'a str>,
}

impl<'a> FileTags<'a> {
    pub(super) fn of(job: &'a super::RenderJob) -> Self {
        Self {
            clip: job.config.clip_tag.as_deref(),
            kills: job.kill_times.as_deref().ok(),
            colours: colour_matrix::avi_mark(&job.clip, &job.config),
        }
    }
}

/// The output options that write `tags` into the video; none for no tags.
/// MOV and MP4 keep a custom key only with `use_metadata_tags` (without it
/// FFmpeg drops the key); MKV keeps any key as it is. AVI keeps no custom key
/// at all, so an AVI render is found by its stream tag or fingerprint
/// instead, and its kill times are in `kill_list`; it does keep a comment,
/// which says what only its colours need said (#2128). `-movflags` is left off
/// every other container so a Custom render's own `-movflags` stays the only
/// one.
pub(super) fn tag_args(tags: FileTags, file_ext: &str) -> Vec<String> {
    let mut args: Vec<String> = [
        (crate::hlcr::clip_id::METADATA_KEY, tags.clip),
        (crate::hlcr::kill_times::METADATA_KEY, tags.kills),
        ("comment", tags.colours.filter(|_| file_ext == ".avi")),
    ]
    .iter()
    .filter_map(|(key, value)| Some(format!("{key}={}", (*value)?)))
    .flat_map(|tag| ["-metadata".to_string(), tag])
    .collect();
    if !args.is_empty() && (file_ext == ".mov" || file_ext == ".mp4") {
        args.extend(["-movflags".to_string(), "use_metadata_tags".to_string()]);
    }
    args
}

#[cfg(test)]
#[path = "ffmpeg_args_tests.rs"]
mod tests;
