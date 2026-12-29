//! Running Combine Clips' FFmpegs: the join, reading a clip from end to end,
//! and asking what is in one. Each sees Cancel at once, and none waits for
//! ever for an FFmpeg that stands still (`ffmpeg_stall`).

use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;
use tokio::time::MissedTickBehavior;

use super::{ClipInfo, cancelled_error, out_time_us, probe_within};
use crate::hlcr::ffmpeg_stall::{AfterStall, Run, StallLimit, StoodStill, end};
use crate::messages::ffmpeg_stall as msg;

/// The FFmpeg one combine runs, and what ends its runs early.
#[derive(Clone, Copy)]
pub(super) struct Ffmpeg<'a> {
    pub(super) path: &'a Path,
    pub(super) cancel: &'a AtomicBool,
    pub(super) limit: StallLimit,
}

/// One FFmpeg run with a `-progress` report on its stdout.
pub(super) struct Pass<'a> {
    pub(super) args: &'a [String],
    /// What it is, as its activity log line starts.
    pub(super) who: String,
    /// What it is on Studio's way out (`messages::FFMPEG_*`).
    pub(super) what: &'static str,
    /// The file it writes, if it writes one.
    pub(super) output: Option<PathBuf>,
}

/// An FFmpeg that has exited.
pub(super) struct Exited {
    pub(super) status: ExitStatus,
    /// What it printed as errors.
    pub(super) log: String,
    /// The last time in its report, in seconds.
    pub(super) reported_secs: f64,
}

/// How one try of a pass went.
enum Once {
    Exited(Exited),
    /// It stood still, and was ended.
    StoodStill(StoodStill),
}

/// Returns once `cancel` is set.
async fn cancelled(cancel: &AtomicBool) {
    while !cancel.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(16)).await;
    }
}

impl Ffmpeg<'_> {
    /// [`super::probe`] that Cancel ends.
    pub(super) async fn probe(&self, clip: &Path) -> Result<ClipInfo, String> {
        #[cfg(test)]
        let _going = crate::hlcr::ffmpeg_stall::for_tests::Going::new(&format!("reading {clip:?}"));
        tokio::select! {
            info = probe_within(self.path, clip, self.limit.0) => info,
            // Giving the question up ends its FFmpeg.
            () = cancelled(self.cancel) => Err(cancelled_error()),
        }
    }

    /// Runs `pass` until it exits, once more if it stands still. `reported`
    /// gets each time in its report, in microseconds. An error when it can't
    /// be started, is cancelled or stood still twice; what it wrote may be
    /// there then.
    pub(super) async fn run(
        &self,
        pass: Pass<'_>,
        mut reported: impl FnMut(u64),
    ) -> Result<Exited, String> {
        let run = Run {
            who: pass.who,
            work: msg::Work::Combine,
            output: pass.output,
            limit: self.limit,
        };
        let mut tried_before = false;
        loop {
            let once = self.once(&run, pass.args, pass.what, &mut reported).await?;
            let still = match once {
                Once::Exited(exited) => return Ok(exited),
                Once::StoodStill(still) => still,
            };
            match run.after_stall(&still, tried_before).await {
                AfterStall::TryAgain => tried_before = true,
                AfterStall::GiveUp(message) => return Err(message),
            }
        }
    }

    async fn once(
        &self,
        run: &Run,
        args: &[String],
        what: &'static str,
        reported: &mut impl FnMut(u64),
    ) -> Result<Once, String> {
        let ffmpeg = self.path;
        let mut cmd = Command::new(ffmpeg);
        #[cfg(target_os = "windows")]
        cmd.creation_flags(crate::sys::CREATE_NO_WINDOW);
        cmd.kill_on_drop(true)
            .args(args)
            // As in the renderer's `ffmpeg_command`: FFmpeg watches its stdin.
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = crate::sys::child_job::spawn_ending_with_studio(&mut cmd, what)
            .map_err(|e| crate::messages::labeled("FFmpeg", e))?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        // Read on a task of its own, so a full pipe can't stop FFmpeg.
        let errors = tokio::spawn(async move {
            let mut bytes = Vec::new();
            if let Some(mut stderr) = stderr {
                let _ = stderr.read_to_end(&mut bytes).await;
            }
            String::from_utf8_lossy(&bytes).trim().to_string()
        });
        let mut lines = stdout.map(|stdout| BufReader::new(stdout).lines());
        let mut watch = run.watch(&child);
        let mut last_us = 0;
        let mut turn = tokio::time::interval(Duration::from_millis(16));
        // Not a turn for each one missed while the PC slept.
        turn.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let status = loop {
            tokio::select! {
                line = next_line(&mut lines) => {
                    watch.line(&line);
                    if let Some(us) = out_time_us(&line) {
                        last_us = us;
                        reported(us);
                    }
                }
                // Once its report has closed: the last line says how far it got.
                status = child.wait(), if lines.is_none() => {
                    break status.map_err(|e| crate::messages::labeled("FFmpeg", e))?;
                }
                _ = turn.tick() => {
                    if self.cancel.load(Ordering::Relaxed) {
                        if !end(&mut child).await {
                            crate::log_markdown(&msg::cancelled_not_ended(&run.who));
                        }
                        return Err(cancelled_error());
                    }
                    if let Some(still) = watch.turn().await {
                        return Ok(Once::StoodStill(still.end(&mut child).await));
                    }
                }
            }
        };
        Ok(Once::Exited(Exited {
            status,
            log: errors.await.unwrap_or_default(),
            reported_secs: last_us as f64 / 1_000_000.0,
        }))
    }
}

/// The next line of `lines`, which become `None` where they end; never
/// returns after that.
async fn next_line(
    lines: &mut Option<tokio::io::Lines<BufReader<tokio::process::ChildStdout>>>,
) -> String {
    if let Some(reading) = lines {
        // A pipe that can't be read any more has ended too.
        if let Ok(Some(line)) = reading.next_line().await {
            return line;
        }
        *lines = None;
    }
    std::future::pending().await
}
