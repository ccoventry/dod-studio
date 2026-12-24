//! The FFmpeg command line a render job runs: its inputs for each take
//! shape, the encoder settings and container for each codec, and the output
//! options every render shares. Pure: nothing here reads the disk or spawns.

use std::path::Path;

use crate::hlcr::config::{RenderCodec, RenderConfig};
use crate::hlcr::scanner::{ClipData, ClipType};

/// The HUD pass's merge: the HUD's colour (input 0) with the matte HLAE
/// writes into the red channel of `hudalpha` (input 1).
///
/// `format=gbrp` first, because `extractplanes=r` has no red plane to take
/// from a YUV picture and FFmpeg stops the render. Takes captured with the
/// old "x264 lossless" option have a `yuv444p` `hudalpha` (#1662); for RGB
/// input (BMP, Ut Video, FFV1, x264 RGB) the conversion changes no pixel.
macro_rules! hud_alpha_merge {
    () => {
        "[1:v]format=gbrp,extractplanes=r[alpha];[0:v][alpha]alphamerge"
    };
}
pub(super) const HUD_ALPHA_MERGE: &str = hud_alpha_merge!();
/// [`HUD_ALPHA_MERGE`] with its output labelled `[hud]` for `-map`.
const HUD_ALPHA_MERGE_TO_HUD: &str = concat!(hud_alpha_merge!(), "[hud]");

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
/// The length is the larger of the row's frame count and the frames on disk
/// now: a scan can stage a take that is still being written, and a Queued
/// row keeps its count across later scans, so the row's count alone could
/// cut the render short. The picture's rate is the one a frame sequence is
/// read at, or a video's own from its AVI header (HLAE writes a video take
/// as an AVI). `None` where either is unknown: no frames counted (an
/// autosave-recovered stub whose take is gone) or an unreadable header, and
/// `-shortest` alone ends the track.
fn silent_track_secs(clip: &ClipData, fps: u32) -> Option<f64> {
    let stream = Path::new(&clip.take_folder).join(&clip.img_folder);
    let frames = clip
        .frame_count
        .max(crate::hlcr::scanner::stream_frame_count(&stream));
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
pub(super) fn input_args(clip: &ClipData, fps: u32) -> Vec<String> {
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
                HUD_ALPHA_MERGE_TO_HUD,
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
        let hud_color_input = format!("{}/%05d.bmp", clip.img_folder);
        let hud_alpha_input = format!("{}/%05d.bmp", alpha_folder);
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
            HUD_ALPHA_MERGE_TO_HUD,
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
        let img_input = format!("{}/%05d.bmp", clip.img_folder);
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
    pub(super) encode: &'a Encode<'a>,
    pub(super) threads: usize,
    pub(super) out_file: &'a Path,
    /// The render's DoD Studio tag, when the job has one (#1442).
    pub(super) clip_tag: Option<&'a str>,
}

impl FfmpegArgs<'_> {
    pub(super) fn to_args(&self) -> Vec<String> {
        let mut args: Vec<String> = vec!["-y".to_string(), "-hide_banner".to_string()];
        args.extend(input_args(self.clip, self.fps));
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
        if let Some(tag) = self.clip_tag {
            args.extend(tag_args(tag, self.encode.file_ext));
        }
        args.push(self.out_file.to_string_lossy().into_owned());
        args
    }
}

/// The output options that write `tag` into the video (#1442). MOV and MP4
/// keep a custom key only with `use_metadata_tags` (without it FFmpeg drops
/// the key); MKV keeps any key as it is. AVI keeps no custom key at all, so an
/// AVI render is found by its stream tag or fingerprint instead. `-movflags`
/// is left off every other container so a Custom render's own `-movflags`
/// stays the only one.
pub(super) fn tag_args(tag: &str, file_ext: &str) -> Vec<String> {
    let mut args = vec![
        "-metadata".to_string(),
        format!("{}={tag}", crate::hlcr::clip_id::METADATA_KEY),
    ];
    if file_ext == ".mov" || file_ext == ".mp4" {
        args.extend(["-movflags".to_string(), "use_metadata_tags".to_string()]);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn config(codec: RenderCodec, custom: &str) -> RenderConfig {
        RenderConfig {
            ffmpeg_path: "ffmpeg".to_string(),
            source_folder: String::new(),
            export_directories: Vec::new(),
            fps: 300,
            target_codec: codec,
            custom_codec_args: custom.to_string(),
            max_concurrent_renders: 1,
            clip_tag: None,
            resumable_renders: true,
            live_thread_share: Default::default(),
            segment_runners: Default::default(),
        }
    }

    fn clip(
        clip_type: ClipType,
        img: &str,
        wav: Option<&str>,
        video: Option<&str>,
        alpha: Option<&str>,
    ) -> ClipData {
        ClipData {
            clip_name: None,
            take_folder: String::new(),
            clip_type,
            img_folder: img.to_string(),
            wav_file: wav.map(str::to_string),
            base_name: "t".to_string(),
            frame_count: 10,
            width: 0,
            height: 0,
            date: "-".to_string(),
            video_file: video.map(str::to_string),
            alpha_folder: alpha.map(str::to_string),
            partial: None,
            has_no_sound: false,
        }
    }

    fn encode_line(is_hud: bool, codec: RenderCodec, custom: &str) -> String {
        let config = config(codec, custom);
        let e = encode_settings(is_hud, &config).unwrap();
        format!("{} {}", e.video_args.join(" "), e.file_ext)
    }

    /// ProRes renders through `prores_aw` with its numbered profiles
    /// (#1854); `prores_ks` took about 3x as long.
    #[test]
    fn each_prores_choice_renders_with_prores_aw_and_its_own_profile() {
        let args = |c: RenderCodec| prores_args(c).join(" ");
        assert_eq!(
            args(RenderCodec::ProRes),
            "-c:v prores_aw -profile:v 3 -pix_fmt yuv422p10le"
        );
        assert_eq!(
            args(RenderCodec::ProRes422),
            "-c:v prores_aw -profile:v 2 -pix_fmt yuv422p10le"
        );
        assert_eq!(
            args(RenderCodec::ProResLt),
            "-c:v prores_aw -profile:v 1 -pix_fmt yuv422p10le"
        );
        assert_eq!(
            args(RenderCodec::ProRes4444),
            "-c:v prores_aw -profile:v 4 -pix_fmt yuv444p10le"
        );
        assert_eq!(args(RenderCodec::DnxHr), "");
    }

    /// Both NVENC choices render at a constant QP of 15, which has no
    /// bitrate ceiling, not `-cq 15`, which NVENC's VBR caps at about
    /// 120 Mb/s at 1440p 300 fps (#1853).
    #[test]
    fn nvenc_renders_at_constant_qp_15_without_cq() {
        for codec in [RenderCodec::NvencH264, RenderCodec::NvencHevc] {
            let line = encode_line(false, codec, "");
            assert!(line.contains(" -rc constqp -qp 15 "), "{codec:?}: {line}");
            assert!(!line.contains("-cq"), "{codec:?}: {line}");
        }
    }

    /// Every codec's encoder arguments and container: as renders ran them
    /// before #1177 split `run_render_job` (captured from its command lines),
    /// with ProRes through `prores_aw` (#1854) and NVENC at constant QP and
    /// HEVC NVENC (#1853) since.
    #[test]
    fn each_codec_has_its_encoder_and_container() {
        use RenderCodec::*;
        let cases = [
            (
                NvencH264,
                "-c:v h264_nvenc -preset p6 -tune hq -rc constqp -qp 15 -pix_fmt yuv420p .mp4",
            ),
            (
                NvencHevc,
                "-c:v hevc_nvenc -preset p6 -tune hq -rc constqp -qp 15 -pix_fmt yuv420p -tag:v hvc1 .mp4",
            ),
            (
                H264Software,
                "-c:v libx264 -preset fast -crf 16 -pix_fmt yuv420p .mp4",
            ),
            (
                ProRes,
                "-c:v prores_aw -profile:v 3 -pix_fmt yuv422p10le .mov",
            ),
            (
                ProRes422,
                "-c:v prores_aw -profile:v 2 -pix_fmt yuv422p10le .mov",
            ),
            (
                ProResLt,
                "-c:v prores_aw -profile:v 1 -pix_fmt yuv422p10le .mov",
            ),
            (
                ProRes4444,
                "-c:v prores_aw -profile:v 4 -pix_fmt yuv444p10le .mov",
            ),
            (
                DnxHr,
                "-c:v dnxhd -profile:v dnxhr_hq -pix_fmt yuv422p .mov",
            ),
            (HuffYuv, "-c:v huffyuv -pix_fmt yuv422p .avi"),
            (Uncompressed, "-c:v rawvideo -pix_fmt yuyv422 .avi"),
            (UncompressedRgb, "-c:v rawvideo -pix_fmt bgr24 .avi"),
        ];
        for (codec, expected) in cases {
            assert_eq!(encode_line(false, codec, ""), expected, "{codec:?}");
            // The HUD stream is always ProRes 4444 with alpha in a MOV.
            assert_eq!(
                encode_line(true, codec, ""),
                "-c:v prores_ks -profile:v 4444 -pix_fmt yuva444p10le .mov",
                "{codec:?}"
            );
        }
        assert_eq!(
            encode_line(false, Custom, "  -c:v   ffv1 -level 3 "),
            "-c:v ffv1 -level 3 .mkv"
        );
    }

    /// Each Uncompressed choice writes a format VEGAS 14 and 21 import
    /// (#1739): YUY2, or plain RGB (BI_RGB, no FourCC); never planar
    /// 4:2:2's Y42B, which they refuse. Skipped (passes) where no
    /// FFmpeg runs.
    #[test]
    fn each_uncompressed_choice_writes_its_own_fourcc() {
        let Some(ffmpeg) = crate::test_support::test_ffmpeg() else {
            eprintln!("no FFmpeg: set DODSTUDIO_TEST_FFMPEG to run this test");
            return;
        };
        // The video stream's BITMAPINFOHEADER: the `strf` after the `strh`
        // whose type is `vids`; biBitCount at +14, biCompression at +16.
        fn video_format(avi: &[u8]) -> ([u8; 4], u16) {
            let find = |from: usize, tag: &[u8]| {
                avi[from..]
                    .windows(4)
                    .position(|w| w == tag)
                    .map(|i| from + i)
            };
            let mut at = 0;
            let strh = loop {
                let i = find(at, b"strh").expect("no video strh");
                if &avi[i + 8..i + 12] == b"vids" {
                    break i;
                }
                at = i + 4;
            };
            let bih = find(strh, b"strf").expect("no strf") + 8;
            let bits = u16::from_le_bytes([avi[bih + 14], avi[bih + 15]]);
            let compression = avi[bih + 16..bih + 20].try_into().unwrap();
            (compression, bits)
        }
        let dir = crate::test_support::Scratch::new("uncompressed_fourcc");
        // biCompression 0 is BI_RGB: plain RGB.
        let cases = [
            (RenderCodec::Uncompressed, *b"YUY2", 16),
            (RenderCodec::UncompressedRgb, [0; 4], 24),
        ];
        for (codec, compression, bits) in cases {
            let out = dir.join(format!("{}.avi", codec.to_str_id()));
            let config = config(codec, "");
            let e = encode_settings(false, &config).unwrap();
            let status = std::process::Command::new(&ffmpeg)
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi"])
                .args(["-i", "testsrc2=size=64x48:rate=30", "-frames:v", "3"])
                .args(&e.video_args)
                .arg(&out)
                .status()
                .expect("FFmpeg starts");
            assert!(status.success(), "FFmpeg failed to write {}", out.display());
            let bytes = std::fs::read(&out).unwrap();
            assert_eq!(video_format(&bytes), (compression, bits), "{codec:?}");
        }
    }

    /// Each ProRes choice's `prores_aw` arguments run in a real FFmpeg and
    /// write the profile's own QuickTime tag, which is how VEGAS and the
    /// segment join (`combine.rs`) tell the profiles apart (#1854).
    /// Skipped (passes) where no FFmpeg runs.
    #[test]
    fn each_prores_choice_writes_its_profile_tag_in_a_real_ffmpeg() {
        let Some(ffmpeg) = crate::test_support::test_ffmpeg() else {
            eprintln!("no FFmpeg: set DODSTUDIO_TEST_FFMPEG to run this test");
            return;
        };
        let dir = crate::test_support::Scratch::new("prores_aw_profiles");
        for (codec, tag) in [
            (RenderCodec::ProRes, "apch"),
            (RenderCodec::ProRes422, "apcn"),
            (RenderCodec::ProResLt, "apcs"),
            (RenderCodec::ProRes4444, "ap4h"),
        ] {
            let config = config(codec, "");
            let e = encode_settings(false, &config).unwrap();
            let out = dir.join(format!("{}{}", codec.to_str_id(), e.file_ext));
            let status = std::process::Command::new(&ffmpeg)
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi"])
                .args(["-i", "testsrc2=size=64x48:rate=30", "-frames:v", "3"])
                .args(&e.video_args)
                .arg(&out)
                .status()
                .expect("FFmpeg starts");
            assert!(status.success(), "FFmpeg failed to write {}", out.display());
            let bytes = std::fs::read(&out).unwrap();
            assert!(
                bytes.windows(4).any(|w| w == tag.as_bytes()),
                "{codec:?}: no {tag} in {}",
                out.display()
            );
        }
    }

    /// Both NVENC choices' arguments run in a real FFmpeg on an NVIDIA GPU
    /// (#1853). Ignored: CI has no GPU.
    #[test]
    #[ignore = "needs an NVIDIA GPU and an FFmpeg with h264_nvenc and hevc_nvenc: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
    fn each_nvenc_choice_renders_in_a_real_ffmpeg() {
        let ffmpeg = crate::test_support::test_ffmpeg().expect(
            "no FFmpeg: set DODSTUDIO_TEST_FFMPEG to ffmpeg.exe's path, or put ffmpeg on PATH",
        );
        let dir = crate::test_support::Scratch::new("nvenc_constqp");
        for (codec, tag) in [
            (RenderCodec::NvencH264, "avc1"),
            (RenderCodec::NvencHevc, "hvc1"),
        ] {
            let config = config(codec, "");
            let e = encode_settings(false, &config).unwrap();
            let out = dir.join(format!("{}{}", codec.to_str_id(), e.file_ext));
            let status = std::process::Command::new(&ffmpeg)
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi"])
                .args(["-i", "testsrc2=size=256x144:rate=300", "-frames:v", "30"])
                .args(&e.video_args)
                .arg(&out)
                .status()
                .expect("FFmpeg starts");
            assert!(status.success(), "FFmpeg failed to write {}", out.display());
            let bytes = std::fs::read(&out).unwrap();
            assert!(
                bytes.windows(4).any(|w| w == tag.as_bytes()),
                "{codec:?}: no {tag} in {}",
                out.display()
            );
        }
    }

    #[test]
    fn custom_without_arguments_and_skip_have_no_encoder() {
        assert_eq!(
            encode_settings(false, &config(RenderCodec::Custom, "  ")),
            Err("Custom codec selected but no FFmpeg arguments were entered.".to_string())
        );
        assert_eq!(
            encode_settings(false, &config(RenderCodec::SourceCopy, "")),
            Err("Internal error: SourceCopy reached the FFmpeg codec path.".to_string())
        );
        // The HUD stream ignores the choice, so neither is refused for it.
        assert!(encode_settings(true, &config(RenderCodec::Custom, "")).is_ok());
    }

    #[test]
    fn mp4_gets_aac_and_every_other_container_pcm() {
        assert_eq!(audio_codec_args(".mp4"), ["-c:a", "aac", "-b:a", "192k"]);
        for ext in [".mov", ".avi", ".mkv"] {
            assert_eq!(audio_codec_args(ext), ["-c:a", "pcm_s16le"]);
        }
    }

    #[test]
    fn threads_are_shared_between_concurrent_renders() {
        assert_eq!(threads_per_process(Some(16), 2), 8);
        assert_eq!(threads_per_process(Some(16), 3), 5);
        assert_eq!(threads_per_process(Some(2), 4), 1);
        assert_eq!(threads_per_process(None, 4), 2);
    }

    /// Each take shape's inputs, as renders ran them before #1177 split
    /// `run_render_job` (captured from its command lines).
    #[test]
    fn each_take_shape_has_its_inputs() {
        let bmp_in = "-probesize 32 -analyzeduration 0 -framerate 30 -i";
        let merge = "-filter_complex [1:v]format=gbrp,extractplanes=r[alpha];[0:v][alpha]alphamerge[hud] -map [hud] -map 2:a";
        let cases = [
            (
                clip(ClipType::Single, "all", Some("sound.wav"), None, None),
                format!("{bmp_in} all/%05d.bmp -i sound.wav"),
            ),
            (
                clip(
                    ClipType::HudOnly,
                    "hudcolor",
                    Some("sound.wav"),
                    None,
                    Some("hudalpha"),
                ),
                format!(
                    "{bmp_in} hudcolor/%05d.bmp {bmp_in} hudalpha/%05d.bmp -i sound.wav {merge}"
                ),
            ),
            // An older autosave with no alpha folder recorded.
            (
                clip(ClipType::HudOnly, "hudcolor", Some("sound.wav"), None, None),
                format!(
                    "{bmp_in} hudcolor/%05d.bmp {bmp_in} hudalpha/%05d.bmp -i sound.wav {merge}"
                ),
            ),
            (
                clip(
                    ClipType::Single,
                    "all",
                    Some("alt.wav"),
                    Some("video.avi"),
                    None,
                ),
                "-i all/video.avi -i alt.wav".to_string(),
            ),
            (
                clip(
                    ClipType::HudOnly,
                    "hudcolor",
                    Some("sound.wav"),
                    Some("video.avi"),
                    Some("hudalpha"),
                ),
                format!("-i hudcolor/video.avi -i hudalpha/video.avi -i sound.wav {merge}"),
            ),
            (
                clip(ClipType::Single, "all", None, Some("video.mp4"), None),
                "-i all/video.mp4".to_string(),
            ),
        ];
        for (clip, expected) in cases {
            assert_eq!(input_args(&clip, 30).join(" "), expected, "{clip:?}");
        }
    }

    /// A take with no sound (#2300) gets FFmpeg's silent source where its
    /// wav would go, in every shape: the HUD's `-map 2:a` then maps it. The
    /// source is bounded to the picture's length and a second: 10 frames at
    /// the 30 fps a sequence is read at, or at a video's own 60 fps from its
    /// AVI header. A row whose count is stale (scanned while its take was
    /// still being written) is bounded by the frames on disk: 10 says the
    /// row, 45 the folder. Unbounded where that length is unknown: a frame
    /// count of 0, or a video whose header can't be read.
    #[test]
    fn a_take_with_no_sound_gets_a_silent_track_where_its_wav_would_go() {
        let take = crate::test_support::Scratch::new("silent_track_args");
        for stream in ["all", "hudcolor"] {
            std::fs::create_dir_all(take.join(stream)).unwrap();
            std::fs::write(take.join(stream).join("video.avi"), avi_at_60_fps()).unwrap();
        }
        std::fs::create_dir_all(take.join("seq")).unwrap();
        for frame in 0..45 {
            std::fs::write(take.join("seq").join(format!("{frame:05}.bmp")), b"").unwrap();
        }
        let no_sound = |clip: ClipData| ClipData {
            has_no_sound: true,
            ..clip
        };
        let in_take = |clip: ClipData| ClipData {
            take_folder: take.path().to_string_lossy().into_owned(),
            ..no_sound(clip)
        };
        let bmp_in = "-probesize 32 -analyzeduration 0 -framerate 30 -i";
        let track = "-f lavfi -i anullsrc=r=22050:cl=stereo";
        let seq_track = format!("-t 1.333 {track}");
        let video_track = format!("-t 1.167 {track}");
        let merge = "-filter_complex [1:v]format=gbrp,extractplanes=r[alpha];[0:v][alpha]alphamerge[hud] -map [hud] -map 2:a";
        let cases = [
            (
                no_sound(clip(ClipType::Single, "all", None, None, None)),
                format!("{bmp_in} all/%05d.bmp {seq_track}"),
            ),
            // The row says 10 frames; the folder holds 45 now.
            (
                in_take(clip(ClipType::Single, "seq", None, None, None)),
                format!("{bmp_in} seq/%05d.bmp -t 2.500 {track}"),
            ),
            (
                no_sound(clip(
                    ClipType::HudOnly,
                    "hudColor",
                    None,
                    None,
                    Some("hudAlpha"),
                )),
                format!(
                    "{bmp_in} hudColor/%05d.bmp {bmp_in} hudAlpha/%05d.bmp {seq_track} {merge}"
                ),
            ),
            (
                in_take(clip(ClipType::Single, "all", None, Some("video.avi"), None)),
                format!("-i all/video.avi {video_track}"),
            ),
            (
                in_take(clip(
                    ClipType::HudOnly,
                    "hudcolor",
                    None,
                    Some("video.avi"),
                    Some("hudalpha"),
                )),
                format!("-i hudcolor/video.avi -i hudalpha/video.avi {video_track} {merge}"),
            ),
            // No header to read the video's rate from.
            (
                no_sound(clip(ClipType::Single, "all", None, Some("video.avi"), None)),
                format!("-i all/video.avi {track}"),
            ),
            // No frame count (an autosave-recovered stub).
            (
                ClipData {
                    frame_count: 0,
                    ..no_sound(clip(ClipType::Single, "all", None, None, None))
                },
                format!("{bmp_in} all/%05d.bmp {track}"),
            ),
        ];
        for (clip, expected) in cases {
            assert_eq!(input_args(&clip, 30).join(" "), expected, "{clip:?}");
        }
    }

    /// Enough of an AVI for its video stream header to say 60 fps.
    fn avi_at_60_fps() -> Vec<u8> {
        let mut strh = vec![0u8; 56];
        strh[0..4].copy_from_slice(b"vids");
        strh[20..24].copy_from_slice(&1u32.to_le_bytes()); // scale
        strh[24..28].copy_from_slice(&60u32.to_le_bytes()); // rate
        let mut hdrl = b"hdrl".to_vec();
        hdrl.extend_from_slice(b"strh");
        hdrl.extend_from_slice(&(strh.len() as u32).to_le_bytes());
        hdrl.extend_from_slice(&strh);
        let mut riff = b"AVI ".to_vec();
        riff.extend_from_slice(b"LIST");
        riff.extend_from_slice(&(hdrl.len() as u32).to_le_bytes());
        riff.extend_from_slice(&hdrl);
        let mut avi = b"RIFF".to_vec();
        avi.extend_from_slice(&(riff.len() as u32).to_le_bytes());
        avi.extend_from_slice(&riff);
        avi
    }

    /// #2300 in a real FFmpeg: a frame sequence and a HUD pair with no sound
    /// render with a 22,050 Hz stereo track that ends with the picture, to
    /// H.264 (AAC) and ProRes (PCM), all 45 frames on disk even where the
    /// row's count is stale. Skipped (passes) where no FFmpeg runs.
    #[test]
    fn a_take_with_no_sound_renders_with_a_silent_track_in_a_real_ffmpeg() {
        let Some(ffmpeg) = crate::test_support::test_ffmpeg() else {
            eprintln!("no FFmpeg: set DODSTUDIO_TEST_FFMPEG to run this test");
            return;
        };
        let take = crate::test_support::Scratch::new("silent_track_render");
        let run = |args: &[String]| {
            std::process::Command::new(&ffmpeg)
                .current_dir(take.path())
                .args(args)
                .output()
                .expect("FFmpeg runs")
        };
        let make = |output: &str, codec: &str| {
            let folder = Path::new(output).parent().unwrap();
            std::fs::create_dir_all(take.join(folder)).unwrap();
            let mut args: Vec<String> =
                "-y -loglevel error -f lavfi -i testsrc2=size=64x48:rate=30 -frames:v 45"
                    .split(' ')
                    .map(String::from)
                    .collect();
            args.extend(codec.split_whitespace().map(String::from));
            args.push(output.to_string());
            assert!(run(&args).status.success(), "makes {output}");
        };
        // HLAE numbers a sequence from 00000.
        make("all/%05d.bmp", "-start_number 0");
        make("hudcolor/video.avi", "-c:v utvideo -pix_fmt gbrp");
        make("hudalpha/video.avi", "-c:v utvideo -pix_fmt gbrp");
        // A stale count: the row was scanned at 10 frames, while the take was
        // still being written. The silent track's bound (the picture's length
        // and a second) comes from the 45 frames on disk.
        let no_sound = |clip: ClipData| ClipData {
            has_no_sound: true,
            frame_count: 10,
            take_folder: take.path().to_string_lossy().into_owned(),
            ..clip
        };
        let single = no_sound(clip(ClipType::Single, "all", None, None, None));
        let hud = no_sound(clip(
            ClipType::HudOnly,
            "hudcolor",
            None,
            Some("video.avi"),
            Some("hudalpha"),
        ));
        for (clip, codec, name) in [
            (&single, RenderCodec::H264Software, "single.mp4"),
            (&single, RenderCodec::ProRes, "single.mov"),
            (&hud, RenderCodec::ProRes4444, "hud.mov"),
        ] {
            let is_hud = clip.clip_type == ClipType::HudOnly;
            let config = config(codec, "");
            let encode = encode_settings(is_hud, &config).unwrap();
            let out_file = take.join(name);
            let args = FfmpegArgs {
                clip,
                fps: 30,
                encode: &encode,
                threads: 2,
                out_file: &out_file,
                clip_tag: None,
            }
            .to_args();
            assert!(
                args.join(" ").contains("-t 2.500 -f lavfi"),
                "{name}: the silent track is bounded to 1.5 s and a second: {args:?}"
            );
            let out = run(&args);
            assert!(
                out.status.success(),
                "{name}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            // The sound track's format and length, from FFmpeg's own report.
            let probe = run(&[
                "-hide_banner".to_string(),
                "-i".to_string(),
                name.to_string(),
            ]);
            let report = String::from_utf8_lossy(&probe.stderr);
            let audio = report
                .lines()
                .find(|l| l.contains("Audio:"))
                .unwrap_or_else(|| panic!("{name} has a sound track: {report}"));
            assert!(
                audio.contains("22050 Hz") && audio.contains("stereo"),
                "{audio}"
            );
            assert!(
                report.contains("Duration: 00:00:01.5"),
                "{name} ends with its 1.5 s picture: {report}"
            );
        }
    }

    /// The whole command line for a BMP take to H.264, as captured from a
    /// render before #1177 split `run_render_job`.
    #[test]
    fn a_whole_command_line_runs_inputs_encoder_threads_audio_then_output() {
        let clip = clip(ClipType::Single, "all", Some("sound.wav"), None, None);
        let config = config(RenderCodec::H264Software, "");
        let encode = encode_settings(false, &config).unwrap();
        let out_file = PathBuf::from("export").join("bmp_h264.mp4");
        let args = FfmpegArgs {
            clip: &clip,
            fps: 30,
            encode: &encode,
            threads: 8,
            out_file: &out_file,
            clip_tag: None,
        }
        .to_args();
        let mut expected: Vec<String> = "-y -hide_banner -probesize 32 -analyzeduration 0 -framerate 30 -i all/%05d.bmp -i sound.wav -c:v libx264 -preset fast -crf 16 -pix_fmt yuv420p -threads 8 -c:a aac -b:a 192k -shortest -progress pipe:1 -loglevel error"
            .split(' ')
            .map(str::to_string)
            .collect();
        expected.push(out_file.to_string_lossy().into_owned());
        assert_eq!(args, expected);
    }

    #[test]
    fn a_tagged_mov_render_writes_the_tag_as_a_kept_custom_key_before_the_output() {
        let clip = clip(ClipType::Single, "all", Some("sound.wav"), None, None);
        let config = config(RenderCodec::ProRes, "");
        let encode = encode_settings(false, &config).unwrap();
        let out_file = PathBuf::from("export").join("clip.mov");
        let args = FfmpegArgs {
            clip: &clip,
            fps: 30,
            encode: &encode,
            threads: 8,
            out_file: &out_file,
            clip_tag: Some("v1/s/t/1/all"),
        }
        .to_args();
        let tail: Vec<&str> = args[args.len() - 5..].iter().map(String::as_str).collect();
        let out = out_file.to_string_lossy();
        assert_eq!(
            tail,
            [
                "-metadata",
                "dodstudio_clip=v1/s/t/1/all",
                "-movflags",
                "use_metadata_tags",
                &out
            ]
        );
    }

    /// A direct-to-video HUD take run through the renderer's real inputs and
    /// merge (#1662): a `hudalpha` from the old "x264 lossless" option is
    /// `yuv444p`, which `extractplanes=r` alone refuses ("Requested planes
    /// not available"), and an RGB one must come out exactly as it did
    /// before `format=gbrp` was added. Skipped (passes) where no FFmpeg runs.
    #[test]
    fn a_hud_take_renders_with_a_yuv_or_an_rgb_alpha_video() {
        let Some(ffmpeg) = crate::test_support::test_ffmpeg() else {
            eprintln!("no FFmpeg: set DODSTUDIO_TEST_FFMPEG to run this test");
            return;
        };
        let take = crate::test_support::Scratch::new("hud_alpha_formats");
        let run = |args: &[String]| {
            std::process::Command::new(&ffmpeg)
                .current_dir(take.path())
                .args(["-y", "-hide_banner", "-loglevel", "error"])
                .args(args)
                .output()
                .expect("FFmpeg runs")
        };
        let make = |folder: &str, codec: &str| {
            std::fs::create_dir_all(take.join(folder)).unwrap();
            let mut args: Vec<String> = ["-f", "lavfi", "-i", "testsrc2=size=64x48:rate=30"]
                .map(String::from)
                .to_vec();
            args.extend(["-frames:v", "6"].map(String::from));
            args.extend(codec.split_whitespace().map(String::from));
            args.push(format!("{folder}/video.avi"));
            let out = run(&args);
            out.status.success().then_some(()).ok_or(out)
        };
        make("hudcolor", "-c:v utvideo -pix_fmt gbrp").expect("makes the HUD colour");
        let wav = ["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "1"];
        let mut wav: Vec<String> = wav.map(String::from).to_vec();
        wav.push("sound.wav".into());
        assert!(run(&wav).status.success(), "makes sound.wav");

        let hud = clip(
            ClipType::HudOnly,
            "hudcolor",
            Some("sound.wav"),
            Some("video.avi"),
            Some("hudalpha"),
        );
        // The renderer's real arguments, or the same with the merge graph this
        // PR replaced, written out so a later change to the constant can't
        // turn "before" into a copy of "now".
        const OLD_GRAPH: &str = "[1:v]extractplanes=r[alpha];[0:v][alpha]alphamerge[hud]";
        let args_with = |old_graph: bool| {
            let mut args: Vec<String> = input_args(&hud, 30)
                .into_iter()
                .map(|a| {
                    if old_graph && a == HUD_ALPHA_MERGE_TO_HUD {
                        OLD_GRAPH.to_string()
                    } else {
                        a
                    }
                })
                .collect();
            args.extend(["-f", "framemd5", "-"].map(String::from));
            args
        };
        assert_ne!(
            args_with(false),
            args_with(true),
            "the HUD inputs must use the merge constant"
        );
        let render = |old_graph: bool| run(&args_with(old_graph));
        let video_frames = |framemd5: &[u8]| {
            String::from_utf8_lossy(framemd5)
                .lines()
                .filter(|l| l.starts_with("0,"))
                .map(|l| l.rsplit(',').next().unwrap_or("").trim().to_string())
                .collect::<Vec<_>>()
        };

        // An RGB alpha: the same frames as the graph without `format=gbrp`.
        make("hudalpha", "-c:v utvideo -pix_fmt gbrp").expect("makes an RGB alpha");
        let now = render(false);
        assert!(
            now.status.success(),
            "{}",
            String::from_utf8_lossy(&now.stderr)
        );
        let before = render(true);
        assert!(
            before.status.success(),
            "the old graph renders an RGB alpha"
        );
        assert_eq!(video_frames(&now.stdout).len(), 6);
        assert_eq!(video_frames(&now.stdout), video_frames(&before.stdout));

        // An old x264 lossless take's alpha (`yuv444p`).
        if !crate::test_support::ffmpeg_has_encoder(&ffmpeg, "libx264") {
            eprintln!("this FFmpeg has no libx264: the yuv444p alpha case is skipped");
            return;
        }
        make("hudalpha", "-c:v libx264 -qp 0 -pix_fmt yuv444p")
            .expect("makes an old x264 lossless alpha");
        let old_take = render(false);
        assert!(
            old_take.status.success(),
            "a yuv444p alpha must render: {}",
            String::from_utf8_lossy(&old_take.stderr)
        );
        assert_eq!(video_frames(&old_take.stdout).len(), 6);
    }

    #[test]
    fn only_mov_and_mp4_get_the_movflags() {
        assert_eq!(tag_args("t", ".mp4").len(), 4);
        assert_eq!(tag_args("t", ".mkv"), ["-metadata", "dodstudio_clip=t"]);
        assert_eq!(tag_args("t", ".avi").len(), 2);
    }

    /// The tag args as a real FFmpeg takes them, read back by Studio's own
    /// reader from each codec's container (#1442): ProRes and the HUD pass
    /// (MOV), H.264 (MP4).
    #[test]
    #[ignore = "needs FFmpeg: set DOD_FFMPEG to ffmpeg.exe's path"]
    fn a_real_ffmpeg_render_keeps_the_tag_where_studio_reads_it() {
        let ffmpeg = std::env::var("DOD_FFMPEG").expect("DOD_FFMPEG must name ffmpeg.exe");
        let dir = crate::test_support::Scratch::new("ffmpeg_clip_tag");
        for (is_hud, codec) in [
            (false, RenderCodec::ProRes),
            (false, RenderCodec::H264Software),
            (true, RenderCodec::ProRes),
        ] {
            let config = config(codec, "");
            let encode = encode_settings(is_hud, &config).unwrap();
            let out = dir.path().join(format!("clip_{is_hud}{}", encode.file_ext));
            let tag = format!("v1/s/t/{}/all", out.display().to_string().len());
            let status = std::process::Command::new(&ffmpeg)
                .args(["-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi"])
                .args(["-i", "testsrc2=size=64x48:rate=30:duration=0.2"])
                .args(&encode.video_args)
                .args(tag_args(&tag, encode.file_ext))
                .arg(&out)
                .status()
                .unwrap();
            assert!(status.success(), "{}", out.display());
            assert_eq!(
                crate::hlcr::clip_id::mov_tags::read_mov_tag(
                    &out,
                    crate::hlcr::clip_id::METADATA_KEY
                ),
                Some(tag),
                "{}",
                out.display()
            );
        }
    }
}
