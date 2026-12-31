//! "Stop after this clip": ends a running batch between two clips, so no clip
//! is cut short the way a Cancel cuts one.
//!
//! The page asks ([`stop_batch_after_clip`]), the capture engine has the
//! hook's batch hold at the clip boundary after that clip
//! (`StopCause::after_clip_due`, the hold Render While Capturing uses, #861),
//! and once the game says it holds, [`AfterClip`] lets the take just recorded
//! reach the disk and ends the batch. Only a batch the hook runs can hold, so
//! only there is it offered ([`BatchPlan::event`]'s `can_stop_after_clip`).
//! Two clips so close together that the game records them without a run-up
//! between have no boundary, so the second is recorded too. A batch that holds
//! already, for room or an unplugged capture drive (#2014), ends without
//! another clip.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lock_recover::lock_or_recover;
use native::capture_engine::{StopCause, StopReason};
use native::log_markdown;
use native::patch::types::CaptureBlock;
use serde_json::{Value, json};
use tauri::Emitter;

use crate::capture_manager::CaptureManager;
use crate::messages::capture as text;

/// How long the take just recorded gets before the game is closed: HLAE's
/// FFmpeg closes the video a moment after the recording stops.
const FLUSH: Duration = Duration::from_secs(2);
/// How often a take that Render While Capturing still waits for is looked at.
const POLL: Duration = Duration::from_millis(250);

/// Asks the running batch to stop once the clip it records is done. Returns
/// whether it holds between two clips now, and so ends without another one.
#[tauri::command]
pub async fn stop_batch_after_clip(
    state: tauri::State<'_, CaptureManager>,
) -> Result<bool, String> {
    let running = state.is_running();
    let held = running && state.stop_cause.ask_after_clip();
    log_markdown(&text::stop_after_clip_asked(running, held));
    Ok(held)
}

/// Says to the page that the game holds between two clips, or goes on: a stop
/// asked for while it holds leaves out the clip it would go to. Render While
/// Capturing's own word on a hold comes later, and with its figures.
pub(crate) fn emit_held(app: &tauri::AppHandle, held: bool) {
    let _ = app.emit("capture_batch_held", json!({ "held": held }));
}

/// One clip of the batch, in the order the game records them.
struct PlannedClip {
    /// Its demo, counted from 1 as `DEMO_START` does.
    demo: u32,
    /// The ticks its `START_RECORD` and `STOP_RECORD` name.
    start_tick: i64,
    stop_tick: i64,
    /// Its highlights' durable ids.
    uids: Vec<String>,
}

/// The batch's clips, to say which one a marker is about. A skipped demo sends
/// no markers for its clips, so a count would fall behind.
pub(crate) struct BatchPlan(Vec<PlannedClip>);

impl BatchPlan {
    /// `demos` holds the clips of each demo that has any.
    pub(crate) fn new<'a>(
        streak_uids: &[String],
        demos: impl Iterator<Item = &'a [CaptureBlock]>,
    ) -> Self {
        let clips = (1..).zip(demos).flat_map(|(demo, blocks)| {
            let mut blocks: Vec<&CaptureBlock> = blocks.iter().collect();
            blocks.sort_by_key(|b| b.block_index);
            blocks.into_iter().map(move |b| PlannedClip {
                demo,
                start_tick: b.record_start_tick.into(),
                stop_tick: b.record_stop_tick.into(),
                uids: b
                    .source_streak_indices
                    .iter()
                    .filter_map(|&at| streak_uids.get(at).cloned())
                    .collect(),
            })
        });
        Self(clips.collect())
    }

    /// The `capture_batch_planned` event: which highlights each clip records,
    /// so the page can say where each one is.
    pub(crate) fn event(&self, session_id: &str, can_stop_after_clip: bool) -> Value {
        let clips: Vec<Value> = self
            .0
            .iter()
            .map(|clip| json!({ "demo": clip.demo, "uids": clip.uids }))
            .collect();
        json!({
            "session_id": session_id,
            "can_stop_after_clip": can_stop_after_clip,
            "clips": clips,
        })
    }

    fn place(&self, demo: u32, is_it: impl Fn(&PlannedClip) -> bool) -> Option<usize> {
        self.0.iter().position(|c| c.demo == demo && is_it(c))
    }
}

/// Ends the batch it is made for once the game holds between two clips and
/// the user asked for that. Dropped as the batch ends, after which it raises
/// nothing: the cancel flag is the next batch's then.
pub(crate) struct AfterClip {
    stop_cause: Arc<StopCause>,
    cancel: Arc<AtomicBool>,
    plan: BatchPlan,
    /// The demo that plays.
    demo: u32,
    /// The batch's last clip was recorded.
    all_recorded: bool,
    /// The batch ended. Held while the flag goes up, so neither can come
    /// between the other's look and act.
    over: Arc<Mutex<bool>>,
    /// The held batch is being ended, unless this goes down first: a clip
    /// that starts shows that it did not hold.
    ending: Option<Arc<AtomicBool>>,
    flush: Duration,
}

impl AfterClip {
    pub(crate) fn new(
        plan: BatchPlan,
        stop_cause: Arc<StopCause>,
        cancel: Arc<AtomicBool>,
    ) -> Self {
        Self {
            stop_cause,
            cancel,
            plan,
            demo: 0,
            all_recorded: false,
            over: Arc::new(Mutex::new(false)),
            ending: None,
            flush: FLUSH,
        }
    }

    /// Demo `demo` started, counted from 1.
    pub(crate) fn demo_started(&mut self, demo: u32) {
        self.demo = demo;
    }

    /// The place in the batch, from 0, of the clip whose recording started.
    pub(crate) fn clip_started(&mut self, tick: Option<i64>) -> Option<usize> {
        if let Some(goes_on) = self.ending.take() {
            goes_on.store(false, Ordering::Relaxed);
        }
        self.plan.place(self.demo, |c| Some(c.start_tick) == tick)
    }

    /// The same for one whose recording stopped.
    pub(crate) fn clip_recorded(&mut self, tick: Option<i64>) -> Option<usize> {
        let place = self.plan.place(self.demo, |c| Some(c.stop_tick) == tick);
        self.all_recorded |= place.is_some_and(|at| at + 1 == self.plan.0.len());
        place
    }

    /// The game holds between two clips. The hook repeats this while it
    /// holds. `settling` says whether Render While Capturing still sees a
    /// recorded take change: its video may not be closed yet, and the batch's
    /// end closes the game.
    pub(crate) fn held(&mut self, settling: impl Fn() -> bool + Send + 'static) {
        if self.ending.is_some() || !self.stop_cause.after_clip_due() {
            return;
        }
        if self.all_recorded {
            // Nothing is left to leave out: the batch ends by itself.
            self.stop_cause.drop_after_clip();
            log_markdown(text::STOP_AFTER_CLIP_WAS_LAST);
            return;
        }
        let goes_on = Arc::new(AtomicBool::new(true));
        self.ending = Some(Arc::clone(&goes_on));
        log_markdown(text::STOP_AFTER_CLIP_HELD);
        let (stop_cause, cancel) = (Arc::clone(&self.stop_cause), Arc::clone(&self.cancel));
        let (over, flush) = (Arc::clone(&self.over), self.flush);
        std::thread::spawn(move || {
            std::thread::sleep(flush);
            while settling() && !*lock_or_recover(&over) && !cancel.load(Ordering::Relaxed) {
                std::thread::sleep(POLL.min(flush));
            }
            if goes_on.load(Ordering::Relaxed) {
                end_batch(&over, &stop_cause, &cancel);
            }
        });
    }
}

impl Drop for AfterClip {
    fn drop(&mut self) {
        *lock_or_recover(&self.over) = true;
    }
}

/// Raises the cancel flag with the reason set first, as `stop_for_room` does,
/// unless the batch is over or the flag is up already.
fn end_batch(over: &Mutex<bool>, stop_cause: &StopCause, cancel: &AtomicBool) {
    let over = lock_or_recover(over);
    if *over || cancel.load(Ordering::Relaxed) {
        return;
    }
    stop_cause.set(StopReason::AfterClip);
    cancel.store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two clips of one demo and one of another, in Studio's plan.
    fn plan() -> BatchPlan {
        let uids: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        let demos = [
            vec![block(1, vec![2]), block(0, vec![0, 1])],
            vec![block(0, vec![3])],
        ];
        BatchPlan::new(&uids, demos.iter().map(Vec::as_slice))
    }

    /// An `AfterClip` that waits no 2 s, its stop asked for while the batch
    /// was at a clip.
    fn asked() -> (AfterClip, Arc<StopCause>, Arc<AtomicBool>) {
        let cause = Arc::new(StopCause::default());
        cause.clip_started();
        cause.ask_after_clip();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut after = AfterClip::new(plan(), Arc::clone(&cause), Arc::clone(&cancel));
        after.flush = Duration::from_millis(1);
        (after, cause, cancel)
    }

    /// Whether the flag goes up within a second.
    fn goes_up(cancel: &AtomicBool) -> bool {
        (0..200).any(|_| {
            std::thread::sleep(Duration::from_millis(5));
            cancel.load(Ordering::Relaxed)
        })
    }

    #[test]
    fn a_held_batch_is_ended_with_the_reason_set() {
        let (mut after, cause, cancel) = asked();
        after.demo_started(1);
        assert_eq!(after.clip_started(Some(100)), Some(0));
        assert_eq!(after.clip_recorded(Some(150)), Some(0));
        after.held(|| false);
        assert!(goes_up(&cancel));
        assert_eq!(cause.get(), Some(StopReason::AfterClip));
    }

    /// The take is still being written, so the game isn't closed yet; and the
    /// hook repeats that it holds.
    #[test]
    fn a_take_that_settles_is_waited_for() {
        let (mut after, _, cancel) = asked();
        let settling = Arc::new(AtomicBool::new(true));
        let asks = Arc::clone(&settling);
        after.held(move || asks.load(Ordering::Relaxed));
        after.held(|| false);
        std::thread::sleep(Duration::from_millis(50));
        assert!(!cancel.load(Ordering::Relaxed), "it settles still");
        settling.store(false, Ordering::Relaxed);
        assert!(goes_up(&cancel));
    }

    /// The batch was thought to hold and did not: that clip is not cut.
    #[test]
    fn a_clip_that_starts_calls_the_end_off() {
        let (mut after, cause, cancel) = asked();
        after.flush = Duration::from_millis(40);
        after.demo_started(1);
        after.held(|| false);
        assert_eq!(after.clip_started(Some(200)), Some(1));
        std::thread::sleep(Duration::from_millis(120));
        assert!(!cancel.load(Ordering::Relaxed));
        // The stop is still due, at that clip's end.
        assert!(cause.after_clip_due());
        after.held(|| false);
        assert!(goes_up(&cancel));
    }

    /// The flag is the next batch's once this one ended, and a Cancel that
    /// came first stays a Cancel.
    #[test]
    fn a_batch_that_is_over_or_cancelled_is_not_ended_again() {
        let (mut after, cause, cancel) = asked();
        after.flush = Duration::from_millis(40);
        after.held(|| false);
        drop(after);
        std::thread::sleep(Duration::from_millis(120));
        assert!(!cancel.load(Ordering::Relaxed));
        cancel.store(true, Ordering::Relaxed);
        end_batch(&Mutex::new(false), &cause, &cancel);
        assert_eq!(cause.get(), None);
    }

    /// A hold after the last clip has nothing to stop: the batch goes on to
    /// its own end, and its clips are finished as any batch's.
    #[test]
    fn the_last_clip_lets_the_batch_finish() {
        let (mut after, cause, _) = asked();
        after.demo_started(2);
        assert_eq!(after.clip_recorded(Some(150)), Some(2));
        after.held(|| false);
        assert!(!cause.after_clip_due());
        assert!(after.ending.is_none());
    }

    #[test]
    fn a_hold_nobody_asked_for_ends_nothing() {
        let cause = Arc::new(StopCause::default());
        let mut after = AfterClip::new(plan(), cause, Arc::new(AtomicBool::new(false)));
        after.held(|| false);
        assert!(after.ending.is_none());
    }

    /// Block `index` of its demo, recorded from tick 100 to 150 for the
    /// first one and 100 ticks later for each after it.
    fn block(index: usize, streaks: Vec<usize>) -> CaptureBlock {
        let start = 100 * (index as i32 + 1);
        CaptureBlock {
            demo_name: "d".into(),
            block_index: index,
            drive_index: 0,
            take_folder: format!("b{index}").into(),
            take_key: format!("s/b{index}"),
            source_streak_indices: streaks,
            start_tick: 0,
            end_tick: 0,
            record_start_tick: start,
            record_stop_tick: start + 50,
            ramped_gaps: 0,
            plan: None,
            planned_bytes: None,
            route_link: None,
        }
    }

    #[test]
    fn the_plan_names_each_clips_highlights_in_the_order_they_record() {
        assert_eq!(
            plan().event("s1", true),
            json!({
                "session_id": "s1",
                "can_stop_after_clip": true,
                "clips": [
                    { "demo": 1, "uids": ["a", "b"] },
                    { "demo": 1, "uids": ["c"] },
                    { "demo": 2, "uids": ["d"] },
                ],
            })
        );
    }

    #[test]
    fn a_marker_no_clip_has_is_nobodys() {
        let (mut after, ..) = asked();
        after.demo_started(1);
        assert_eq!(after.clip_started(Some(150)), None);
        assert_eq!(after.clip_recorded(None), None);
        assert!(!after.all_recorded);
    }
}
