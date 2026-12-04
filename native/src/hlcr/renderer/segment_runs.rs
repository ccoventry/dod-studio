//! Running a segmented render's segments (#1451), several at once on the
//! runners the scheduler grants it (#1512): which segment starts when, how
//! one segment is rendered and counted, and what the first one to end other
//! than finished says about the render. Moved out of `segmented.rs`, which
//! keeps the segment folder, the join and the render's start and end.

use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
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
/// it, for runners it asks back, and for Cancel between its segments.
const RUNNER_POLL: std::time::Duration = std::time::Duration::from_millis(200);

/// One segment running: its index and how it went, once it has.
type Running<'a> = Pin<Box<dyn Future<Output = (usize, Step)> + Send + 'a>>;

/// What every segment of one run shares: the job, the render's segments and
/// the row's progress.
pub(super) struct SegmentRun<'a> {
    pub(super) job: &'a RenderJob,
    pub(super) segments: &'a [Segment],
    pub(super) progress: &'a CombinedProgress,
}

/// How [`run_segments`] went: the frames its segments rendered, and the end
/// that decides how the render went ([`deciding_end`]), with its segment.
pub(super) struct Ran {
    pub(super) rendered_frames: usize,
    pub(super) first_end: Option<(usize, Step)>,
}

/// Of the segments that ended other than finished, the one that says how
/// the render went: the earliest in the take. A segment that came out short
/// before a later one failed sends the take to one piece, as it would with
/// one runner, where the later one would never have started (review of
/// #1512).
pub(super) fn deciding_end(ends: Vec<(usize, Step)>) -> Option<(usize, Step)> {
    ends.into_iter().min_by_key(|(index, _)| *index)
}

/// Renders the segments `board` has not finished, as many at once as the
/// job's runners allow, each by `render_one` (the segment, its FFmpeg
/// threads, and a stop flag it ends early on, as on Cancel), and returns
/// once none is running.
///
/// A segment ending other than finished starts nothing more and stops the
/// segments after it; the ones before it run to their end, since one of
/// them coming out short decides the render ([`deciding_end`]). While the
/// scheduler reclaims runners for a queued render, the newest segments past
/// the grant are stopped and go back to be rendered later. A segment that
/// ends Studio's way returns at once: the way out has ended every FFmpeg.
pub(super) async fn run_segments<'a, F, Fut>(
    run: &SegmentRun<'a>,
    board: &mut SegmentBoard,
    threads: &mut SegmentThreads,
    render_one: F,
) -> Ran
where
    F: Fn(Segment, usize, Arc<AtomicBool>) -> Fut,
    Fut: Future<Output = Step> + Send + 'a,
{
    let job = run.job;
    let runners = job.config.segment_runners.for_render();
    let mut running: Vec<Running<'a>> = Vec::new();
    // Each running segment's stop flag, in the order they started.
    let mut started: Vec<(usize, Arc<AtomicBool>)> = Vec::new();
    // Stopped for an earlier segment's end, or given back to the scheduler.
    let mut stopped_after_end: HashSet<usize> = HashSet::new();
    let mut given_back: HashSet<usize> = HashSet::new();
    let mut ends: Vec<(usize, Step)> = Vec::new();
    let mut rendered_frames = 0;
    let mut most_at_once = 1;
    let mut poll = tokio::time::interval(RUNNER_POLL);
    loop {
        let stopping =
            !ends.is_empty() || job.cancel.load(Ordering::Relaxed) || super::is_exiting();
        if !stopping {
            while let Some(index) = board.next_to_start() {
                let Some(slot) = runners.try_start() else {
                    break;
                };
                board.start(index);
                let stop = Arc::new(AtomicBool::new(false));
                started.push((index, stop.clone()));
                let segment_run = render_one(run.segments[index], threads.for_segment(index), stop);
                running.push(Box::pin(async move {
                    let step = segment_run.await;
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
            let want = runners.to_give_back().saturating_sub(given_back.len());
            if want > 0 {
                let newest: Vec<usize> = started
                    .iter()
                    .rev()
                    .map(|(index, _)| *index)
                    .filter(|index| !given_back.contains(index))
                    .take(want)
                    .collect();
                for index in newest {
                    stop_segment(&started, index);
                    given_back.insert(index);
                }
                crate::log_markdown(&msg::segments_given_back(&job.job_id, given_back.len()));
            }
        }
        // A render stopping starts nothing more: it asks for no runner.
        runners.set_unstarted(if stopping { 0 } else { board.unstarted() });
        if running.is_empty() {
            return Ran {
                rendered_frames,
                first_end: deciding_end(ends),
            };
        }
        tokio::select! {
            (index, step) = next_to_end(&mut running) => {
                started.retain(|(i, _)| *i != index);
                let was_given_back = given_back.remove(&index);
                let was_stopped = stopped_after_end.remove(&index);
                match step {
                    Step::Next => {
                        board.finish(index);
                        run.progress.finished(index);
                        rendered_frames += run.segments[index].frames;
                    }
                    Step::Exiting => {
                        return Ran {
                            rendered_frames,
                            first_end: Some((index, Step::Exiting)),
                        };
                    }
                    // Given back: rendered again once a runner is free.
                    _ if was_given_back => {
                        board.requeue(index);
                        run.progress.given_back(index);
                    }
                    Step::Ended(RunEnd::Cancelled) if was_stopped => {
                        run.progress.dropped(index);
                    }
                    end => {
                        run.progress.dropped(index);
                        for (later, _) in started.iter().filter(|(i, _)| *i > index) {
                            stopped_after_end.insert(*later);
                        }
                        for later in stopped_after_end.iter() {
                            stop_segment(&started, *later);
                        }
                        ends.push((index, end));
                    }
                }
            },
            _ = poll.tick() => {}
        }
    }
}

/// Sets the stop flag of running segment `index`.
fn stop_segment(started: &[(usize, Arc<AtomicBool>)], index: usize) {
    if let Some((_, stop)) = started.iter().find(|(i, _)| *i == index) {
        stop.store(true, Ordering::Relaxed);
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
    /// It ended without a segment (cancelled, stopped, failed, or its file
    /// couldn't be named), its partial file removed.
    Ended(RunEnd),
}

/// Renders one segment of `render` into its file with `threads` FFmpeg
/// threads, its progress shown with the run's others, and counts its
/// frames. `stop` ends it early, as Cancel does: an earlier segment ended
/// other than finished, or its runner is given back.
pub(super) async fn render_segment(
    run: &SegmentRun<'_>,
    render: &SegmentedRender<'_>,
    segment: Segment,
    threads: usize,
    stop: Arc<AtomicBool>,
) -> Step {
    let job = run.job;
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
        combined: run.progress,
        index: segment.index,
    };
    match run_to_end(job, args, &job.take_folder, Some(to), Some(&stop)).await {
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

#[cfg(test)]
#[path = "segment_runs_tests.rs"]
mod tests;
