//! Render while capturing (#861): when a running capture batch should stop at
//! a clip boundary so renders can catch up and their takes be deleted, and
//! when it may go on.
//!
//! A batch's raw takes normally all sit on disk until it ends. With "Render
//! while capturing" on, each take is rendered as soon as it is recorded and,
//! with "After a clip is finished" set to delete (#644), deleted once its
//! render verifies. Disk use then stays near the takes not yet rendered, as
//! long as renders keep up. When they don't, the batch holds between two
//! clips until enough space is back for the next one.
//!
//! Everything here is pure: the caller measures the drive and lists the
//! takes, this decides. Sizes are bytes on the drive the next clip records
//! to; takes and render output on other drives free or cost nothing there.

use std::time::{Duration, Instant};

/// One take this batch recorded that is still on disk.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingTake {
    /// What the take holds on disk.
    pub raw_bytes: u64,
    /// Its clip file's size once its render finished, `None` before.
    pub output_bytes: Option<u64>,
    /// Whether the render writes its clip to the same drive as the take, so
    /// a clip still to be written eats into what deleting the take frees.
    pub output_on_same_drive: bool,
    /// Whether the take goes once its render verifies: "After a clip is
    /// finished" deletes it for good. Keep and the Recycle Bin free nothing.
    pub deleted_after_render: bool,
    /// Whether a render of it is still coming or done ([`render_coming`]).
    /// A take whose render failed, was cancelled or was never queued is never
    /// deleted from here, so it frees nothing: counting on it held a batch
    /// for space that never came (#1438).
    pub render_coming: bool,
}

impl PendingTake {
    /// A take whose clip is finished and which take clean-up deletes as soon
    /// as its room is asked for ("Only when space is needed"). Its clip is
    /// written, so all of it comes free.
    pub fn kept(raw_bytes: u64) -> Self {
        Self {
            raw_bytes,
            output_bytes: Some(0),
            output_on_same_drive: false,
            deleted_after_render: true,
            render_coming: true,
        }
    }

    /// What deleting this take after its render frees on the drive, with
    /// `output_ratio` (clip bytes per take byte) standing in for a clip not
    /// written yet. `None` when that can't be known yet.
    ///
    /// A clip already written is on the drive and in its free space, so
    /// deleting its take frees the whole take; pricing it at take minus clip
    /// understated what a delete frees, and a hold asked clean-up a second
    /// time a look later (#1684).
    fn frees(&self, output_ratio: Option<f64>) -> Option<u64> {
        if !self.deleted_after_render || !self.render_coming {
            return Some(0);
        }
        if !self.output_on_same_drive || self.output_bytes.is_some() {
            return Some(self.raw_bytes);
        }
        let output = (self.raw_bytes as f64 * output_ratio?).ceil() as u64;
        Some(self.raw_bytes.saturating_sub(output))
    }
}

/// How long after a take is handed to the Render tab a render of it may
/// still be missing from the list: the frontend queues it at once, retrying
/// for about 10 s while a scan the user started holds the queue.
pub const QUEUE_GRACE: Duration = Duration::from_secs(120);

/// How long a take whose renders all finished counts on being deleted with
/// nothing else known about it: take cleanup deletes it at once. One still
/// there after this was declined (rendered from outside the Destinations
/// folders, a render file missing), so it never goes from here (#1438).
///
/// With "Only when space is needed" a finished take stays until it is asked
/// for, so its age says nothing: past this, a caller about to call a clip
/// one that can't fit asks what clean-up would delete and counts that
/// ([`PendingTake::kept`], #1489).
pub const FINISHED_GRACE: Duration = Duration::from_secs(60);

/// What is known about one take's render, for [`render_coming`].
#[derive(Debug, Clone, Copy, Default)]
pub struct TakeRenderState<'a> {
    /// The statuses of its rows in the Render tab.
    pub statuses: &'a [&'a str],
    /// How long ago it was handed to the Render tab; `None`: never.
    pub since_handover: Option<Duration>,
    /// How long ago its rows were first seen all finished; `None`: not yet,
    /// or just now.
    pub since_finished: Option<Duration>,
    /// Take cleanup is deleting it now. Its rows leave the list a moment
    /// before its files go (seconds, for a frame sequence).
    pub deleting: bool,
}

/// Whether a take's render will still free its space (#1438). Being deleted,
/// queued or rendering: coming. All finished: for [`FINISHED_GRACE`]. No row
/// past [`QUEUE_GRACE`] after the hand-over, or every row ended without all
/// finishing (an error, a cancel): nothing will ever delete it, until the
/// user retries it, which queues it again.
pub fn render_coming(take: &TakeRenderState) -> bool {
    if take.deleting {
        return true;
    }
    let statuses = take.statuses;
    if statuses.is_empty() {
        return take.since_handover.is_some_and(|d| d < QUEUE_GRACE);
    }
    if statuses.iter().any(|s| *s == "Queued" || *s == "Rendering") {
        return true;
    }
    statuses.iter().all(|s| *s == "Finished")
        && take.since_finished.is_none_or(|d| d < FINISHED_GRACE)
}

/// How long a held batch must stay unable to fit, with its drive's free
/// space not rising, before it stops: a take between losing its rows and
/// losing its files, or a render that errored, can make one look say "can
/// never fit" for a moment (#1438).
pub const STOP_DEBOUNCE: Duration = Duration::from_secs(20);

/// A rise in free space this large restarts [`STOP_DEBOUNCE`]: something is
/// still freeing the drive. Smaller ones are other programs' writes coming
/// and going.
pub const FREEING_BYTES: u64 = 256 * 1024 * 1024;

/// Whether a held batch has had a reason to stop for long enough to act on
/// it: it can't fit ([`STOP_DEBOUNCE`], the default), or nothing renders.
#[derive(Debug, Clone)]
pub struct StopDebounce {
    /// How long the reason must last.
    lasts: Duration,
    /// When the reason's current run began, and the free space then.
    since: Option<(Instant, u64)>,
}

impl Default for StopDebounce {
    fn default() -> Self {
        Self::lasting(STOP_DEBOUNCE)
    }
}

impl StopDebounce {
    /// One whose reason must last `lasts`.
    pub fn lasting(lasts: Duration) -> Self {
        Self { lasts, since: None }
    }

    /// One look: `reason` to stop, `free` the drive's free bytes. True once
    /// every look for long enough had the reason, with free space not rising
    /// by [`FREEING_BYTES`]. A look on which the batch may not stop has no
    /// reason: the time before it could stop never counts.
    pub fn should_stop(&mut self, reason: bool, free: u64, now: Instant) -> bool {
        if !reason {
            self.since = None;
            return false;
        }
        match self.since {
            Some((at, base)) if free <= base.saturating_add(FREEING_BYTES) => {
                now.saturating_duration_since(at) >= self.lasts
            }
            _ => {
                self.since = Some((now, free));
                false
            }
        }
    }

    /// How long the reason must still last at `now` before
    /// [`StopDebounce::should_stop`] says stop; `None` while it has no run
    /// going (its last look had no reason). For a status line's countdown.
    pub fn left(&self, now: Instant) -> Option<Duration> {
        let (at, _) = self.since?;
        Some(self.lasts.saturating_sub(now.saturating_duration_since(at)))
    }
}

/// Where the batch stands at a clip boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomInputs<'a> {
    /// Free space on the next clip's drive now.
    pub free_bytes: u64,
    /// What the capture leaves free on every drive it writes to
    /// (`MIN_DRIVE_HEADROOM_BYTES`).
    pub headroom_bytes: u64,
    /// What the clip being recorded now still has to write; 0 between clips.
    pub writing_bytes: u64,
    /// What the next clip is expected to need.
    pub next_clip_bytes: u64,
    /// The takes on that drive still on disk, recorded earlier in the batch.
    pub pending: &'a [PendingTake],
    /// Clip bytes per take byte, learned from this batch's finished renders.
    pub output_ratio: Option<f64>,
}

impl RoomInputs<'_> {
    /// What the drive must have free for the next clip to start.
    pub fn needed_bytes(&self) -> u64 {
        self.writing_bytes
            .saturating_add(self.next_clip_bytes)
            .saturating_add(self.headroom_bytes)
    }

    /// What the pending takes free once rendered and deleted, and whether any
    /// of them can't be priced yet (no render finished to learn from).
    pub fn reclaimable(&self) -> (u64, bool) {
        let mut total = 0u64;
        let mut unknown = false;
        for take in self.pending {
            match take.frees(self.output_ratio) {
                Some(bytes) => total = total.saturating_add(bytes),
                None => unknown = true,
            }
        }
        (total, unknown)
    }
}

/// What the batch does at the next clip boundary.
#[derive(Debug, Clone, PartialEq)]
pub enum RoomDecision {
    /// The next clip fits: go on.
    Continue,
    /// Hold before the next clip until renders free `short_bytes`;
    /// `reclaimable_bytes` is what the pending takes are expected to free.
    Hold {
        short_bytes: u64,
        reclaimable_bytes: u64,
    },
    /// Even every pending take rendered and deleted leaves the next clip
    /// `short_bytes` short: holding would wait forever.
    CannotFit { short_bytes: u64 },
}

/// Whether the next clip fits, can be made to fit by waiting for renders, or
/// can't fit at all.
///
/// A take whose clip size can't be priced yet (nothing has rendered in this
/// batch to learn the ratio from, and the clip goes to the same drive) is
/// waited for rather than written off: its render finishing teaches the
/// ratio, and the next decision knows.
pub fn decide(inputs: &RoomInputs) -> RoomDecision {
    let needed = inputs.needed_bytes();
    if inputs.free_bytes >= needed {
        return RoomDecision::Continue;
    }
    let short_bytes = needed - inputs.free_bytes;
    let (reclaimable_bytes, unknown) = inputs.reclaimable();
    if reclaimable_bytes >= short_bytes || unknown {
        RoomDecision::Hold {
            short_bytes,
            reclaimable_bytes,
        }
    } else {
        RoomDecision::CannotFit { short_bytes }
    }
}

/// While held: what the drive must have free for the batch to go on. The
/// next clip's room, plus, while renders and deletes can still free more,
/// one more clip's worth, so it doesn't stop again right after the next
/// clip. With nothing left to free, the next clip's room alone. A take that
/// can't be priced yet asks for the whole extra clip, as its render teaches
/// the price.
///
/// The extra is capped at what the pending takes can still free. That cap
/// never changes when a hold resumes ([`may_resume`] answers the same with
/// or without it: while anything is left to free, the drive can't reach the
/// cap without reaching the whole clip). It sizes what the hold asks take
/// clean-up for: no more than deleting and rendering can reach (#1684).
///
/// The hold's watcher resumes at this figure and asks take clean-up ("Only
/// when space is needed") to make room up to it. Were the two figures
/// different, clean-up would stop deleting short of what the release waits
/// for, the kept takes would stay, and the hold would wait for room nothing
/// was asked to make (#1684).
pub fn resume_bytes(inputs: &RoomInputs) -> u64 {
    let needed = inputs.needed_bytes();
    let (reclaimable, unknown) = inputs.reclaimable();
    let extra = if unknown {
        inputs.next_clip_bytes
    } else {
        let reachable = inputs.free_bytes.saturating_add(reclaimable);
        inputs.next_clip_bytes.min(reachable.saturating_sub(needed))
    };
    needed.saturating_add(extra)
}

/// While held: whether the batch may go on ([`resume_bytes`]).
pub fn may_resume(inputs: &RoomInputs) -> bool {
    inputs.free_bytes >= resume_bytes(inputs)
}

/// About how long a hold lasts: the bytes still short over what renders free
/// per second. `None` before a render rate is known.
pub fn hold_seconds(short_bytes: u64, freed_bytes_per_sec: Option<f64>) -> Option<f64> {
    let rate = freed_bytes_per_sec.filter(|r| r.is_finite() && *r > 0.0)?;
    Some(short_bytes as f64 / rate)
}

/// What a clip is expected to need, learned from the takes this batch has
/// already recorded.
///
/// The planner's figure (`CaptureBlock::planned_bytes`) is a fixed rate per
/// pixel: the uncompressed size for frame sequences, a lossless-video guess for
/// Video mode (#1103). Once a take has landed, what it wrote against what the
/// planner priced it at gives a closer figure; the largest such share seen,
/// plus a margin, since footage varies (smoke and fast motion compress
/// worse). Never above the planner's: the planner placed each block against
/// its own figure, so a larger one could hold for room the drive never had.
/// In Video mode that cap can trim the margin (1.66 B/px seen x 1.5 is above
/// #1103's 2 B/px); `MIN_DRIVE_HEADROOM_BYTES` covers the difference.
///
/// It learns against the planner's figure rather than per demo tick: a
/// second of a 25 fps demo is 25 ticks and of a 100 fps demo 100, but both
/// record the same frames, so a rate per tick learned from one demo
/// under-counted a clip of the other (#1497).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClipSizeModel {
    /// The largest take bytes per planned byte seen.
    share_of_planned: Option<f64>,
}

/// Head-room over the largest take rate seen.
pub const CLIP_SIZE_MARGIN: f64 = 1.5;

impl ClipSizeModel {
    /// A take the planner priced at `planned_bytes` wrote `bytes`.
    pub fn learn(&mut self, bytes: u64, planned_bytes: u64) {
        if bytes == 0 || planned_bytes == 0 {
            return;
        }
        let share = bytes as f64 / planned_bytes as f64;
        self.share_of_planned = Some(self.share_of_planned.map_or(share, |s| s.max(share)));
    }

    /// The expected bytes of a clip the planner priced at `planned_bytes`.
    pub fn estimate(&self, planned_bytes: u64) -> u64 {
        match self.share_of_planned {
            Some(share) => {
                ((share * CLIP_SIZE_MARGIN * planned_bytes as f64).ceil() as u64).min(planned_bytes)
            }
            None => planned_bytes,
        }
    }
}

/// Clip bytes per take byte, from the renders that finished in this batch:
/// the largest seen, so one small clip can't talk the estimate down.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutputRatio {
    ratio: Option<f64>,
}

impl OutputRatio {
    pub fn learn(&mut self, raw_bytes: u64, output_bytes: u64) {
        if raw_bytes == 0 {
            return;
        }
        let ratio = output_bytes as f64 / raw_bytes as f64;
        self.ratio = Some(self.ratio.map_or(ratio, |r| r.max(ratio)));
    }

    pub fn get(&self) -> Option<f64> {
        self.ratio
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;

    fn take(raw: u64) -> PendingTake {
        PendingTake {
            raw_bytes: raw,
            output_bytes: None,
            output_on_same_drive: false,
            deleted_after_render: true,
            render_coming: true,
        }
    }

    fn inputs(free: u64, next: u64, pending: &[PendingTake]) -> RoomInputs<'_> {
        RoomInputs {
            free_bytes: free,
            headroom_bytes: 15 * GB,
            writing_bytes: 0,
            next_clip_bytes: next,
            pending,
            output_ratio: None,
        }
    }

    #[test]
    fn a_clip_that_fits_past_the_headroom_goes_on() {
        assert_eq!(
            decide(&inputs(20 * GB, 5 * GB, &[])),
            RoomDecision::Continue
        );
        assert_eq!(
            decide(&inputs(20 * GB - 1, 5 * GB, &[])),
            RoomDecision::CannotFit { short_bytes: 1 }
        );
    }

    #[test]
    fn the_clip_still_recording_counts_against_the_next() {
        let mut i = inputs(25 * GB, 5 * GB, &[]);
        i.writing_bytes = 6 * GB;
        assert_eq!(i.needed_bytes(), 26 * GB);
        assert_eq!(decide(&i), RoomDecision::CannotFit { short_bytes: GB });
    }

    #[test]
    fn it_holds_when_renders_can_free_enough() {
        let pending = [take(3 * GB), take(3 * GB)];
        assert_eq!(
            decide(&inputs(16 * GB, 5 * GB, &pending)),
            RoomDecision::Hold {
                short_bytes: 4 * GB,
                reclaimable_bytes: 6 * GB
            }
        );
    }

    #[test]
    fn it_cannot_fit_when_every_render_would_still_leave_it_short() {
        let pending = [take(GB)];
        assert_eq!(
            decide(&inputs(16 * GB, 5 * GB, &pending)),
            RoomDecision::CannotFit {
                short_bytes: 4 * GB
            }
        );
    }

    #[test]
    fn kept_or_recycled_takes_free_nothing() {
        let mut kept = take(10 * GB);
        kept.deleted_after_render = false;
        assert_eq!(
            decide(&inputs(16 * GB, 5 * GB, &[kept])),
            RoomDecision::CannotFit {
                short_bytes: 4 * GB
            }
        );
    }

    /// #1684: a clip already written to the take's drive is in its free space
    /// already, so deleting the take frees all of it, whatever the clip's size.
    #[test]
    fn a_take_whose_clip_is_written_frees_the_whole_take() {
        let mut t = take(10 * GB);
        t.output_on_same_drive = true;
        t.output_bytes = Some(7 * GB);
        assert_eq!(t.frees(None), Some(10 * GB));
        assert_eq!(
            decide(&inputs(16 * GB, 5 * GB, &[t])),
            RoomDecision::Hold {
                short_bytes: 4 * GB,
                reclaimable_bytes: 10 * GB
            }
        );
    }

    #[test]
    fn an_unrendered_clip_on_the_same_drive_is_priced_by_the_learned_ratio() {
        let mut t = take(10 * GB);
        t.output_on_same_drive = true;
        let pending = [t];
        let mut i = inputs(16 * GB, 5 * GB, &pending);
        i.output_ratio = Some(0.7);
        assert_eq!(
            decide(&i),
            RoomDecision::CannotFit {
                short_bytes: 4 * GB
            }
        );
        i.output_ratio = Some(0.5);
        assert_eq!(
            decide(&i),
            RoomDecision::Hold {
                short_bytes: 4 * GB,
                reclaimable_bytes: 5 * GB
            }
        );
    }

    #[test]
    fn before_any_render_finished_it_waits_to_learn_rather_than_giving_up() {
        let mut t = take(GB);
        t.output_on_same_drive = true;
        let pending = [t];
        assert_eq!(
            decide(&inputs(16 * GB, 5 * GB, &pending)),
            RoomDecision::Hold {
                short_bytes: 4 * GB,
                reclaimable_bytes: 0
            }
        );
    }

    /// #1438: a take whose render failed, was cancelled or never got queued
    /// frees nothing. Counted on, it held the batch for good; now the clip
    /// can't fit and the batch stops with the reason.
    #[test]
    fn a_take_no_render_will_delete_frees_nothing() {
        let mut stuck = take(10 * GB);
        stuck.render_coming = false;
        assert_eq!(
            decide(&inputs(16 * GB, 5 * GB, &[stuck.clone()])),
            RoomDecision::CannotFit {
                short_bytes: 4 * GB
            }
        );
        // Not even as a take whose clip size can't be priced yet: that one
        // is waited for only while its render can still teach the ratio.
        stuck.output_on_same_drive = true;
        assert_eq!(
            decide(&inputs(16 * GB, 5 * GB, &[stuck])),
            RoomDecision::CannotFit {
                short_bytes: 4 * GB
            }
        );
        // With nothing left that will free space, the next clip's room alone
        // lets the batch go on.
        let mut gone = take(10 * GB);
        gone.render_coming = false;
        assert!(may_resume(&inputs(20 * GB, 5 * GB, &[gone])));
    }

    fn coming(statuses: &[&str], since_handover: Option<Duration>) -> bool {
        render_coming(&TakeRenderState {
            statuses,
            since_handover,
            ..TakeRenderState::default()
        })
    }

    #[test]
    fn a_render_is_coming_while_queued_running_or_just_handed_over() {
        let secs = |s| Some(Duration::from_secs(s));
        assert!(coming(&["Queued"], None));
        assert!(coming(&["Finished", "Rendering"], None));
        assert!(coming(&["Error", "Queued"], None));
        // All finished, just seen: the take goes now.
        assert!(coming(&["Finished", "Finished"], None));
        // Not in the list yet: coming for a while after the hand-over.
        assert!(coming(&[], secs(5)));
        assert!(!coming(&[], Some(QUEUE_GRACE)));
        assert!(!coming(&[], None));
        // Every row ended and not all finished: nothing will delete it.
        assert!(!coming(&["Error"], None));
        assert!(!coming(&["Cancelled"], secs(5)));
        assert!(!coming(&["Finished", "Error"], None));
    }

    /// Take cleanup takes a rendered take's rows out of the list before it
    /// deletes its files: in that window it is still coming, however long
    /// ago it was handed over.
    #[test]
    fn a_take_being_deleted_is_still_coming_with_no_rows_left() {
        let deleting = TakeRenderState {
            statuses: &[],
            since_handover: Some(QUEUE_GRACE * 3),
            deleting: true,
            ..TakeRenderState::default()
        };
        assert!(render_coming(&deleting));
        assert!(!render_coming(&TakeRenderState {
            deleting: false,
            ..deleting
        }));
    }

    /// A take whose renders all finished but that cleanup declined to delete
    /// stops counting after [`FINISHED_GRACE`], instead of holding for good.
    #[test]
    fn a_finished_take_cleanup_never_deletes_stops_counting() {
        let finished = |since| TakeRenderState {
            statuses: &["Finished"],
            since_finished: Some(since),
            ..TakeRenderState::default()
        };
        assert!(render_coming(&finished(Duration::from_secs(5))));
        assert!(!render_coming(&finished(FINISHED_GRACE)));
    }

    #[test]
    fn a_held_batch_stops_only_after_it_stays_unable_to_fit() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let mut stop = StopDebounce::default();
        assert!(!stop.should_stop(true, 10 * GB, at(0)));
        assert!(!stop.should_stop(true, 10 * GB, at(19)));
        assert!(stop.should_stop(true, 10 * GB, at(20)));

        // A look that fits starts it over.
        let mut stop = StopDebounce::default();
        assert!(!stop.should_stop(true, 10 * GB, at(0)));
        assert!(!stop.should_stop(false, 10 * GB, at(10)));
        assert!(!stop.should_stop(true, 10 * GB, at(25)));
        assert!(stop.should_stop(true, 10 * GB, at(45)));

        // Free space rising (a take being deleted) starts it over; small
        // wobbles don't.
        let mut stop = StopDebounce::default();
        assert!(!stop.should_stop(true, 10 * GB, at(0)));
        assert!(!stop.should_stop(true, 12 * GB, at(15)));
        assert!(!stop.should_stop(true, 12 * GB, at(30)));
        assert!(!stop.should_stop(true, 12 * GB + FREEING_BYTES, at(34)));
        assert!(stop.should_stop(true, 12 * GB, at(35)));
    }

    /// #2014: the time a run has left counts down from its start, and there
    /// is none without a run.
    #[test]
    fn a_debounce_says_how_long_its_run_has_left() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let mut stop = StopDebounce::lasting(Duration::from_secs(60));
        assert_eq!(stop.left(at(0)), None);
        assert!(!stop.should_stop(true, 0, at(5)));
        assert_eq!(stop.left(at(5)), Some(Duration::from_secs(60)));
        assert_eq!(stop.left(at(50)), Some(Duration::from_secs(15)));
        assert_eq!(stop.left(at(90)), Some(Duration::ZERO));
        assert!(!stop.should_stop(false, 0, at(51)));
        assert_eq!(stop.left(at(51)), None);
    }

    #[test]
    fn it_resumes_with_a_clip_to_spare_while_renders_can_free_more() {
        let pending = [take(10 * GB)];
        // Room for the next clip only: wait for one more.
        assert!(!may_resume(&inputs(20 * GB, 5 * GB, &pending)));
        assert!(may_resume(&inputs(25 * GB, 5 * GB, &pending)));
        // Nothing left to free: the next clip's room is enough.
        assert!(may_resume(&inputs(20 * GB, 5 * GB, &[])));
        assert!(!may_resume(&inputs(19 * GB, 5 * GB, &[])));
    }

    /// #1684: takes kept after their render ("Only when space is needed";
    /// `take` is one) ask for the extra clip's worth only as far as deleting
    /// them can reach.
    #[test]
    fn kept_takes_ask_for_the_extra_clip_they_can_free() {
        let pending = [take(3 * GB)];
        let i = inputs(20 * GB, 5 * GB, &pending);
        assert_eq!(i.needed_bytes(), 20 * GB);
        // Free + what the kept take frees reaches 23 GB: the extra is 3 GB,
        // not the whole 5 GB clip nothing would ever free.
        assert_eq!(resume_bytes(&i), 23 * GB);
        assert!(!may_resume(&i));
        assert!(may_resume(&inputs(23 * GB, 5 * GB, &[])));
        // Plenty to free: the whole extra clip.
        let pending = [take(10 * GB)];
        assert_eq!(resume_bytes(&inputs(20 * GB, 5 * GB, &pending)), 25 * GB);
    }

    /// Deletable takes while still short of the bare need: the figure is the
    /// need plus what they can free beyond it, up to a clip.
    #[test]
    fn deletable_takes_short_of_the_need_ask_for_need_plus_extra() {
        let pending = [take(2 * GB), take(2 * GB)];
        let i = inputs(17 * GB, 5 * GB, &pending);
        assert_eq!(resume_bytes(&i), 21 * GB);
        assert!(!may_resume(&i));
        assert!(matches!(decide(&i), RoomDecision::Hold { .. }));
    }

    /// Exactly the room asked for goes on, a byte less doesn't.
    #[test]
    fn exactly_enough_room_goes_on() {
        let pending = [take(10 * GB)];
        assert!(may_resume(&inputs(25 * GB, 5 * GB, &pending)));
        assert!(!may_resume(&inputs(25 * GB - 1, 5 * GB, &pending)));
        assert!(may_resume(&inputs(20 * GB, 5 * GB, &[])));
    }

    /// Nothing deletable and short: no extra to wait for, and `decide` says
    /// it can't fit, so the hold stops clearly rather than waiting.
    #[test]
    fn nothing_deletable_and_short_cannot_fit() {
        let mut gone = take(10 * GB);
        gone.render_coming = false;
        let i = inputs(18 * GB, 5 * GB, std::slice::from_ref(&gone));
        assert_eq!(resume_bytes(&i), 20 * GB);
        assert!(!may_resume(&i));
        assert_eq!(
            decide(&i),
            RoomDecision::CannotFit {
                short_bytes: 2 * GB
            }
        );
        // With the need met and nothing to free, it goes on.
        assert!(may_resume(&inputs(20 * GB, 5 * GB, &[gone])));
    }

    /// A take that can't be priced yet asks for the whole extra clip.
    #[test]
    fn an_unpriced_take_asks_for_the_whole_extra_clip() {
        let mut unpriced = take(GB);
        unpriced.output_on_same_drive = true;
        assert_eq!(resume_bytes(&inputs(20 * GB, 5 * GB, &[unpriced])), 25 * GB);
    }

    #[test]
    fn a_hold_lasts_the_shortfall_over_the_rate_renders_free_space() {
        assert_eq!(hold_seconds(4 * GB, Some(GB as f64 / 2.0)), Some(8.0));
        assert_eq!(hold_seconds(4 * GB, None), None);
        assert_eq!(hold_seconds(4 * GB, Some(0.0)), None);
    }

    #[test]
    fn the_clip_size_learns_from_landed_takes_and_never_passes_the_planner() {
        let mut model = ClipSizeModel::default();
        assert_eq!(model.estimate(9 * GB), 9 * GB);
        model.learn(GB, 4 * GB);
        model.learn(GB / 2, 4 * GB);
        // The largest share, a quarter of the planned bytes, times the margin.
        assert_eq!(model.estimate(8 * GB), 3 * GB);
        model.learn(0, 0);
        model.learn(GB, 0);
        assert_eq!(model.estimate(8 * GB), 3 * GB);
        // Never above the planner's figure.
        model.learn(3 * GB, 4 * GB);
        assert_eq!(model.estimate(8 * GB), 8 * GB);
    }

    /// #1497: a take from a 100 fps demo (1000 ticks for 10 s) teaches
    /// nothing about ticks of a 25 fps demo (250 ticks for 10 s). Both 10 s
    /// clips are planned at 4 GB; the first wrote 2 GB, so the second is
    /// expected at about the same, not at a quarter of it, which a rate per
    /// demo tick gave (0.75 GB).
    #[test]
    fn a_take_from_one_demo_rate_prices_a_clip_of_another_by_the_plan() {
        let mut model = ClipSizeModel::default();
        model.learn(2 * GB, 4 * GB);
        assert_eq!(model.estimate(4 * GB), 3 * GB);
    }

    #[test]
    fn the_output_ratio_keeps_the_largest_seen() {
        let mut ratio = OutputRatio::default();
        assert_eq!(ratio.get(), None);
        ratio.learn(10, 4);
        ratio.learn(10, 2);
        assert_eq!(ratio.get(), Some(0.4));
        ratio.learn(0, 5);
        assert_eq!(ratio.get(), Some(0.4));
    }
}
