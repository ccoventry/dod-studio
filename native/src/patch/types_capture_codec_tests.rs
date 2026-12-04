use super::CaptureCodec;

const ALL: [CaptureCodec; 4] = [
    CaptureCodec::UtVideo,
    CaptureCodec::Ffv1,
    CaptureCodec::X264Lossless,
    CaptureCodec::RawVideo,
];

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
fn test_no_codec_uses_chroma_subsampling() {
    // Any yuv420p/yuv422p entry would wreck the HUD alpha with no error
    // anywhere — the failure would only show up in a finished render.
    for codec in ALL {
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
fn test_no_codec_is_lossy() {
    // The render pass always re-encodes, so a lossy capture codec costs
    // quality for no benefit. x264 is admitted only at -qp 0.
    for codec in ALL {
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
        CaptureCodec::X264Lossless.args(),
        "-c:v libx264rgb -qp 0 -pix_fmt bgr24"
    );
}

#[test]
fn test_ffv1_asks_for_bgr0() {
    // FFV1 has no 8-bit planar RGB (`gbrp` is refused); bgr0 is its 8-bit RGB
    // format and round-trips HLAE's bgr24 and bgra frames bit-exact.
    assert_eq!(
        CaptureCodec::Ffv1.args(),
        "-c:v ffv1 -level 3 -pix_fmt bgr0"
    );
}

#[test]
fn test_default_is_the_one_proven_in_a_real_capture() {
    assert_eq!(CaptureCodec::default(), CaptureCodec::UtVideo);
}
