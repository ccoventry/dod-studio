use super::CaptureCodec;

const ALL: [CaptureCodec; 5] = [
    CaptureCodec::UtVideo,
    CaptureCodec::Ffv1,
    CaptureCodec::X264Lossless,
    CaptureCodec::RawVideo,
    CaptureCodec::HevcNvenc,
];

/// The ones a render re-encodes: every one but the finished picture's.
fn intermediates() -> impl Iterator<Item = CaptureCodec> {
    ALL.into_iter().filter(|c| !c.records_finished_picture())
}

#[test]
fn test_str_id_round_trips_through_every_codec() {
    // Settings persist the string id, so these must stay inverses or a
    // saved choice silently reverts to the default on next launch.
    for codec in ALL {
        assert_eq!(CaptureCodec::from_str_id(codec.to_str_id()), codec);
    }
}

#[test]
fn test_unknown_id_falls_back_to_default() {
    // A settings file naming a codec this build does not have must not
    // stop a capture.
    assert_eq!(CaptureCodec::from_str_id("h265"), CaptureCodec::default());
    assert_eq!(CaptureCodec::from_str_id(""), CaptureCodec::default());
}

#[test]
fn test_every_codec_pins_an_explicit_pixel_format() {
    // hudAlpha carries the HUD matte in its red channel and the renderer
    // reads it with extractplanes=r. Leaving pix_fmt to FFmpeg's
    // negotiation is what would silently destroy that.
    for codec in ALL {
        assert!(
            codec.args().contains("-pix_fmt"),
            "{:?} must pin a pixel format",
            codec
        );
    }
}

#[test]
fn test_no_intermediate_uses_chroma_subsampling() {
    // Any yuv420p/yuv422p entry would wreck the HUD alpha with no error
    // anywhere — the failure would only show up in a finished render. The
    // finished picture's codec never gets a HUD stream (`helper_cfg`).
    for codec in intermediates() {
        let args = codec.args();
        assert!(
            !args.contains("yuv420") && !args.contains("yuv422"),
            "{:?} must stay RGB/4:4:4, got {}",
            codec,
            args
        );
    }
}

#[test]
fn test_no_intermediate_is_lossy() {
    // The render pass re-encodes these, so a lossy one costs quality for no
    // benefit. x264 is admitted only at -qp 0.
    for codec in intermediates() {
        let args = codec.args();
        if args.contains("libx264") {
            assert!(args.contains("-qp 0"), "x264 must be lossless: {}", args);
        }
    }
}

/// The value after `flag` in `args`, e.g. the encoder after `-c:v`.
fn value_after<'a>(args: &'a str, flag: &str) -> &'a str {
    let mut words = args.split_whitespace();
    words.find(|w| *w == flag);
    words
        .next()
        .unwrap_or_else(|| panic!("no {flag} in {args}"))
}

#[test]
fn test_every_pixel_format_is_one_its_encoder_accepts() {
    // #1662: FFmpeg swaps a format the encoder refuses for its own pick and
    // only warns, so `gbrp` with FFV1 silently became bgr0 and with libx264
    // became yuv444p (not lossless). The 8-bit RGB formats each encoder lists
    // under `ffmpeg -h encoder=<name>`, the same on FFmpeg 7.1, 8.1 and 9.1
    // (rawvideo takes any format; these are the RGB ones).
    let accepted = |encoder: &str| -> &[&str] {
        match encoder {
            "utvideo" => &["gbrp", "gbrap"],
            "ffv1" => &["bgr0", "bgra"],
            "libx264rgb" => &["bgr0", "bgr24", "rgb24"],
            "rawvideo" => &["bgr24", "rgb24", "bgra", "bgr0"],
            // 4:2:0 on purpose: what players and editors decode in hardware.
            "hevc_nvenc" => &["yuv420p"],
            other => panic!("no accepted-format list for encoder {other}"),
        }
    };
    for codec in ALL {
        let args = codec.args();
        let (encoder, pix_fmt) = (value_after(args, "-c:v"), value_after(args, "-pix_fmt"));
        assert!(
            accepted(encoder).contains(&pix_fmt),
            "{codec:?}: {encoder} does not accept {pix_fmt}, FFmpeg would pick another"
        );
    }
}

#[test]
fn test_x264_uses_the_rgb_encoder() {
    // Plain libx264 only takes YUV, so from HLAE's RGB frames it can never be
    // lossless; libx264rgb encodes the RGB planes as they are.
    assert_eq!(
        value_after(CaptureCodec::X264Lossless.args(), "-c:v"),
        "libx264rgb"
    );
}

#[test]
fn test_ffv1_asks_for_bgr0() {
    // FFV1 has no 8-bit planar RGB (`gbrp` is refused); bgr0 is its 8-bit RGB
    // format and round-trips HLAE's bgr24 and bgra frames bit-exact.
    assert_eq!(value_after(CaptureCodec::Ffv1.args(), "-pix_fmt"), "bgr0");
}

/// framemd5's per-frame hashes from FFmpeg's output, in order.
fn frame_hashes(framemd5: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(framemd5)
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| l.rsplit(',').next().map(|h| h.trim().to_string()))
        .collect()
}

/// Encodes 12 frames of noisy test picture with each codec's `args()` the way
/// HLAE does (raw `bgr24` or `bgra` piped into `-i pipe:0`, HLAE's own input
/// options and `vflip`, `AfxHookGoldSrc/filming.cpp`), then checks FFmpeg
/// kept the asked format (no "Incompatible pixel format") and the decode's
/// RGB matches the input bit for bit. Skipped (passes) where no FFmpeg runs.
/// Only `libx264rgb` may be missing (FFmpeg builds without libx264); Ut
/// Video, FFV1 and rawvideo are built into every FFmpeg.
#[test]
fn test_every_codec_round_trips_hlae_frames_bit_exact_through_ffmpeg() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let Some(ffmpeg) = crate::test_support::test_ffmpeg() else {
        eprintln!("no FFmpeg: set DODSTUDIO_TEST_FFMPEG to run this test");
        return;
    };
    let dir = crate::test_support::Scratch::new("capture_codec_round_trip");
    let (size, frames) = ("64x48", "12");
    let frames_as = |pix_fmt: &str| {
        let raw = Command::new(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=size={size}:rate=120"))
            .args(["-frames:v", frames, "-vf", "noise=alls=60:allf=t+u"])
            .args(["-pix_fmt", pix_fmt, "-f", "rawvideo", "-"])
            .output()
            .expect("FFmpeg makes the test frames")
            .stdout;
        assert!(!raw.is_empty(), "no {pix_fmt} test frames were made");
        raw
    };
    let raw = frames_as("bgr24");
    let raw_path = dir.join("frames.raw");
    std::fs::write(&raw_path, &raw).unwrap();
    let hashes_of = |input: &[&str], extra: &[&str]| {
        let out = Command::new(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error"])
            .args(input)
            .args(extra)
            .args(["-pix_fmt", "bgr24", "-f", "framemd5", "-"])
            .output()
            .expect("FFmpeg hashes the frames");
        frame_hashes(&out.stdout)
    };
    let raw_input = [
        "-f",
        "rawvideo",
        "-pixel_format",
        "bgr24",
        "-video_size",
        size,
        "-framerate",
        "120",
        "-i",
        raw_path.to_str().unwrap(),
    ];
    let expected = hashes_of(&raw_input, &["-vf", "vflip"]);
    assert_eq!(expected.len(), 12, "the input should hash to 12 frames");

    // Same pictures, as HLAE's other input format: the RGB is identical, so
    // the expected hashes are too.
    let inputs = [("bgr24", raw), ("bgra", frames_as("bgra"))];

    let mut ran = 0;
    for codec in intermediates() {
        let args = codec.args();
        let encoder = value_after(args, "-c:v");
        if encoder == "libx264rgb" && !crate::test_support::ffmpeg_has_encoder(&ffmpeg, encoder) {
            eprintln!("{codec:?}: this FFmpeg has no {encoder}, skipped");
            continue;
        }
        for (pix_fmt, piped) in &inputs {
            let out = dir.join(format!("{}_{pix_fmt}.avi", codec.to_str_id()));
            let mut child = Command::new(&ffmpeg)
                .args(["-y", "-f", "rawvideo", "-pixel_format", pix_fmt])
                .args(["-loglevel", "repeat+level+warning", "-framerate", "120"])
                .args(["-video_size", size, "-i", "pipe:0"])
                .args(["-vf", "setsar=sar=1/1,vflip"])
                .args(args.split_whitespace())
                .arg(&out)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .expect("FFmpeg starts");
            // An encoder that stops early breaks the pipe; its log, checked
            // below, says why.
            let _ = child.stdin.take().unwrap().write_all(piped);
            let encoded = child.wait_with_output().unwrap();
            let log = String::from_utf8_lossy(&encoded.stderr);
            assert!(
                encoded.status.success(),
                "{codec:?} from {pix_fmt} failed to encode: {log}"
            );
            assert!(
                !log.contains("Incompatible pixel format") && !log.contains("auto-selecting"),
                "{codec:?} from {pix_fmt}: FFmpeg refused the asked pixel format: {log}"
            );
            let got = hashes_of(&["-i", out.to_str().unwrap()], &[]);
            assert_eq!(
                got, expected,
                "{codec:?} from {pix_fmt} is not lossless ({args})"
            );
        }
        ran += 1;
    }
    assert!(ran >= 3, "only {ran} codecs were encoded");
}

#[test]
fn test_only_nvenc_records_the_finished_picture() {
    let finished: Vec<_> = ALL
        .into_iter()
        .filter(|c| c.records_finished_picture())
        .collect();
    assert_eq!(finished, [CaptureCodec::HevcNvenc]);
    // A bitrate cap would starve a busy clip (#1853), and `hev1` is a tag
    // some editors refuse.
    let args = CaptureCodec::HevcNvenc.args();
    assert_eq!(value_after(args, "-rc"), "constqp");
    assert_eq!(value_after(args, "-tag:v"), "hvc1");
}

/// A direct-to-video config recording the finished picture.
fn nvenc_config() -> super::PatcherConfig {
    super::PatcherConfig {
        capture_mode: super::CaptureMode::DirectToVideo,
        ffmpeg_capture_codec: CaptureCodec::HevcNvenc,
        ..super::PatcherConfig::default()
    }
}

#[test]
fn test_layers_put_the_finished_picture_back_to_ut_video() {
    let mut plain = nvenc_config();
    assert_eq!(plain.settle_capture_codec(), None);
    assert_eq!(plain.ffmpeg_capture_codec, CaptureCodec::HevcNvenc);

    let mut hud = nvenc_config();
    hud.init_commands = vec!["mirv_movie_separate_hud 1".to_string()];
    assert_eq!(hud.settle_capture_codec(), Some("mirv_movie_separate_hud"));
    assert_eq!(hud.ffmpeg_capture_codec, CaptureCodec::UtVideo);

    let mut split = nvenc_config();
    split.custom_commands = vec![super::CustomCommand {
        command: "mirv_movie_splitstreams 3".to_string(),
        offset: 2.0,
        relation: super::CommandRelation::Before,
    }];
    assert_eq!(
        split.settle_capture_codec(),
        Some("mirv_movie_splitstreams")
    );
}

#[test]
fn test_layers_leave_a_lossless_codec_and_other_modes_alone() {
    let layers = vec!["mirv_movie_separate_hud 1".to_string()];
    let mut ffv1 = nvenc_config();
    ffv1.ffmpeg_capture_codec = CaptureCodec::Ffv1;
    ffv1.init_commands.clone_from(&layers);
    assert_eq!(ffv1.settle_capture_codec(), None);
    assert_eq!(ffv1.ffmpeg_capture_codec, CaptureCodec::Ffv1);

    let mut frames = nvenc_config();
    frames.capture_mode = super::CaptureMode::FrameSequence;
    frames.init_commands = layers;
    assert_eq!(frames.settle_capture_codec(), None);
}

#[test]
fn test_default_is_the_one_proven_in_a_real_capture() {
    assert_eq!(CaptureCodec::default(), CaptureCodec::UtVideo);
}

/// The conversion to YUV as the finished picture's recording asks for it, on
/// HLAE's own `bgr24`: FFmpeg's fast one rounds red and blue down, which shows
/// as a green tint (#1863).
#[test]
fn test_the_finished_picture_keeps_the_games_colours() {
    use std::io::Write;
    let Some(ffmpeg) = crate::test_support::test_ffmpeg() else {
        eprintln!("no FFmpeg: set DODSTUDIO_TEST_FFMPEG to run this test");
        return;
    };
    let args = CaptureCodec::HevcNvenc.args();
    let convert = |flags: &str| ["-sws_flags", flags, "-pix_fmt", "yuv420p"].map(String::from);
    let pipe = |from: &str, to: &[String], picture: &[u8]| -> Vec<u8> {
        let mut child = std::process::Command::new(&ffmpeg)
            .args(["-v", "error", "-f", "rawvideo", "-s", "320x180"])
            .args(["-pix_fmt", from, "-i", "-"])
            .args(to)
            .args(["-f", "rawvideo", "-"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let picture = picture.to_vec();
        let feed = std::thread::spawn(move || stdin.write_all(&picture));
        let out = child.wait_with_output().unwrap();
        feed.join().unwrap().unwrap();
        out.stdout
    };
    // Columns of flat colour, as walls and sky are.
    let game: Vec<u8> = (0..180)
        .flat_map(|_| 0..320usize)
        .flat_map(|x| [40 + x / 16 * 7, 60 + x / 16 * 6, 180 - x / 16 * 5])
        .map(|v| v as u8)
        .collect();
    // How far each of blue, green and red is off on average, once read back.
    let off = |to: &[String]| -> [f64; 3] {
        let yuv = pipe("bgr24", to, &game);
        let exact = "accurate_rnd+full_chroma_int";
        let back = ["-sws_flags", exact, "-pix_fmt", "bgr24"].map(String::from);
        let seen = pipe("yuv420p", &back, &yuv);
        assert_eq!(seen.len(), game.len());
        [0, 1, 2].map(|c| {
            let sum: i64 = seen
                .iter()
                .zip(&game)
                .skip(c)
                .step_by(3)
                .map(|(s, g)| i64::from(*s) - i64::from(*g))
                .sum();
            sum as f64 / (game.len() / 3) as f64
        })
    };
    let ours = off(&convert(value_after(args, "-sws_flags")));
    assert!(
        ours.iter().all(|c| c.abs() < 0.5),
        "blue, green, red: {ours:?}"
    );
    // The same picture a render to 4:2:0 makes from a Ut Video take (`gbrp`).
    let flags = convert(value_after(args, "-sws_flags"));
    let recorded = |picture: &[u8]| pipe("bgr24", &flags, picture);
    let take = pipe("bgr24", &["-pix_fmt", "gbrp"].map(String::from), &game);
    let rendered = pipe("gbrp", &["-pix_fmt", "yuv420p"].map(String::from), &take);
    let straight = recorded(&game);
    assert_eq!(straight.len(), rendered.len());
    let most = straight.iter().zip(&rendered).map(|(a, b)| a.abs_diff(*b));
    assert!(most.max().unwrap() <= 1, "not a render's colours");
    // Pure red's brightness tells the colour matrix: 81 is BT.601, limited.
    let red = [0, 0, 255].repeat(320 * 180);
    assert_eq!(recorded(&red)[0], 81);
    // For whoever wonders whether the flags are still needed.
    let fast = off(&["-pix_fmt", "yuv420p"].map(String::from));
    eprintln!("blue, green, red: {ours:?} off, {fast:?} without the flags");
}
