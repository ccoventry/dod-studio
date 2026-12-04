//! Running a segmented render's segments (#1451), several at once on the
//! runners the scheduler grants it (#1512): which segment starts when, how
//! one segment is rendered and counted, and what the first one to end other
//! than finished says about the render. Moved out of `segmented.rs`, which
//! keeps the segment folder, the join and the render's start and end.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Poll;

use super::RenderJob;
use super::clip_frames::count_frames;
use super::ffmpeg_run::{ProgressTo, RunEnd, run_to_end};
use super::partial_output;
use super::remove_partial_output;
use super::segment_board::{CombinedProgress, SegmentBoard};
use super::segment_plan::{Segment, SegmentArgs};
use super::segmented::{FrameCheck, SegmentedRender, check_frames, flush_to_disk};
use super::thread_share::SegmentThreads;
use crate::messages::render as msg;

/// How often a segmented render looks for a runner the scheduler freed for
/// it, and for Cancel between its segments.
const RUNNER_POLL: std::time::Duration = std::time::Duration::from_millis(200);

/// One segment running: its index and how it went, once it has.
type Running<'a> = Pin<Box<dyn Future<Output = (usize, Step)> + Send + 'a>>;

/// How [`run_segments`] went: the frames its segments rendered, and the
/// first segment that ended other than finished, with its index.
pub(super) struct Ran {
    pub(super) rendered_frames: usize,
    pub(super) first_end: Option<(usize, Step)>,
}

/// Renders the segments `board` has not finished, as many at once as the
/// job's runners allow, until none is left or one ends other than finished
/// (or Cancel is seen), and returns once none is running. A segment that
/// ends Studio's way returns at once: the way out has ended every FFmpeg.
pub(super) async fn run_segments(
    job: &RenderJob,
    render: &SegmentedRender<'_>,
    segments: &[Segment],
    board: &mut SegmentBoard,
    threads: &mut SegmentThreads,
    progress: &CombinedProgress,
) -> Ran {
    let runners = job.config.segment_runners.for_render();
    // Set when a segment fails or comes out short: the others stop too.
    let siblings = AtomicBool::new(false);
    let mut running: Vec<Running<'_>> = Vec::new();
    let mut ran = Ran {
        rendered_frames: 0,
        first_end: None,
    };
    let mut most_at_once = 1;
    let mut poll = tokio::time::interval(RUNNER_POLL);
    loop {
        let stopping =
            ran.first_end.is_some() || job.cancel.load(Ordering::Relaxed) || super::is_exiting();
        if !stopping {
            while let Some(index) = board.next_to_start() {
                let Some(slot) = runners.try_start() else {
                    break;
                };
                board.start(index);
                let segment = segments[index];
                let threads_now = threads.for_segment(index);
                let siblings = &siblings;
                running.push(Box::pin(async move {
                    let step =
                        render_segment(job, render, segment, threads_now, progress, siblings).await;
                    drop(slot);
                    (index, step)
                }));
            }
            if board.running() > most_at_once {
                most_at_once = board.running();
                crate::log_markdown(&msg::segments_at_once(
                    &job.job_id,
                    most_at_once,
                    board.unstarted(),
                ));
            }
        }
        // A render stopping starts nothing more: it asks for no runner.
        runners.set_unstarted(if stopping { 0 } else { board.unstarted() });
        if running.is_empty() {
            return ran;
        }
        tokio::select! {
            (index, step) = next_to_end(&mut running) => match step {
                Step::Next => {
                    board.finish(index);
                    progress.finished(index);
                    ran.rendered_frames += segments[index].frames;
                }
                Step::Exiting => {
                    ran.first_end = Some((index, Step::Exiting));
                    return ran;
                }
                end => {
                    progress.dropped(index);
                    // The segments stopped for it end Cancelled: only the
                    // first end says how the render went.
                    if ran.first_end.is_none() {
                        siblings.store(true, Ordering::Relaxed);
                        ran.first_end = Some((index, end));
                    }
                }
            },
            _ = poll.tick() => {}
        }
    }
}

/// The first of `running` to end, taken out of it: its index and how it
/// went. Never ends while `running` is empty.
fn next_to_end<'r, 'a>(
    running: &'r mut Vec<Running<'a>>,
) -> impl Future<Output = (usize, Step)> + 'r
where
    'a: 'r,
{
    std::future::poll_fn(move |cx| {
        for i in 0..running.len() {
            if let Poll::Ready(ended) = running[i].as_mut().poll(cx) {
                drop(running.swap_remove(i));
                return Poll::Ready(ended);
            }
        }
        Poll::Pending
    })
}

/// How rendering one segment went.
#[derive(Debug)]
pub(super) enum Step {
    /// It is on disk under its finished name.
    Next,
    /// It holds only this many frames: the take ends early there.
    Short(usize),
    /// Studio is closing: nothing is sent, the finished segments stay.
    Exiting,
    /// It ended without a segment (cancelled, stopped beside a failed one,
    /// failed, or its file couldn't be named), its partial file removed.
    Ended(RunEnd),
}

/// Renders one segment into its file with `threads` FFmpeg threads, its
/// progress shown with the render's others (`progress`), and counts its
/// frames. `siblings` stops it when another segment of the render failed.
async fn render_segment(
    job: &RenderJob,
    render: &SegmentedRender<'_>,
    segment: Segment,
    threads: usize,
    progress: &CombinedProgress,
    siblings: &AtomicBool,
) -> Step {
    let held = partial_output::in_flight().hold(render.folder.segment_file(segment.index));
    let args = SegmentArgs {
        clip: &job.clip,
        plan: render.plan,
        segment,
        encode: render.encode,
        threads,
        out_file: &held.partial,
    }
    .to_args();
    let to = ProgressTo::Segment {
        combined: progress,
        index: segment.index,
    };
    match run_to_end(job, args, &job.take_folder, Some(to), Some(siblings)).await {
        RunEnd::Succeeded { last_frame } => {
            let container = count_frames(&held.partial, render.encode.file_ext);
            if let FrameCheck::Short(frames) = check_frames(container, last_frame, segment.frames) {
                remove_partial_output(&held.partial).await;
                return Step::Short(frames);
            }
            flush_to_disk(&held.partial).await;
            match partial_output::in_flight().finish(&held) {
                Ok(_) => Step::Next,
                Err(e) => {
                    let message =
                        msg::rename_failed(held.partial.display(), held.out_file.display(), e);
                    remove_partial_output(&held.partial).await;
                    Step::Ended(RunEnd::Failed(message))
                }
            }
        }
        // The finished segments stay; Studio's way out removes this one.
        RunEnd::Exiting => Step::Exiting,
        end => {
            remove_partial_output(&held.partial).await;
            Step::Ended(end)
        }
    }
}
