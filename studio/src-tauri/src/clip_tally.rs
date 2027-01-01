//! How far a capture batch is (#76): the Capture footer's "clip 11 of 30",
//! the notifications' "20 of 30 clips total" and the time left (#643), from
//! the engine's own console markers.
//!
//! A demo's place comes from the batch's plan by the number its `DEMO_START`
//! gives, not from a count of the demos heard so far: a demo the hook skips
//! (#2025) sends no `DEMO_START`, and a count then stays behind by its clips
//! for the rest of the batch.

use std::ops::Range;

use crate::batch_eta::BatchEta;

/// How many of a capture batch's clips are behind it. The progress bar used
/// to count game sessions, and a chained batch is often a single session, so
/// it sat at one end for the whole capture.
///
/// Every `at` is in seconds since the batch's engine started.
#[derive(Debug, Default)]
pub(crate) struct ClipTally {
    /// Each demo's clips by their place in the batch, from 0. Holds the demos
    /// with clips, in the order the game plays them.
    demos: Vec<Range<usize>>,
    eta: BatchEta,
    /// Clips on every demo up to and including the current one. This is
    /// the "X of Y clips total" the notifications show.
    pub(crate) through_current_demo: u32,
    /// Clips recorded, or left out with a skipped demo.
    pub(crate) done: u32,
    /// The place after the last clip whose recording ended. Ahead of `done`
    /// from there until the next clip or demo.
    recorded: usize,
    /// When a clip last ended or a demo was last skipped.
    settled_at: f64,
    /// Seconds spent on demos up to their skip, which priced no clip.
    lost: f64,
}

impl ClipTally {
    /// `clip_frames`: the frames each clip records, for each demo with clips,
    /// in batch order.
    pub(crate) fn new(clip_frames: &[Vec<i64>]) -> Self {
        let mut next = 0;
        let demos = clip_frames
            .iter()
            .map(|clips| {
                let first = next;
                next += clips.len();
                first..next
            })
            .collect();
        Self {
            demos,
            eta: BatchEta::new(clip_frames.iter().flatten().copied()),
            through_current_demo: 0,
            done: 0,
            recorded: 0,
            settled_at: 0.0,
            lost: 0.0,
        }
    }

    /// Demo `demo` (1-based) starts: every clip of the demos before it is
    /// recorded, or was left out with a demo that never started.
    pub(crate) fn demo_loading(&mut self, demo: u32, clip_count: u32) {
        let heard = self.through_current_demo as usize;
        // A demo the plan doesn't have goes after the ones heard.
        let first = self.clips_of(demo).map_or(heard, |clips| clips.start);
        self.eta.leave_out(heard..first);
        self.done = first as u32;
        self.through_current_demo = self.done + clip_count;
    }

    /// Clip `clip_idx` (1-based) of the current demo is next, so the ones
    /// before it are recorded.
    pub(crate) fn fast_forward_to(&mut self, clip_idx: u32, clip_count_this_demo: u32) {
        let before_this_demo = self
            .through_current_demo
            .saturating_sub(clip_count_this_demo);
        self.done = before_this_demo + clip_idx.saturating_sub(1);
    }

    /// A clip's recording starts. `place`: the clip's place in the batch, from
    /// 0. Gives whether that moved the count on: the first of several clips
    /// recorded straight after one another has a `NEXT_CLIP`, the rest only
    /// this.
    pub(crate) fn clip_started(&mut self, place: Option<usize>) -> bool {
        let Some(behind) = place.filter(|&place| place > self.done as usize) else {
            return false;
        };
        self.done = behind as u32;
        true
    }

    /// A clip's recording ended. `place`: the clip's place in the batch, from
    /// 0, or `None` for one the plan doesn't have, which counts as the next one.
    /// `done` doesn't say it: a clip recorded straight after another has no
    /// `NEXT_CLIP` of its own.
    pub(crate) fn clip_recorded(&mut self, place: Option<usize>, at: f64) {
        self.recorded = place.unwrap_or_else(|| self.recorded.max(self.done as usize)) + 1;
        self.settled_at = at;
    }

    /// The hook gave up on demo `demo` (1-based): the clips it hadn't
    /// recorded there are left out of the time left, and so is the time spent
    /// since the last clip (a load that timed out takes three minutes).
    pub(crate) fn demo_skipped(&mut self, demo: u32, at: f64) {
        if let Some(clips) = self.clips_of(demo) {
            let recorded = self.recorded.max(self.done as usize);
            self.eta.leave_out(clips.start.max(recorded)..clips.end);
            self.lost += at - self.settled_at;
            self.settled_at = at;
        }
    }

    /// The game session ended: every clip it loaded is recorded.
    pub(crate) fn session_finished(&mut self) {
        self.done = self.through_current_demo;
    }

    pub(crate) fn seconds_left(&self, at: f64) -> Option<u64> {
        self.eta.seconds_left(self.done, at - self.lost)
    }

    fn clips_of(&self, demo: u32) -> Option<Range<usize>> {
        self.demos.get((demo as usize).checked_sub(1)?).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Demos of these many clips, each clip 100 frames.
    fn tally(clips: &[usize]) -> ClipTally {
        ClipTally::new(&clips.iter().map(|&n| vec![100; n]).collect::<Vec<_>>())
    }

    /// The bar's figure (#76): how many clips are recorded, as the engine's
    /// console markers say, across two demos of a chained batch.
    #[test]
    fn the_clip_tally_counts_recorded_clips_across_demos() {
        let mut clips = tally(&[3, 2]);
        clips.demo_loading(1, 3);
        clips.fast_forward_to(1, 3);
        assert_eq!((clips.done, clips.through_current_demo), (0, 3));
        clips.fast_forward_to(3, 3);
        assert_eq!(clips.done, 2);

        // The next demo: all three of the first are recorded.
        clips.demo_loading(2, 2);
        assert_eq!((clips.done, clips.through_current_demo), (3, 5));
        clips.fast_forward_to(2, 2);
        assert_eq!(clips.done, 4);

        clips.session_finished();
        assert_eq!(clips.done, 5);
    }

    /// The hook skips the first of three demos and sends no `DEMO_START` for
    /// it: the second one's first clip is still the batch's eleventh.
    #[test]
    fn a_skipped_demo_leaves_the_count_at_the_clips_place_in_the_batch() {
        let mut clips = tally(&[10, 10, 10]);
        clips.demo_loading(2, 10);
        assert_eq!((clips.done, clips.through_current_demo), (10, 20));
        clips.fast_forward_to(4, 10);
        assert_eq!(clips.done, 13);
        clips.demo_loading(3, 10);
        clips.fast_forward_to(10, 10);
        assert_eq!((clips.done, clips.through_current_demo), (29, 30));
    }

    /// Three clips recorded straight after one another: only the first is
    /// announced, and the footer named it until the third had ended.
    #[test]
    fn clips_recorded_straight_after_another_are_counted_as_they_start() {
        let mut clips = tally(&[2, 4]);
        clips.demo_loading(2, 4);
        clips.fast_forward_to(1, 4);
        assert!(!clips.clip_started(Some(2)), "announced already");
        assert_eq!(clips.done, 2);
        clips.clip_recorded(Some(2), 30.0);
        assert!(clips.clip_started(Some(3)));
        assert_eq!(clips.done, 3);
        clips.clip_recorded(Some(3), 50.0);
        assert!(clips.clip_started(Some(4)));
        assert_eq!((clips.done, clips.through_current_demo), (4, 6));
        // The plan doesn't have it, or it comes late: nothing goes back.
        assert!(!clips.clip_started(None));
        assert!(!clips.clip_started(Some(2)));
        assert_eq!(clips.done, 4);
        clips.fast_forward_to(4, 4);
        assert_eq!(clips.done, 5);
    }

    /// Clips that were never recorded took no time, so they don't count in
    /// the pace: 5 clips in 100 s leave 15 at 20 s each.
    #[test]
    fn a_skipped_demos_clips_are_not_in_the_pace() {
        let mut clips = tally(&[10, 10, 10]);
        clips.demo_loading(2, 10);
        assert_eq!(clips.seconds_left(30.0), None);
        clips.fast_forward_to(6, 10);
        assert_eq!(clips.seconds_left(100.0), Some(300));
    }

    /// The commonest skip: the first of three demos doesn't load in three
    /// minutes. Those say nothing about the clips, 20 s each here.
    #[test]
    fn the_time_a_skipped_demo_took_to_time_out_is_not_in_the_pace() {
        let mut clips = tally(&[10, 10, 10]);
        clips.demo_skipped(1, 180.0);
        clips.demo_loading(2, 10);
        for (recorded, left) in [(1, 380), (2, 360), (5, 300)] {
            let at = 180.0 + 20.0 * f64::from(recorded);
            clips.clip_recorded(Some(9 + recorded as usize), at);
            clips.fast_forward_to(recorded + 1, 10);
            assert_eq!(clips.seconds_left(at), Some(left), "after {recorded}");
        }

        // The middle one: only the time after the first demo's last clip.
        let mut clips = tally(&[10, 10, 10]);
        clips.demo_loading(1, 10);
        clips.fast_forward_to(10, 10);
        clips.clip_recorded(Some(9), 200.0);
        clips.demo_skipped(2, 380.0);
        clips.demo_loading(3, 10);
        assert_eq!(clips.seconds_left(380.0), Some(200));
    }

    /// A demo can end after its last clip but before the lines that follow
    /// it have run, which the hook reports as a skip.
    #[test]
    fn a_demo_that_ends_after_its_last_clip_keeps_that_clip_in_the_pace() {
        let mut clips = tally(&[2, 2]);
        clips.demo_loading(1, 2);
        clips.clip_recorded(Some(0), 20.0);
        clips.fast_forward_to(2, 2);
        clips.clip_recorded(Some(1), 40.0);
        clips.demo_skipped(1, 40.0);
        clips.demo_loading(2, 2);
        assert_eq!(clips.seconds_left(40.0), Some(40));

        let mut clips = tally(&[1, 1, 1, 1]);
        clips.demo_loading(1, 1);
        clips.clip_recorded(Some(0), 20.0);
        clips.demo_skipped(1, 20.0);
        clips.demo_loading(2, 1);
        assert_eq!(clips.seconds_left(20.0), Some(60));
    }

    /// Two highlights so close that the game records on from one into the
    /// next: no `NEXT_CLIP` comes between them. Also with markers that name
    /// no clip of the plan.
    #[test]
    fn clips_recorded_back_to_back_stay_in_the_pace_after_a_skip() {
        for known in [true, false] {
            let place = |at: usize| known.then_some(at);
            let mut clips = tally(&[2, 2]);
            clips.demo_loading(1, 2);
            clips.clip_recorded(place(0), 20.0);
            clips.clip_recorded(place(1), 40.0);
            clips.demo_skipped(1, 40.0);
            clips.demo_loading(2, 2);
            assert_eq!(clips.seconds_left(40.0), Some(40));

            let mut clips = tally(&[4, 4]);
            clips.demo_loading(1, 4);
            clips.clip_recorded(place(0), 20.0);
            clips.clip_recorded(place(1), 40.0);
            clips.clip_recorded(place(2), 60.0);
            clips.demo_skipped(1, 70.0);
            clips.demo_loading(2, 4);
            assert_eq!(clips.seconds_left(70.0), Some(80));
        }
    }

    /// A demo that stops part way: only the clips after its last recorded one
    /// are left out, also when the skip and the next `DEMO_START` both say so.
    #[test]
    fn a_demo_skipped_part_way_keeps_the_clips_it_recorded() {
        let mut clips = tally(&[4, 4]);
        clips.demo_loading(1, 4);
        clips.fast_forward_to(2, 4);
        clips.clip_recorded(Some(1), 100.0);
        clips.fast_forward_to(3, 4);
        clips.demo_skipped(1, 130.0);
        clips.demo_loading(2, 4);
        assert_eq!(clips.done, 4);
        // Two clips in 100 s, then 30 s on the third; four to go.
        assert_eq!(clips.seconds_left(130.0), Some(200));

        // One skipped before it started takes none of the last demo's clips.
        let mut clips = tally(&[2, 2, 2]);
        clips.demo_loading(1, 2);
        clips.fast_forward_to(2, 2);
        clips.clip_recorded(Some(1), 100.0);
        clips.demo_skipped(2, 100.0);
        clips.demo_loading(3, 2);
        assert_eq!(clips.done, 4);
        assert_eq!(clips.seconds_left(100.0), Some(100));
    }

    #[test]
    fn a_demo_the_plan_does_not_have_goes_after_the_ones_heard() {
        let mut clips = tally(&[2]);
        clips.demo_loading(1, 2);
        clips.demo_loading(5, 3);
        assert_eq!((clips.done, clips.through_current_demo), (2, 5));
        clips.demo_skipped(0, 10.0);
        clips.demo_skipped(9, 10.0);
    }
}
