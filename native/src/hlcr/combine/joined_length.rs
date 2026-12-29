//! Whether a finished join holds all of its clips.
//!
//! At a clip it can't open, or can't read to its end (a drive that dropped
//! out, a file moved or cut short since it was checked), FFmpeg ends the video
//! there, or leaves a hole of the clip's length in a copied MKV, and still
//! exits 0. `-xerror`, which the renderer's segment join ends on, can't be used
//! here: it also ends the join of ordinary AAC clips, whose last sound packet
//! reaches a few milliseconds into the next clip.
//!
//! So the length is checked instead. When it is short, or FFmpeg printed an
//! error, every clip is read again to find the one that can't be: a length
//! alone also comes out short when a clip holds a longer track that the join
//! doesn't use (a second sound track, subtitles), and that video is whole.

use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::process::Command;

use super::{ClipInfo, cancelled_error, out_time_us, probe};

/// How far short of its clips a whole join may be: `SLACK_SECS`, and
/// `SLACK_PER_CLIP_SECS` more for each clip, whose length FFmpeg prints to
/// 0.01 s. Over about 80 joins of every container, copied and re-encoded, the
/// shortest was 0.003 s a clip short (FFmpeg 6.1).
const SLACK_SECS: f64 = 0.25;
const SLACK_PER_CLIP_SECS: f64 = 0.02;

/// Whether `written_secs` of video hold `clips` clips of `whole_secs` in all.
fn holds(whole_secs: f64, clips: usize, written_secs: f64) -> bool {
    written_secs + SLACK_SECS + SLACK_PER_CLIP_SECS * clips as f64 >= whole_secs
}

/// How long the clip's picture and sound are, by what its file says. An MKV's
/// length counts from 0, not from its first picture as the other containers'
/// do, and a join leaves that wait out.
fn said_secs(clip: &ClipInfo) -> f64 {
    let from_zero = Path::new(&clip.path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mkv"));
    let wait = if from_zero {
        clip.start_secs.max(0.0)
    } else {
        0.0
    };
    (clip.duration_secs - wait).max(0.0)
}

/// An error, naming the clip where it can, unless the `written_secs` of joined
/// video hold all of `clips`. `log` is what FFmpeg printed as it joined them.
/// `checked(done)` is called around each clip that has to be read again.
pub(super) async fn check(
    ffmpeg: &Path,
    clips: &[ClipInfo],
    written_secs: f64,
    log: &str,
    cancel: &AtomicBool,
    mut checked: impl FnMut(usize),
) -> Result<(), String> {
    let said: f64 = clips.iter().map(said_secs).sum();
    if log.is_empty() && holds(said, clips.len(), written_secs) {
        return Ok(());
    }
    let mut whole = 0.0;
    for (i, clip) in clips.iter().enumerate() {
        checked(i);
        let read = tokio::select! {
            read = read_through(ffmpeg, clip) => read,
            () = cancelled(cancel) => return Err(cancelled_error()),
        };
        if read.damaged && (read.secs == 0.0 || !holds(said_secs(clip), 1, read.secs)) {
            return Err(crate::messages::combine_clip_cut_short(
                &clip.path,
                read.secs,
                said_secs(clip),
                log,
            ));
        }
        whole += read.secs;
    }
    checked(clips.len());
    if holds(whole, clips.len(), written_secs) {
        return Ok(());
    }
    Err(crate::messages::combine_came_out_short(
        written_secs,
        whole,
        log,
    ))
}

async fn cancelled(cancel: &AtomicBool) {
    while !cancel.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(16)).await;
    }
}

/// What reading a clip from end to end gave.
struct Read {
    /// The length of the picture and sound a join takes from it.
    secs: f64,
    /// It can't be opened, FFmpeg printed an error as it read it, or its file
    /// is shorter than when the join was planned (a cut AVI gives no error).
    damaged: bool,
}

async fn read_through(ffmpeg: &Path, clip: &ClipInfo) -> Read {
    let gone = Read {
        secs: 0.0,
        damaged: true,
    };
    let path = Path::new(&clip.path);
    let Ok(now) = probe(ffmpeg, path).await else {
        return gone;
    };
    let mut cmd = Command::new(ffmpeg);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(crate::sys::CREATE_NO_WINDOW);
    cmd.kill_on_drop(true)
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-map", "0:v:0", "-map", "0:a:0?", "-c", "copy"])
        .args(["-progress", "pipe:1", "-f", "null", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let what = crate::messages::FFMPEG_CLIP_PROBE;
    let Ok(out) = crate::sys::child_job::output_ending_with_studio(&mut cmd, what).await else {
        return gone;
    };
    let progress = String::from_utf8_lossy(&out.stdout);
    let us = progress.lines().rev().find_map(out_time_us).unwrap_or(0);
    Read {
        secs: us as f64 / 1_000_000.0,
        damaged: !out.stderr.is_empty() || !holds(said_secs(clip), 1, said_secs(&now)),
    }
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
    use super::super::{ClipInfo, CombineProgress, combine, is_cancelled, plan, probe};
    use super::{holds, said_secs};
    use crate::test_support::Scratch;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    const H264: &[&str] = &["-c:v", "libx264", "-pix_fmt", "yuv420p"];
    const PRORES: &[&str] = &["-c:v", "prores_aw", "-pix_fmt", "yuv422p10le"];
    const HUFFYUV: &[&str] = &["-c:v", "huffyuv", "-pix_fmt", "yuv422p"];

    fn clip(path: &str, duration_secs: f64, start_secs: f64) -> ClipInfo {
        ClipInfo {
            path: path.into(),
            duration_secs,
            start_secs,
            ..ClipInfo::default()
        }
    }

    fn holds_every_clip(clips: &[ClipInfo], written_secs: f64) -> bool {
        holds(clips.iter().map(said_secs).sum(), clips.len(), written_secs)
    }

    #[test]
    fn a_join_missing_a_clip_is_short_and_a_rounded_length_is_not() {
        let clips = [2.0, 2.0, 1.0].map(|secs| clip("a.mp4", secs, 0.0));
        assert!(holds_every_clip(&clips, 5.0));
        assert!(holds_every_clip(&clips, 4.95));
        assert!(holds_every_clip(&clips, 5.4));
        // The last, the middle, or all but the first.
        for written in [4.0, 3.0, 2.0] {
            assert!(!holds_every_clip(&clips, written), "{written}");
        }
        // Rounding adds up over many clips.
        let many: Vec<ClipInfo> = (0..100).map(|_| clip("a.mp4", 3.0, 0.0)).collect();
        assert!(holds_every_clip(&many, 299.0));
        assert!(!holds_every_clip(&many, 297.0));
    }

    #[test]
    fn the_wait_before_a_clips_first_picture_is_not_missed() {
        // An MKV's length holds the wait, an MP4's doesn't.
        for late in [clip("a.MKV", 7.0, 5.0), clip("a.mp4", 2.0, 5.0)] {
            let clips = [late, clip("b.mp4", 2.0, -0.021)];
            assert!(holds_every_clip(&clips, 4.0));
            assert!(!holds_every_clip(&clips, 2.0));
        }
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
        cmd.args(encoder).arg(&out);
        crate::test_support::run_in_time(&mut cmd, STEP_LIMIT);
        out
    }

    /// The longest one FFmpeg step of these tests may take: each takes a
    /// second or two. FFmpeg 8.1 has hung in one of them on CI, and past this
    /// the test says which instead of holding the runner for its 30 minutes.
    const STEP_LIMIT: Duration = Duration::from_secs(120);

    /// Joins `clips` into `output` after `meanwhile` has run, as a drive
    /// dropping out between the check and the join would.
    async fn join(
        ffmpeg: &Path,
        clips: &[PathBuf],
        output: &Path,
        meanwhile: impl FnOnce(),
    ) -> (bool, Result<(), String>) {
        let plan = tokio::time::timeout(STEP_LIMIT, plan(ffmpeg, clips))
            .await
            .unwrap_or_else(|_| panic!("FFmpeg hung reading one of {clips:?}"))
            .unwrap();
        meanwhile();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut reached = None;
        let joining = combine(ffmpeg, &plan, output, cancel, |p| reached = Some(p));
        let result = tokio::time::timeout(STEP_LIMIT, joining).await;
        let result = result.unwrap_or_else(|_| {
            panic!("FFmpeg hung joining {clips:?} into {output:?}, last at {reached:?}")
        });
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

    /// Cuts `file` to half its bytes.
    fn halve(file: &Path) {
        let file = std::fs::File::options().write(true).open(file).unwrap();
        file.set_len(file.metadata().unwrap().len() / 2).unwrap();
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
                halve(&half);
            })
            .await;
            assert_eq!(copied, expect_copy);
            let err = result.unwrap_err();
            assert!(err.contains("half.avi"), "{first}: {err}");
            assert!(!err.contains("FFmpeg said"), "{first}: {err}");
            assert!(!output.exists());
        }
    }

    /// An MKV holds the length it should have, so a copied join has a hole
    /// where the cut clip ends and is as long as ever.
    #[tokio::test]
    #[ignore = "needs an FFmpeg with libx264: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
    async fn a_clip_cut_short_in_the_middle_of_an_mkv_join_is_an_error() {
        let ffmpeg = crate::test_support::required_test_ffmpeg();
        let dir = Scratch::new("combine_mkv_hole");
        let clips = ["a.mkv", "cut.mkv", "c.mkv"]
            .map(|name| make(&ffmpeg, &dir, name, (4.0, Some(4.0)), H264));
        halve(&clips[1]);
        let output = dir.join("joined.mkv");
        let (copied, result) = join(&ffmpeg, &clips, &output, || {}).await;
        assert!(copied);
        let err = result.unwrap_err();
        assert!(err.contains("cut.mkv"), "{err}");
        assert!(!output.exists());
        assert!(!dir.join("joined.partial.mkv").exists());
    }

    /// A second sound track or subtitles past the end of the picture: the file
    /// says their length, and the join takes neither.
    #[tokio::test]
    #[ignore = "needs an FFmpeg with libx264: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
    async fn a_clip_with_a_longer_track_nobody_joins_is_saved() {
        let ffmpeg = crate::test_support::required_test_ffmpeg();
        let dir = Scratch::new("combine_longer_track");
        let with = |more: &[&'static str]| [more, H264].concat();
        let tracks = ["-map", "0", "-map", "1", "-map", "2"];
        let voice = with(&[&["-f", "lavfi", "-i", "sine=duration=3"], &tracks[..]].concat());
        let text = "data:text/plain,1\n00:00:00,100 --> 00:00:05,000\nhi\n";
        let text = with(&[&["-f", "srt", "-i", text], &tracks[..]].concat());
        // A longer first track, and more channels in the one after it.
        let wide = ["-map", "0", "-map", "2", "-map", "1", "-ac:a:1", "6"];
        let wide = with(&[&["-f", "lavfi", "-i", "sine=duration=4"], &wide[..]].concat());
        let sound = Some(2.0);
        let c = make(&ffmpeg, &dir, "c.mp4", (2.0, sound), &wide);
        let d = make(&ffmpeg, &dir, "d.mp4", (2.0, sound), &wide);
        let a = make(&ffmpeg, &dir, "a.mp4", (2.0, sound), &voice);
        let b = make(&ffmpeg, &dir, "b.mp4", (2.0, sound), &voice);
        let subbed = make(&ffmpeg, &dir, "subbed.mkv", (2.0, sound), &text);
        let plain = make(&ffmpeg, &dir, "plain.mov", (2.0, sound), H264);
        for (clips, expect_copy) in [
            (vec![a.clone(), b.clone()], true),
            (vec![c, d], true),
            (vec![plain.clone(), a.clone()], false),
            (vec![plain.clone(), a, plain.clone()], false),
            (vec![plain, subbed], false),
        ] {
            let output = dir.join("joined.mp4");
            let (copied, result) = join(&ffmpeg, &clips, &output, || {}).await;
            assert_eq!(copied, expect_copy, "{clips:?}");
            assert_eq!(result, Ok(()), "{clips:?}");
        }
    }

    /// Reading long clips again takes a while, and Cancel still works then.
    #[tokio::test]
    #[ignore = "needs an FFmpeg with libx264: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
    async fn cancel_works_while_the_clips_are_read_again() {
        let ffmpeg = crate::test_support::required_test_ffmpeg();
        let dir = Scratch::new("combine_cancel_check");
        let clips =
            ["a.mkv", "b.mkv"].map(|name| make(&ffmpeg, &dir, name, (2.0, Some(2.0)), H264));
        let output = dir.join("joined.mkv");
        let plan = plan(&ffmpeg, &clips).await.unwrap();
        halve(&clips[0]);
        let cancel = Arc::new(AtomicBool::new(false));
        let result = combine(&ffmpeg, &plan, &output, Arc::clone(&cancel), |p| {
            if matches!(p, CombineProgress::Checking { .. }) {
                cancel.store(true, Ordering::Relaxed);
            }
        })
        .await;
        assert!(is_cancelled(&result.unwrap_err()));
        assert!(!output.exists());
        assert!(!dir.join("joined.partial.mkv").exists());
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
