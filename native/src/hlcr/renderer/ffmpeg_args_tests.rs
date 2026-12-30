//! Tests of the FFmpeg command lines that `ffmpeg_args.rs` builds. The real
//! FFmpeg ones run when `DODSTUDIO_TEST_FFMPEG` names an FFmpeg (the `#[ignore]`
//! ones as their reasons say), and skip otherwise.

use super::*;
use crate::hlcr::config::RenderColours;
use std::path::PathBuf;

fn config(codec: RenderCodec, custom: &str) -> RenderConfig {
    RenderConfig {
        ffmpeg_path: "ffmpeg".to_string(),
        source_folder: String::new(),
        export_directories: Vec::new(),
        fps: 300,
        target_codec: codec,
        custom_codec_args: custom.to_string(),
        colours: RenderColours::Untagged,
        max_concurrent_renders: 1,
        clip_tag: None,
        resumable_renders: true,
        live_thread_share: Default::default(),
        segment_runners: Default::default(),
        stall_limit: Default::default(),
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
        (
            UncompressedRgb,
            "-c:v rawvideo -pix_fmt bgr24 -flipped_raw_rgb 1 .avi",
        ),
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
    let ffmpeg = crate::test_support::test_ffmpeg()
        .expect("no FFmpeg: set DODSTUDIO_TEST_FFMPEG to ffmpeg.exe's path, or put ffmpeg on PATH");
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
    let merge = "-filter_complex [1:v]format=gbrp,extractplanes=r[alpha];[0:v][alpha]alphamerge=shortest=1[hud] -map [hud] -map 2:a";
    let cases = [
        (
            clip(ClipType::Single, "all", Some("sound.wav"), None, None),
            format!("{bmp_in} all/%05d.bmp -i sound.wav"),
        ),
        // FFmpeg reads a lone `%` as part of the number.
        (
            clip(ClipType::Single, "100% hud", Some("sound.wav"), None, None),
            format!("{bmp_in} 100%% hud/%05d.bmp -i sound.wav"),
        ),
        (
            clip(
                ClipType::HudOnly,
                "hudcolor",
                Some("sound.wav"),
                None,
                Some("hudalpha"),
            ),
            format!("{bmp_in} hudcolor/%05d.bmp {bmp_in} hudalpha/%05d.bmp -i sound.wav {merge}"),
        ),
        // An older autosave with no alpha folder recorded.
        (
            clip(ClipType::HudOnly, "hudcolor", Some("sound.wav"), None, None),
            format!("{bmp_in} hudcolor/%05d.bmp {bmp_in} hudalpha/%05d.bmp -i sound.wav {merge}"),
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
        assert_eq!(input_args(&clip, 30, None).join(" "), expected, "{clip:?}");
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
    let merge = "-filter_complex [1:v]format=gbrp,extractplanes=r[alpha];[0:v][alpha]alphamerge=shortest=1[hud] -map [hud] -map 2:a";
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
            format!("{bmp_in} hudColor/%05d.bmp {bmp_in} hudAlpha/%05d.bmp {seq_track} {merge}"),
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
        assert_eq!(input_args(&clip, 30, None).join(" "), expected, "{clip:?}");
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
            picture_filter: None,
            encode: &encode,
            threads: 2,
            out_file: &out_file,
            tags: FileTags::default(),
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
        picture_filter: None,
        encode: &encode,
        threads: 8,
        out_file: &out_file,
        tags: FileTags::default(),
    }
    .to_args();
    let mut expected: Vec<String> = "-y -hide_banner -probesize 32 -analyzeduration 0 -framerate 30 -i all/%05d.bmp -i sound.wav -c:v libx264 -preset fast -crf 16 -pix_fmt yuv420p -threads 8 -c:a aac -b:a 192k -shortest -progress pipe:1 -loglevel error"
        .split(' ')
        .map(str::to_string)
        .collect();
    expected.push(out_file.to_string_lossy().into_owned());
    assert_eq!(args, expected);
}

/// The picture's filter goes in after the inputs and before the encoder, so
/// a Custom render's own arguments still come after it (#1680).
#[test]
fn a_picture_filter_goes_between_the_inputs_and_the_encoder() {
    let clip = clip(
        ClipType::Single,
        "all",
        Some("sound.wav"),
        Some("video.avi"),
        None,
    );
    let config = config(RenderCodec::H264Software, "");
    let encode = encode_settings(false, &config).unwrap();
    let args = FfmpegArgs {
        clip: &clip,
        fps: 30,
        picture_filter: Some("null"),
        encode: &encode,
        threads: 8,
        out_file: Path::new("clip.mp4"),
        tags: FileTags::default(),
    }
    .to_args();
    let line = args.join(" ");
    assert!(
        line.contains(" -i all/video.avi -i sound.wav -vf null -c:v libx264 "),
        "{line}"
    );
}

/// FFmpeg refuses a `-vf` beside the HUD pair's `-filter_complex`, so the
/// filter follows the merge there (#2128).
#[test]
fn a_hud_takes_filter_goes_after_the_alpha_merge() {
    let clip = clip(
        ClipType::HudOnly,
        "hudcolor",
        Some("sound.wav"),
        Some("video.avi"),
        Some("hudalpha"),
    );
    let config = config(RenderCodec::H264Software, "");
    let encode = encode_settings(true, &config).unwrap();
    let args = FfmpegArgs {
        clip: &clip,
        fps: 30,
        picture_filter: Some("null"),
        encode: &encode,
        threads: 8,
        out_file: Path::new("clip.mov"),
        tags: FileTags::default(),
    }
    .to_args();
    let line = args.join(" ");
    assert!(
        line.contains(
            ";[0:v][alpha]alphamerge=shortest=1,null[hud] -map [hud] -map 2:a -c:v prores_ks"
        ),
        "{line}"
    );
    assert!(!line.contains("-vf"), "{line}");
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
        picture_filter: None,
        encode: &encode,
        threads: 8,
        out_file: &out_file,
        tags: FileTags {
            clip: Some("v1/s/t/1/all"),
            kills: Some("v1/9.000/4.510,hs,K98"),
            colours: None,
        },
    }
    .to_args();
    let tail: Vec<&str> = args[args.len() - 7..].iter().map(String::as_str).collect();
    let out = out_file.to_string_lossy();
    assert_eq!(
        tail,
        [
            "-metadata",
            "dodstudio_clip=v1/s/t/1/all",
            "-metadata",
            "dodstudio_kills=v1/9.000/4.510,hs,K98",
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
        let mut args: Vec<String> = input_args(&hud, 30, None)
            .into_iter()
            .map(|a| {
                if old_graph && a == hud_graph(None) + "[hud]" {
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
    let tags = FileTags {
        clip: Some("t"),
        kills: None,
        colours: None,
    };
    assert_eq!(tag_args(tags, ".mp4").len(), 4);
    assert_eq!(tag_args(tags, ".mkv"), ["-metadata", "dodstudio_clip=t"]);
    assert_eq!(tag_args(tags, ".avi").len(), 2);
}

/// An AVI has no field for its colours, so a comment says them (#2128); the
/// other containers' own tags do.
#[test]
fn only_an_avi_gets_its_colours_as_a_comment() {
    let tags = FileTags {
        colours: Some("BT.709 colours"),
        ..FileTags::default()
    };
    assert_eq!(
        tag_args(tags, ".avi"),
        ["-metadata", "comment=BT.709 colours"]
    );
    for other in [".mov", ".mp4", ".mkv"] {
        assert!(tag_args(tags, other).is_empty(), "{other}");
    }
}

#[test]
fn a_render_with_no_tags_gets_no_metadata_options() {
    assert!(tag_args(FileTags::default(), ".mov").is_empty());
}

/// The tag args as a real FFmpeg takes them, read back by Studio's own
/// reader from each codec's container (#1442): ProRes and the HUD pass
/// (MOV), H.264 (MP4).
#[test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
fn a_real_ffmpeg_render_keeps_the_tag_where_studio_reads_it() {
    let ffmpeg = crate::test_support::required_test_ffmpeg();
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
        let kills = "v1/0.200/0.050,hs,M1 Carbine/0.100,,";
        let tags = FileTags {
            clip: Some(&tag),
            kills: Some(kills),
            colours: None,
        };
        let status = std::process::Command::new(&ffmpeg)
            .args(["-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi"])
            .args(["-i", "testsrc2=size=64x48:rate=30:duration=0.2"])
            .args(&encode.video_args)
            .args(tag_args(tags, encode.file_ext))
            .arg(&out)
            .status()
            .unwrap();
        assert!(status.success(), "{}", out.display());
        let read = |key| crate::hlcr::clip_id::mov_tags::read_mov_tag(&out, key);
        assert_eq!(
            read(crate::hlcr::clip_id::METADATA_KEY),
            Some(tag),
            "{}",
            out.display()
        );
        assert_eq!(
            read(crate::hlcr::kill_times::METADATA_KEY).as_deref(),
            Some(kills),
            "{}",
            out.display()
        );
    }
}
