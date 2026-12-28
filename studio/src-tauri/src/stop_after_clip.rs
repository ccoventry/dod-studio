//! "Stop after this clip": ends a running batch between two clips, so no clip
//! is cut short the way a Cancel cuts one.
//!
//! The page asks ([`stop_batch_after_clip`]), the capture engine has the
//! hook's batch hold at the next clip boundary (`StopCause::after_clip_asked`,
//! the hold Render While Capturing uses, #861), and once the game says it
//! holds, [`AfterClip`] lets the take just recorded reach the disk and ends
//! the batch. Only a batch the hook runs can hold, so only there is it offered
//! (`planned_event`'s `can_stop_after_clip`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lock_recover::lock_or_recover;
use native::capture_engine::{StopCause, StopReason};
use native::log_markdown;
use native::patch::types::CaptureBlock;
use serde_json::{Value, json};

use crate::capture_manager::CaptureManager;
use crate::messages::capture as text;

/// How long the take just recorded gets before the game is closed: HLAE's
/// FFmpeg closes the video a moment after the recording stops.
const FLUSH: Duration = Duration::from_secs(2);
/// How often a take that Render While Capturing still waits for is looked at.
const POLL: Duration = Duration::from_millis(250);

/// Asks the running batch to stop once the clip it records is done.
#[tauri::command]
pub async fn stop_batch_after_clip(state: tauri::State<'_, CaptureManager>) -> Result<(), String> {
    let running = state.is_running();
    log_markdown(&text::stop_after_clip_asked(running));
    if running {
        state.stop_cause.ask_after_clip();
    }
    Ok(())
}

/// The `capture_batch_planned` event: which highlights each clip of the batch
/// records, in the order the game records them, so the page can say where each
/// one is. `demos` holds each demo's clips; `demo` counts them as `DEMO_START`
/// does, from 1.
pub(crate) fn planned_event<'a>(
    session_id: &str,
    streak_uids: &[String],
    demos: impl Iterator<Item = &'a [CaptureBlock]>,
    can_stop_after_clip: bool,
) -> Value {
    let clips: Vec<Value> = demos
        .enumerate()
        .flat_map(|(i, blocks)| {
            let mut blocks: Vec<&CaptureBlock> = blocks.iter().collect();
            blocks.sort_by_key(|b| b.block_index);
            blocks.into_iter().map(move |b| {
                let uids: Vec<&String> = b
                    .source_streak_indices
                    .iter()
                    .filter_map(|&at| streak_uids.get(at))
                    .collect();
                json!({ "demo": i + 1, "uids": uids })
            })
        })
        .collect();
    json!({
        "session_id": session_id,
        "can_stop_after_clip": can_stop_after_clip,
        "clips": clips,
    })
}

/// Ends the batch it is made for once the game holds between two clips and
/// the user asked for that. Dropped as the batch ends, after which it raises
/// nothing: the cancel flag is the next batch's then.
pub(crate) struct AfterClip {
    stop_cause: Arc<StopCause>,
    cancel: Arc<AtomicBool>,
    /// The batch ended. Held while the flag goes up, so neither can come
    /// between the other's look and act.
    over: Arc<Mutex<bool>>,
    /// The clip the game is at is the batch's last.
    at_last_clip: bool,
    /// The held batch is being ended.
    ending: bool,
}

impl AfterClip {
    pub(crate) fn new(stop_cause: Arc<StopCause>, cancel: Arc<AtomicBool>) -> Self {
        Self {
            stop_cause,
            cancel,
            over: Arc::new(Mutex::new(false)),
            at_last_clip: false,
            ending: false,
        }
    }

    /// The batch goes to clip `clip` of `clips` in demo `demo` of `demos`.
    pub(crate) fn at_clip(&mut self, demo: u32, demos: u32, clip: u32, clips: u32) {
        self.at_last_clip = demo >= demos && clip >= clips;
    }

    /// The game holds between two clips. The hook repeats this while it
    /// holds. `settling` says whether a recorded take is still being handed
    /// to its render, which the batch's end would call off.
    pub(crate) fn held(&mut self, settling: impl Fn() -> bool + Send + 'static) {
        if self.ending || !self.stop_cause.after_clip_asked() {
            return;
        }
        if self.at_last_clip {
            // Nothing is left to leave out: the batch ends by itself.
            self.stop_cause.drop_after_clip();
            log_markdown(text::STOP_AFTER_CLIP_WAS_LAST);
            return;
        }
        self.ending = true;
        log_markdown(text::STOP_AFTER_CLIP_HELD);
        let (stop_cause, cancel) = (Arc::clone(&self.stop_cause), Arc::clone(&self.cancel));
        let over = Arc::clone(&self.over);
        std::thread::spawn(move || {
            std::thread::sleep(FLUSH);
            while settling() && !*lock_or_recover(&over) && !cancel.load(Ordering::Relaxed) {
                std::thread::sleep(POLL);
            }
            end_batch(&over, &stop_cause, &cancel);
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

    fn asked() -> (Arc<StopCause>, Arc<AtomicBool>) {
        let cause = Arc::new(StopCause::default());
        cause.ask_after_clip();
        (cause, Arc::new(AtomicBool::new(false)))
    }

    #[test]
    fn a_held_batch_is_ended_with_the_reason_set() {
        let (cause, cancel) = asked();
        end_batch(&Mutex::new(false), &cause, &cancel);
        assert!(cancel.load(Ordering::Relaxed));
        assert_eq!(cause.get(), Some(StopReason::AfterClip));
    }

    /// The flag is the next batch's once this one ended, and a Cancel that
    /// came first stays a Cancel.
    #[test]
    fn a_batch_that_is_over_or_cancelled_is_not_ended_again() {
        let (cause, cancel) = asked();
        let after_clip = AfterClip::new(Arc::clone(&cause), Arc::clone(&cancel));
        let over = Arc::clone(&after_clip.over);
        drop(after_clip);
        end_batch(&over, &cause, &cancel);
        assert!(!cancel.load(Ordering::Relaxed));
        cancel.store(true, Ordering::Relaxed);
        end_batch(&Mutex::new(false), &cause, &cancel);
        assert_eq!(cause.get(), None);
    }

    /// A hold for the last clip's end has nothing to stop: the batch goes on
    /// to its own end, and its clips are finished as any batch's.
    #[test]
    fn the_last_clip_lets_the_batch_finish() {
        let (cause, cancel) = asked();
        let mut after_clip = AfterClip::new(Arc::clone(&cause), cancel);
        after_clip.at_clip(2, 2, 3, 3);
        after_clip.held(|| false);
        assert!(!cause.after_clip_asked());
        assert!(!after_clip.ending);
    }

    #[test]
    fn a_hold_nobody_asked_for_ends_nothing() {
        let cause = Arc::new(StopCause::default());
        let mut after_clip = AfterClip::new(cause, Arc::new(AtomicBool::new(false)));
        after_clip.at_clip(1, 2, 1, 3);
        after_clip.held(|| false);
        assert!(!after_clip.ending);
    }

    fn block(index: usize, streaks: Vec<usize>) -> CaptureBlock {
        CaptureBlock {
            demo_name: "d".into(),
            block_index: index,
            drive_index: 0,
            take_folder: format!("b{index}").into(),
            take_key: format!("s/b{index}"),
            source_streak_indices: streaks,
            start_tick: 0,
            end_tick: 0,
            record_start_tick: 0,
            record_stop_tick: 0,
            ramped_gaps: 0,
            plan: None,
            planned_bytes: None,
            route_link: None,
        }
    }

    #[test]
    fn the_plan_names_each_clips_highlights_in_the_order_they_record() {
        let uids: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        let demos = [
            vec![block(1, vec![2]), block(0, vec![0, 1])],
            vec![block(0, vec![3])],
        ];
        let event = planned_event("s1", &uids, demos.iter().map(Vec::as_slice), true);
        assert_eq!(
            event,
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
}
