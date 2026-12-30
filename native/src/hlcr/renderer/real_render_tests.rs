//! Small takes made by a real FFmpeg and rendered as Studio renders them, for
//! the test files that look at the finished one. Holds no test itself.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, mpsc};

use super::{RenderUpdate, run_render_job};
use crate::hlcr::config::{RenderCodec, RenderColours, RenderConfig};
use crate::hlcr::scanner::{ClipData, ClipType};
use crate::test_support::{FFMPEG_TEST_LIMIT, ends_in_time, output_in_time};

/// The rate the takes are read at.
const FPS: u32 = 3;
/// Frames that render in one piece: up to two segments of 10 s.
pub(super) const ONE_PIECE: usize = 6;
/// Frames that render in three segments, for a codec that joins cleanly.
pub(super) const SEGMENTED: usize = 65;
/// DNxHR takes no picture smaller than 256x120.
pub(super) const SIZE: (u32, u32) = (256, 144);

/// A take on disk and what its row says.
pub(super) struct TestTake<'a> {
    pub(super) ffmpeg: &'a Path,
    pub(super) root: &'a Path,
    pub(super) frames: usize,
    /// The HUD pass's colour and alpha pair instead of the main picture.
    pub(super) is_hud: bool,
}

/// Runs FFmpeg and returns what it wrote to stdout.
pub(super) fn ffmpeg(exe: &Path, args: &[&str]) -> Vec<u8> {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["-y", "-hide_banner", "-loglevel", "error"])
        .args(args);
    let out = output_in_time(&mut cmd, FFMPEG_TEST_LIMIT);
    let log = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {log}");
    out.stdout
}

impl TestTake<'_> {
    /// Writes the take: every frame is `picture` (a lavfi source), stored in
    /// Ut Video RGB, with sound past its end. The HUD's alpha is white.
    pub(super) fn write(&self, picture: &str) {
        let streams = if self.is_hud {
            vec![("hudcolor", picture), ("hudalpha", "color=white")]
        } else {
            vec![("all", picture)]
        };
        for (folder, source) in streams {
            let folder = self.root.join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            let (width, height) = SIZE;
            let joint = if source.contains('=') { ':' } else { '=' };
            let source = format!("{source}{joint}size={width}x{height}:rate={FPS},format=gbrp");
            let frames = self.frames.to_string();
            let video = folder.join("video.avi").to_string_lossy().into_owned();
            let encode = ["-frames:v", &frames, "-c:v", "utvideo", &video];
            ffmpeg(
                self.ffmpeg,
                &[&["-f", "lavfi", "-i", &source][..], &encode[..]].concat(),
            );
        }
        let seconds = (self.frames as u32 / FPS + 1).to_string();
        let wav = self.root.join("sound.wav").to_string_lossy().into_owned();
        let sound = ["-f", "lavfi", "-i", "sine=sample_rate=22050"];
        ffmpeg(self.ffmpeg, &[&sound[..], &["-t", &seconds, &wav]].concat());
    }

    /// Renders the take as the app does and returns the finished file.
    pub(super) async fn render(&self, codec: RenderCodec, colours: RenderColours) -> PathBuf {
        let export = self.root.join(format!(
            "export_{}_{}",
            codec.to_str_id(),
            colours.to_str_id()
        ));
        std::fs::create_dir_all(&export).unwrap();
        let config = RenderConfig {
            ffmpeg_path: self.ffmpeg.to_string_lossy().into_owned(),
            export_directories: vec![export],
            fps: FPS,
            target_codec: codec,
            colours,
            max_concurrent_renders: 1,
            ..RenderConfig::default()
        };
        let (tx, rx) = mpsc::channel();
        ends_in_time(run_render_job(
            "2128".to_string(),
            self.clip(),
            config,
            tx,
            Arc::new(AtomicBool::new(false)),
            Arc::new(Mutex::new(HashMap::new())),
        ))
        .await;
        let updates: Vec<RenderUpdate> = rx.try_iter().collect();
        let output = updates.iter().find_map(|update| match update {
            RenderUpdate::OutputPath(_, path) => Some(PathBuf::from(path)),
            _ => None,
        });
        output.unwrap_or_else(|| panic!("{codec:?} {colours:?} did not render: {updates:?}"))
    }

    fn clip(&self) -> ClipData {
        ClipData {
            clip_name: Some("clip".to_string()),
            take_folder: self.root.to_string_lossy().into_owned(),
            clip_type: if self.is_hud {
                ClipType::HudOnly
            } else {
                ClipType::Single
            },
            img_folder: if self.is_hud { "hudcolor" } else { "all" }.to_string(),
            wav_file: Some("sound.wav".to_string()),
            base_name: "t".to_string(),
            frame_count: self.frames,
            width: SIZE.0,
            height: SIZE.1,
            date: "-".to_string(),
            video_file: Some("video.avi".to_string()),
            alpha_folder: self.is_hud.then(|| "hudalpha".to_string()),
            partial: None,
            has_no_sound: false,
        }
    }
}
