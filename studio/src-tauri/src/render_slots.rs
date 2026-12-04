// studio/src-tauri/src/render_slots.rs
//
// How many FFmpegs the render scheduler runs at once and who gets them: the
// cap ("renders at once", or Render While Capturing's, #861), the order
// queued jobs start in (#1438), the runners a running segmented render may
// use for its segments when nothing is queued (#1512), and the thread share
// the renders split the machine by. The decisions are `native`'s
// (`segment_runners::plan_grants`, `thread_share::thread_share`); this file
// keeps the scheduler's book of them.

use super::RenderJobRuntime;
use native::hlcr::renderer::segment_runners::{Runners, SegmentRunners, occupied, plan_grants};
use native::hlcr::renderer::thread_share::{Game, LiveThreadShare, ShareCount, thread_share};
use std::collections::HashMap;

/// What the scheduler may run at once: the batch's own number, or, while a
/// capture runs, Render While Capturing's "Renders at once" (at least one, at most
/// the batch's own number). Each of those renders still gets the threads one
/// of the batch's usual renders would (the scheduler's `thread_share`), so
/// the setting decides how much of the machine the renders take from the
/// game: one render at 4 at once measured ~1/3 of a 16-thread CPU busy.
pub(super) fn concurrency_cap(configured: usize, while_capturing: Option<usize>) -> usize {
    let configured = configured.max(1);
    match while_capturing {
        Some(renders) => configured.min(renders.max(1)),
        None => configured,
    }
}

/// The order queued jobs start in, given each one's index in the list and
/// whether its take is on the drive a held capture waits on: those first,
/// since only they free its room (#1438), then the rest, each in list order.
pub(super) fn start_order(queued: impl IntoIterator<Item = (usize, bool)>) -> Vec<usize> {
    let (first, rest): (Vec<_>, Vec<_>) = queued.into_iter().partition(|&(_, on)| on);
    first.into_iter().chain(rest).map(|(i, _)| i).collect()
}

/// The thread share for `renders` running: that many, or while a capture
/// records, the batch's own `batch_renders` (`thread_share`, #1512).
///
/// Renders, not runners: a render's extra segments (#1512) each take the
/// render's whole share, so while several run they ask more threads than the
/// machine has, and the one still running when the others end has every
/// thread its render had rather than a third of them. An FFmpeg's threads are
/// fixed when it starts. Measured on 16 threads (ProRes 422, FFmpeg 7.1.1,
/// three renders at once, one 10,500-frame): the long render's tail after the
/// short ones ended was 207 s one segment at a time, 228 s with the extra
/// segments' threads split by runners, 185 s split by renders.
pub(super) fn share_for(renders: usize, batch_renders: usize, game: Game) -> usize {
    thread_share(ShareCount {
        running: renders,
        batch_renders,
        game,
    })
}

/// The runners of each job this scheduler run started, by job id (#1512).
/// Kept by the scheduler's own task, so it needs no lock of its own.
#[derive(Default)]
pub(super) struct RunnerBook {
    by_job: HashMap<String, SegmentRunners>,
}

impl RunnerBook {
    /// New runners for job `job_id` starting now, granted one.
    pub(super) fn link(&mut self, job_id: &str) -> SegmentRunners {
        let runners = SegmentRunners::linked();
        self.by_job.insert(job_id.to_string(), runners.clone());
        runners
    }

    /// Each Rendering job's runners as they are now, in list order; one
    /// runner for a job this run didn't start. Forgets jobs no longer
    /// rendering.
    fn rendering(&mut self, jobs: &[RenderJobRuntime]) -> Vec<(String, Runners)> {
        let rendering: Vec<(String, Runners)> = jobs
            .iter()
            .filter(|j| j.status == "Rendering")
            .map(|j| {
                let now = self.by_job.get(&j.id).and_then(SegmentRunners::snapshot);
                (j.id.clone(), now.unwrap_or_default())
            })
            .collect();
        self.by_job
            .retain(|id, _| rendering.iter().any(|(rendering, _)| rendering == id));
        rendering
    }

    /// The runners the Rendering jobs take now: what a queued job has to fit
    /// beside under the cap.
    pub(super) fn occupied(&mut self, jobs: &[RenderJobRuntime]) -> usize {
        let runners: Vec<Runners> = self.rendering(jobs).into_iter().map(|(_, r)| r).collect();
        occupied(&runners)
    }

    /// Grants the Rendering jobs their runners for the next pass: every one
    /// back to one while a job is queued (queued work comes first), else
    /// the free runners to the segmented renders that can use them
    /// ([`plan_grants`]). The thread share for the renders running
    /// ([`share_for`]) is set on `share` first, so a segment started on a
    /// new grant already counts its threads by it. Returns the runners
    /// planned.
    pub(super) fn regrant(
        &mut self,
        jobs: &[RenderJobRuntime],
        cap: usize,
        share: (&LiveThreadShare, usize, Game),
    ) -> usize {
        let rendering = self.rendering(jobs);
        let states: Vec<Runners> = rendering.iter().map(|(_, r)| *r).collect();
        let grants = if jobs.iter().any(|j| j.status == "Queued") {
            vec![1; states.len()]
        } else {
            plan_grants(cap, &states)
        };
        let planned: Vec<Runners> = states
            .iter()
            .zip(&grants)
            .map(|(state, &granted)| Runners { granted, ..*state })
            .collect();
        let runners = occupied(&planned);
        let (live, batch_renders, game) = share;
        live.set(share_for(rendering.len(), batch_renders, game));
        for ((id, _), granted) in rendering.iter().zip(grants) {
            if let Some(job) = self.by_job.get(id) {
                job.grant(granted);
            }
        }
        runners
    }
}

#[cfg(test)]
mod tests {
    use super::super::autosave::fixtures::{autosave_job, session};
    use super::super::autosave::recovered_jobs;
    use super::*;
    use native::hlcr::autosave::RenderJobStatus as AutosaveJobStatus;
    use native::hlcr::renderer::segment_runners::RunnerSlot;

    #[test]
    fn renders_while_a_capture_runs_follow_the_setting_within_the_batchs_own_number() {
        assert_eq!(concurrency_cap(4, None), 4);
        assert_eq!(concurrency_cap(4, Some(1)), 1);
        assert_eq!(concurrency_cap(4, Some(3)), 3);
        // Never more than the Render tab's own number, never none.
        assert_eq!(concurrency_cap(2, Some(4)), 2);
        assert_eq!(concurrency_cap(4, Some(0)), 1);
        assert_eq!(concurrency_cap(0, None), 1);
        assert_eq!(concurrency_cap(0, Some(1)), 1);
    }

    /// #1438: while a capture holds for room on one drive, queued renders of
    /// takes there start first; the rest keep their order behind them.
    #[test]
    fn renders_that_free_the_held_drive_start_first() {
        assert_eq!(
            start_order([(0, false), (2, true), (3, false), (5, true)]),
            vec![2, 5, 0, 3]
        );
        assert_eq!(start_order([(1, false), (4, false)]), vec![1, 4]);
        assert!(start_order([]).is_empty());
    }

    /// Three jobs with the given statuses.
    fn jobs_with(statuses: [&str; 3]) -> Vec<RenderJobRuntime> {
        let mut jobs = recovered_jobs(&session(vec![
            autosave_job("a", AutosaveJobStatus::Pending, true),
            autosave_job("b", AutosaveJobStatus::Pending, true),
            autosave_job("c", AutosaveJobStatus::Pending, true),
        ]));
        for (job, status) in jobs.iter_mut().zip(statuses) {
            job.status = status.to_string();
        }
        jobs
    }

    /// #861: while a capture records, the share stays the batch's however
    /// many are left; otherwise it is the renders running.
    #[test]
    fn the_share_is_the_renders_running_or_the_batchs_while_capturing() {
        assert_eq!(share_for(3, 3, Game::Idle), 3);
        assert_eq!(share_for(1, 3, Game::Idle), 1);
        assert_eq!(share_for(0, 3, Game::Idle), 1);
        assert_eq!(share_for(1, 3, Game::Capturing), 3);
    }

    /// The scheduler's book with every Rendering job linked, and the long
    /// one (index `long`) as `run_segmented` has it: one segment running
    /// (the slot returned, held by the test), `unstarted` still to start.
    fn book_for(
        jobs: &[RenderJobRuntime],
        long: usize,
        unstarted: usize,
    ) -> (RunnerBook, RunnerSlot) {
        let mut book = RunnerBook::default();
        let mut slot = None;
        for (i, job) in jobs.iter().enumerate() {
            let runners = book.link(&job.id);
            if i == long {
                slot = runners.try_start();
                runners.set_unstarted(unstarted);
            }
        }
        (book, slot.expect("one runner is always granted"))
    }

    /// The case #1512 is about: the two short renders have finished, the long
    /// one has three segments to start, 3 at once: it gets all 3 runners,
    /// and the thread share counts renders, so each of its segments takes
    /// every thread: the one running last keeps them all.
    #[test]
    fn a_lone_long_render_gets_the_free_runners_and_the_share_counts_renders() {
        let jobs = jobs_with(["Finished", "Rendering", "Finished"]);
        let (mut book, _running) = book_for(&jobs, 1, 3);
        let live = LiveThreadShare::new(3);
        assert_eq!(book.regrant(&jobs, 3, (&live, 3, Game::Idle)), 3);
        assert_eq!(live.current(), Some(1));
        let runners = book.by_job.get(&jobs[1].id).unwrap().snapshot().unwrap();
        assert_eq!(runners.granted, 3);
        // A queued job can't start beside it until those runners free up.
        assert_eq!(book.occupied(&jobs), 3);
    }

    /// A queued job puts every grant back to one: its render starts as the
    /// extra segments end.
    #[test]
    fn a_queued_job_takes_the_runners_back() {
        let mut jobs = jobs_with(["Finished", "Rendering", "Finished"]);
        let (mut book, _running) = book_for(&jobs, 1, 3);
        let live = LiveThreadShare::new(3);
        book.regrant(&jobs, 3, (&live, 3, Game::Idle));
        jobs[2].status = "Queued".to_string();
        assert_eq!(book.regrant(&jobs, 3, (&live, 3, Game::Idle)), 1);
        let runners = book.by_job.get(&jobs[1].id).unwrap().snapshot().unwrap();
        assert_eq!(runners.granted, 1);
        assert_eq!(book.occupied(&jobs), 1);
    }

    /// While a capture records the runners stay within its "Renders at
    /// once" cap and each keeps the batch's usual share (#861).
    #[test]
    fn while_capturing_runners_stay_in_the_cap_with_the_batchs_share() {
        let jobs = jobs_with(["Finished", "Rendering", "Finished"]);
        let (mut book, _running) = book_for(&jobs, 1, 3);
        let live = LiveThreadShare::new(4);
        assert_eq!(book.regrant(&jobs, 2, (&live, 4, Game::Capturing)), 2);
        assert_eq!(live.current(), Some(4));
    }

    /// Jobs that stopped rendering leave the book; a Rendering job this run
    /// didn't start counts one runner.
    #[test]
    fn the_book_forgets_jobs_that_ended_and_counts_strangers_as_one() {
        let mut jobs = jobs_with(["Rendering", "Rendering", "Rendering"]);
        let mut book = RunnerBook::default();
        book.link(&jobs[0].id);
        assert_eq!(book.occupied(&jobs), 3);
        jobs[0].status = "Finished".to_string();
        assert_eq!(book.occupied(&jobs), 2);
        assert!(book.by_job.is_empty());
    }
}
