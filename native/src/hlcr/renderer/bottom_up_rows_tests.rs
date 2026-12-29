//! Tests of `bottom_up_rows` (#2068): the header's height, and, with a real
//! FFmpeg (`DODSTUDIO_TEST_FFMPEG`, else on PATH), the finished file's rows.

use super::*;
use crate::hlcr::config::RenderColours;
use crate::hlcr::renderer::real_render_tests::{ONE_PIECE, SEGMENTED, SIZE, TestTake, ffmpeg};
use crate::test_support::{Scratch, required_test_ffmpeg};

fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
    out
}

/// An AVI's header with a sound stream before its picture of `height`.
fn avi(height: i32) -> Vec<u8> {
    let stream = |kind: &[u8; 4], format: &[u8]| {
        let mut body = b"strl".to_vec();
        body.extend(chunk(b"strh", &[&kind[..], &[0; 52]].concat()));
        body.extend(chunk(b"strf", format));
        chunk(b"LIST", &body)
    };
    let mut format = 40u32.to_le_bytes().to_vec();
    format.extend_from_slice(&64u32.to_le_bytes());
    format.extend_from_slice(&height.to_le_bytes());
    format.extend_from_slice(&[0; 28]);
    let mut header = b"hdrl".to_vec();
    header.extend(chunk(b"avih", &[0; 56]));
    header.extend(stream(b"auds", &[0xff; 18]));
    header.extend(stream(b"vids", &format));
    let mut body = b"AVI ".to_vec();
    body.extend(chunk(b"LIST", &header));
    chunk(b"RIFF", &body)
}

#[test]
fn only_the_pictures_height_changes_and_only_when_it_is_negative() {
    let dir = Scratch::new("bottom_up_header");
    let file = dir.join("clip.avi");
    for before in [-48, 48] {
        std::fs::write(&file, avi(before)).unwrap();
        mark_bottom_up(&file).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), avi(48), "from {before}");
    }
}

#[test]
fn a_file_with_no_video_header_is_an_error_and_stays_as_it_is() {
    let dir = Scratch::new("bottom_up_no_header");
    let file = dir.join("clip.avi");
    let whole = avi(-48);
    for bytes in [&b"not an AVI"[..], &whole[..whole.len() / 2], &[]] {
        std::fs::write(&file, bytes).unwrap();
        assert!(mark_bottom_up(&file).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
    }
    assert!(mark_bottom_up(&dir.join("gone.avi")).is_err());
}

#[test]
fn only_a_raw_rgb_main_picture_is_turned_over() {
    assert_eq!(
        filter_for(false, RenderCodec::UncompressedRgb),
        Some("vflip")
    );
    assert_eq!(filter_for(true, RenderCodec::UncompressedRgb), None);
    assert_eq!(filter_for(false, RenderCodec::Uncompressed), None);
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
        let (_, stored) = avi_stored_height(&clip).expect("an AVI");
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
