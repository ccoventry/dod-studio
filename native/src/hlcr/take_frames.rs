//! A take's picture without a player (#1069): a few frames spread across one
//! stream of a take, made once and cached beside it, for the Render tab's
//! thumbnail, hover preview and contact sheet.
//!
//! The pieces are kept apart so the take checks (#1084) can reuse them for
//! their own pass over the same take:
//!
//! - [`stream_media`] says what a stream folder holds: a frame sequence
//!   (HLAE's BMP or TGA files) or one video (HLAE direct-to-video, OBS).
//! - [`sequence_picks`] / [`video_picks`] spread `n` frames across it.
//! - [`run_ffmpeg`] runs one FFmpeg command, polled and cancellable, and
//!   returns what it printed, so a check can run `signalstats` or `astats`
//!   through it and parse the report.
//! - [`cache_dir`] is the take's own folder for what these passes make
//!   (`<take>/dodstudio_preview/<stream>/`). It lives inside the take folder,
//!   so Delete Take (#644) sends it to the Recycle Bin with the take.
//!
//! Frame files are picked, not decoded: a frame sequence's chosen files are
//! only scaled down to JPEG; a video is seeked (`-ss` before `-i`), which
//! is near-instant for intra-only codecs (Ut Video, ProRes) but costs a
//! decode from the last keyframe for the long-GOP ones: OBS's H.264 and
//! direct-to-video's x264 lossless (keyframes 250 frames apart, about 1.5 s
//! a frame at 720p). FFV1 has a keyframe every 12 frames and is slow to
//! decode.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::hlcr::scanner;

/// The folder inside a take that holds every stream's cached frames.
pub const PREVIEW_DIR: &str = "dodstudio_preview";
/// The list of a stream's frames, written last so a half-made set is never
/// read back.
pub const MANIFEST_FILE: &str = "sheet.json";
/// Frames on a contact sheet. Odd, so the middle one (the row's thumbnail)
/// is the clip's exact middle; 3 × 3 on the sheet.
pub const SHEET_FRAMES: usize = 9;
/// Width of each cached frame, enough for the hover preview and the sheet.
pub const FRAME_WIDTH: u32 = 640;
/// Bumped when the cached set changes shape, so older sets are made again.
const MANIFEST_VERSION: u32 = 1;
/// Longest one FFmpeg call may run before it is stopped. One frame is well
/// under a second; this only catches a file FFmpeg hangs on.
const FFMPEG_TIMEOUT: Duration = Duration::from_secs(60);

/// Frame-sequence file types HLAE writes.
const SEQUENCE_EXTENSIONS: &[&str] = &["bmp", "tga"];

/// What one stream folder holds.
#[derive(Debug, Clone, PartialEq)]
pub enum StreamMedia {
    /// One file per frame, in frame order.
    Sequence(Vec<PathBuf>),
    /// One video file.
    Video(PathBuf),
}

/// What a stream folder holds, or `None` when it holds neither shape.
pub fn stream_media(stream_folder: &Path) -> Option<StreamMedia> {
    if let Some(video) = scanner::stream_video_path(stream_folder) {
        return Some(StreamMedia::Video(video));
    }
    let frames = sequence_files(stream_folder);
    (!frames.is_empty()).then_some(StreamMedia::Sequence(frames))
}

/// A frame sequence's files, sorted by name (HLAE numbers them `00000.bmp`
/// up, zero-padded, so name order is frame order).
pub fn sequence_files(folder: &Path) -> Vec<PathBuf> {
    let Ok(read_dir) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = read_dir
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .map(|x| x.to_string_lossy().to_lowercase())
                .is_some_and(|x| SEQUENCE_EXTENSIONS.contains(&x.as_str()))
        })
        .collect();
    files.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    files
}

/// Where `n` frames sit across a clip, as fractions of its length: the
/// middle of `n` equal parts, so the first and last frames stay clear of the
/// clip's very ends (often a black first frame or a cut).
pub fn spread(n: usize) -> Vec<f64> {
    (0..n).map(|i| (i as f64 + 0.5) / n as f64).collect()
}

/// The frame indexes to show from a sequence of `frame_count` frames: `n`
/// spread across it, fewer when the clip is shorter than `n` frames.
pub fn sequence_picks(frame_count: usize, n: usize) -> Vec<usize> {
    let mut picks: Vec<usize> = spread(n)
        .into_iter()
        .map(|f| ((f * frame_count as f64) as usize).min(frame_count.saturating_sub(1)))
        .collect();
    if frame_count == 0 {
        return Vec::new();
    }
    picks.dedup();
    picks
}

/// The times (seconds) to show from a video `duration_secs` long.
pub fn video_picks(duration_secs: f64, n: usize) -> Vec<f64> {
    if !duration_secs.is_finite() || duration_secs <= 0.0 {
        return Vec::new();
    }
    spread(n).into_iter().map(|f| f * duration_secs).collect()
}

/// Whether `stream` is a bare folder name, safe to join onto a take folder.
pub fn is_plain_stream_name(stream: &str) -> bool {
    !stream.is_empty()
        && stream != "."
        && stream != ".."
        && !stream.contains(['/', '\\', ':'])
        && !stream.eq_ignore_ascii_case(PREVIEW_DIR)
}

/// The folder a stream's cached frames go in.
pub fn cache_dir(take_folder: &Path, stream: &str) -> PathBuf {
    take_folder.join(PREVIEW_DIR).join(stream)
}

/// What the cached set was made from, so a take re-captured into the same
/// folder makes a new set instead of showing the old one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SourceStamp {
    /// The video's size, or the last frame file's.
    pub len: u64,
    /// The video's (or last frame file's) last-write time, ms since 1970.
    pub modified_ms: u64,
    /// Frame files in a sequence; 0 for a video.
    pub frame_count: usize,
}

fn file_stamp(path: &Path, frame_count: usize) -> SourceStamp {
    let meta = std::fs::metadata(path).ok();
    SourceStamp {
        len: meta.as_ref().map(|m| m.len()).unwrap_or(0),
        modified_ms: meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0),
        frame_count,
    }
}

/// The stamp of what a stream holds now.
pub fn source_stamp(media: &StreamMedia) -> SourceStamp {
    match media {
        StreamMedia::Video(file) => file_stamp(file, 0),
        StreamMedia::Sequence(frames) => match frames.last() {
            Some(last) => file_stamp(last, frames.len()),
            None => SourceStamp::default(),
        },
    }
}

/// One cached frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetFrame {
    /// File name inside the stream's cache folder.
    pub file: String,
    /// Frame number in the clip, counting from 0, when known (always for a
    /// sequence; from the time and rate for a video).
    pub frame: Option<u64>,
    /// Time into the clip, in seconds, when known (a sequence needs the
    /// take's recorded rate for this).
    pub secs: Option<f64>,
}

/// A stream's cached frames, in clip order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    pub version: u32,
    /// The stream folder's name.
    pub stream: String,
    /// `"video"` or `"sequence"`.
    pub kind: String,
    pub source: SourceStamp,
    /// The clip's length in seconds, when known.
    pub duration_secs: Option<f64>,
    /// Frames per second, when known.
    pub fps: Option<f64>,
    pub frames: Vec<SheetFrame>,
}

impl Sheet {
    /// The frame the row's thumbnail shows: the middle one.
    pub fn middle(&self) -> Option<&SheetFrame> {
        self.frames.get(self.frames.len() / 2)
    }
}

/// The cached set for a stream, when there is a complete one made from what
/// the stream holds now.
pub fn read_cached(take_folder: &Path, stream: &str) -> Option<Sheet> {
    let media = stream_media(&take_folder.join(stream))?;
    read_cached_for(take_folder, stream, &media)
}

fn read_cached_for(take_folder: &Path, stream: &str, media: &StreamMedia) -> Option<Sheet> {
    let dir = cache_dir(take_folder, stream);
    let text = std::fs::read_to_string(dir.join(MANIFEST_FILE)).ok()?;
    let sheet: Sheet = serde_json::from_str(&text).ok()?;
    let usable = sheet.version == MANIFEST_VERSION
        && sheet.source == source_stamp(media)
        && !sheet.frames.is_empty()
        && sheet.frames.iter().all(|f| dir.join(&f.file).is_file());
    usable.then_some(sheet)
}

/// The error a cancelled pass returns.
pub fn cancelled_error() -> String {
    crate::messages::TAKE_FRAMES_CANCELLED.to_string()
}

/// Whether `err` is a cancelled pass.
pub fn is_cancelled(err: &str) -> bool {
    err == crate::messages::TAKE_FRAMES_CANCELLED
}

/// What a finished FFmpeg run said.
#[derive(Debug, Clone)]
pub struct FfmpegRun {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

#[cfg(target_os = "windows")]
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

/// Runs FFmpeg with `args` and returns its output. Polled, never awaited
/// blind: `cancel` (checked every cycle) and the timeout both kill it, and
/// `kill_on_drop` makes sure it can't outlive Studio.
pub async fn run_ffmpeg(
    ffmpeg: &Path,
    args: &[String],
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<FfmpegRun, String> {
    run_ffmpeg_watched(ffmpeg, args, cancel, timeout, |_| {}).await
}

/// [`run_ffmpeg`], handing each line FFmpeg writes to stdout to `on_line`
/// as it arrives (with `-progress pipe:1`, its progress report), from the
/// polling loop, so a long pass can show how far it is.
pub async fn run_ffmpeg_watched(
    ffmpeg: &Path,
    args: &[String],
    cancel: &AtomicBool,
    timeout: Duration,
    on_line: impl FnMut(&str),
) -> Result<FfmpegRun, String> {
    run_ffmpeg_stall_watched(ffmpeg, args, cancel, timeout, None, on_line).await
}

/// Whether a progress line says FFmpeg moved on: `frame=` or `out_time_us=`
/// with a value other than the last one seen (`last`, updated). Other lines
/// (and `N/A` times before the first frame) are not progress.
pub fn progress_advanced(last: &mut (Option<String>, Option<String>), line: &str) -> bool {
    let (slot, value) = if let Some(v) = line.strip_prefix("frame=") {
        (&mut last.0, v)
    } else if let Some(v) = line.strip_prefix("out_time_us=") {
        (&mut last.1, v)
    } else {
        return false;
    };
    let value = value.trim();
    if value == "N/A" || slot.as_deref() == Some(value) {
        return false;
    }
    *slot = Some(value.to_string());
    true
}

/// How long one turn of the watch loop may take before it is read as the
/// PC having slept rather than as FFmpeg being quiet; the loop turns every
/// 16 ms.
const PAUSE_TURN: Duration = Duration::from_secs(30);

/// Judges from the watch loop's turns whether a pass has gone quiet. The
/// caller passes every time in, so its rules are tested without a child or a
/// real wait (#1953).
struct StallWatch {
    /// The longest quiet allowed; `None` allows any.
    limit: Option<Duration>,
    /// When the report last moved. `None` until FFmpeg's first progress
    /// block: it prints none until every mapped stream has produced a frame,
    /// which a late-starting sound track can delay for minutes of healthy
    /// decoding (#1682).
    last_advance: Option<Instant>,
    last_turn: Instant,
}

impl StallWatch {
    fn new(limit: Option<Duration>, started: Instant) -> Self {
        Self {
            limit,
            last_advance: None,
            last_turn: started,
        }
    }

    /// Takes the loop's turn at `now`; `advanced` is whether the report moved
    /// since the turn before. Returns the limit once the report, having
    /// begun, has been quiet for longer than it.
    fn turn(&mut self, now: Instant, advanced: bool) -> Option<Duration> {
        let since_last_turn = now.saturating_duration_since(self.last_turn);
        self.last_turn = now;
        // After a pause (the PC slept, or Studio was frozen), FFmpeg's quiet
        // says nothing about FFmpeg.
        if advanced || (self.last_advance.is_some() && since_last_turn > PAUSE_TURN) {
            self.last_advance = Some(now);
        }
        let quiet = now.saturating_duration_since(self.last_advance?);
        self.limit.filter(|limit| quiet > *limit)
    }
}

/// [`run_ffmpeg_watched`] that also stops FFmpeg when its `-progress` report,
/// once it has begun, hasn't advanced for `stall` (a hung file), whatever
/// time is left of `timeout` (#1682). Before the first progress block only
/// `timeout` applies.
pub async fn run_ffmpeg_stall_watched(
    ffmpeg: &Path,
    args: &[String],
    cancel: &AtomicBool,
    timeout: Duration,
    stall: Option<Duration>,
    mut on_line: impl FnMut(&str),
) -> Result<FfmpegRun, String> {
    let mut cmd = Command::new(ffmpeg);
    // No window, and below-normal priority: these passes run in the
    // background, and must never take CPU from the game capturing, OBS or
    // a render (#1084).
    #[cfg(target_os = "windows")]
    cmd.creation_flags(crate::sys::CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    cmd.kill_on_drop(true)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = crate::sys::child_job::spawn_ending_with_studio(
        &mut cmd,
        crate::messages::FFMPEG_TAKE_FRAMES,
    )
    .map_err(|e| crate::messages::labeled("FFmpeg", e))?;
    // Both pipes drain while FFmpeg runs, so a long report (signalstats
    // prints a line per frame) can't fill a pipe and stall it.
    let (line_tx, mut line_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let stdout = tokio::spawn(read_lines(child.stdout.take(), line_tx));
    let stderr = tokio::spawn(read_all(child.stderr.take()));
    let started = Instant::now();
    let mut watch = StallWatch::new(stall, started);
    let mut last_seen = (None, None);
    let mut out = String::new();
    let mut take_lines = |out: &mut String| -> bool {
        let mut advanced = false;
        while let Ok(line) = line_rx.try_recv() {
            advanced |= progress_advanced(&mut last_seen, &line);
            on_line(&line);
            out.push_str(&line);
            out.push('\n');
        }
        advanced
    };
    let status = loop {
        let advanced = take_lines(&mut out);
        let stalled = watch.turn(Instant::now(), advanced);
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill().await;
            return Err(cancelled_error());
        }
        if started.elapsed() > timeout {
            let _ = child.kill().await;
            return Err(crate::messages::take_frames_timed_out(timeout.as_secs()));
        }
        if let Some(limit) = stalled {
            let _ = child.kill().await;
            return Err(crate::messages::take_frames_stalled(limit.as_secs()));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => return Err(crate::messages::labeled("FFmpeg", e)),
        }
        tokio::time::sleep(Duration::from_millis(16)).await;
    };
    // The pipe closes with the process; what it wrote last is read here.
    let _ = stdout.await;
    let _ = take_lines(&mut out);
    Ok(FfmpegRun {
        success: status.success(),
        stdout: out,
        stderr: stderr.await.unwrap_or_default(),
    })
}

async fn read_lines(
    pipe: Option<impl tokio::io::AsyncRead + Unpin>,
    tx: tokio::sync::mpsc::UnboundedSender<String>,
) {
    use tokio::io::AsyncBufReadExt;
    let Some(pipe) = pipe else { return };
    let mut lines = tokio::io::BufReader::new(pipe).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if tx.send(line).is_err() {
            return;
        }
    }
}

async fn read_all(pipe: Option<impl tokio::io::AsyncRead + Unpin>) -> String {
    let mut bytes = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_end(&mut bytes).await;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A video's length in seconds and its frame rate, from `ffmpeg -i`'s report.
pub async fn probe_video(
    ffmpeg: &Path,
    video: &Path,
    cancel: &AtomicBool,
) -> Result<(f64, Option<f64>), String> {
    let args = vec![
        "-hide_banner".to_string(),
        "-i".to_string(),
        video.to_string_lossy().into_owned(),
    ];
    // `ffmpeg -i` with no output exits 1 after printing the report.
    let run = run_ffmpeg(ffmpeg, &args, cancel, FFMPEG_TIMEOUT).await?;
    let info = crate::hlcr::combine::parse_report(&video.to_string_lossy(), &run.stderr)
        .filter(|i| i.duration_secs > 0.0)
        .ok_or_else(|| crate::messages::take_frames_no_length(video.display()))?;
    Ok((info.duration_secs, parse_rate(&info.fps)))
}

/// A frame rate as FFmpeg prints it: a number, or a whole thousand with a
/// `k` (`1k` is 1000 fps).
pub fn parse_rate(text: &str) -> Option<f64> {
    let text = text.trim();
    match text.strip_suffix('k') {
        Some(thousands) => thousands.parse::<f64>().ok().map(|v| v * 1000.0),
        None => text.parse().ok(),
    }
}

/// Where one frame comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum FrameInput<'a> {
    /// A frame file of a sequence.
    File(&'a Path),
    /// A time (seconds) in a video.
    VideoAt(&'a Path, f64),
}

/// FFmpeg's name for a numbered sequence of pictures in `folder`: HLAE's
/// numbers of `digits` digits. A `%` in the folder's own path is doubled, or
/// FFmpeg reads it as part of the number.
pub(super) fn sequence_pattern(folder: &str, digits: usize, extension: &str) -> String {
    format!("{}/%0{digits}d.{extension}", folder.replace('%', "%%"))
}

/// FFmpeg's arguments for writing one frame, scaled to `width`, as a JPEG.
/// Both files are named as they are: FFmpeg would read a `%d` in a folder's
/// name as a frame number.
pub fn frame_args(input: &FrameInput, out: &Path, width: u32) -> Vec<String> {
    let mut args: Vec<String> = ["-hide_banner", "-loglevel", "error", "-y"]
        .map(String::from)
        .to_vec();
    match input {
        FrameInput::File(file) => {
            args.extend(["-f", "image2", "-pattern_type", "none", "-i"].map(String::from));
            args.push(file.to_string_lossy().into_owned());
        }
        FrameInput::VideoAt(video, secs) => args.extend([
            "-ss".to_string(),
            format!("{secs:.3}"),
            "-i".to_string(),
            video.to_string_lossy().into_owned(),
        ]),
    }
    args.extend([
        "-map".to_string(),
        "0:v:0".to_string(),
        "-frames:v".to_string(),
        "1".to_string(),
        "-vf".to_string(),
        format!("scale={width}:-2"),
        "-q:v".to_string(),
        "4".to_string(),
        "-update".to_string(),
        "1".to_string(),
        out.to_string_lossy().into_owned(),
    ]);
    args
}

/// Writes one frame from `input` to `out`.
pub async fn extract_frame(
    ffmpeg: &Path,
    input: &FrameInput<'_>,
    out: &Path,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let _ = std::fs::remove_file(out);
    let run = run_ffmpeg(
        ffmpeg,
        &frame_args(input, out, FRAME_WIDTH),
        cancel,
        FFMPEG_TIMEOUT,
    )
    .await?;
    if !run.success {
        return Err(crate::messages::combine_failed(run.stderr.trim()));
    }
    if !out.is_file() {
        let (at, source) = match input {
            FrameInput::File(f) => ("its only frame".to_string(), f.display().to_string()),
            FrameInput::VideoAt(v, s) => (format!("{s:.2} s"), v.display().to_string()),
        };
        return Err(crate::messages::take_frames_no_frame(&at, source));
    }
    Ok(())
}

/// The take's frames for `stream`: the cached set when it is current, else a
/// new one, `progress(done, total)` after each frame. `fps` is the take's
/// recorded rate, when known, for a sequence's times.
///
/// Frames made are logged once, with the time they took, and every failure
/// with its error; a cache read-back and a cancel write nothing.
pub async fn make_sheet(
    ffmpeg: &Path,
    take_folder: &Path,
    stream: &str,
    fps: Option<f64>,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(usize, usize),
) -> Result<(Sheet, bool), String> {
    let started = Instant::now();
    let result = build_sheet(ffmpeg, take_folder, stream, fps, cancel, progress).await;
    if let Some(line) = sheet_log_line(
        take_folder,
        stream,
        &result,
        started.elapsed().as_secs_f64(),
    ) {
        crate::log_markdown(&line);
    }
    result
}

/// The activity-log line for a [`make_sheet`] result: one for frames just
/// made, one for a failure, none for a cache read-back or a cancel.
pub fn sheet_log_line(
    take_folder: &Path,
    stream: &str,
    result: &Result<(Sheet, bool), String>,
    secs: f64,
) -> Option<String> {
    match result {
        Ok((_, true)) => None,
        Ok((sheet, false)) => Some(crate::messages::take_frames_made(
            take_folder.display(),
            stream,
            sheet.frames.len(),
            secs,
        )),
        Err(e) if is_cancelled(e) => None,
        Err(e) => Some(crate::messages::take_frames_failed(
            take_folder.display(),
            stream,
            e,
        )),
    }
}

async fn build_sheet(
    ffmpeg: &Path,
    take_folder: &Path,
    stream: &str,
    fps: Option<f64>,
    cancel: Arc<AtomicBool>,
    mut progress: impl FnMut(usize, usize),
) -> Result<(Sheet, bool), String> {
    if !is_plain_stream_name(stream) {
        return Err(crate::messages::take_frames_bad_stream_name(stream));
    }
    let media = stream_media(&take_folder.join(stream))
        .ok_or_else(|| crate::messages::take_frames_no_stream(stream, take_folder.display()))?;
    if let Some(sheet) = read_cached_for(take_folder, stream, &media) {
        return Ok((sheet, true));
    }

    let dir = cache_dir(take_folder, stream);
    std::fs::create_dir_all(&dir).map_err(|e| crate::messages::labeled(dir.display(), e))?;
    let manifest = dir.join(MANIFEST_FILE);
    // Gone before any frame is rewritten, so a pass cut off halfway leaves
    // no list pointing at a mix of old and new frames.
    let _ = std::fs::remove_file(&manifest);

    let fps = fps.filter(|f| *f > 0.0);
    let mut sheet = Sheet {
        version: MANIFEST_VERSION,
        stream: stream.to_string(),
        kind: String::new(),
        source: source_stamp(&media),
        duration_secs: None,
        fps,
        frames: Vec::new(),
    };
    match &media {
        StreamMedia::Sequence(files) => {
            sheet.kind = "sequence".to_string();
            sheet.duration_secs = fps.map(|f| files.len() as f64 / f);
            let picks = sequence_picks(files.len(), SHEET_FRAMES);
            for (i, &index) in picks.iter().enumerate() {
                let file = format!("frame_{i}.jpg");
                extract_frame(
                    ffmpeg,
                    &FrameInput::File(&files[index]),
                    &dir.join(&file),
                    &cancel,
                )
                .await?;
                sheet.frames.push(SheetFrame {
                    file,
                    frame: Some(index as u64),
                    secs: fps.map(|f| index as f64 / f),
                });
                progress(i + 1, picks.len());
            }
        }
        StreamMedia::Video(video) => {
            sheet.kind = "video".to_string();
            let (duration, video_fps) = probe_video(ffmpeg, video, &cancel).await?;
            let rate = video_fps.or(fps);
            sheet.duration_secs = Some(duration);
            sheet.fps = rate;
            let picks = video_picks(duration, SHEET_FRAMES);
            for (i, &secs) in picks.iter().enumerate() {
                let file = format!("frame_{i}.jpg");
                extract_frame(
                    ffmpeg,
                    &FrameInput::VideoAt(video, secs),
                    &dir.join(&file),
                    &cancel,
                )
                .await?;
                sheet.frames.push(SheetFrame {
                    file,
                    frame: rate.map(|r| (secs * r).round() as u64),
                    secs: Some(secs),
                });
                progress(i + 1, picks.len());
            }
        }
    }

    let text = serde_json::to_string_pretty(&sheet).map_err(|e| e.to_string())?;
    let part = dir.join(format!("{MANIFEST_FILE}.part"));
    std::fs::write(&part, text).map_err(|e| crate::messages::labeled(part.display(), e))?;
    std::fs::rename(&part, &manifest)
        .map_err(|e| crate::messages::labeled(manifest.display(), e))?;
    Ok((sheet, false))
}

/// A cached frame as `data:image/jpeg;base64,...`, for the webview.
pub fn frame_data_uri(path: &Path) -> Result<String, String> {
    use base64::Engine as _;
    let bytes = std::fs::read(path).map_err(|e| crate::messages::labeled(path.display(), e))?;
    Ok(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::test_ffmpeg;

    fn sheet_of(frames: usize) -> Sheet {
        Sheet {
            version: MANIFEST_VERSION,
            stream: "s".into(),
            kind: "video".into(),
            source: SourceStamp {
                len: 0,
                modified_ms: 0,
                frame_count: 0,
            },
            duration_secs: None,
            fps: None,
            frames: (0..frames)
                .map(|i| SheetFrame {
                    file: format!("frame_{i}.jpg"),
                    frame: None,
                    secs: None,
                })
                .collect(),
        }
    }

    #[test]
    fn frames_made_log_one_line_and_a_cache_hit_or_cancel_none() {
        let take = Path::new("T/take0");
        let made = sheet_log_line(take, "video", &Ok((sheet_of(6), false)), 2.0).unwrap();
        assert!(
            made.starts_with("[take frames] made 6 frames of video in "),
            "{made}"
        );
        assert_eq!(
            sheet_log_line(take, "video", &Ok((sheet_of(6), true)), 0.0),
            None
        );
        assert_eq!(
            sheet_log_line(take, "video", &Err(cancelled_error()), 1.0),
            None
        );
        let failed = sheet_log_line(take, "video", &Err("no ffmpeg".into()), 1.0).unwrap();
        assert!(failed.starts_with("[take frames] video in "), "{failed}");
        assert!(failed.ends_with("failed: no ffmpeg"), "{failed}");
    }

    #[test]
    fn rates_as_ffmpeg_prints_them() {
        assert_eq!(parse_rate("1k"), Some(1000.0));
        assert_eq!(parse_rate("2k"), Some(2000.0));
        assert_eq!(parse_rate("29.97"), Some(29.97));
        assert_eq!(parse_rate("300"), Some(300.0));
        assert_eq!(parse_rate(""), None);
        assert_eq!(parse_rate("k"), None);
    }

    #[test]
    fn only_a_changed_frame_or_time_is_progress() {
        let mut last = (None, None);
        assert!(!progress_advanced(&mut last, "out_time_us=N/A"));
        assert!(progress_advanced(&mut last, "frame=10"));
        assert!(!progress_advanced(&mut last, "frame=10"));
        assert!(progress_advanced(&mut last, "out_time_us=500000"));
        assert!(!progress_advanced(&mut last, "out_time_us=500000"));
        assert!(!progress_advanced(&mut last, "speed=1x"));
        assert!(progress_advanced(&mut last, "frame=11"));
    }

    /// Feeds a stall watch one turn a second for `secs` seconds, with the
    /// report moving at the seconds `moves` says, and returns the second it
    /// first called the pass quiet.
    fn quiet_at(limit_secs: u64, secs: u64, moves: impl Fn(u64) -> bool) -> Option<u64> {
        let started = Instant::now();
        let limit = Duration::from_secs(limit_secs);
        let mut watch = StallWatch::new(Some(limit), started);
        (1..=secs).find(|&s| {
            let quiet = watch.turn(started + Duration::from_secs(s), moves(s));
            assert!(quiet.is_none_or(|l| l == limit));
            quiet.is_some()
        })
    }

    #[test]
    fn a_report_that_stops_moving_is_quiet_once_past_the_limit() {
        // Last moved at 10 s: 300 s of quiet is still allowed, 301 s is not.
        assert_eq!(quiet_at(300, 1000, |s| s <= 10), Some(311));
    }

    /// Each move starts the wait again, however long the pass runs against
    /// the limit.
    #[test]
    fn a_report_that_keeps_moving_is_never_quiet() {
        assert_eq!(quiet_at(4, 10_000, |s| s % 4 == 0), None);
    }

    /// Nothing is judged before the first progress block, which FFmpeg holds
    /// back until every stream has a frame; from there the limit counts.
    #[test]
    fn a_late_first_line_is_not_a_stall() {
        assert_eq!(quiet_at(2, 10_000, |_| false), None);
        assert_eq!(quiet_at(2, 10_000, |s| s == 600), Some(603));
    }

    #[test]
    fn a_long_gap_between_turns_is_a_pause_not_a_stall() {
        let started = Instant::now();
        let at = |secs| started + Duration::from_secs(secs);
        let limit = Duration::from_secs(40);
        let mut watch = StallWatch::new(Some(limit), started);
        assert_eq!(watch.turn(at(1), true), None);
        // The PC slept an hour: the quiet counts from the waking.
        assert_eq!(watch.turn(at(3600), false), None);
        assert_eq!(watch.turn(at(3620), false), None);
        assert_eq!(watch.turn(at(3640), false), None);
        assert_eq!(watch.turn(at(3641), false), Some(limit));
        // A gap no longer than the pause turn is the pass's own quiet.
        let mut watch = StallWatch::new(Some(limit), started);
        assert_eq!(watch.turn(at(1), true), None);
        assert_eq!(watch.turn(at(31), false), None);
        assert_eq!(watch.turn(at(42), false), Some(limit));
    }

    #[test]
    fn a_pause_before_the_first_line_starts_no_wait() {
        let started = Instant::now();
        let limit = Duration::from_secs(2);
        let mut watch = StallWatch::new(Some(limit), started);
        for secs in [3600, 3610, 3620] {
            assert_eq!(
                watch.turn(started + Duration::from_secs(secs), false),
                None,
                "{secs}"
            );
        }
    }

    #[test]
    fn a_watch_with_no_limit_is_never_quiet() {
        let started = Instant::now();
        let mut watch = StallWatch::new(None, started);
        assert_eq!(watch.turn(started, true), None);
        // Turn by turn for an hour, longer than any limit Studio sets.
        for turn in 1..=180 {
            let now = started + Duration::from_secs(20 * turn);
            assert_eq!(watch.turn(now, false), None);
        }
    }

    /// A child that reports once and then goes quiet is stopped by the stall
    /// watch long before the total limit: the loop hands the watch what the
    /// child printed and acts on its answer. What is quiet and what isn't is
    /// tested on the watch alone, above: a real child that must *not* be
    /// stopped can always be slower than a limit short enough for a test
    /// (#1953).
    #[cfg(windows)]
    #[tokio::test]
    async fn a_quiet_child_is_stopped_as_stalled() {
        let args: Vec<String> = [
            "-NoProfile",
            "-Command",
            "Write-Output 'frame=1'; Start-Sleep -Seconds 90",
        ]
        .map(String::from)
        .to_vec();
        let cancel = AtomicBool::new(false);
        let started = Instant::now();
        let err = run_ffmpeg_stall_watched(
            Path::new("powershell.exe"),
            &args,
            &cancel,
            // Well above PowerShell's start-up on a loaded runner: the stall
            // clock starts at its first line, so only this limit can race it.
            Duration::from_secs(60),
            Some(Duration::from_secs(2)),
            |_| {},
        )
        .await
        .unwrap_err();
        assert_eq!(err, crate::messages::take_frames_stalled(2));
        assert!(started.elapsed() < Duration::from_secs(55));
    }

    /// A frame check's FFmpeg ends with Studio (#1496): while it runs, it is
    /// in Studio's job. `waitfor` stands in for FFmpeg, since what's checked
    /// is how the child is started, not what it does: one process, so its
    /// pipes close the moment it is ended (a `cmd` running `ping` left the
    /// grandchild holding them for the whole ping). No other test puts a
    /// `waitfor.exe` in that job, so the one found is this test's. Watched
    /// from beside the run rather than from its output: the pass runs at
    /// below-normal priority, and `waitfor` prints nothing anyway.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_frame_checks_ffmpeg_is_in_studios_job_while_it_runs() {
        let cancel = AtomicBool::new(false);
        let signal = format!("dodstudio_test_{}", std::process::id());
        let args: Vec<String> = vec!["/t".into(), "30".into(), signal];
        let run = run_ffmpeg(
            Path::new("waitfor"),
            &args,
            &cancel,
            Duration::from_secs(60),
        );
        let watch = async {
            for _ in 0..200 {
                if !crate::sys::child_job::children_in_studio_job("waitfor.exe").is_empty() {
                    // Seen once is enough: end it rather than wait it out.
                    cancel.store(true, Ordering::Relaxed);
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            cancel.store(true, Ordering::Relaxed);
            false
        };
        let (_, seen_in_job) = tokio::join!(run, watch);
        assert!(seen_in_job);
    }

    #[test]
    fn frames_are_spread_across_the_clip_with_the_thumbnail_in_the_middle() {
        assert_eq!(spread(3), vec![1.0 / 6.0, 0.5, 5.0 / 6.0]);
        let picks = sequence_picks(900, SHEET_FRAMES);
        assert_eq!(picks, vec![50, 150, 250, 350, 450, 550, 650, 750, 850]);
        assert_eq!(picks[picks.len() / 2], 450);
    }

    #[test]
    fn a_clip_shorter_than_the_sheet_shows_each_frame_once() {
        assert_eq!(sequence_picks(4, SHEET_FRAMES), vec![0, 1, 2, 3]);
        assert_eq!(sequence_picks(1, SHEET_FRAMES), vec![0]);
        assert!(sequence_picks(0, SHEET_FRAMES).is_empty());
    }

    #[test]
    fn video_times_stay_inside_the_clip() {
        let t = video_picks(18.0, SHEET_FRAMES);
        assert_eq!(t.len(), 9);
        assert!((t[0] - 1.0).abs() < 1e-9);
        assert!((t[4] - 9.0).abs() < 1e-9);
        assert!((t[8] - 17.0).abs() < 1e-9);
        assert!(video_picks(0.0, 9).is_empty());
        assert!(video_picks(f64::NAN, 9).is_empty());
    }

    #[test]
    fn only_a_bare_folder_name_is_a_stream() {
        assert!(is_plain_stream_name("all"));
        assert!(is_plain_stream_name("hudColor"));
        for bad in [
            "",
            ".",
            "..",
            "../x",
            "a/b",
            "a\\b",
            "C:",
            "dodstudio_preview",
        ] {
            assert!(!is_plain_stream_name(bad), "{bad}");
        }
    }

    #[test]
    fn the_cache_lives_inside_the_take_so_deleting_the_take_takes_it_too() {
        let take = Path::new("D:/caps/session_1/chain_01_b0/take0000");
        let dir = cache_dir(take, "all");
        assert!(dir.starts_with(take));
        assert_eq!(dir, take.join("dodstudio_preview").join("all"));
    }

    #[test]
    fn frame_args_seek_before_the_input_and_scale_down() {
        let out = Path::new("o.jpg");
        let v = Path::new("video.avi");
        let args = frame_args(&FrameInput::VideoAt(v, 2.5), out, 640);
        let ss = args.iter().position(|a| a == "-ss").unwrap();
        let i = args.iter().position(|a| a == "-i").unwrap();
        assert!(ss < i, "input seek, not output seek: {args:?}");
        assert_eq!(args[ss + 1], "2.500");
        assert!(args.contains(&"scale=640:-2".to_string()));
        let file = frame_args(&FrameInput::File(Path::new("00010.bmp")), out, 640);
        assert!(!file.contains(&"-ss".to_string()));
        assert_eq!(file.last().unwrap(), "o.jpg");
    }

    fn temp_take(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dodstudio_take_frames_{name}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("all")).unwrap();
        dir
    }

    #[test]
    fn a_sequence_lists_bmp_and_tga_frames_in_order() {
        let take = temp_take("seq");
        for n in ["00002.bmp", "00000.bmp", "00001.BMP", "notes.txt"] {
            std::fs::write(take.join("all").join(n), b"x").unwrap();
        }
        let Some(StreamMedia::Sequence(files)) = stream_media(&take.join("all")) else {
            panic!("not a sequence");
        };
        let names: Vec<_> = files
            .iter()
            .map(|f| f.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["00000.bmp", "00001.BMP", "00002.bmp"]);
        let _ = std::fs::remove_dir_all(&take);
    }

    #[test]
    fn a_cached_set_is_used_only_while_the_stream_is_unchanged() {
        let take = temp_take("cache");
        let video = take.join("all").join("video.avi");
        std::fs::write(&video, b"abc").unwrap();
        let media = stream_media(&take.join("all")).unwrap();
        let dir = cache_dir(&take, "all");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("frame_0.jpg"), b"jpg").unwrap();
        let sheet = Sheet {
            version: MANIFEST_VERSION,
            stream: "all".into(),
            kind: "video".into(),
            source: source_stamp(&media),
            duration_secs: Some(1.0),
            fps: Some(60.0),
            frames: vec![SheetFrame {
                file: "frame_0.jpg".into(),
                frame: Some(30),
                secs: Some(0.5),
            }],
        };
        std::fs::write(
            dir.join(MANIFEST_FILE),
            serde_json::to_string(&sheet).unwrap(),
        )
        .unwrap();
        assert_eq!(read_cached(&take, "all"), Some(sheet));

        // A re-capture into the same folder: the set is made again.
        std::fs::write(&video, b"abcdef").unwrap();
        assert_eq!(read_cached(&take, "all"), None);
        let _ = std::fs::remove_dir_all(&take);
    }

    /// FFmpeg reads `%d` anywhere in a picture's path as a frame number.
    /// Skipped (passes) where no FFmpeg runs.
    #[tokio::test]
    async fn a_picture_is_made_in_a_folder_with_a_percent_sign() {
        let Some(ffmpeg) = test_ffmpeg() else {
            eprintln!("no FFmpeg: set DODSTUDIO_TEST_FFMPEG to run this test");
            return;
        };
        let folder = temp_take("percent").join("100%done");
        std::fs::create_dir_all(&folder).unwrap();
        let made = std::process::Command::new(&ffmpeg)
            .current_dir(&folder)
            .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
            .args(["testsrc2=size=64x48:rate=30", "-frames:v", "1", "00000.bmp"])
            .status()
            .unwrap();
        assert!(made.success());
        let out = folder.join("frame_0.jpg");
        let cancel = AtomicBool::new(false);
        let file = folder.join("00000.bmp");
        extract_frame(&ffmpeg, &FrameInput::File(&file), &out, &cancel)
            .await
            .unwrap();
        assert!(out.is_file());
        let _ = std::fs::remove_dir_all(folder.parent().unwrap());
    }

    /// Makes a 3 s, 30 fps test video and a 12-frame BMP sequence with
    /// FFmpeg, then builds both sheets. Skipped (passes) where no FFmpeg runs.
    #[tokio::test]
    async fn makes_a_sheet_from_a_real_video_and_a_real_sequence() {
        let Some(ffmpeg) = test_ffmpeg() else {
            eprintln!("no FFmpeg: set DODSTUDIO_TEST_FFMPEG to run this test");
            return;
        };
        let take = temp_take("real");
        let make = |args: &[&str]| {
            let ok = std::process::Command::new(&ffmpeg)
                .args(["-hide_banner", "-loglevel", "error", "-y"])
                .args(args)
                .status()
                .unwrap()
                .success();
            assert!(ok, "{args:?}");
        };
        let video = take.join("all").join("video.avi");
        make(&[
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=320x180:rate=30:duration=3",
            "-c:v",
            "mjpeg",
            video.to_str().unwrap(),
        ]);
        std::fs::create_dir_all(take.join("hudcolor")).unwrap();
        make(&[
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=320x180:rate=30:duration=0.4",
            "-start_number",
            "0",
            take.join("hudcolor").join("%05d.bmp").to_str().unwrap(),
        ]);

        let cancel = Arc::new(AtomicBool::new(false));
        let mut steps = Vec::new();
        let (sheet, cached) = make_sheet(&ffmpeg, &take, "all", None, cancel.clone(), |d, t| {
            steps.push((d, t))
        })
        .await
        .unwrap();
        assert!(!cached);
        assert_eq!(sheet.kind, "video");
        assert_eq!(sheet.frames.len(), SHEET_FRAMES);
        assert_eq!(steps.last(), Some(&(SHEET_FRAMES, SHEET_FRAMES)));
        assert!((sheet.duration_secs.unwrap() - 3.0).abs() < 0.1);
        assert_eq!(sheet.fps, Some(30.0));
        let mid = sheet.middle().unwrap();
        assert!((mid.secs.unwrap() - 1.5).abs() < 0.1);
        assert!(
            frame_data_uri(&cache_dir(&take, "all").join(&mid.file))
                .unwrap()
                .starts_with("data:image/jpeg;base64,/9j/")
        );

        let (again, cached) = make_sheet(&ffmpeg, &take, "all", None, cancel.clone(), |_, _| {})
            .await
            .unwrap();
        assert!(cached);
        assert_eq!(again.source, sheet.source);
        assert_eq!(again.frames.len(), sheet.frames.len());
        assert_eq!(again.frames[8].frame, Some(85));

        let (seq, _) = make_sheet(
            &ffmpeg,
            &take,
            "hudcolor",
            Some(30.0),
            cancel.clone(),
            |_, _| {},
        )
        .await
        .unwrap();
        assert_eq!(seq.kind, "sequence");
        assert_eq!(seq.frames.len(), 9);
        assert_eq!(seq.middle().unwrap().frame, Some(6));
        assert!((seq.middle().unwrap().secs.unwrap() - 0.2).abs() < 1e-9);

        cancel.store(true, Ordering::SeqCst);
        std::fs::remove_file(cache_dir(&take, "all").join(MANIFEST_FILE)).unwrap();
        let err = make_sheet(&ffmpeg, &take, "all", None, cancel, |_, _| {})
            .await
            .unwrap_err();
        assert!(is_cancelled(&err), "{err}");
        let _ = std::fs::remove_dir_all(&take);
    }
}
