//! Tests of `colour_matrix` (#2128): which renders get the BT.709 step, and,
//! with a real FFmpeg (`DODSTUDIO_TEST_FFMPEG`, else on PATH), the colours and
//! the tags in the finished files.

use std::path::Path;

use super::*;
use crate::hlcr::renderer::real_render_tests::{ONE_PIECE, SEGMENTED, SIZE, TestTake, ffmpeg};
use crate::test_support::{
    FFMPEG_TEST_LIMIT, Scratch, ffmpeg_has_encoder, output_in_time, required_test_ffmpeg,
};

const YUV_CODECS: [RenderCodec; 10] = [
    RenderCodec::NvencH264,
    RenderCodec::NvencHevc,
    RenderCodec::H264Software,
    RenderCodec::ProRes,
    RenderCodec::ProRes422,
    RenderCodec::ProResLt,
    RenderCodec::ProRes4444,
    RenderCodec::DnxHr,
    RenderCodec::HuffYuv,
    RenderCodec::Uncompressed,
];

fn filter(is_hud: bool, codec: RenderCodec, colours: RenderColours) -> Option<&'static str> {
    let config = RenderConfig {
        target_codec: codec,
        colours,
        ..RenderConfig::default()
    };
    filter_for(is_hud, &config)
}

#[test]
fn bt709_reaches_every_yuv_codec_and_the_old_choice_adds_nothing() {
    for codec in YUV_CODECS {
        let bt709 = filter(false, codec, RenderColours::Bt709);
        assert_eq!(bt709, Some(BT709), "{codec:?}");
        assert_eq!(
            filter(false, codec, RenderColours::Untagged),
            None,
            "{codec:?}"
        );
    }
}

/// The HUD pass is ProRes 4444 even beside a main picture the choice leaves
/// alone.
#[test]
fn rgb_custom_and_skip_are_left_alone_but_their_hud_pass_is_not() {
    for codec in [
        RenderCodec::UncompressedRgb,
        RenderCodec::Custom,
        RenderCodec::SourceCopy,
    ] {
        assert_eq!(filter(false, codec, RenderColours::Bt709), None);
        assert_eq!(filter(true, codec, RenderColours::Bt709), Some(BT709));
        assert_eq!(filter(true, codec, RenderColours::Untagged), None);
    }
}

/// An HLAE take's AVI is marked when the choice made it BT.709; an OBS take
/// is BT.709 to begin with; RGB never is.
#[test]
fn an_avi_is_marked_when_its_numbers_are_bt709() {
    let hlae = ClipData {
        clip_name: None,
        take_folder: String::new(),
        clip_type: ClipType::Single,
        img_folder: "all".to_string(),
        wav_file: Some("sound.wav".to_string()),
        base_name: "t".to_string(),
        frame_count: 10,
        width: 0,
        height: 0,
        date: "-".to_string(),
        video_file: Some("video.avi".to_string()),
        alpha_folder: None,
        partial: None,
        has_no_sound: false,
    };
    let silent = ClipData {
        wav_file: None,
        has_no_sound: true,
        ..hlae.clone()
    };
    let obs = ClipData {
        wav_file: None,
        ..hlae.clone()
    };
    let marked = |clip: &ClipData, target_codec, colours| {
        let config = RenderConfig {
            target_codec,
            colours,
            ..RenderConfig::default()
        };
        avi_mark(clip, &config).is_some()
    };
    for (clip, with_old_choice) in [(&hlae, false), (&silent, false), (&obs, true)] {
        for codec in [RenderCodec::HuffYuv, RenderCodec::Uncompressed] {
            assert!(marked(clip, codec, RenderColours::Bt709));
            let old = marked(clip, codec, RenderColours::Untagged);
            assert_eq!(old, with_old_choice);
        }
        let rgb = RenderCodec::UncompressedRgb;
        assert!(!marked(clip, rgb, RenderColours::Bt709));
    }
}

// ── With a real FFmpeg ───────────────────────────────────────────────────────

/// Pure red in 8-bit limited-range YUV: by the BT.709 matrix, and by the
/// BT.601 one FFmpeg uses by itself.
const RED_BT709: [u8; 3] = [63, 102, 240];
const RED_BT601: [u8; 3] = [81, 90, 240];

/// The Y, U and V in the middle of `video`'s first frame, as stored: 4:4:4
/// output only repeats the colour planes, and asks for no other matrix.
fn stored_yuv(exe: &Path, video: &Path) -> [u8; 3] {
    let input = video.to_string_lossy();
    let output = ["-frames:v", "1", "-pix_fmt", "yuv444p", "-f", "rawvideo"];
    let raw = ffmpeg(exe, &[&["-i", &input][..], &output[..], &["-"]].concat());
    let (width, height) = (SIZE.0 as usize, SIZE.1 as usize);
    assert_eq!(raw.len(), width * height * 3);
    let middle = width * (height / 2) + width / 2;
    [0, 1, 2].map(|plane| raw[plane * width * height + middle])
}

/// What FFmpeg says of `video`.
fn report_on(exe: &Path, video: &Path) -> String {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["-hide_banner", "-i"]).arg(video);
    let out = output_in_time(&mut cmd, FFMPEG_TEST_LIMIT);
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// FFmpeg's own line about `video`'s picture, which names its tags.
fn picture_line(exe: &Path, video: &Path) -> String {
    let report = report_on(exe, video);
    let line = report.lines().find(|line| line.contains("Video:"));
    line.unwrap_or_else(|| panic!("no picture in {report}"))
        .to_string()
}

/// A red take rendered with `codec` holds BT.709 red and says so, and with the
/// old choice what FFmpeg makes of it alone. FFmpeg prints `bt709` once when
/// matrix, primaries and transfer all say it, and `a/b/c` when they differ. An
/// AVI holds no tags: its comment says it.
async fn check_red(take: &TestTake<'_>, codec: RenderCodec) {
    let close = |stored: [u8; 3], expected: [u8; 3]| {
        let near = |(s, e): (&u8, &u8)| s.abs_diff(*e) <= 1;
        let all = stored.iter().zip(&expected).all(near);
        assert!(all, "{codec:?}: {stored:?} is not {expected:?}");
    };
    let new = take.render(codec, RenderColours::Bt709).await;
    close(stored_yuv(take.ffmpeg, &new), RED_BT709);
    let line = picture_line(take.ffmpeg, &new);
    let is_avi = new.extension().is_some_and(|e| e == "avi");
    assert_eq!(has_avi_mark(take.ffmpeg, &new), is_avi, "{codec:?}");
    if !is_avi {
        assert!(line.contains("bt709"), "{codec:?}: {line}");
        let all_three = !line.contains("bt709/") && !line.contains("/bt709");
        assert!(all_three, "{codec:?}: {line}");
    }
    let old = take.render(codec, RenderColours::Untagged).await;
    close(stored_yuv(take.ffmpeg, &old), RED_BT601);
    let line = picture_line(take.ffmpeg, &old);
    // FFmpeg calls the matrix of every DNxHR picture BT.709, but this one's
    // primaries and transfer unknown.
    let untagged = !line.contains("bt709") || line.contains("bt709/unknown/unknown");
    assert!(untagged, "{codec:?}: {line}");
    assert!(!has_avi_mark(take.ffmpeg, &old), "{codec:?}");
}

fn has_avi_mark(exe: &Path, video: &Path) -> bool {
    let report = report_on(exe, video);
    let mut fields = report.lines().filter_map(|line| line.split_once(':'));
    fields.any(|(key, value)| key.trim() == "comment" && value.trim() == AVI_MARK)
}

#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn a_red_take_renders_to_bt709_red_in_every_software_codec() {
    let exe = required_test_ffmpeg();
    let root = Scratch::new("colour_matrix_one_piece");
    let take = TestTake {
        ffmpeg: &exe,
        root: root.path(),
        frames: ONE_PIECE,
        is_hud: false,
    };
    take.write("color=0xff0000");
    for codec in YUV_CODECS {
        match codec {
            // `each_nvenc_choice_stores_bt709_red` has these.
            RenderCodec::NvencH264 | RenderCodec::NvencHevc => continue,
            RenderCodec::H264Software if !ffmpeg_has_encoder(&exe, "libx264") => continue,
            _ => check_red(&take, codec).await,
        }
    }
}

/// The join of a long take's segments keeps their tags, and marks an AVI.
#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn a_red_take_rendered_in_segments_is_bt709_too() {
    let exe = required_test_ffmpeg();
    let root = Scratch::new("colour_matrix_segments");
    let take = TestTake {
        ffmpeg: &exe,
        root: root.path(),
        frames: SEGMENTED,
        is_hud: false,
    };
    take.write("color=0xff0000");
    for codec in [RenderCodec::ProRes422, RenderCodec::HuffYuv] {
        check_red(&take, codec).await;
    }
}

#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn a_red_hud_renders_to_bt709_red_in_one_piece_and_in_segments() {
    let exe = required_test_ffmpeg();
    for frames in [ONE_PIECE, SEGMENTED] {
        let root = Scratch::new(format_args!("colour_matrix_hud_{frames}"));
        let take = TestTake {
            ffmpeg: &exe,
            root: root.path(),
            frames,
            is_hud: true,
        };
        take.write("color=0xff0000");
        check_red(&take, RenderCodec::UncompressedRgb).await;
        let hud = take
            .render(RenderCodec::ProRes422, RenderColours::Bt709)
            .await;
        let line = picture_line(&exe, &hud);
        assert!(line.contains("yuva444p"), "the HUD keeps its alpha: {line}");
    }
}

/// CI has no graphics card for these two.
#[tokio::test]
#[ignore = "needs an NVIDIA GPU and an FFmpeg with h264_nvenc and hevc_nvenc: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn each_nvenc_choice_stores_bt709_red() {
    let exe = required_test_ffmpeg();
    let root = Scratch::new("colour_matrix_nvenc");
    let take = TestTake {
        ffmpeg: &exe,
        root: root.path(),
        frames: ONE_PIECE,
        is_hud: false,
    };
    take.write("color=0xff0000");
    for codec in [RenderCodec::NvencH264, RenderCodec::NvencHevc] {
        check_red(&take, codec).await;
    }
}
