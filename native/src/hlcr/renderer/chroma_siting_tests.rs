//! Tests of `chroma_siting`: which renders take the chroma location tag off,
//! and, with a real FFmpeg (`DODSTUDIO_TEST_FFMPEG`, else on PATH), that a
//! render's colour is the same whichever capture codec made the take (#1680).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, mpsc};

use super::*;
use crate::hlcr::renderer::{RenderUpdate, run_render_job};
use crate::test_support::{Scratch, ffmpeg_has_encoder, required_test_ffmpeg};

/// A take of `frame_count` frames: a video, or BMP files for `None`.
fn clip(take: &Path, video: Option<&str>, frame_count: usize) -> ClipData {
    ClipData {
        clip_name: Some("clip".to_string()),
        take_folder: take.to_string_lossy().into_owned(),
        clip_type: ClipType::Single,
        img_folder: "all".to_string(),
        wav_file: Some("sound.wav".to_string()),
        base_name: "t".to_string(),
        frame_count,
        width: 64,
        height: 48,
        date: "-".to_string(),
        video_file: video.map(str::to_string),
        alpha_folder: None,
        partial: None,
        has_no_sound: false,
    }
}

fn config(codec: RenderCodec, custom: &str) -> RenderConfig {
    RenderConfig {
        fps: FPS,
        target_codec: codec,
        custom_codec_args: custom.to_string(),
        max_concurrent_renders: 1,
        ..RenderConfig::default()
    }
}

#[test]
fn only_a_converted_video_picture_can_need_the_tag_off() {
    let take = Path::new("take0000");
    let video = clip(take, Some("video.avi"), 10);
    let prores = config(RenderCodec::ProRes422, "");
    assert!(can_need_untag(&video, &prores));
    assert!(!can_need_untag(&clip(take, None, 10), &prores), "BMP files");
    let hud = ClipData {
        clip_type: ClipType::HudOnly,
        ..video.clone()
    };
    assert!(!can_need_untag(&hud, &prores), "the HUD pass is 4:4:4");
    let skip = config(RenderCodec::SourceCopy, "");
    assert!(!can_need_untag(&video, &skip), "Skip converts nothing");
    let with = |args| can_need_untag(&video, &config(RenderCodec::Custom, args));
    assert!(with("-c:v ffv1 -level 3"));
    assert!(!with("-c:v libx264 -vf scale=1280:-2"));
}

/// FFmpeg refuses a `-vf` beside a copied picture or a `-filter_complex`, so
/// those Custom renders must not get one; the sound's own options don't
/// matter.
#[test]
fn a_custom_render_with_its_own_filter_or_a_copied_picture_is_left_alone() {
    for args in [
        "-vf hflip",
        "-filter:v:0 hflip",
        "-filter_complex [0:v]hflip[v] -map [v]",
        "-lavfi hflip",
        "-/filter:v graph.txt",
        "-c copy",
        "-c:v copy",
        "-codec:v:0 copy",
        "-vcodec copy",
    ] {
        assert!(has_no_place_for_a_filter(args), "{args}");
    }
    for args in [
        "-c:v ffv1 -c:a copy",
        "-c:v libx264 -crf 12 -filter:a volume=2",
        "-c:v libx264 -af volume=2",
    ] {
        assert!(!has_no_place_for_a_filter(args), "{args}");
    }
}

/// FFmpeg 6.1 and 7.0 have a `setparams` without the option and would refuse
/// it.
#[test]
fn an_ffmpeg_without_the_option_gets_no_filter() {
    let without = "setparams AVOptions:\n   field_mode  <int>\n   colorspace  <int>\n";
    let with = "setparams AVOptions:\n   colorspace  <int>\n   chroma_location  <int>\n";
    assert_eq!(untag_from_help(without), None);
    assert_eq!(untag_from_help(with), Some(UNTAG));
}

// ── With a real FFmpeg ───────────────────────────────────────────────────────

/// The rate the takes are made and read at.
const FPS: u32 = 3;
/// Two segments of a segmented render (30 frames each at 3 fps) and a bit, so
/// ProRes and HuffYUV render in segments and H.264 in one piece.
const FRAMES: usize = 65;

/// Runs FFmpeg and returns what it wrote to stdout.
fn ffmpeg(exe: &Path, args: &[&str]) -> Vec<u8> {
    let out = std::process::Command::new(exe)
        .args(["-y", "-hide_banner", "-loglevel", "error"])
        .args(args)
        .output()
        .expect("FFmpeg starts");
    let log = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {log}");
    out.stdout
}

/// A take in `root/name` whose video is `source`'s frames encoded with
/// `codec_args`. Every take gets the same sound.
fn take_from(exe: &Path, root: &Path, name: &str, source: &str, codec_args: &str) -> PathBuf {
    let take = root.join(name);
    std::fs::create_dir_all(take.join("all")).unwrap();
    let video = take.join("all").join("video.avi");
    let mut args = vec!["-i", source];
    args.extend(codec_args.split(' '));
    let video = video.to_string_lossy();
    args.push(&video);
    ffmpeg(exe, &args);
    let wav = take.join("sound.wav");
    let seconds = (FRAMES as u32 / FPS + 1).to_string();
    let sound = [
        "-f",
        "lavfi",
        "-i",
        "sine=sample_rate=22050",
        "-t",
        &seconds,
    ];
    ffmpeg(exe, &[&sound[..], &[&wav.to_string_lossy()]].concat());
    take
}

/// Each frame of `video`'s hash, decoded, in order.
fn frame_hashes(exe: &Path, video: &Path) -> Vec<String> {
    let input = video.to_string_lossy();
    let out = ffmpeg(exe, &["-i", &input, "-map", "0:v", "-f", "framemd5", "-"]);
    String::from_utf8_lossy(&out)
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.rsplit(',').next().map(|hash| hash.trim().to_string()))
        .collect()
}

/// Renders `take` as the app does and returns the finished clip's frames.
async fn rendered_frames(exe: &Path, take: &Path, codec: RenderCodec) -> Vec<String> {
    let export = take.join(format!("export_{}", codec.to_str_id()));
    std::fs::create_dir_all(&export).unwrap();
    let config = RenderConfig {
        ffmpeg_path: exe.to_string_lossy().into_owned(),
        export_directories: vec![export],
        ..config(codec, "")
    };
    let (tx, rx) = mpsc::channel();
    run_render_job(
        "1680".to_string(),
        clip(take, Some("video.avi"), FRAMES),
        config,
        tx,
        Arc::new(AtomicBool::new(false)),
        Arc::new(Mutex::new(HashMap::new())),
    )
    .await;
    let updates: Vec<RenderUpdate> = rx.try_iter().collect();
    let output = updates.iter().find_map(|update| match update {
        RenderUpdate::OutputPath(_, path) => Some(PathBuf::from(path)),
        _ => None,
    });
    let output = output.unwrap_or_else(|| panic!("{codec:?} did not render: {updates:?}"));
    frame_hashes(exe, &output)
}

/// The same RGB frames captured with Ut Video and with x264 lossless render
/// to the same frames, in one piece and in segments, to 4:2:2 and 4:2:0. The
/// Ut Video take has no tag, so its render is what every FFmpeg made of
/// either take before 9.1 followed the tag.
#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn an_x264_take_renders_to_the_same_frames_as_a_ut_video_one() {
    let exe = required_test_ffmpeg();
    assert!(
        ffmpeg_has_encoder(&exe, "libx264rgb"),
        "needs an FFmpeg with libx264rgb"
    );
    let root = Scratch::new("chroma_siting");
    // Noise, so that half a pixel of shift shows in every frame.
    let source = root.join("source.avi").to_string_lossy().into_owned();
    let picture = format!("testsrc2=size=64x48:rate={FPS},noise=alls=60:allf=t,format=gbrp");
    let frames = FRAMES.to_string();
    let make = ["-f", "lavfi", "-i", &picture, "-frames:v", &frames];
    let as_ffv1 = ["-c:v", "ffv1", "-pix_fmt", "bgr0", &source];
    ffmpeg(&exe, &[&make[..], &as_ffv1[..]].concat());
    let utvideo = "-c:v utvideo -pix_fmt gbrp";
    let utvideo = take_from(&exe, root.path(), "utvideo", &source, utvideo);
    let x264 = "-c:v libx264rgb -preset ultrafast -qp 0 -pix_fmt bgr24";
    let x264 = take_from(&exe, root.path(), "x264", &source, x264);
    for codec in [
        RenderCodec::ProRes422,
        RenderCodec::HuffYuv,
        RenderCodec::H264Software,
    ] {
        let expected = rendered_frames(&exe, &utvideo, codec).await;
        assert_eq!(expected.len(), FRAMES, "{codec:?}");
        let rendered = rendered_frames(&exe, &x264, codec).await;
        assert_eq!(rendered, expected, "{codec:?}");
    }
}
