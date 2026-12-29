//! Whether a finished join holds all of its clips.
//!
//! At a clip it can't open, or can't read to its end (a drive that dropped
//! out, a file moved or cut short since it was checked), FFmpeg ends the video
//! there and still exits 0. `-xerror`, which the renderer's segment join ends
//! on, can't be used here: it also ends the join of ordinary AAC clips, whose
//! last sound packet reaches a few milliseconds into the next clip. So the
//! length is checked instead.

use std::path::Path;

use super::{ClipInfo, probe};

/// How far short of its clips a whole join may be: `SLACK_SECS`, and
/// `SLACK_PER_CLIP_SECS` more for each clip, whose length FFmpeg prints to
/// 0.01 s. Over about 80 joins of every container, copied and re-encoded, the
/// shortest was 0.003 s a clip short (FFmpeg 6.1).
const SLACK_SECS: f64 = 0.25;
const SLACK_PER_CLIP_SECS: f64 = 0.02;

/// Whether `written_secs` of video hold all of `clips`.
pub(super) fn holds_every_clip(clips: &[ClipInfo], written_secs: f64) -> bool {
    let whole: f64 = clips.iter().map(least_secs).sum();
    let slack = SLACK_SECS + SLACK_PER_CLIP_SECS * clips.len() as f64;
    written_secs + slack >= whole
}

/// The least `clip` adds to a join. An MKV's length counts from 0, not from
/// its first picture, and a join leaves that wait out.
fn least_secs(clip: &ClipInfo) -> f64 {
    (clip.duration_secs - clip.start_secs.max(0.0)).max(0.0)
}

/// How long the video in `file` is: the longer of what the file says and what
/// FFmpeg reported as it wrote it (`reported_secs`). An AVI says only its
/// picture's length, though the last clip's sound may run on.
pub(super) async fn written_secs(ffmpeg: &Path, file: &Path, reported_secs: f64) -> f64 {
    let said = probe(ffmpeg, file).await.map(|info| info.duration_secs);
    said.unwrap_or(0.0).max(reported_secs)
}

#[cfg(test)]
mod tests {
    use super::super::{ClipInfo, combine, plan, probe};
    use super::holds_every_clip;
    use crate::test_support::Scratch;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    const H264: &[&str] = &["-c:v", "libx264", "-pix_fmt", "yuv420p"];
    const PRORES: &[&str] = &["-c:v", "prores_aw", "-pix_fmt", "yuv422p10le"];
    const HUFFYUV: &[&str] = &["-c:v", "huffyuv", "-pix_fmt", "yuv422p"];

    fn clip(duration_secs: f64, start_secs: f64) -> ClipInfo {
        ClipInfo {
            duration_secs,
            start_secs,
            ..ClipInfo::default()
        }
    }

    #[test]
    fn a_join_missing_a_clip_is_short_and_a_rounded_length_is_not() {
        let clips = [clip(2.0, 0.0), clip(2.0, 0.0), clip(1.0, 0.0)];
        assert!(holds_every_clip(&clips, 5.0));
        assert!(holds_every_clip(&clips, 4.95));
        assert!(holds_every_clip(&clips, 5.4));
        // The last, the middle, or all but the first.
        for written in [4.0, 3.0, 2.0] {
            assert!(!holds_every_clip(&clips, written), "{written}");
        }
        // Rounding adds up over many clips.
        let many: Vec<ClipInfo> = (0..100).map(|_| clip(3.0, 0.0)).collect();
        assert!(holds_every_clip(&many, 299.0));
        assert!(!holds_every_clip(&many, 297.0));
    }

    #[test]
    fn the_wait_before_a_clips_first_picture_is_not_missed() {
        let clips = [clip(7.0, 5.0), clip(2.0, -0.021)];
        assert!(holds_every_clip(&clips, 4.0));
        assert!(!holds_every_clip(&clips, 2.0));
    }

    /// Makes `<dir>/<name>`: `secs` of a test picture at 60 fps, with `sound`
    /// seconds of a tone when it has any.
    fn make(
        ffmpeg: &Path,
        dir: &Scratch,
        name: &str,
        (secs, sound): (f64, Option<f64>),
        encoder: &[&str],
    ) -> PathBuf {
        let out = dir.join(name);
        let mut cmd = std::process::Command::new(ffmpeg);
        cmd.args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=duration={secs}:size=320x240:rate=60"));
        if let Some(sound) = sound {
            cmd.args(["-f", "lavfi", "-i"])
                .arg(format!("sine=duration={sound}"));
        }
        assert!(cmd.args(encoder).arg(&out).status().unwrap().success());
        out
    }

    /// Joins `clips` into `output` after `meanwhile` has run, as a drive
    /// dropping out between the check and the join would.
    async fn join(
        ffmpeg: &Path,
        clips: &[PathBuf],
        output: &Path,
        meanwhile: impl FnOnce(),
    ) -> (bool, Result<(), String>) {
        let plan = plan(ffmpeg, clips).await.unwrap();
        meanwhile();
        let cancel = Arc::new(AtomicBool::new(false));
        let result = combine(ffmpeg, &plan, output, cancel, |_| {}).await;
        (plan.stream_copy, result)
    }

    #[tokio::test]
    #[ignore = "needs an FFmpeg with libx264: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
    async fn a_clip_gone_mid_join_is_an_error_and_the_old_video_stays() {
        let ffmpeg = crate::test_support::required_test_ffmpeg();
        let dir = Scratch::new("combine_clip_gone");
        let clips: Vec<PathBuf> = ["a.mp4", "b.mp4", "c.mp4"]
            .iter()
            .map(|name| make(&ffmpeg, &dir, name, (1.0, Some(1.0)), H264))
            .collect();
        let output = dir.join("joined.mp4");
        std::fs::write(&output, b"good").unwrap();
        let (copied, result) = join(&ffmpeg, &clips, &output, || {
            std::fs::remove_file(&clips[1]).unwrap();
        })
        .await;
        assert!(copied);
        let err = result.unwrap_err();
        assert!(err.contains("b.mp4"), "{err}");
        assert_eq!(std::fs::read(&output).unwrap(), b"good");
        assert!(!dir.join("joined.partial.mp4").exists());
    }

    /// An AVI cut to half after it was checked: FFmpeg reads what is left and
    /// exits 0 without a word, joining or re-encoding.
    #[tokio::test]
    #[ignore = "needs an FFmpeg with libx264: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
    async fn a_clip_that_ends_early_is_an_error_joined_or_re_encoded() {
        let ffmpeg = crate::test_support::required_test_ffmpeg();
        let dir = Scratch::new("combine_clip_half");
        for (first, encoder, expect_copy) in [("a.avi", HUFFYUV, true), ("a.mp4", H264, false)] {
            let whole = make(&ffmpeg, &dir, first, (1.0, Some(1.0)), encoder);
            let half = make(&ffmpeg, &dir, "half.avi", (2.0, Some(2.0)), HUFFYUV);
            let output = dir.join(if expect_copy {
                "copy.avi"
            } else {
                "encode.mp4"
            });
            let (copied, result) = join(&ffmpeg, &[whole, half.clone()], &output, || {
                let file = std::fs::File::options().write(true).open(&half).unwrap();
                file.set_len(file.metadata().unwrap().len() / 2).unwrap();
            })
            .await;
            assert_eq!(copied, expect_copy);
            assert!(result.is_err(), "{first}");
            assert!(!output.exists());
        }
    }

    /// Joins that hold every clip are never refused, whatever the container,
    /// with clips of any length, no sound, or sound that ends before or after
    /// the picture.
    #[tokio::test]
    #[ignore = "needs an FFmpeg with libx264: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
    async fn whole_joins_of_every_container_are_saved() {
        let ffmpeg = crate::test_support::required_test_ffmpeg();
        let dir = Scratch::new("combine_whole");
        let same = Some(0.0);
        for (ext, encoder, sound) in [
            ("mp4", H264, same),
            ("mp4", H264, None),
            ("mp4", H264, Some(0.7)),
            ("mp4", H264, Some(-0.4)),
            ("mkv", H264, same),
            ("mkv", H264, None),
            ("mov", PRORES, same),
            ("mov", PRORES, None),
            ("avi", HUFFYUV, same),
            ("avi", HUFFYUV, None),
        ] {
            let clips: Vec<PathBuf> = [1.0, 2.37, 0.51]
                .iter()
                .enumerate()
                .map(|(i, secs)| {
                    let sound = sound.map(|more| secs + more);
                    make(
                        &ffmpeg,
                        &dir,
                        &format!("{i}.{ext}"),
                        (*secs, sound),
                        encoder,
                    )
                })
                .collect();
            // Saved as they are, and in an AVI, whose own length is its
            // picture's however long the sound is.
            for out in [ext, "avi"] {
                let output = dir.join(format!("joined.{out}"));
                let (copied, result) = join(&ffmpeg, &clips, &output, || {}).await;
                assert!(copied, "{ext}, sound {sound:?}");
                assert_eq!(result, Ok(()), "{ext} as {out}, sound {sound:?}");
            }
        }
    }

    /// A Studio render, an MP4 counting in frames as OBS writes one, a clip
    /// with no sound and an MKV whose first picture comes late.
    #[tokio::test]
    #[ignore = "needs an FFmpeg with libx264: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
    async fn mixed_clips_are_re_encoded_at_their_full_length() {
        let ffmpeg = crate::test_support::required_test_ffmpeg();
        let dir = Scratch::new("combine_mixed");
        let with = |more: &[&'static str]| [H264, more].concat();
        let sound = Some(2.0);
        let ours = make(&ffmpeg, &dir, "ours.mp4", (2.0, sound), H264);
        let ticks = with(&["-video_track_timescale", "60"]);
        let obs = make(&ffmpeg, &dir, "obs.mp4", (2.0, sound), &ticks);
        let late = with(&["-output_ts_offset", "5"]);
        let late = make(&ffmpeg, &dir, "late.mkv", (2.0, sound), &late);
        let mute = make(&ffmpeg, &dir, "mute.mov", (2.0, None), PRORES);
        for clips in [
            vec![ours.clone(), obs.clone()],
            vec![obs.clone(), ours.clone()],
            vec![late, ours, mute, obs],
        ] {
            let output = dir.join("joined.mp4");
            let (copied, result) = join(&ffmpeg, &clips, &output, || {}).await;
            assert!(!copied, "{clips:?}");
            assert_eq!(result, Ok(()), "{clips:?}");
            let joined = probe(&ffmpeg, &output).await.unwrap();
            let whole = 2.0 * clips.len() as f64;
            assert!((joined.duration_secs - whole).abs() < 0.2, "{joined:?}");
        }
    }
}
