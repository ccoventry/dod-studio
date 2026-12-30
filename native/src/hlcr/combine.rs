//! Joining rendered clips into one video (#107).
//!
//! When every clip has the same video codec, size, frame rate and pixel
//! format, and the same audio, they are joined without re-encoding (FFmpeg's
//! concat demuxer with `-c copy`): seconds, and no quality lost. Otherwise
//! every clip is scaled and padded to the first one's size (made even, for
//! H.264) and frame rate and the whole video is re-encoded to H.264 and AAC;
//! a clip with no sound gets silence for its length.

mod ffmpeg_pass;
mod joined_length;

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde::Serialize;
use tokio::process::Command;

pub use self::clip_colours::ClipColours;
use self::ffmpeg_pass::{Ffmpeg, Pass};
use super::ffmpeg_stall::StallLimit;
use super::renderer::colour_matrix::AVI_MARK;
use super::{clip_id, kill_times};

mod clip_colours;

/// What `ffmpeg -i` says about one clip.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct ClipInfo {
    pub path: String,
    pub duration_secs: f64,
    /// The first timestamp in the file: 0 for nearly every clip.
    pub start_secs: f64,
    pub video_codec: String,
    /// The codec tag FFmpeg prints beside the codec ("apch" for ProRes HQ,
    /// "apcn" for 422, "apcs" for LT), when it prints one.
    pub video_tag: Option<String>,
    pub pix_fmt: String,
    /// What its numbers are in: BT.709 for a render since #2128, unless
    /// "Colours" says otherwise.
    pub colours: ClipColours,
    /// Whether an AVI's raw RGB picture is stored bottom row first, as
    /// Uncompressed RGB renders are since #2068; false for any other clip.
    pub bottom_up: bool,
    pub width: u32,
    pub height: u32,
    /// As FFmpeg prints it ("60", "29.97").
    pub fps: String,
    pub audio_codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub channels: Option<String>,
    /// What the video's timestamps count in, as FFmpeg prints it ("15360",
    /// "30k"): 1/15360 s in FFmpeg's own 60 fps MP4, 1/60 s in OBS's.
    pub time_base: String,
}

/// How a set of clips would be joined.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CombinePlan {
    pub clips: Vec<ClipInfo>,
    /// True when the clips can be joined without re-encoding.
    pub stream_copy: bool,
    pub total_secs: f64,
}

/// Reads one clip's streams from `ffmpeg -i <clip>`'s report, which reads
/// only the start of it and takes a moment. An error, naming the clip, when
/// FFmpeg hasn't answered in the time a run may stand still.
pub async fn probe(ffmpeg: &Path, clip: &Path) -> Result<ClipInfo, String> {
    probe_within(ffmpeg, clip, StallLimit::default().0).await
}

/// [`probe`] with its limit.
async fn probe_within(
    ffmpeg: &Path,
    clip: &Path,
    limit: std::time::Duration,
) -> Result<ClipInfo, String> {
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
    let report = String::from_utf8_lossy(&out.stderr);
    let info = parse_report(&clip.to_string_lossy(), &report)
        .ok_or_else(|| crate::messages::combine_unreadable_clip(&clip.to_string_lossy()))?;
    Ok(ClipInfo {
        bottom_up: info.pix_fmt == "bgr24" && is_bottom_up(clip),
        ..info
    })
}

/// Whether `clip` is an AVI whose header says bottom row first. FFmpeg's
/// report doesn't.
fn is_bottom_up(clip: &Path) -> bool {
    super::scanner::avi_stored_height(clip).is_some_and(|height| height > 0)
}

/// Picks the first video and first audio stream out of an `ffmpeg -i` report.
pub fn parse_report(path: &str, report: &str) -> Option<ClipInfo> {
    let mut info = ClipInfo {
        path: path.to_string(),
        ..ClipInfo::default()
    };
    let mut have_video = false;
    for line in report.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("Duration: ") {
            let mut fields = rest.split(',');
            info.duration_secs = parse_clock(fields.next().unwrap_or(""))?;
            info.start_secs = fields
                .find_map(|f| f.trim().strip_prefix("start: ")?.parse().ok())
                .unwrap_or(0.0);
        } else if let Some(at) = line.find(": Video: ").filter(|_| !have_video) {
            let fields: Vec<&str> = split_fields(&line[at + 9..]);
            info.video_codec = first_word(fields.first()?);
            info.video_tag = codec_tag(fields.first()?);
            let format = fields.get(1).copied().unwrap_or("");
            info.pix_fmt = first_word(format).trim_end_matches('(').to_string();
            info.colours = ClipColours::read(&info.video_codec, format, report);
            let (w, h) = fields.iter().find_map(|f| size_of(f))?;
            info.width = w;
            info.height = h;
            info.fps = fields
                .iter()
                .find_map(|f| f.trim().strip_suffix(" fps"))
                .unwrap_or("")
                .trim()
                .to_string();
            info.time_base = fields
                .iter()
                .find_map(|f| f.trim().split_once(" tbn"))
                .map_or(String::new(), |(base, _)| base.to_string());
            have_video = true;
        } else if let Some(at) = line
            .find(": Audio: ")
            .filter(|_| info.audio_codec.is_none())
        {
            let fields: Vec<&str> = split_fields(&line[at + 9..]);
            info.audio_codec = Some(first_word(fields.first()?));
            info.sample_rate = fields
                .iter()
                .find_map(|f| f.trim().strip_suffix(" Hz"))
                .and_then(|r| r.trim().parse().ok());
            info.channels = fields
                .iter()
                .position(|f| f.trim().ends_with(" Hz"))
                .and_then(|i| fields.get(i + 1))
                .map(|c| c.trim().to_string());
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

fn first_word(field: &str) -> String {
    field
        .trim()
        .split(|c: char| c.is_whitespace() || c == '(')
        .next()
        .unwrap_or("")
        .to_string()
}

/// "apch" out of `prores (HQ) (apch / 0x68637061)`.
fn codec_tag(field: &str) -> Option<String> {
    let (before, _) = field.split_once(" / 0x")?;
    Some(before.rsplit('(').next()?.trim().to_string())
}

fn size_of(field: &str) -> Option<(u32, u32)> {
    let word = field.split_whitespace().next()?;
    let (w, h) = word.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

/// "00:01:05.25" in seconds.
fn parse_clock(text: &str) -> Option<f64> {
    let mut secs = 0.0;
    for part in text.trim().split(':') {
        secs = secs * 60.0 + part.parse::<f64>().ok()?;
    }
    Some(secs)
}

/// Whether `clips` can be joined without re-encoding: same container,
/// video codec and tag, size, frame rate, time base and pixel format, the same
/// audio (or none on all of them). The tag keeps ProRes HQ and 422 clips,
/// which share a codec and pixel format, out of one copied stream that the
/// file would label with only the first clip's profile. Clips that say BT.709
/// and ones that don't are kept apart too, or the first one's colours would be
/// claimed for all of them, and raw RGB clips stored top row first and bottom
/// row first: the file has one height, so one of them would play upside down.
pub fn can_stream_copy(clips: &[ClipInfo]) -> bool {
    let Some(first) = clips.first() else {
        return false;
    };
    let ext = |c: &ClipInfo| {
        Path::new(&c.path)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
    };
    clips.iter().all(|c| {
        ext(c) == ext(first)
            && c.video_codec == first.video_codec
            && c.video_tag == first.video_tag
            && (c.width, c.height) == (first.width, first.height)
            && c.fps == first.fps
            && c.pix_fmt == first.pix_fmt
            && c.colours.copies_with(&first.colours)
            && c.bottom_up == first.bottom_up
            && c.audio_codec == first.audio_codec
            && c.sample_rate == first.sample_rate
            && c.channels == first.channels
            // A copy reads every clip's timestamps in the first one's time base:
            // clips of two of them came out minutes long, or racing.
            && c.time_base == first.time_base
    })
}

/// Probes every clip and says how they would be joined.
pub async fn plan(ffmpeg: &Path, clips: &[PathBuf]) -> Result<CombinePlan, String> {
    plan_with_progress(ffmpeg, clips, &AtomicBool::new(false), |_, _| {}).await
}

/// `plan`, calling `checked(done, total)` before the first clip is read and
/// after each one, so the window can say "Checking the clips (3 of 8)" (#955).
/// One call per clip: each is an FFmpeg run, far longer than 33 ms. `cancel`
/// ends it with [`cancelled_error`].
pub async fn plan_with_progress(
    ffmpeg: &Path,
    clips: &[PathBuf],
    cancel: &AtomicBool,
    mut checked: impl FnMut(usize, usize),
) -> Result<CombinePlan, String> {
    let ffmpeg = Ffmpeg {
        path: ffmpeg,
        cancel,
        limit: StallLimit::default(),
    };
    let mut infos = Vec::with_capacity(clips.len());
    checked(0, clips.len());
    for clip in clips {
        infos.push(ffmpeg.probe(clip).await?);
        checked(infos.len(), clips.len());
    }
    Ok(CombinePlan {
        stream_copy: can_stream_copy(&infos),
        total_secs: infos.iter().map(|c| c.duration_secs).sum(),
        clips: infos,
    })
}

/// One `combine_progress` event: the clips being re-read, then FFmpeg
/// joining them (`fraction` of the total length written, 0..1), then the clips
/// again when the video may lack one.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum CombineProgress {
    Checking { done: usize, total: usize },
    Joining { fraction: f64 },
}

/// Whether `err` is what `combine` returns when it was cancelled.
pub fn is_cancelled(err: &str) -> bool {
    err == crate::messages::COMBINE_CANCELLED
}

/// The error `combine` returns when it was cancelled.
pub fn cancelled_error() -> String {
    crate::messages::COMBINE_CANCELLED.to_string()
}

/// The concat demuxer's list file. Forward slashes, single quotes escaped
/// the way FFmpeg's tokenizer reads them.
pub fn concat_list(clips: &[ClipInfo]) -> String {
    clips
        .iter()
        .map(|c| {
            format!(
                "file '{}'\n",
                c.path.replace('\\', "/").replace('\'', "'\\''")
            )
        })
        .collect()
}

/// The arguments for a join, without the leading FFmpeg path. `list` is
/// where `concat_list` was written (stream copy only).
pub fn combine_args(plan: &CombinePlan, list: &Path, output: &Path) -> Vec<String> {
    let mut args: Vec<String> = vec!["-y".into(), "-hide_banner".into()];
    if plan.stream_copy {
        args.extend(["-f", "concat", "-safe", "0", "-i"].map(String::from));
        args.push(list.to_string_lossy().into_owned());
        // The first picture and sound, which the plan compares: FFmpeg itself
        // would pick the sound track with the most channels.
        args.extend(["-map", "0:v:0", "-map", "0:a:0?", "-c", "copy"].map(String::from));
        let avi = output
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("avi"));
        if avi && plan.clips.iter().all(|c| c.colours == ClipColours::Bt709) {
            args.extend(["-metadata".to_string(), format!("comment={AVI_MARK}")]);
        }
    } else {
        let first = &plan.clips[0];
        let fps = if first.fps.is_empty() {
            "60"
        } else {
            first.fps.as_str()
        };
        let colours = clip_colours::steps(plan.clips.iter().map(|clip| &clip.colours));
        // H.264 takes no odd size, and a take may have been captured at one.
        let (w, h) = (first.width & !1, first.height & !1);
        let mut filter = String::new();
        for (i, (clip, (from, to))) in plan.clips.iter().zip(&colours).enumerate() {
            args.push("-i".into());
            args.push(clip.path.clone());
            filter.push_str(&format!(
                "[{i}:v]{from}scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps={fps},{to}format=yuv420p[v{i}];",
            ));
            if clip.audio_codec.is_some() {
                filter.push_str(&format!(
                    "[{i}:a]aresample=48000,aformat=channel_layouts=stereo[a{i}];"
                ));
            } else {
                filter.push_str(&format!(
                    "anullsrc=r=48000:cl=stereo,atrim=duration={:.3}[a{i}];",
                    clip.duration_secs
                ));
            }
        }
        for i in 0..plan.clips.len() {
            filter.push_str(&format!("[v{i}][a{i}]"));
        }
        filter.push_str(&format!("concat=n={}:v=1:a=1[v][a]", plan.clips.len()));
        args.extend(["-filter_complex".to_string(), filter]);
        args.extend(
            [
                "-map", "[v]", "-map", "[a]", "-c:v", "libx264", "-preset", "medium", "-crf", "18",
                "-c:a", "aac", "-b:a", "320k",
            ]
            .map(String::from),
        );
        // FFmpeg copies the first clip's tags, and an MKV keeps Studio's: a
        // video of several clips has neither one clip's ID nor its kill times.
        for key in [clip_id::METADATA_KEY, kill_times::METADATA_KEY] {
            args.extend(["-metadata".to_string(), format!("{key}=")]);
        }
    }
    args.extend(["-progress", "pipe:1", "-loglevel", "error"].map(String::from));
    args.push(output.to_string_lossy().into_owned());
    args
}

/// The concat list file of one combine, removed when the combine returns by
/// any path (a failed FFmpeg start included): it holds the user's clip paths,
/// and each combine's name is its own, so a leftover is never overwritten.
struct ListFile(PathBuf);

impl Drop for ListFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The microseconds in one of FFmpeg's `-progress` lines, `out_time_us=<n>`.
fn out_time_us(line: &str) -> Option<u64> {
    line.strip_prefix("out_time_us=")?.trim().parse().ok()
}

/// Joins `plan`'s clips into `output`. `progress` gets the fraction joined, as
/// often as FFmpeg reports it (twice a second), and each clip that is read
/// again when the video may lack one (`joined_length`); `cancel` stops FFmpeg
/// and removes the half-written file. A file already at `output` is replaced
/// only once the join has finished and holds every clip. A join that stands
/// still is ended and run once more.
pub async fn combine(
    ffmpeg: &Path,
    plan: &CombinePlan,
    output: &Path,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(CombineProgress),
) -> Result<(), String> {
    let ffmpeg = Ffmpeg {
        path: ffmpeg,
        cancel: &cancel,
        limit: StallLimit::default(),
    };
    combine_with(ffmpeg, plan, output, progress).await
}

/// [`combine`] with its FFmpeg, its Cancel and how long it may stand still.
async fn combine_with(
    ffmpeg: Ffmpeg<'_>,
    plan: &CombinePlan,
    output: &Path,
    mut progress: impl FnMut(CombineProgress),
) -> Result<(), String> {
    if plan.clips.len() < 2 {
        return Err(crate::messages::COMBINE_NEEDS_TWO.to_string());
    }
    if plan.clips.iter().any(|c| Path::new(&c.path) == output) {
        return Err(crate::messages::COMBINE_OUTPUT_IS_INPUT.to_string());
    }
    // Written under its unfinished name, and listed, until it is finished
    // (#1496): a combine that Studio's way out stops leaves nothing under
    // `output`, and a file already there stays as it was until the rename.
    let in_flight = crate::hlcr::renderer::partial_output::in_flight();
    let held = in_flight
        .hold_combine(output.to_path_buf())
        .ok_or_else(|| crate::messages::COMBINE_NAME_BEING_WRITTEN.to_string())?;
    // One list file per combine, not per process: two combines at once
    // (the tests run them in parallel) would otherwise read each other's.
    static NEXT_LIST: AtomicU64 = AtomicU64::new(0);
    let list_file = ListFile(std::env::temp_dir().join(format!(
        "dodstudio_combine_{}_{}.txt",
        std::process::id(),
        NEXT_LIST.fetch_add(1, Ordering::Relaxed)
    )));
    #[cfg(test)]
    tests::LAST_LIST.with(|last| *last.borrow_mut() = Some(list_file.0.clone()));
    let list = list_file.0.as_path();
    if plan.stream_copy {
        std::fs::write(list, concat_list(&plan.clips))
            .map_err(|e| crate::messages::labeled(list.display(), e))?;
    }
    let whole = join_whole(ffmpeg, plan, list, &held.partial, &mut progress).await;
    if let Err(e) = whole {
        let _ = std::fs::remove_file(&held.partial);
        return Err(e);
    }
    in_flight
        .finish_replacing(&held)
        .map_err(|e| crate::messages::combine_rename_failed(held.partial.display(), e))?;
    progress(CombineProgress::Joining { fraction: 1.0 });
    Ok(())
}

/// Joins `plan`'s clips into `partial` and checks that it holds them all. An
/// error leaves whatever is in `partial` for the caller to remove.
async fn join_whole(
    ffmpeg: Ffmpeg<'_>,
    plan: &CombinePlan,
    list: &Path,
    partial: &Path,
    progress: &mut impl FnMut(CombineProgress),
) -> Result<(), String> {
    let pass = Pass {
        args: &combine_args(plan, list, partial),
        who: crate::messages::ffmpeg_stall::COMBINE.to_string(),
        what: crate::messages::FFMPEG_COMBINE,
        output: Some(partial.to_path_buf()),
    };
    let total_us = (plan.total_secs * 1_000_000.0).max(1.0);
    progress(CombineProgress::Joining { fraction: 0.0 });
    let joined = ffmpeg
        .run(pass, |us| {
            let fraction = (us as f64 / total_us).min(1.0);
            progress(CombineProgress::Joining { fraction });
        })
        .await?;
    if !joined.status.success() {
        return Err(crate::messages::combine_failed(&joined.log));
    }
    let written_secs = joined_length::written_secs(ffmpeg, partial, joined.reported_secs).await?;
    joined_length::check(ffmpeg, &plan.clips, written_secs, &joined.log, |done| {
        progress(CombineProgress::Checking {
            done,
            total: plan.clips.len(),
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{FFMPEG_TEST_LIMIT, ends_in_time, output_in_time, run_in_time};

    thread_local! {
        /// The list file the last `combine` on this thread named.
        pub(super) static LAST_LIST: std::cell::RefCell<Option<PathBuf>> =
            const { std::cell::RefCell::new(None) };
    }

    #[tokio::test]
    async fn a_combine_that_cannot_start_ffmpeg_leaves_no_list_file() {
        let a = parse_report("a.mp4", H264).unwrap();
        let plan = CombinePlan {
            stream_copy: true,
            total_secs: 10.06,
            clips: vec![a.clone(), a],
        };
        let dir = crate::test_support::Scratch::new("combine_no_ffmpeg");
        let output = dir.join("out.mp4");
        let result = combine(
            Path::new("Z:/no/such/ffmpeg.exe"),
            &plan,
            &output,
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .await;
        assert!(result.is_err());
        let list = LAST_LIST
            .with(|last| last.borrow().clone())
            .expect("a list was named");
        assert!(!list.exists(), "{} was left behind", list.display());
    }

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
    fn progress_events_name_their_step() {
        let checking =
            serde_json::to_value(CombineProgress::Checking { done: 3, total: 8 }).unwrap();
        assert_eq!(
            checking,
            serde_json::json!({ "step": "checking", "done": 3, "total": 8 })
        );
        let joining = serde_json::to_value(CombineProgress::Joining { fraction: 0.5 }).unwrap();
        assert_eq!(
            joining,
            serde_json::json!({ "step": "joining", "fraction": 0.5 })
        );
    }

    #[tokio::test]
    async fn checking_counts_from_zero_and_stops_at_a_bad_clip() {
        // No FFmpeg at this path: the first clip fails, after the 0-of-N call.
        let mut seen = Vec::new();
        let result = plan_with_progress(
            Path::new("Z:/no/such/ffmpeg.exe"),
            &[PathBuf::from("a.mp4"), PathBuf::from("b.mp4")],
            &AtomicBool::new(false),
            |done, total| seen.push((done, total)),
        )
        .await;
        assert!(result.is_err());
        assert_eq!(seen, vec![(0, 2)]);
    }

    #[test]
    fn reads_an_ffmpeg_report() {
        let a = parse_report("a.mp4", H264).unwrap();
        assert_eq!(
            a,
            ClipInfo {
                path: "a.mp4".into(),
                duration_secs: 5.03,
                start_secs: 0.0,
                video_codec: "h264".into(),
                video_tag: Some("avc1".into()),
                pix_fmt: "yuv420p".into(),
                colours: ClipColours::Bt709,
                bottom_up: false,
                width: 1920,
                height: 1080,
                fps: "60".into(),
                audio_codec: Some("aac".into()),
                sample_rate: Some(48000),
                channels: Some("stereo".into()),
                time_base: "15360".into(),
            }
        );
        let b = parse_report("b.mov", PRORES_SILENT).unwrap();
        assert_eq!(
            (b.video_codec.as_str(), b.pix_fmt.as_str()),
            ("prores", "yuv422p10le")
        );
        assert_eq!(b.video_tag.as_deref(), Some("apch"));
        assert_eq!((b.width, b.height, b.fps.as_str()), (1280, 720, "29.97"));
        assert_eq!(b.duration_secs, 62.5);
        assert_eq!(b.audio_codec, None);
        assert_eq!(parse_report("x.txt", "x.txt: Invalid data found"), None);
    }

    #[test]
    fn copies_only_when_everything_matches() {
        let a = parse_report("C:/r/a.mp4", H264).unwrap();
        let a2 = ClipInfo {
            path: "C:/r/b.mp4".into(),
            ..a.clone()
        };
        assert!(can_stream_copy(&[a.clone(), a2.clone()]));
        let other_fps = ClipInfo {
            fps: "30".into(),
            ..a2.clone()
        };
        assert!(!can_stream_copy(&[a.clone(), other_fps]));
        let other_box = ClipInfo {
            path: "C:/r/b.mov".into(),
            ..a2
        };
        assert!(!can_stream_copy(&[a.clone(), other_box]));
        // A clip rendered before the switch to BT.709 and one after (#2128).
        let old_colours = ClipInfo {
            colours: ClipColours::FfmpegDefault,
            ..a.clone()
        };
        assert!(!can_stream_copy(&[a.clone(), old_colours.clone()]));
        assert!(can_stream_copy(&[old_colours.clone(), old_colours]));
        // An Uncompressed RGB clip from before #2068 and one from after.
        let bottom_up = ClipInfo {
            bottom_up: true,
            ..a.clone()
        };
        assert!(!can_stream_copy(&[a.clone(), bottom_up.clone()]));
        assert!(can_stream_copy(&[bottom_up.clone(), bottom_up]));
        let b = parse_report("b.mov", PRORES_SILENT).unwrap();
        assert!(!can_stream_copy(&[a, b.clone()]));
        assert!(!can_stream_copy(&[]));
        // ProRes HQ and 422: same codec and pixel format, different profile.
        let standard = parse_report(
            "c.mov",
            &PRORES_SILENT.replace(
                "prores (HQ) (apch / 0x68637061)",
                "prores (Standard) (apcn / 0x6E637061)",
            ),
        )
        .unwrap();
        assert_eq!(standard.video_tag.as_deref(), Some("apcn"));
        assert!(!can_stream_copy(&[b.clone(), standard]));
        let b2 = ClipInfo {
            path: "d.mov".into(),
            ..b.clone()
        };
        assert!(can_stream_copy(&[b, b2]));
    }

    #[test]
    fn the_list_file_quotes_paths_ffmpeg_style() {
        let clip = ClipInfo {
            path: r"C:\clips\it's here.mp4".into(),
            ..ClipInfo::default()
        };
        assert_eq!(concat_list(&[clip]), "file 'C:/clips/it'\\''s here.mp4'\n");
    }

    /// The two clips read the same but for the time base: OBS's MP4 counts in
    /// frames, FFmpeg's in 1/15360 s, and a copy reads one with the other's.
    #[test]
    fn clips_with_different_time_bases_are_re_encoded() {
        let ours = parse_report("C:/r/a.mp4", H264).unwrap();
        let obs = parse_report("C:/r/b.mp4", &H264.replace("15360 tbn", "60 tbn")).unwrap();
        assert!(!can_stream_copy(&[ours, obs.clone()]));
        assert!(can_stream_copy(&[obs.clone(), obs]));
    }

    #[test]
    fn a_re_encode_fits_every_clip_to_the_first_and_fills_silence() {
        let a = parse_report("a.mp4", H264).unwrap();
        let b = parse_report("b.mov", PRORES_SILENT).unwrap();
        let plan = CombinePlan {
            stream_copy: false,
            total_secs: 67.53,
            clips: vec![a, b],
        };
        let args = combine_args(&plan, Path::new("list.txt"), Path::new("out.mp4"));
        let filter = &args[args.iter().position(|a| a == "-filter_complex").unwrap() + 1];
        assert!(
            filter.contains(
                "[1:v]setparams=colorspace=bt709,scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080"
            )
        );
        assert!(filter.contains("fps=60"));
        assert!(filter.contains("anullsrc=r=48000:cl=stereo,atrim=duration=62.500[a1]"));
        assert!(filter.ends_with("[v0][a0][v1][a1]concat=n=2:v=1:a=1[v][a]"));
        assert!(!args.contains(&"list.txt".to_string()));
        // Neither the first clip's ID nor its kill times.
        let line = args.join(" ");
        assert!(line.contains("-metadata dodstudio_clip= -metadata dodstudio_kills= "));
    }

    /// libx264 refuses an odd size, and a take may have been captured at one.
    #[test]
    fn a_re_encode_of_an_odd_sized_first_clip_comes_out_even() {
        let odd = parse_report("a.mp4", &H264.replace("1920x1080", "853x481")).unwrap();
        let plan = CombinePlan {
            stream_copy: false,
            total_secs: 10.06,
            clips: vec![odd.clone(), odd],
        };
        let args = combine_args(&plan, Path::new("list.txt"), Path::new("out.mp4"));
        let filter = &args[args.iter().position(|a| a == "-filter_complex").unwrap() + 1];
        assert!(filter.contains("scale=852:480:"), "{filter}");
        assert!(filter.contains("pad=852:480:"), "{filter}");
    }

    /// Joins two short generated clips for real, both ways. Needs an FFmpeg:
    /// `DODSTUDIO_TEST_FFMPEG=<path to ffmpeg.exe>`, else ffmpeg on PATH.
    #[tokio::test]
    #[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
    async fn joins_real_clips() {
        let ffmpeg = crate::test_support::required_test_ffmpeg();
        let dir = crate::test_support::Scratch::new("combine_real");
        let make = |name: &str, size: &str, rate: &str| {
            let out = dir.join(name);
            let mut cmd = std::process::Command::new(&ffmpeg);
            cmd.args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
                .arg(format!("testsrc=duration=1:size={size}:rate={rate}"))
                .args([
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=duration=1",
                    "-shortest",
                    "-pix_fmt",
                    "yuv420p",
                ])
                .arg(&out);
            run_in_time(&mut cmd, FFMPEG_TEST_LIMIT);
            out
        };
        let a = make("a.mp4", "320x240", "30");
        let b = make("b.mp4", "320x240", "30");
        let c = make("c.mp4", "160x120", "25");

        let same = ends_in_time(plan(&ffmpeg, &[a.clone(), b])).await.unwrap();
        assert!(same.stream_copy);
        let out = dir.join("copy.mp4");
        ends_in_time(combine(
            &ffmpeg,
            &same,
            &out,
            Arc::new(AtomicBool::new(false)),
            |_| {},
        ))
        .await
        .unwrap();
        let joined = ends_in_time(probe(&ffmpeg, &out)).await.unwrap();
        assert!(
            (joined.duration_secs - 2.0).abs() < 0.2,
            "{}",
            joined.duration_secs
        );

        let mixed = ends_in_time(plan(&ffmpeg, &[a, c])).await.unwrap();
        assert!(!mixed.stream_copy);
        let out = dir.join("encode.mp4");
        let mut last = None;
        ends_in_time(combine(
            &ffmpeg,
            &mixed,
            &out,
            Arc::new(AtomicBool::new(false)),
            |p| last = Some(p),
        ))
        .await
        .unwrap();
        assert_eq!(last, Some(CombineProgress::Joining { fraction: 1.0 }));
        let joined = ends_in_time(probe(&ffmpeg, &out)).await.unwrap();
        assert_eq!((joined.width, joined.height), (320, 240));
        assert!(
            (joined.duration_secs - 2.0).abs() < 0.2,
            "{}",
            joined.duration_secs
        );
    }

    /// Red clips of every kind of colours (#2128) come out the same red,
    /// whichever is first, and the video says BT.709. Two that match are
    /// copied, and an AVI still says what it is.
    #[tokio::test]
    #[ignore = "needs an FFmpeg with libx264: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
    async fn joins_old_and_bt709_clips_in_the_same_colours() {
        use crate::hlcr::renderer::colour_matrix::BT709;
        let ffmpeg = crate::test_support::required_test_ffmpeg();
        let dir = crate::test_support::Scratch::new("combine_colours");
        let make = |name: &str, filter: &str, encoder: &[&str]| {
            let out = dir.join(name);
            let mut cmd = std::process::Command::new(&ffmpeg);
            cmd.args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
                .arg("color=0xff0000:duration=1:size=256x144:rate=10,format=gbrp")
                .args(["-f", "lavfi", "-i", "sine=duration=1", "-shortest"])
                .args(["-vf", filter])
                .args(encoder)
                .arg(&out);
            run_in_time(&mut cmd, FFMPEG_TEST_LIMIT);
            out
        };
        let prores = ["-c:v", "prores_aw", "-pix_fmt", "yuv422p10le"];
        let dnxhr = ["-c:v", "dnxhd", "-profile:v", "dnxhr_hq"];
        let dnxhr = [&dnxhr[..], &["-pix_fmt", "yuv422p"]].concat();
        let huff = ["-c:v", "huffyuv", "-pix_fmt", "yuv422p"];
        let mark = format!("comment={AVI_MARK}");
        let huff_new = [&huff[..], &["-metadata", &mark]].concat();
        let old_prores = make("old.mov", "null", &prores);
        let new_prores = make("new.mov", BT709, &prores);
        let old_dnxhr = make("old_dnxhr.mov", "null", &dnxhr);
        let new_dnxhr = make("new_dnxhr.mov", BT709, &dnxhr);
        let old_huff = make("old.avi", "null", &huff);
        let new_huff = make("new.avi", BT709, &huff_new);
        // Another program's file, which says neither its colours nor FFmpeg.
        let silent = [&huff[..], &["-fflags", "+bitexact"]].concat();
        let other = make("other.avi", BT709, &silent);
        // A Custom render, which is always an MKV.
        let x264 = ["-c:v", "libx264", "-pix_fmt", "yuv420p"];
        let old_mkv = make("old.mkv", "null", &x264);
        let rgb = make(
            "rgb.avi",
            "null",
            &["-c:v", "rawvideo", "-pix_fmt", "bgr24"],
        );

        for (one, two, copied) in [
            (&old_prores, &new_prores, false),
            (&old_dnxhr, &new_dnxhr, false),
            (&old_dnxhr, &new_prores, false),
            (&old_huff, &new_huff, false),
            (&new_huff, &new_prores, false),
            (&other, &new_prores, false),
            (&old_mkv, &new_prores, false),
            (&old_huff, &rgb, false),
            (&new_huff, &new_huff, true),
        ] {
            for clips in [[one.clone(), two.clone()], [two.clone(), one.clone()]] {
                let names = format!("{} and {}", clips[0].display(), clips[1].display());
                let plan = ends_in_time(plan(&ffmpeg, &clips)).await.unwrap();
                assert_eq!(plan.stream_copy, copied, "{names}");
                let out = dir.join(if copied { "joined.avi" } else { "joined.mp4" });
                let cancel = Arc::new(AtomicBool::new(false));
                ends_in_time(combine(&ffmpeg, &plan, &out, cancel, |_| {}))
                    .await
                    .unwrap();
                let joined = ends_in_time(probe(&ffmpeg, &out)).await.unwrap();
                assert_eq!(joined.colours, ClipColours::Bt709, "{names}");
                let mut cmd = std::process::Command::new(&ffmpeg);
                cmd.args(["-loglevel", "error", "-i"])
                    .arg(&out)
                    .args(["-map", "0:v", "-vf", "extractplanes=y", "-f", "rawvideo"])
                    .arg("-");
                let brightness = output_in_time(&mut cmd, FFMPEG_TEST_LIMIT);
                let frames: Vec<&[u8]> = brightness.stdout.chunks(256 * 144).collect();
                assert!(frames.len() >= 19, "{names}: {} frames", frames.len());
                // Red is 63 in BT.709 and 81 in BT.601.
                for frame in frames {
                    assert!(frame[0].abs_diff(63) <= 2, "{names}: {}", frame[0]);
                }
            }
        }
    }

    /// Uncompressed RGB clips from before #2068 (top row first) and since: two
    /// new ones join by copy, and an old and a new one re-encode, since one
    /// height can't be right for both. Either way every frame is the right
    /// way up.
    #[tokio::test]
    #[ignore = "needs an FFmpeg with libx264: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
    async fn joins_raw_rgb_clips_the_right_way_up() {
        let ffmpeg = crate::test_support::required_test_ffmpeg();
        let dir = crate::test_support::Scratch::new("combine_raw_rgb");
        let run = |filter: &str, more: &[&str], out: &Path| {
            let mut cmd = std::process::Command::new(&ffmpeg);
            cmd.args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
                .arg("color=white:duration=1:size=64x48:rate=10")
                .args(["-f", "lavfi", "-i", "sine=duration=1", "-shortest"])
                .args(["-vf", filter, "-c:v", "rawvideo", "-pix_fmt", "bgr24"])
                .args(more)
                .arg(out);
            run_in_time(&mut cmd, FFMPEG_TEST_LIMIT);
        };
        // White over black.
        let picture = "drawbox=y=24:h=24:color=black:t=fill";
        let old = dir.join("old.avi");
        run(picture, &[], &old);
        let new = dir.join("new.avi");
        run(
            &format!("{picture},vflip"),
            &["-flipped_raw_rgb", "1"],
            &new,
        );

        for (clips, copied, name) in [
            ([new.clone(), new.clone()], true, "copied.avi"),
            ([old, new], false, "encoded.mp4"),
        ] {
            let plan = ends_in_time(plan(&ffmpeg, &clips)).await.unwrap();
            assert_eq!(plan.stream_copy, copied, "{name}");
            let out = dir.join(name);
            let cancel = Arc::new(AtomicBool::new(false));
            ends_in_time(combine(&ffmpeg, &plan, &out, cancel, |_| {}))
                .await
                .unwrap();
            let expected = if copied {
                ClipColours::Rgb
            } else {
                ClipColours::Bt709
            };
            let joined = ends_in_time(probe(&ffmpeg, &out)).await.unwrap();
            assert_eq!(joined.colours, expected, "{name}");
            let mut cmd = std::process::Command::new(&ffmpeg);
            cmd.args(["-loglevel", "error", "-i"])
                .arg(&out)
                .args(["-map", "0:v", "-pix_fmt", "gray", "-f", "rawvideo", "-"]);
            let gray = output_in_time(&mut cmd, FFMPEG_TEST_LIMIT);
            let frames: Vec<&[u8]> = gray.stdout.chunks(64 * 48).collect();
            assert!(frames.len() >= 19, "{name}: {} frames", frames.len());
            for frame in frames {
                assert!(frame[0] > 200 && frame[64 * 47] < 50, "{name}");
            }
        }
    }

    /// A ProRes 422 render from before #1854 (`prores_ks`) and one after it
    /// (`prores_aw`) carry the same `apcn` tag, so they join without a
    /// re-encode and the joined file holds both. Needs an FFmpeg:
    /// `DODSTUDIO_TEST_FFMPEG=<path to ffmpeg.exe>`, else ffmpeg on PATH.
    #[tokio::test]
    #[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
    async fn joins_a_prores_ks_and_a_prores_aw_render_without_re_encoding() {
        let ffmpeg = crate::test_support::required_test_ffmpeg();
        let dir = crate::test_support::Scratch::new("combine_prores_ks_aw");
        let make = |name: &str, encoder: [&str; 4]| {
            let out = dir.join(name);
            let mut cmd = std::process::Command::new(&ffmpeg);
            cmd.args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
                .arg("testsrc2=duration=1:size=320x240:rate=300")
                .args(["-f", "lavfi", "-i", "sine=duration=1", "-shortest"])
                .args(encoder)
                .args(["-pix_fmt", "yuv422p10le", "-c:a", "pcm_s16le"])
                .arg(&out);
            run_in_time(&mut cmd, FFMPEG_TEST_LIMIT);
            out
        };
        let old = make("ks.mov", ["-c:v", "prores_ks", "-profile:v", "standard"]);
        let new = make("aw.mov", ["-c:v", "prores_aw", "-profile:v", "2"]);
        let joined_plan = ends_in_time(plan(&ffmpeg, &[old, new])).await.unwrap();
        assert!(joined_plan.stream_copy);
        let out = dir.join("joined.mov");
        ends_in_time(combine(
            &ffmpeg,
            &joined_plan,
            &out,
            Arc::new(AtomicBool::new(false)),
            |_| {},
        ))
        .await
        .unwrap();
        let joined = ends_in_time(probe(&ffmpeg, &out)).await.unwrap();
        assert_eq!(joined.video_tag.as_deref(), Some("apcn"));
        assert!(
            (joined.duration_secs - 2.0).abs() < 0.1,
            "{}",
            joined.duration_secs
        );
    }
}

#[cfg(test)]
mod stall_tests;
