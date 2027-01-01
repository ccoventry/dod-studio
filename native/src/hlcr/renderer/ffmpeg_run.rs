//! Running one FFmpeg render: looking whether it is there, spawning it,
//! turning its `-progress` lines into updates, stopping it on Cancel, and
//! reporting how it ended. FFmpeg is polled, never waited on blindly: the
//! cancel flag is checked every 200 ms while it reads frames and while it
//! exits, and one that stands still is ended and run once more
//! (`ffmpeg_stall`).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStdout, Command};
use tokio::task::JoinHandle;
use tokio::time::Interval;

use super::ffmpeg_failure::{Picture, failure_text};
use super::partial_output::{self, Reserved};
use super::segment_board::CombinedProgress;
use super::{
    RenderJob, RenderUpdate, is_exiting, rate_key, record_output_size, remove_partial_output,
    stops_short,
};
use crate::hlcr::ffmpeg_stall::{AfterStall, Run, RunWatch, StoodStill, end};
use crate::hlcr::take_meta::StopsShort;
use crate::messages::ffmpeg_stall as stall_msg;
use crate::sys::child_job::FfmpegFamily;

/// Runs FFmpeg with `args` for `job` and sends every update up to its
/// `Finished`. `output.partial` is the file the last argument names: renamed
/// to `output.out_file` when FFmpeg succeeds, removed if the render is
/// cancelled or fails. FFmpeg ends with Studio, however Studio exits; once
/// Studio is closing, the job sends nothing and renames nothing, and Studio's
/// way out removes its file (#1439).
pub(super) async fn run_ffmpeg(job: &RenderJob, args: Vec<String>, output: &Reserved<'_>) {
    job.send(RenderUpdate::Status(
        job.job_id.clone(),
        "Rendering".to_string(),
    ));
    let whole_take = ProgressTo::Whole {
        total_frames: job.clip.frame_count,
    };
    match run_to_end(job, args, &job.take_folder, Some(whole_take), None).await {
        RunEnd::Succeeded { last_frame, log } => {
            let short = stops_short::report(job, &output.partial, last_frame, log.as_deref());
            finish_render(job, output, short);
        }
        RunEnd::Exiting => {}
        RunEnd::NotStarted(reason) => job.refuse(reason),
        RunEnd::Cancelled => {
            remove_partial_output(&output.partial).await;
            job.finish_cancelled();
        }
        RunEnd::Failed(message) | RunEnd::Stalled(message) => {
            remove_partial_output(&output.partial).await;
            job.finish_error(message);
        }
        RunEnd::Lost(message) => job.finish_error(message),
    }
}

/// Ends a render whose FFmpeg wrote `output.partial` successfully: names
/// it ([`name_output`]) and sends the job's last updates. `short` is where the
/// video stops, for one that ends before its take does.
fn finish_render(job: &RenderJob, output: &Reserved<'_>, short: Option<StopsShort>) {
    send_named(job, name_output(job, output, short));
}

/// Learns a finished render's size for later reservations, unless it stops
/// `short` of its take (a cut-off file over the whole take's frames is too
/// small a size for each, and the next render would reserve too little), and
/// gives it its real name: where it is, or the error to finish the job with.
/// The render itself is good either way: on a failed rename it stays under its
/// partial name for the user to rename, and the error says where.
pub(super) fn name_output(
    job: &RenderJob,
    output: &Reserved<'_>,
    short: Option<StopsShort>,
) -> Result<String, String> {
    let partial = output.partial.as_path();
    if let Ok(meta) = std::fs::metadata(partial)
        // The rate `run_render_job` read the frames at, so the key matches
        // the one later jobs' reservations look up (#1918).
        && let Some(key) = rate_key(
            &job.clip,
            job.config.target_codec,
            &job.config.custom_codec_args,
            job.fps_used,
        )
        && short.is_none()
    {
        // Sound that ends before the frames do ends the video there, so its
        // size is of fewer frames than the take has.
        let frames = stops_short::frames_when_whole(job)
            .filter(|&frames| frames > 0)
            .unwrap_or(job.clip.frame_count);
        record_output_size(key, frames, meta.len());
    }
    partial_output::in_flight()
        .finish(output)
        .map(|done| done.to_string_lossy().into_owned())
        .map_err(|e| {
            crate::messages::render::rename_failed(partial.display(), output.out_file.display(), e)
        })
}

/// Sends a named render's last updates: [`name_output`]'s result.
pub(super) fn send_named(job: &RenderJob, named: Result<String, String>) {
    match named {
        Ok(done) => job.finish_ok(done),
        Err(message) => job.finish_error(message),
    }
}

/// Where one FFmpeg run's `-progress` lines go: the job's percentage and
/// speed cell.
#[derive(Clone, Copy)]
pub(super) enum ProgressTo<'a> {
    /// The whole take in one run: its frames over the take's.
    Whole { total_frames: usize },
    /// Segment `index` of a segmented render (#1451), whose segments may run
    /// at once (#1512): the row shows them all together.
    Segment {
        combined: &'a CombinedProgress,
        index: usize,
    },
}

/// How one FFmpeg run ended.
#[derive(Debug)]
pub(super) enum RunEnd {
    /// It exited with success, having written `last_frame` frames by its
    /// last `frame=` line (`None` if it printed none). `log` is what it
    /// printed as errors all the same, like a frame it couldn't read.
    Succeeded {
        last_frame: Option<usize>,
        log: Option<String>,
    },
    /// Cancel was seen; FFmpeg was ended.
    Cancelled,
    /// Studio is closing (#1439): send nothing, rename nothing.
    Exiting,
    /// It could not be started: why, for the job's refusal.
    NotStarted(String),
    /// It exited with an error: the message with its exit code and log.
    Failed(String),
    /// It stood still, and so did a second try (or it couldn't be ended): what
    /// to tell the user. Nothing is wrong with the take or what was finished
    /// of it.
    Stalled(String),
    /// Waiting for it failed; whatever it wrote is left as it is.
    Lost(String),
}

/// Runs FFmpeg with `args` for `job`, in folder `cwd` (relative inputs are
/// read from it), until it exits or Cancel ends it, sending progress and
/// speed updates to `progress` on the way, or none at all when `progress`
/// is `None` (the join, whose row says it is joining), and says how it
/// ended. The last of `args` is the file it writes. `segment_stop` is one
/// segment's own stop in a segmented render (#1512): set when an earlier
/// segment ended other than finished, or when its runner is given back to
/// the scheduler (#1698), it ends this run as Cancel does, and the run says
/// `Cancelled`. A run that stands still is ended and run once more. Sends no
/// status of its own.
pub(super) async fn run_to_end(
    job: &RenderJob,
    args: Vec<String>,
    cwd: &Path,
    progress: Option<ProgressTo<'_>>,
    segment_stop: Option<&AtomicBool>,
) -> RunEnd {
    let stop = Stop {
        cancel: &job.cancel,
        segment: segment_stop,
    };
    let (who, work) = match progress {
        Some(ProgressTo::Whole { .. }) => (stall_msg::render(&job.job_id), stall_msg::Work::Render),
        Some(ProgressTo::Segment { index, .. }) => (
            stall_msg::segment(&job.job_id, index + 1),
            stall_msg::Work::Segments,
        ),
        None => (
            stall_msg::segment_join(&job.job_id),
            stall_msg::Work::Segments,
        ),
    };
    let run = Run {
        who,
        work,
        output: args.last().map(|output| cwd.join(output)),
        limit: job.config.stall_limit,
    };
    let mut tried_before = false;
    loop {
        let still = match run_once(job, &args, cwd, progress, &stop, &run).await {
            Once::Ended(end) => return end,
            Once::StoodStill(still) => still,
        };
        match run.after_stall(&still, tried_before).await {
            AfterStall::TryAgain => {
                tried_before = true;
                job.send(RenderUpdate::Speed(
                    job.job_id.clone(),
                    stall_msg::TRYING_AGAIN.to_string(),
                ));
            }
            AfterStall::GiveUp(_) if is_exiting() => return RunEnd::Exiting,
            AfterStall::GiveUp(message) => return RunEnd::Stalled(message),
        }
    }
}

/// How one run of FFmpeg went.
enum Once {
    Ended(RunEnd),
    /// It stood still, and was ended.
    StoodStill(StoodStill),
}

/// One run of [`run_to_end`]'s FFmpeg.
async fn run_once(
    job: &RenderJob,
    args: &[String],
    cwd: &Path,
    progress: Option<ProgressTo<'_>>,
    stop: &Stop<'_>,
    run: &Run,
) -> Once {
    let mut cmd = ffmpeg_command(job, args, cwd);
    if is_exiting() {
        return Once::Ended(RunEnd::Exiting);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Once::Ended(RunEnd::NotStarted(spawn_error_text(&e))),
    };
    if let Err(e) = crate::sys::child_job::end_with_studio(&child, crate::messages::FFMPEG_RENDER) {
        crate::log_markdown(&crate::messages::render::not_tied_to_studio(&job.job_id, e));
    }
    // Held for the whole run: nothing FFmpeg starts is meant to outlive it.
    let family = FfmpegFamily::of(&child, &run.who);

    // Both pipes are set to piped by `ffmpeg_command`, so `take()` has them.
    // Stderr is read on its own task so a full pipe can't stall FFmpeg.
    #[expect(
        clippy::unwrap_used,
        reason = "ffmpeg_command pipes stderr and stdout, so take() has them"
    )]
    let stderr_log = collect_stderr(child.stderr.take().unwrap());
    // Held until the job ends: FFmpeg's stdout stays open while it exits.
    #[expect(
        clippy::unwrap_used,
        reason = "ffmpeg_command pipes stderr and stdout, so take() has them"
    )]
    let mut reader = BufReader::new(child.stdout.take().unwrap()).lines();

    let mut interval = tokio::time::interval(tokio::time::Duration::from_millis(200));
    // Not a tick for each one missed while the PC slept.
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let mut watch = run.watch(&child);
    let reading = read_progress(job, stop, &mut reader, &mut interval, &mut watch, progress).await;
    let polled = match reading {
        Polled::Done(frame) => wait_for_exit(stop, &mut child, &mut interval, &mut watch)
            .await
            .map(|status| (frame, status)),
        Polled::Cancelled => Polled::Cancelled,
        Polled::StoodStill(still) => Polled::StoodStill(still),
    };
    if is_exiting() {
        return Once::Ended(RunEnd::Exiting);
    }
    let (last_frame, exit_status) = match polled {
        Polled::Done(done) => done,
        Polled::StoodStill(still) => return Once::StoodStill(still.end(&mut child).await),
        Polled::Cancelled => {
            // The child is ended here, its exit says nothing more.
            let all_gone = family.end().await;
            if !end(&mut child).await || !all_gone {
                crate::log_markdown(&stall_msg::cancelled_not_ended(&run.who));
            }
            return Once::Ended(RunEnd::Cancelled);
        }
    };

    let err_log = finished_stderr(stderr_log).await;

    Once::Ended(match exit_status {
        Ok(status) if status.success() => RunEnd::Succeeded {
            last_frame,
            log: err_log,
        },
        Ok(status) => {
            let exit_code = status
                .code()
                .map(|c| c.to_string())
                .unwrap_or_else(|| "Unknown".to_string());
            let picture = (!job.is_hud).then(|| Picture::of(&job.clip, job.config.target_codec));
            RunEnd::Failed(failure_text(
                &exit_code,
                err_log.as_deref().unwrap_or(""),
                picture.as_ref(),
            ))
        }
        Err(e) => RunEnd::Lost(crate::messages::render::ffmpeg_wait_failed(e)),
    })
}

/// The FFmpeg process for `args`: run in `cwd` (the take folder for a render,
/// whose inputs are relative to it), no console window, both pipes read, and
/// killed if the job is dropped.
fn ffmpeg_command(job: &RenderJob, args: &[String], cwd: &Path) -> Command {
    let mut cmd = Command::new(&job.config.ffmpeg_path);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(crate::sys::CREATE_NO_WINDOW);
    cmd.kill_on_drop(true);
    cmd.args(args);
    cmd.current_dir(cwd);
    // FFmpeg looks for a pressed key on its stdin all through a run. One it
    // shares with a terminal or another process can stop it (a typed `q`) or
    // keep it waiting.
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd
}

/// How often a job that waits for an answer looks at its cancel flag.
const CANCEL_POLL: Duration = Duration::from_millis(200);

/// The question to FFmpeg, or the look for it, was given up: the job was
/// cancelled, or Studio is closing. Not "no filter", which would read as other
/// settings and clear the segments a stopped render left to resume.
pub(super) struct GivenUp;

/// Returns once `cancel` is set.
pub(super) async fn cancelled(cancel: &AtomicBool) {
    while !cancel.load(Ordering::Relaxed) {
        tokio::time::sleep(CANCEL_POLL).await;
    }
}

/// Whether the job has the FFmpeg it needs, looked for before `check_inputs`.
/// The look (`is_file`) is off the async worker, and Cancel doesn't wait for
/// it: a drive that doesn't answer can hold it for 20 seconds, and other
/// renders with it.
pub(super) async fn ffmpeg_is_there(
    job: &RenderJob,
    is_file: fn(&Path) -> bool,
) -> Result<bool, GivenUp> {
    if job.cancel.load(Ordering::Relaxed) {
        return Err(GivenUp);
    }
    // Skip mode never spawns FFmpeg, so a misconfigured FFmpeg path must not
    // block a plain file copy.
    if job.is_source_copy || job.config.ffmpeg_path == "ffmpeg" {
        return Ok(true);
    }
    let ffmpeg_path = PathBuf::from(&job.config.ffmpeg_path);
    let look = tokio::task::spawn_blocking(move || is_file(&ffmpeg_path));
    let looked = tokio::select! {
        looked = look => looked,
        () = cancelled(&job.cancel) => return Err(GivenUp),
    };
    // Cancelled since the flag was last read: not "FFmpeg not found".
    if job.cancel.load(Ordering::Relaxed) || is_exiting() {
        return Err(GivenUp);
    }
    // A look that panicked leaves it to the spawn to say what is wrong.
    Ok(looked.unwrap_or(true))
}

/// What the user is told when FFmpeg won't start: where to set it up when
/// there is no FFmpeg at all, the OS error otherwise.
fn spawn_error_text(e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::NotFound {
        crate::messages::render::ffmpeg_not_installed()
    } else {
        crate::messages::render::ffmpeg_would_not_start(e)
    }
}

/// The most stderr kept for the failure log: FFmpeg prints its reason last,
/// so a long run keeps the tail, not the banner.
const STDERR_TAIL_BYTES: usize = 16 * 1024;

/// How long to wait for the stderr task after FFmpeg has exited. The pipe
/// closes with the process, so this only guards a grandchild holding it open.
const STDERR_DRAIN_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Collects FFmpeg's stderr on a task of its own, so a full pipe can never
/// deadlock the render. The task returns the last [`STDERR_TAIL_BYTES`] as
/// raw bytes, decoded once at the end so a character split across two reads
/// is not lost. Any reader, so the tests can feed it a pipe of their own.
fn collect_stderr(
    mut stderr_handle: impl tokio::io::AsyncRead + Unpin + Send + 'static,
) -> JoinHandle<Vec<u8>> {
    tokio::spawn(async move {
        let mut tail: Vec<u8> = Vec::new();
        let mut buf = vec![0u8; 4096];
        while let Ok(n) = stderr_handle.read(&mut buf).await {
            if n == 0 {
                break;
            }
            push_tail(&mut tail, &buf[..n]);
        }
        tail
    })
}

/// Appends `chunk` to `tail`, dropping the oldest bytes past the cap.
fn push_tail(tail: &mut Vec<u8>, chunk: &[u8]) {
    tail.extend_from_slice(chunk);
    if tail.len() > STDERR_TAIL_BYTES {
        tail.drain(..tail.len() - STDERR_TAIL_BYTES);
    }
}

/// Waits for the stderr task to finish reading (FFmpeg has exited, so the
/// pipe is closed) and returns its log; whatever was read is lost only if
/// the task is stuck past [`STDERR_DRAIN_WAIT`].
async fn finished_stderr(task: JoinHandle<Vec<u8>>) -> Option<String> {
    let bytes = tokio::time::timeout(STDERR_DRAIN_WAIT, task)
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    stderr_text(&bytes)
}

/// The collected stderr as text, `None` when it is blank.
fn stderr_text(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    if text.trim().is_empty() {
        None
    } else {
        Some(text.into_owned())
    }
}

/// What ends a run early: the job's Cancel, or the segment's own stop (an
/// earlier segment ended, or its runner is given back).
struct Stop<'a> {
    cancel: &'a AtomicBool,
    segment: Option<&'a AtomicBool>,
}

impl Stop<'_> {
    fn is_set(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
            || self.segment.is_some_and(|s| s.load(Ordering::Relaxed))
    }
}

/// How a polling loop ended: its result, or what a tick found.
enum Polled<T> {
    Done(T),
    Cancelled,
    StoodStill(StoodStill),
}

impl<T> Polled<T> {
    fn map<U>(self, f: impl FnOnce(T) -> U) -> Polled<U> {
        match self {
            Self::Done(done) => Polled::Done(f(done)),
            Self::Cancelled => Polled::Cancelled,
            Self::StoodStill(still) => Polled::StoodStill(still),
        }
    }
}

/// What a tick finds: a stop, a run that stands still, or nothing.
async fn on_tick<T>(stop: &Stop<'_>, watch: &mut RunWatch) -> Option<Polled<T>> {
    if stop.is_set() {
        return Some(Polled::Cancelled);
    }
    watch.turn().await.map(Polled::StoodStill)
}

/// Sends progress and speed updates (to `progress`) from FFmpeg's
/// `-progress` output until it closes, checking `stop` and `watch` on every
/// tick of `interval`. Done with the last `frame=` value it read. Reads by
/// `Lines::next_line`, which keeps a half-read line when the tick wins the
/// `select!` (`read_line` would drop it, and with it maybe the last
/// `frame=`).
async fn read_progress(
    job: &RenderJob,
    stop: &Stop<'_>,
    lines: &mut Lines<BufReader<ChildStdout>>,
    interval: &mut Interval,
    watch: &mut RunWatch,
    to: Option<ProgressTo<'_>>,
) -> Polled<Option<usize>> {
    let mut progress = ProgressLines::default();
    loop {
        tokio::select! {
            _ = interval.tick() => {
                if let Some(end) = on_tick(stop, watch).await {
                    return end;
                }
            }
            read_res = lines.next_line() => {
                match read_res {
                    Ok(Some(line)) => {
                        watch.line(&line);
                        if let Some(update) = progress.update_for(&job.job_id, &line, to) {
                            job.send(update);
                        }
                    }
                    // EOF, or a pipe that can't be read any more.
                    Ok(None) | Err(_) => break,
                }
            }
        }
    }
    Polled::Done(progress.last_frame)
}

/// Waits for FFmpeg to exit, checking `stop` and `watch` on every tick of
/// `interval`.
async fn wait_for_exit(
    stop: &Stop<'_>,
    child: &mut Child,
    interval: &mut Interval,
    watch: &mut RunWatch,
) -> Polled<std::io::Result<std::process::ExitStatus>> {
    loop {
        tokio::select! {
            res = child.wait() => {
                return Polled::Done(res);
            }
            _ = interval.tick() => {
                if let Some(end) = on_tick(stop, watch).await {
                    return end;
                }
            }
        }
    }
}

/// Reads FFmpeg's `-progress` lines (`key=value`): `frame` becomes a
/// percentage of the take's frames (with every other segment's, for a
/// segment), `fps` and `speed` one speed line that shows the latest of
/// both. Remembers the last `frame` value, which the join is checked by.
struct ProgressLines {
    fps: String,
    speed: String,
    last_frame: Option<usize>,
}

impl Default for ProgressLines {
    fn default() -> Self {
        Self {
            fps: "0".to_string(),
            speed: "0x".to_string(),
            last_frame: None,
        }
    }
}

impl ProgressLines {
    /// The update one line makes, if any. A take with no frame count gets no
    /// percentage; a run with no `scale` (the join of segments) gets no
    /// updates at all.
    fn update_for(
        &mut self,
        job_id: &str,
        line: &str,
        to: Option<ProgressTo<'_>>,
    ) -> Option<RenderUpdate> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let pos = trimmed.find('=')?;
        let key = trimmed[..pos].trim();
        let val = trimmed[pos + 1..].trim();
        if key == "frame" {
            self.last_frame = val.parse::<usize>().ok();
        }
        let to = to?;
        let percent = |frame: usize| match to {
            ProgressTo::Whole { total_frames } => (frame * 100)
                .checked_div(total_frames)
                .map(|ratio| ratio.min(100) as u32),
            ProgressTo::Segment { combined, index } => combined.frames(index, frame),
        };
        let speed = |lines: &Self, fps: Option<&str>, speed: Option<&str>| match to {
            ProgressTo::Whole { .. } => {
                crate::messages::render::ffmpeg_speed(&lines.fps, &lines.speed)
            }
            ProgressTo::Segment { combined, index } => combined.rate(index, fps, speed),
        };
        let update = match key {
            "frame" => {
                return Some(RenderUpdate::Progress(
                    job_id.to_string(),
                    percent(self.last_frame?)?,
                ));
            }
            "fps" => {
                self.fps = val.to_string();
                speed(self, Some(val), None)
            }
            "speed" => {
                self.speed = val.to_string();
                speed(self, None, Some(val))
            }
            _ => return None,
        };
        Some(RenderUpdate::Speed(job_id.to_string(), update))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(lines: &[&str], frame_count: usize) -> Vec<String> {
        read_to(
            lines,
            Some(ProgressTo::Whole {
                total_frames: frame_count,
            }),
        )
    }

    fn read_to(lines: &[&str], to: Option<ProgressTo<'_>>) -> Vec<String> {
        let mut progress = ProgressLines::default();
        lines
            .iter()
            .filter_map(|l| progress.update_for("3", l, to))
            .map(|u| match u {
                RenderUpdate::Progress(id, p) => format!("{id} progress {p}"),
                RenderUpdate::Speed(id, s) => format!("{id} speed {s}"),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn frame_lines_become_a_percentage_capped_at_100() {
        assert_eq!(
            read(
                &["frame=0\n", "frame=25", " frame = 50 \r\n", "frame=120"],
                100
            ),
            [
                "3 progress 0",
                "3 progress 25",
                "3 progress 50",
                "3 progress 100"
            ]
        );
        // 2 of 3 frames rounds down.
        assert_eq!(read(&["frame=2"], 3), ["3 progress 66"]);
    }

    /// A segment (#1451) counts with the render's other segments, finished
    /// or running beside it (#1512), so the bar runs once across the take;
    /// it stops at 99% for the join still to come.
    #[test]
    fn a_segments_lines_count_with_the_renders_other_segments() {
        use super::super::segment_plan::Segment;
        let segments: Vec<Segment> = (0..4)
            .map(|index| Segment {
                index,
                start_frame: index * 250,
                frames: 250,
            })
            .collect();
        let combined = CombinedProgress::new(1000, &segments, &[0]);
        let second = Some(ProgressTo::Segment {
            combined: &combined,
            index: 1,
        });
        assert_eq!(
            read_to(&["frame=0", "frame=125", "fps=90", "speed=0.3x"], second),
            [
                "3 progress 25",
                "3 progress 37",
                "3 speed 90 fps (0x)",
                "3 speed 90 fps (0.3x)"
            ]
        );
        let third = Some(ProgressTo::Segment {
            combined: &combined,
            index: 2,
        });
        assert_eq!(
            read_to(&["frame=250", "fps=60", "speed=0.2x"], third),
            [
                "3 progress 62",
                "3 speed 150 fps (0.3x), 2 segments at once",
                "3 speed 150 fps (0.5x), 2 segments at once"
            ]
        );
        let fourth = Some(ProgressTo::Segment {
            combined: &combined,
            index: 3,
        });
        combined.finished(1);
        assert_eq!(read_to(&["frame=250"], fourth), ["3 progress 99"]);
    }

    /// The join sends nothing (its row says it is joining) but keeps the
    /// frame count it reached, which it is checked by.
    #[test]
    fn a_run_with_no_scale_sends_nothing_and_keeps_its_last_frame() {
        let mut progress = ProgressLines::default();
        for line in ["frame=300", "fps=900", "speed=30x", "frame=1000"] {
            assert!(progress.update_for("3", line, None).is_none());
        }
        assert_eq!(progress.last_frame, Some(1000));
    }

    #[test]
    fn a_take_with_no_frame_count_or_a_bad_frame_gets_no_percentage() {
        assert!(read(&["frame=10"], 0).is_empty());
        assert!(read(&["frame=N/A", "frame=-1"], 100).is_empty());
    }

    #[test]
    fn fps_and_speed_each_send_the_latest_of_both() {
        assert_eq!(
            read(&["fps=0.0", "speed=1.5x", "fps=240"], 100),
            [
                "3 speed 0.0 fps (0x)",
                "3 speed 1.5x",
                "3 speed 240 fps (1.5x)",
            ]
        );
    }

    #[test]
    fn other_keys_blank_lines_and_lines_without_a_value_are_ignored() {
        assert!(
            read(
                &[
                    "",
                    "  \n",
                    "progress=continue",
                    "out_time=00:00:01",
                    "frame"
                ],
                100
            )
            .is_empty()
        );
    }

    #[test]
    fn a_missing_ffmpeg_points_at_settings() {
        let not_found = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert_eq!(
            spawn_error_text(&not_found),
            "FFmpeg not found. Please install FFmpeg or set a custom path in Settings."
        );
        let other = std::io::Error::other("boom");
        assert_eq!(
            spawn_error_text(&other),
            "Failed to spawn FFmpeg process: boom"
        );
    }

    #[test]
    fn a_blank_stderr_is_no_log() {
        assert_eq!(stderr_text(b" \n"), None);
        assert_eq!(
            stderr_text(b"Unknown encoder\n"),
            Some("Unknown encoder\n".to_string())
        );
    }

    #[test]
    fn a_long_stderr_keeps_its_last_lines() {
        let mut tail = Vec::new();
        for i in 0..5000 {
            push_tail(&mut tail, format!("line {i}\n").as_bytes());
        }
        assert_eq!(tail.len(), STDERR_TAIL_BYTES);
        let text = stderr_text(&tail).unwrap();
        assert!(text.ends_with("line 4999\n"));
        assert!(!text.contains("line 0\n"));
    }

    #[test]
    fn a_character_split_across_reads_is_kept() {
        let bytes = "Fehler: \u{fc}bergr\u{f6}\u{df}e".as_bytes();
        let mut tail = Vec::new();
        // Split inside the two-byte u-umlaut.
        push_tail(&mut tail, &bytes[..9]);
        push_tail(&mut tail, &bytes[9..]);
        assert_eq!(
            stderr_text(&tail).unwrap(),
            "Fehler: \u{fc}bergr\u{f6}\u{df}e"
        );
    }

    #[tokio::test]
    async fn the_log_is_complete_when_the_pipe_closes_after_the_last_write() {
        let (mut tx, rx) = tokio::io::duplex(64);
        let task = collect_stderr(rx);
        tokio::io::AsyncWriteExt::write_all(&mut tx, b"Error: no such filter\n")
            .await
            .unwrap();
        drop(tx);
        assert_eq!(
            finished_stderr(task).await.as_deref(),
            Some("Error: no such filter\n")
        );
    }
}
