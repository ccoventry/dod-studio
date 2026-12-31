//! Tests of `bottom_up_rows` (#2068): which renders are turned over, and, with
//! a real FFmpeg (`DODSTUDIO_TEST_FFMPEG`, else on PATH), the finished file's rows.

use std::path::Path;

use super::*;
use crate::hlcr::config::{RenderColours, RenderConfig};
use crate::hlcr::renderer::ffmpeg_args::encode_settings;
use crate::hlcr::renderer::real_render_tests::{ONE_PIECE, SEGMENTED, SIZE, TestTake, ffmpeg};
use crate::hlcr::scanner::avi_stored_height;
use crate::test_support::{Scratch, required_test_ffmpeg};

#[test]
fn only_a_raw_rgb_main_picture_is_turned_over() {
    assert_eq!(
        filter_for(false, RenderCodec::UncompressedRgb),
        Some("vflip")
    );
    assert_eq!(filter_for(true, RenderCodec::UncompressedRgb), None);
    assert_eq!(filter_for(false, RenderCodec::Uncompressed), None);
}

/// The rows turned over and the height that says so go together: either alone
/// is an upside-down clip.
#[test]
fn a_turned_over_render_stores_the_height_for_it() {
    for (is_hud, codec) in [
        (false, RenderCodec::UncompressedRgb),
        (true, RenderCodec::UncompressedRgb),
        (false, RenderCodec::Uncompressed),
        (false, RenderCodec::HuffYuv),
    ] {
        let config = RenderConfig {
            target_codec: codec,
            ..RenderConfig::default()
        };
        let args = encode_settings(is_hud, &config).unwrap().video_args;
        let stored = args.windows(2).any(|pair| pair == STORED);
        assert_eq!(stored, filter_for(is_hud, codec).is_some(), "{codec:?}");
    }
}

/// In one piece and joined from segments: the height is positive, the first
/// row in the file is the picture's bottom one, and the clip decodes to the
/// take's own frames.
#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn an_uncompressed_rgb_render_is_stored_bottom_row_first() {
    let exe = required_test_ffmpeg();
    let (width, height) = (SIZE.0 as usize, SIZE.1 as usize);
    let frames_of = |video: &Path| {
        let input = video.to_string_lossy();
        let output = ["-map", "0:v", "-pix_fmt", "bgr24", "-f", "rawvideo", "-"];
        ffmpeg(&exe, &[&["-i", &input][..], &output[..]].concat())
    };
    for frames in [ONE_PIECE, SEGMENTED] {
        let root = Scratch::new(format_args!("bottom_up_{frames}"));
        let take = TestTake {
            ffmpeg: &exe,
            root: root.path(),
            frames,
            is_hud: false,
        };
        take.write("testsrc2");
        let clip = take
            .render(RenderCodec::UncompressedRgb, RenderColours::Bt709)
            .await;
        let stored = avi_stored_height(&clip).expect("an AVI");
        assert_eq!(stored, SIZE.1 as i32, "{frames} frames");

        let source = frames_of(&root.join("all").join("video.avi"));
        assert_eq!(source.len(), width * height * 3 * frames);
        assert!(source == frames_of(&clip), "{frames} frames: other pixels");

        // The first picture chunk holds the first frame, 4-byte rows as they are.
        let file = std::fs::read(&clip).unwrap();
        let find = |from: usize, id: &[u8; 4]| {
            let at = file[from..].windows(4).position(|w| w == id);
            from + at.expect("a chunk")
        };
        // The header's index names `00dc` too, before the frames.
        let first = find(find(0, b"movi"), b"00dc") + 8;
        let row = width * 3;
        let bottom = &source[row * (height - 1)..row * height];
        assert!(file[first..first + row] == *bottom, "{frames} frames");
    }
}
