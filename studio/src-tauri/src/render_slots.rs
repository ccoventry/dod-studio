// studio/src-tauri/src/render_slots.rs
//
// How many FFmpegs the render scheduler runs at once and who gets them: the
// cap ("renders at once", or Render While Capturing's, #861), the order
// queued jobs start in (#1438) and the start each is given, the runners a running segmented render may
// use for its segments when nothing is queued (#1512), and the thread share
// the renders split the machine by. The decisions are `native`'s
// (`segment_runners::plan_grants`, `thread_share::thread_share`); this file
// keeps the scheduler's book of them.

use super::RenderJobRuntime;
use lock_recover::{read_or_recover, write_or_recover};
use native::hlcr::renderer::segment_runners::{
    Runners, SegmentRunners, must_reclaim, occupied, plan_grants, raise_within, runner_budget,
};
use native::hlcr::renderer::thread_share::{Game, LiveThreadShare, ShareCount, thread_share};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// "Max Concurrent Renders" as Settings saved it last; `None` until Settings
/// load. A batch's config carries the number of the last scan, so without
/// this a player who lowers it and retries gets the old number again. When
/// the page couldn't load Settings it saves nothing (`settings_sync.js`), so
/// the box changes nothing until Studio restarts, like the FFmpeg path and
/// the export folders.
#[derive(Clone, Default)]
pub(crate) struct LiveRendersAtOnce(Arc<RwLock<Option<usize>>>);

impl LiveRendersAtOnce {
    /// Settings were loaded or saved with `renders`. Returns the number when
    /// that changed it, for the activity log. Held to the 1 to 8 the scan's
    /// payload is (`render_scan_payload.js`).
    pub(crate) fn saved(&self, renders: i32) -> Option<usize> {
        let renders = renders.clamp(1, 8) as usize;
        let before = write_or_recover(&self.0).replace(renders);
        (before != Some(renders)).then_some(renders)
    }

    /// The number a batch renders at now; `queued_with` while Settings
    /// haven't loaded.
    pub(super) fn now(&self, queued_with: usize) -> usize {
        read_or_recover(&self.0).unwrap_or(queued_with)
    }
}

/// What the scheduler may run at once: the batch's own number, or, while a
/// capture runs, Render While Capturing's "Renders at once" (at least one, at most
/// the batch's own number). Each of those renders still gets the threads one
/// of the batch's usual renders would (the scheduler's `thread_share`), so
/// the setting decides how much of the machine the renders take from the
/// game: one render at 4 at once measured ~1/3 of a 16-thread CPU busy in
/// the app with `prores_ks`. FFmpeg alone at 4 threads, ProRes 422 at
/// 1440p 300 fps: `prores_aw` keeps 22% of the CPU busy against `prores_ks`'s
/// 16% (#1914), so a render beside a capture takes a little more from the
/// game than before, for about a third of the time (one 2 s clip alone: 8.9 s
/// against 24.3 s).
pub(super) fn concurrency_cap(configured: usize, while_capturing: Option<usize>) -> usize {
    let configured = configured.max(1);
    match while_capturing {
        Some(renders) => configured.min(renders.max(1)),
        None => configured,
    }
}

/// When the render that starts at `now` is said to have started: later than
/// `last`, the one before it, whose place it takes. Renders started in one
/// pass share the clock's millisecond, and a video is known by its render's
/// start and stream (`render_locate`), so each has its own.
pub(super) fn next_start_ms(last: &mut u64, now: u64) -> u64 {
    *last = now.max(*last + 1);
    *last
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
/// segments' threads split by runners, 185 s split by renders. Again with
/// `prores_aw` (#1914; six 10 s segments of a 1440p 300 fps take, FFmpeg
/// alone): 163 s one at a time, 171 s split by runners, 158 s split by
/// renders, so splitting by renders still holds.
pub(super) fn share_for(renders: usize, batch_renders: usize, game: Game) -> usize {
    thread_share(ShareCount {
        running: renders,
        batch_renders,
        game,
    })
}

/// Where the thread share goes and what it is counted from: the live share
/// the jobs follow, the batch's own "renders at once" and whether a capture
/// records (#861).
pub(super) struct ShareFor<'a> {
    pub(super) live: &'a LiveThreadShare,
    pub(super) batch_renders: usize,
    pub(super) game: Game,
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

    /// Forgets the jobs no longer rendering. Once a pass, before the rest.
    pub(super) fn forget_ended(&mut self, jobs: &[RenderJobRuntime]) {
        self.by_job
            .retain(|id, _| jobs.iter().any(|j| &j.id == id && j.status == "Rendering"));
    }

    /// Each Rendering job's runners as they are now, in list order; one
    /// runner for a job this run didn't start.
    fn rendering(&self, jobs: &[RenderJobRuntime]) -> Vec<(String, Runners)> {
        jobs.iter()
            .filter(|j| j.status == "Rendering")
            .map(|j| {
                let now = self.by_job.get(&j.id).and_then(SegmentRunners::snapshot);
                (j.id.clone(), now.unwrap_or_default())
            })
            .collect()
    }

    /// The runners the Rendering jobs take now: what a queued job has to fit
    /// beside under the cap.
    pub(super) fn occupied(&self, jobs: &[RenderJobRuntime]) -> usize {
        let runners: Vec<Runners> = self.rendering(jobs).into_iter().map(|(_, r)| r).collect();
        occupied(&runners)
    }

    /// Grants the Rendering jobs their runners for the next pass: the pass's
    /// budget ([`runner_budget`]: the cap less one runner per queued job, and
    /// no extras while a capture records) goes to the segmented renders that
    /// can use it ([`plan_grants`]). When the renders, once the lowered grants
    /// are in, still hold more than the budget, they stop the extra segments
    /// past their grant now ([`SegmentRunners::reclaim`]), so a queued job
    /// starts within a poll and a lowered cap or a recording capture is never
    /// passed for a segment's render time (#1698). The lowered grants are written first and
    /// the raised ones only from what is free after them
    /// ([`raise_within`]), so a render starting more under its old grant
    /// meanwhile never takes the cap past for a segment. The thread share
    /// for the renders running ([`share_for`]) is set before any grant, so
    /// a segment started on a new grant already counts its threads by it.
    /// Returns the runners in use once the grants are in.
    pub(super) fn regrant(
        &self,
        jobs: &[RenderJobRuntime],
        cap: usize,
        share: ShareFor<'_>,
    ) -> usize {
        let before = self.rendering(jobs);
        let states: Vec<Runners> = before.iter().map(|(_, r)| *r).collect();
        let queued = jobs.iter().filter(|j| j.status == "Queued").count();
        let recording = share.game == Game::Capturing;
        let budget = runner_budget(cap, queued, recording, states.len());
        let target = plan_grants(budget, &states);
        share
            .live
            .set(share_for(before.len(), share.batch_renders, share.game));
        self.lower(&before, &target);
        let after = self.rendering(jobs);
        let now: Vec<Runners> = after.iter().map(|(_, r)| *r).collect();
        let reclaim = must_reclaim(budget, &now);
        for (id, _) in &after {
            if let Some(job) = self.by_job.get(id) {
                job.reclaim(reclaim);
            }
        }
        let raised = raise_within(budget, &now, &target);
        for ((id, now), granted) in after.iter().zip(raised) {
            if granted > now.granted
                && let Some(job) = self.by_job.get(id)
            {
                job.grant(granted);
            }
        }
        self.occupied(jobs)
    }

    /// Writes each grant that `target` lowers; raised ones wait for
    /// [`raise_within`].
    fn lower(&self, before: &[(String, Runners)], target: &[usize]) {
        for ((id, now), &target) in before.iter().zip(target) {
            if target < now.granted
                && let Some(job) = self.by_job.get(id)
            {
                job.grant(target);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::autosave::fixtures::{autosave_job, session};
    use super::super::autosave::recovered_jobs;
    use super::*;
    use native::hlcr::autosave::RenderJobStatus as AutosaveJobStatus;
    use native::hlcr::renderer::segment_runners::RunnerSlot;

    /// The scheduler's copy sees a save made after the batch started, held to
    /// what the Render tab allows.
    #[test]
    fn a_number_saved_mid_batch_replaces_the_one_the_batch_was_queued_with() {
        let settings_side = LiveRendersAtOnce::default();
        let scheduler_side = settings_side.clone();
        assert_eq!(scheduler_side.now(4), 4, "Settings not loaded yet");
        assert_eq!(settings_side.saved(4), Some(4));
        assert_eq!(settings_side.saved(4), None, "the same number is no change");
        assert_eq!(settings_side.saved(2), Some(2));
        assert_eq!(scheduler_side.now(4), 2);
        settings_side.saved(0);
        assert_eq!(scheduler_side.now(4), 1);
        settings_side.saved(40);
        assert_eq!(scheduler_side.now(4), 8);
    }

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

    /// A video is told to be a take's by when its render started and its stream,
    /// so two takes whose renders start in one pass must not share a start.
    #[test]
    fn renders_started_together_each_have_their_own_start() {
        let mut last = 0;
        let starts: Vec<u64> = [1_000, 1_000, 1_000, 1_001, 5_000, 4_000]
            .map(|now| next_start_ms(&mut last, now))
            .to_vec();
        assert_eq!(starts, [1_000, 1_001, 1_002, 1_003, 5_000, 5_001]);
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

    fn share(live: &LiveThreadShare, batch_renders: usize, game: Game) -> ShareFor<'_> {
        ShareFor {
            live,
            batch_renders,
            game,
        }
    }

    fn runners_of(book: &RunnerBook, job: &RenderJobRuntime) -> Runners {
        book.by_job.get(&job.id).unwrap().snapshot().unwrap()
    }

    /// The case #1512 is about: the two short renders have finished, the long
    /// one has three segments to start, 3 at once: it gets all 3 runners,
    /// and the thread share counts renders, so each of its segments takes
    /// every thread: the one running last keeps them all.
    #[test]
    fn a_lone_long_render_gets_the_free_runners_and_the_share_counts_renders() {
        let jobs = jobs_with(["Finished", "Rendering", "Finished"]);
        let (book, _running) = book_for(&jobs, 1, 3);
        let live = LiveThreadShare::new(3);
        assert_eq!(book.regrant(&jobs, 3, share(&live, 3, Game::Idle)), 3);
        assert_eq!(live.current(), Some(1));
        assert_eq!(runners_of(&book, &jobs[1]).granted, 3);
        // A queued job can't start beside it until those runners free up.
        assert_eq!(book.occupied(&jobs), 3);
    }

    /// The long render at cap 3 running 3 segments, as the render side
    /// holds them, with the given statuses for the other two rows.
    fn long_render_running_three(
        statuses: [&str; 3],
    ) -> (
        Vec<RenderJobRuntime>,
        RunnerBook,
        SegmentRunners,
        Vec<RunnerSlot>,
    ) {
        let mut jobs = jobs_with(["Finished", "Rendering", "Finished"]);
        let (book, first) = book_for(&jobs, 1, 6);
        let live = LiveThreadShare::new(3);
        book.regrant(&jobs, 3, share(&live, 3, Game::Idle));
        let render_side = book.by_job.get(&jobs[1].id).unwrap().clone();
        let mut slots = vec![first];
        slots.extend((0..2).map(|_| render_side.try_start().unwrap()));
        for (job, status) in jobs.iter_mut().zip(statuses) {
            job.status = status.to_string();
        }
        (jobs, book, render_side, slots)
    }

    /// A queued job takes back only the one runner it needs: the long render
    /// keeps 2 and stops just its newest extra segment (#1698).
    #[test]
    fn a_queued_job_takes_the_runners_back_at_once() {
        let (jobs, book, render_side, _slots) =
            long_render_running_three(["Finished", "Rendering", "Queued"]);
        let live = LiveThreadShare::new(3);
        book.regrant(&jobs, 3, share(&live, 3, Game::Idle));
        let runners = runners_of(&book, &jobs[1]);
        assert_eq!((runners.granted, runners.reclaim), (2, true));
        assert_eq!(render_side.to_give_back(), 1);
        // With a runner free, the queued job starts beside them: no reclaim.
        book.regrant(&jobs, 4, share(&live, 4, Game::Idle));
        assert!(!runners_of(&book, &jobs[1]).reclaim);
    }

    /// Two queued jobs need two runners: the long render keeps one.
    #[test]
    fn two_queued_jobs_take_two_runners_back() {
        let (jobs, book, render_side, _slots) =
            long_render_running_three(["Queued", "Rendering", "Queued"]);
        let live = LiveThreadShare::new(3);
        book.regrant(&jobs, 3, share(&live, 3, Game::Idle));
        assert_eq!(runners_of(&book, &jobs[1]).granted, 1);
        assert_eq!(render_side.to_give_back(), 2);
    }

    /// Granted 3 with only 2 running (its last segments): a runner is already
    /// free for the queued job, so nothing running is stopped (#1698).
    #[test]
    fn a_free_runner_left_by_a_render_ending_is_not_reclaimed() {
        let (jobs, book, render_side, mut slots) =
            long_render_running_three(["Finished", "Rendering", "Queued"]);
        render_side.set_unstarted(0);
        slots.pop();
        let live = LiveThreadShare::new(3);
        book.regrant(&jobs, 3, share(&live, 3, Game::Idle));
        assert!(!runners_of(&book, &jobs[1]).reclaim);
        assert_eq!(render_side.to_give_back(), 0);
    }

    /// While a capture records, a render gets no extra segment even with
    /// runners free under "Renders at once", and the extras it had stop now,
    /// so the game keeps its share of the CPU (#1698).
    #[test]
    fn while_a_capture_records_a_render_runs_no_extra_segments() {
        let (jobs, book, render_side, _slots) =
            long_render_running_three(["Finished", "Rendering", "Finished"]);
        let live = LiveThreadShare::new(3);
        book.regrant(&jobs, 3, share(&live, 3, Game::Capturing));
        let runners = runners_of(&book, &jobs[1]);
        assert_eq!((runners.granted, runners.reclaim), (1, true));
        assert_eq!(render_side.to_give_back(), 2);
        // Held between clips, nothing records: the extras come back.
        book.regrant(&jobs, 3, share(&live, 3, Game::Idle));
        let runners = runners_of(&book, &jobs[1]);
        assert_eq!((runners.granted, runners.reclaim), (3, false));
    }

    /// The cap falls from 3 to 1 as a capture starts (Render While
    /// Capturing) while the long render runs 3: its grant falls to 1 at
    /// once, nothing new starts past it, and the two extras stop now rather
    /// than at the end of their segments (#1698).
    #[test]
    fn a_lowered_cap_lowers_the_grant() {
        let jobs = jobs_with(["Finished", "Rendering", "Finished"]);
        let (book, _first) = book_for(&jobs, 1, 6);
        let live = LiveThreadShare::new(3);
        book.regrant(&jobs, 3, share(&live, 3, Game::Idle));
        let render_side = book.by_job.get(&jobs[1].id).unwrap().clone();
        let _extras: Vec<RunnerSlot> = (0..2).map(|_| render_side.try_start().unwrap()).collect();
        book.regrant(&jobs, 1, share(&live, 3, Game::Capturing));
        assert_eq!(runners_of(&book, &jobs[1]).granted, 1);
        assert!(render_side.try_start().is_none());
        assert_eq!(render_side.to_give_back(), 2);
        assert_eq!(live.current(), Some(3));
        // The same with nothing recording (a lower cap set by hand).
        book.regrant(&jobs, 3, share(&live, 3, Game::Idle));
        book.regrant(&jobs, 1, share(&live, 3, Game::Idle));
        assert_eq!(render_side.to_give_back(), 2);
    }

    /// Render A started 3 under its old grant;
    /// C, planned 3 from the snapshot, is raised only by what is free once
    /// A's grant is lowered: nothing, at cap 4.
    #[test]
    fn a_raise_takes_only_what_is_free_after_the_lowering() {
        let jobs = jobs_with(["Rendering", "Rendering", "Finished"]);
        let mut book = RunnerBook::default();
        let a = book.link(&jobs[0].id);
        let c = book.link(&jobs[1].id);
        a.grant(3);
        let _a_running: Vec<RunnerSlot> = (0..3).map(|_| a.try_start().unwrap()).collect();
        a.set_unstarted(1);
        let _c_running = c.try_start().unwrap();
        c.set_unstarted(10);
        let live = LiveThreadShare::new(2);
        book.regrant(&jobs, 4, share(&live, 4, Game::Idle));
        assert_eq!(runners_of(&book, &jobs[0]).granted, 1);
        assert_eq!(runners_of(&book, &jobs[1]).granted, 1);
        assert!(book.occupied(&jobs) <= 4);
    }

    /// While a capture records each render keeps one runner, whatever
    /// "Renders at once" leaves free (#1698), with the batch's usual share
    /// (#861).
    #[test]
    fn while_capturing_runners_stay_in_the_cap_with_the_batchs_share() {
        let jobs = jobs_with(["Finished", "Rendering", "Finished"]);
        let (book, _running) = book_for(&jobs, 1, 3);
        let live = LiveThreadShare::new(4);
        assert_eq!(book.regrant(&jobs, 2, share(&live, 4, Game::Capturing)), 1);
        assert_eq!(live.current(), Some(4));
    }

    /// Jobs that stopped rendering leave the book; a Rendering job this run
    /// didn't start counts one runner. Counting changes nothing.
    #[test]
    fn the_book_forgets_jobs_that_ended_and_counts_strangers_as_one() {
        let mut jobs = jobs_with(["Rendering", "Rendering", "Rendering"]);
        let mut book = RunnerBook::default();
        book.link(&jobs[0].id);
        assert_eq!(book.occupied(&jobs), 3);
        jobs[0].status = "Finished".to_string();
        assert_eq!(book.occupied(&jobs), 2);
        assert_eq!(book.by_job.len(), 1, "occupied only reads");
        book.forget_ended(&jobs);
        assert!(book.by_job.is_empty());
    }
}
