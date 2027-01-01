//! Free render runners helping a running segmented render (#1512): when no
//! render is queued and the scheduler has room for more FFmpegs than renders
//! are running, a long segmented render (#1451) runs several of its segments
//! at once, each its own FFmpeg. A "runner" is one FFmpeg the scheduler's
//! "renders at once" allows. The scheduler grants each running render its
//! runners ([`plan_grants`]); the render starts a segment only while it holds
//! fewer running than granted ([`SegmentRunners::try_start`]).
//!
//! Queued renders always come first: the grants are planned as if each queued
//! render already held its runner ([`runner_budget`]), and when the renders
//! then hold more than that budget they are told to give the difference back
//! now ([`Runners::reclaim`]): each stops its newest extra segments (they are
//! rendered again later), so the queued render starts within a poll rather
//! than after a segment's render time, and only as many extras stop as the
//! queued renders need (#1698). The same holds when the cap drops (a capture
//! starts with Render While Capturing): the extras over it stop at once
//! rather than at the end of their segment, and while a capture records no
//! render gets an extra segment at all, so the game keeps the CPU it was
//! promised (#1698). A render occupies its granted runners, or the segments
//! it still has running when that is more ([`Runners::occupied`]), and no
//! grant is raised past what is free.

use std::sync::{Arc, Mutex};

use lock_recover::lock_or_recover;

/// One running render's runners as the scheduler and the render share them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Runners {
    /// How many segments the scheduler lets it run at once (at least 1).
    pub granted: usize,
    /// How many it has running now.
    pub running: usize,
    /// Its segments not started yet: how many more runners it could use.
    pub unstarted: usize,
    /// Set by the scheduler while the renders hold more runners than the
    /// pass gives them (a render queued, the cap fell, a capture records):
    /// stop the segments running past the grant now, newest first.
    pub reclaim: bool,
}

impl Default for Runners {
    fn default() -> Self {
        Self {
            granted: 1,
            running: 0,
            unstarted: 0,
            reclaim: false,
        }
    }
}

impl Runners {
    /// The runners this render takes from the cap: its grant, or the
    /// segments still running when a lowered grant left more, and always
    /// one (a render that hasn't started a segment yet, or renders in one
    /// piece, is one FFmpeg).
    pub fn occupied(self) -> usize {
        self.granted.max(self.running).max(1)
    }

    /// How many more runners than granted it could use now.
    fn could_use(self) -> usize {
        (self.running + self.unstarted).saturating_sub(self.granted)
    }
}

/// A render's runners, linked between the scheduler that grants them and
/// the render that uses them, or unlinked (the default): a render nothing
/// schedules (a test, a tool) runs one segment at a time, as before #1512.
#[derive(Clone, Debug, Default)]
pub struct SegmentRunners(Option<Arc<Mutex<Runners>>>);

impl SegmentRunners {
    /// Runners linked to whoever holds a clone, granted one.
    pub fn linked() -> Self {
        Self(Some(Arc::new(Mutex::new(Runners::default()))))
    }

    /// The render's runners as they are now, or `None` when unlinked.
    pub fn snapshot(&self) -> Option<Runners> {
        self.0.as_ref().map(|r| *lock_or_recover(r))
    }

    /// Sets how many segments the render may run at once (at least 1).
    /// Does nothing when unlinked.
    pub fn grant(&self, granted: usize) {
        if let Some(r) = &self.0 {
            lock_or_recover(r).granted = granted.max(1);
        }
    }

    /// Asks the render to stop its segments past the grant now (`true`), or
    /// to let them end on their own. Does nothing when unlinked.
    pub fn reclaim(&self, now: bool) {
        if let Some(r) = &self.0 {
            lock_or_recover(r).reclaim = now;
        }
    }

    /// How many of the render's running segments it should stop now: those
    /// past its grant while the scheduler reclaims them, else none.
    pub fn to_give_back(&self) -> usize {
        self.snapshot()
            .filter(|r| r.reclaim)
            .map_or(0, |r| r.running.saturating_sub(r.granted.max(1)))
    }

    /// The handle a render runs with: these runners, or a private set
    /// granted one when unlinked, so the render counts its own segments
    /// either way.
    pub(super) fn for_render(&self) -> Self {
        match self.0 {
            Some(_) => self.clone(),
            None => Self::linked(),
        }
    }

    /// Takes a runner for one more segment when the render holds fewer
    /// running than granted; the runner goes back when the slot drops. Under
    /// one lock with the scheduler's [`Self::grant`], so a lowered grant is
    /// never passed.
    pub fn try_start(&self) -> Option<RunnerSlot> {
        let r = self.0.as_ref()?;
        let mut runners = lock_or_recover(r);
        if runners.running >= runners.granted.max(1) {
            return None;
        }
        runners.running += 1;
        Some(RunnerSlot(r.clone()))
    }

    /// Tells the scheduler how many segments are not started yet.
    pub fn set_unstarted(&self, unstarted: usize) {
        if let Some(r) = &self.0 {
            lock_or_recover(r).unstarted = unstarted;
        }
    }
}

/// One segment's runner, given back when dropped (the segment ended, or
/// its future was dropped as Studio closes).
pub struct RunnerSlot(Arc<Mutex<Runners>>);

impl Drop for RunnerSlot {
    fn drop(&mut self) {
        let mut runners = lock_or_recover(&self.0);
        runners.running = runners.running.saturating_sub(1);
    }
}

/// The runners already in use by `renders`: what queued renders have to fit
/// beside under the cap.
pub fn occupied(renders: &[Runners]) -> usize {
    renders.iter().map(|r| r.occupied()).sum()
}

/// Each running render's grant when no render is queued, for `cap` runners
/// at once: every render one, and the runners left (`cap` less the renders)
/// go one at a time to the render that could use the most more, the earlier
/// one on a tie. A render never gets more runners than it has segments left
/// to run, so a one-piece render or one on its last segment keeps one.
/// What a render has running is not kept: with the cap lowered, its grant
/// drops and the extras running are not replaced as they end.
pub fn plan_grants(cap: usize, renders: &[Runners]) -> Vec<usize> {
    let mut grants: Vec<Runners> = renders
        .iter()
        .map(|r| Runners { granted: 1, ..*r })
        .collect();
    let mut free = cap.saturating_sub(grants.len());
    while free > 0 {
        // `max_by_key` keeps the last of equal keys: reversed, the first.
        let Some(best) = grants
            .iter_mut()
            .rev()
            .filter(|r| r.could_use() > 0)
            .max_by_key(|r| r.could_use())
        else {
            break;
        };
        best.granted += 1;
        free -= 1;
    }
    grants.into_iter().map(|r| r.granted).collect()
}

/// The runners one scheduler pass gives the running renders: the cap less one
/// for each queued render (queued work comes first), and while a capture
/// records no more than one per render, so no extra segment runs beside the
/// game (#1698).
pub fn runner_budget(cap: usize, queued: usize, recording: bool, renders: usize) -> usize {
    let budget = cap.saturating_sub(queued);
    if recording {
        budget.min(renders)
    } else {
        budget
    }
}

/// Whether the renders, as they are once the lowered grants are in, must
/// give runners back now: they hold more than the pass's `budget`, because a
/// render is queued, the cap fell, or a capture records (#1698). Each gives
/// back only what runs past its own grant ([`SegmentRunners::to_give_back`]).
pub fn must_reclaim(budget: usize, after_lowering: &[Runners]) -> bool {
    occupied(after_lowering) > budget
}

/// The grants to write after the lowered ones are in, for renders as they
/// are `now`: each raised toward its `target`, in order, only by what is
/// free under `cap` now. A render still running more than its grant (from
/// an older, higher one) already holds those runners, so raising it up to
/// that costs nothing.
pub fn raise_within(cap: usize, now: &[Runners], target: &[usize]) -> Vec<usize> {
    let mut free = cap.saturating_sub(occupied(now));
    now.iter()
        .zip(target)
        .map(|(r, &target)| {
            let mut granted = r.granted.max(1);
            while granted < target {
                let more = Runners {
                    granted: granted + 1,
                    ..*r
                };
                let cost = more.occupied() - Runners { granted, ..*r }.occupied();
                if cost > free {
                    break;
                }
                free -= cost;
                granted += 1;
            }
            granted
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(granted: usize, running: usize, unstarted: usize) -> Runners {
        Runners {
            granted,
            running,
            unstarted,
            reclaim: false,
        }
    }

    /// The case #1512 is about: two short renders finished, the long one
    /// has 3 segments to start and 3 runners are allowed.
    #[test]
    fn a_lone_long_render_takes_every_free_runner() {
        assert_eq!(plan_grants(3, &[render(1, 1, 3)]), [3]);
    }

    #[test]
    fn a_render_gets_no_more_runners_than_segments_left() {
        // One running, one left to start: two runners, not three.
        assert_eq!(plan_grants(3, &[render(1, 1, 1)]), [2]);
        // Its last segment running: one.
        assert_eq!(plan_grants(3, &[render(1, 1, 0)]), [1]);
        // A one-piece render tells nothing: one.
        assert_eq!(plan_grants(3, &[render(1, 0, 0)]), [1]);
    }

    #[test]
    fn free_runners_go_to_the_render_with_the_most_left_the_earlier_on_a_tie() {
        assert_eq!(plan_grants(4, &[render(1, 1, 1), render(1, 1, 5)]), [1, 3]);
        assert_eq!(plan_grants(4, &[render(1, 1, 3), render(1, 1, 3)]), [2, 2]);
        assert_eq!(plan_grants(3, &[render(1, 1, 3), render(1, 1, 3)]), [2, 1]);
    }

    /// What a render has running is not a grant: planned from one each, the
    /// cap is never planned past, and segments running over a lowered
    /// grant are still counted as occupied.
    #[test]
    fn segments_still_running_are_counted_and_the_cap_is_never_planned_past() {
        assert_eq!(plan_grants(3, &[render(1, 3, 4), render(1, 0, 0)]), [2, 1]);
        let renders = [render(1, 3, 4), render(1, 1, 0)];
        assert_eq!(occupied(&renders), 4);
        assert_eq!(plan_grants(3, &renders), [2, 1]);
        assert_eq!(plan_grants(0, &[render(1, 1, 3)]), [1]);
        // The cap dropped to 1 under four running: one (#1698).
        assert_eq!(plan_grants(1, &[render(4, 4, 20)]), [1]);
    }

    /// #1698: a capture starts with "Renders at once" 1 while a
    /// lone render runs 4 segments with 20 to go. Each pass plans and
    /// grants; each time a segment ends the render tries to start the next
    /// in the same turn. It drains to one, and stays there.
    #[test]
    fn a_lowered_cap_takes_the_extra_runners_back_as_segments_end() {
        let scheduler = SegmentRunners::linked();
        scheduler.grant(4);
        let render_side = scheduler.for_render();
        render_side.set_unstarted(20);
        let mut slots: Vec<RunnerSlot> = (0..4).map(|_| render_side.try_start().unwrap()).collect();
        for _ in 0..10 {
            let now = scheduler.snapshot().unwrap();
            scheduler.grant(plan_grants(1, &[now])[0]);
            if !slots.is_empty() {
                slots.remove(0);
            }
            if let Some(slot) = render_side.try_start() {
                slots.push(slot);
            }
        }
        assert_eq!(scheduler.snapshot().unwrap().running, 1);
        // At cap 3 it holds 3, stable.
        for _ in 0..3 {
            let now = scheduler.snapshot().unwrap();
            scheduler.grant(plan_grants(3, &[now])[0]);
            while let Some(slot) = render_side.try_start() {
                slots.push(slot);
            }
        }
        assert_eq!(scheduler.snapshot().unwrap().running, 3);
        assert_eq!(plan_grants(3, &[scheduler.snapshot().unwrap()]), [3]);
    }

    /// #1698: grants are raised only by what is free once the
    /// lowered ones are in. A was granted 3 and started 3 meanwhile; C,
    /// planned 3, gets only the one runner left under cap 4.
    #[test]
    fn a_raise_takes_only_what_is_free_after_the_lowering() {
        let now = [render(1, 3, 10), render(1, 1, 10)];
        assert_eq!(raise_within(4, &now, &[1, 3]), [1, 1]);
        let now = [render(1, 1, 10), render(1, 1, 10)];
        assert_eq!(raise_within(4, &now, &[1, 3]), [1, 3]);
        // Running over its grant already: raising up to that is free.
        let now = [render(1, 3, 10)];
        assert_eq!(raise_within(3, &now, &[3]), [3]);
        assert_eq!(raise_within(0, &[render(1, 0, 0)], &[2]), [1]);
    }

    #[test]
    fn a_render_gives_back_only_what_runs_past_its_grant_and_only_when_asked() {
        let scheduler = SegmentRunners::linked();
        scheduler.grant(3);
        let render_side = scheduler.for_render();
        let _slots: Vec<RunnerSlot> = (0..3).map(|_| render_side.try_start().unwrap()).collect();
        scheduler.grant(1);
        assert_eq!(render_side.to_give_back(), 0);
        scheduler.reclaim(true);
        assert_eq!(render_side.to_give_back(), 2);
        assert_eq!(SegmentRunners::default().to_give_back(), 0);
    }

    #[test]
    fn a_render_occupies_its_grant_its_running_segments_or_one() {
        assert_eq!(render(3, 1, 2).occupied(), 3);
        assert_eq!(render(1, 3, 0).occupied(), 3);
        assert_eq!(render(1, 0, 0).occupied(), 1);
        assert_eq!(render(0, 0, 0).occupied(), 1);
    }

    #[test]
    fn a_render_starts_segments_only_up_to_its_grant() {
        let scheduler = SegmentRunners::linked();
        let runners = scheduler.for_render();
        let first = runners.try_start().expect("one runner is always granted");
        assert!(runners.try_start().is_none());
        scheduler.grant(3);
        let second = runners.try_start().unwrap();
        let third = runners.try_start().unwrap();
        assert!(runners.try_start().is_none());
        assert_eq!(scheduler.snapshot().unwrap().running, 3);
        // Lowered while three run: none starts until they are under it.
        scheduler.grant(1);
        drop(first);
        assert!(runners.try_start().is_none());
        drop(second);
        drop(third);
        assert_eq!(scheduler.snapshot().unwrap().running, 0);
        assert!(runners.try_start().is_some());
    }

    #[test]
    fn an_unlinked_render_runs_one_segment_at_a_time() {
        let unlinked = SegmentRunners::default();
        assert_eq!(unlinked.snapshot(), None);
        unlinked.grant(3);
        let runners = unlinked.for_render();
        let _one = runners.try_start().unwrap();
        assert!(runners.try_start().is_none());
    }

    #[test]
    fn a_grant_of_zero_is_one() {
        let scheduler = SegmentRunners::linked();
        scheduler.grant(0);
        assert_eq!(scheduler.snapshot().unwrap().granted, 1);
        assert!(scheduler.for_render().try_start().is_some());
    }

    #[test]
    fn the_render_tells_the_scheduler_what_it_has_left() {
        let scheduler = SegmentRunners::linked();
        scheduler.for_render().set_unstarted(4);
        assert_eq!(
            scheduler.snapshot(),
            Some(Runners {
                granted: 1,
                running: 0,
                unstarted: 4,
                reclaim: false,
            })
        );
    }
}
