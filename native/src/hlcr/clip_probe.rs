//! What `ffmpeg -i` says about a video: how long it is, its frame rate and
//! whether it has sound.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use super::ffmpeg_stall::StallLimit;

/// What `ffmpeg -i` says about one clip.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClipInfo {
    pub duration_secs: f64,
    /// As FFmpeg prints it ("60", "29.97").
    pub fps: String,
    pub has_sound: bool,
}

/// Reads one clip's streams from `ffmpeg -i <clip>`'s report, which reads
/// only the start of it and takes a moment. An error, naming the clip, when
/// FFmpeg hasn't answered in the time a run may stand still.
pub async fn probe(ffmpeg: &Path, clip: &Path) -> Result<ClipInfo, String> {
    probe_within(ffmpeg, clip, StallLimit::default().0).await
}

/// [`probe`] with its limit.
async fn probe_within(ffmpeg: &Path, clip: &Path, limit: Duration) -> Result<ClipInfo, String> {
    let mut cmd = Command::new(ffmpeg);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(crate::sys::CREATE_NO_WINDOW);
    cmd.kill_on_drop(true)
        .args(["-hide_banner", "-i"])
        .arg(clip)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    // `ffmpeg -i` with no output exits 1 after printing the report; that is
    // expected, so only the text matters.
    let what = crate::messages::FFMPEG_CLIP_PROBE;
    let answer = crate::sys::child_job::output_ending_with_studio(&mut cmd, what);
    let out = tokio::time::timeout(limit, answer)
        .await
        .map_err(|_| crate::messages::ffmpeg_stall::clip_not_read_in_time(clip.display(), limit))?
        .map_err(|e| crate::messages::labeled("FFmpeg", e))?;
    parse_report(&String::from_utf8_lossy(&out.stderr))
        .ok_or_else(|| crate::messages::clip_unreadable(clip.display()))
}

/// Reads the first video stream, and whether there is an audio one, out of an
/// `ffmpeg -i` report. `None` when it has no picture FFmpeg can read, which
/// has a size.
pub fn parse_report(report: &str) -> Option<ClipInfo> {
    let mut info = ClipInfo::default();
    let mut have_video = false;
    for line in report.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("Duration: ") {
            info.duration_secs = parse_clock(rest.split(',').next().unwrap_or(""))?;
        } else if let Some(at) = line.find(": Video: ").filter(|_| !have_video) {
            let fields: Vec<&str> = split_fields(&line[at + 9..]);
            if !fields.iter().any(|f| is_size(f)) {
                return None;
            }
            info.fps = fields
                .iter()
                .find_map(|f| f.trim().strip_suffix(" fps"))
                .unwrap_or("")
                .trim()
                .to_string();
            have_video = true;
        } else if line.contains(": Audio: ") {
            info.has_sound = true;
        }
    }
    have_video.then_some(info)
}

/// Splits a stream description at the commas that aren't inside brackets
/// (`yuv420p(tv, bt709, progressive)` is one field).
fn split_fields(text: &str) -> Vec<&str> {
    let mut fields = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, c) in text.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                fields.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    fields.push(&text[start..]);
    fields
}

/// Whether a field starts with a picture's size, "1920x1080".
fn is_size(field: &str) -> bool {
    let word = field.split_whitespace().next();
    word.and_then(|word| word.split_once('x'))
        .is_some_and(|(w, h)| w.parse::<u32>().is_ok() && h.parse::<u32>().is_ok())
}

/// "00:01:05.25" in seconds.
fn parse_clock(text: &str) -> Option<f64> {
    let mut secs = 0.0;
    for part in text.trim().split(':') {
        secs = secs * 60.0 + part.parse::<f64>().ok()?;
    }
    Some(secs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hlcr::ffmpeg_stand_in::{Does, Runs, StandIn};
    use crate::test_support::{Scratch, ends_in_time};

    const H264: &str = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'a.mp4':
  Duration: 00:00:05.03, start: 0.000000, bitrate: 12000 kb/s
  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(tv, bt709, progressive), 1920x1080 [SAR 1:1 DAR 16:9], 11800 kb/s, 60 fps, 60 tbr, 15360 tbn (default)
  Stream #0:1[0x2](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, stereo, fltp, 320 kb/s (default)
";
    const PRORES_SILENT: &str = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'b.mov':
  Duration: 00:01:02.50, start: 0.000000, bitrate: 220000 kb/s
  Stream #0:0[0x1]: Video: prores (HQ) (apch / 0x68637061), yuv422p10le(progressive), 1280x720, 219000 kb/s, 29.97 fps, 29.97 tbr, 30k tbn (default)
";

    #[test]
    fn reads_an_ffmpeg_report() {
        let with_sound = ClipInfo {
            duration_secs: 5.03,
            fps: "60".into(),
            has_sound: true,
        };
        assert_eq!(parse_report(H264), Some(with_sound));
        let silent = ClipInfo {
            duration_secs: 62.5,
            fps: "29.97".into(),
            has_sound: false,
        };
        assert_eq!(parse_report(PRORES_SILENT), Some(silent));
        assert_eq!(parse_report("x.txt: Invalid data found"), None);
        // A damaged video, whose picture FFmpeg can't make out.
        let no_size = H264.replace("1920x1080 [SAR 1:1 DAR 16:9]", "none");
        assert_eq!(parse_report(&no_size), None);
    }

    /// The clip is named, and nothing waits for ever.
    #[tokio::test]
    async fn a_clip_ffmpeg_says_nothing_about_is_named() {
        let dir = Scratch::new("clip_probe_stall");
        let runs = Runs {
            probes: &[Does::PrintsNothing],
            ..Runs::default()
        };
        let stand_in = StandIn::new(dir.path(), runs);
        let clip = dir.join("a.mp4");
        let asked = probe_within(&stand_in.path, &clip, Duration::from_secs(3));
        let why = ends_in_time(asked).await.unwrap_err();
        assert!(why.contains("a.mp4") && why.contains("in 3 s"), "{why}");
    }
}
