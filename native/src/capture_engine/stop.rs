//! Why a batch was told to stop by something other than the user's Cancel.
//!
//! Render While Capturing ends a batch it can never give room to by raising
//! the same cancel flag Cancel Batch raises (#1685). The flag only says "stop",
//! so the reason travels beside it: the room watch sets it before it raises
//! the flag, and the engine reads it when it ends the batch, to log and report
//! what happened instead of a Cancel nobody pressed.
//!
//! "Stop after this clip" travels here too: the user asks, the engine has the
//! hook's batch hold at the next clip boundary, and Studio ends the held batch
//! with [`StopReason::AfterClip`], so no clip is cut short. A batch that holds
//! already, for Render While Capturing's room or an unplugged capture drive
//! (#2014), is ended where it is: it may be holding because the drive is full,
//! and nothing records while it does.

use lock_recover::lock_or_recover;
use std::sync::Mutex;

/// What stopped a batch that nobody cancelled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// Render While Capturing found no way to make room for clip `clip`
    /// (1-based); `why` is its full sentence, with the drive and the
    /// shortfall.
    Room { clip: usize, why: String },
    /// Render While Capturing held the batch before clip `clip` (1-based)
    /// because its capture drive was unplugged, and it stayed gone (#2014);
    /// `why` is its full sentence, with the drive.
    DriveGone { clip: usize, why: String },
    /// The user asked for the batch to stop once its clip was recorded.
    AfterClip,
}

/// The batch's stop reason, shared by the code that raises the cancel flag
/// and the engine that ends the batch.
#[derive(Debug, Default)]
pub struct StopCause {
    reason: Mutex<Option<StopReason>>,
    after_clip: Mutex<AfterClipAsk>,
}

/// "Stop after this clip", against where the batch is. The hook can hold
/// before a clip it already announced has been recorded (its run-up is a clip
/// boundary too), so a stop asked for during a run-up is not due until that
/// clip records: the page names it as the one that will be finished.
#[derive(Debug, Default)]
struct AfterClipAsk {
    asked: bool,
    /// A clip is being recorded, or was, with none announced since.
    at_a_clip: bool,
    /// The batch is to hold at its next clip boundary. It stays once set: the
    /// next clip is announced while the batch already holds.
    due: bool,
    /// The game said the batch holds, and it was not told to go on since.
    held: bool,
    /// It held when it was last told to go on.
    going: bool,
}

impl StopCause {
    /// Records the reason. Call it before raising the cancel flag, so a reader
    /// that sees the flag sees the reason. The first reason stands.
    pub fn set(&self, reason: StopReason) {
        lock_or_recover(&self.reason).get_or_insert(reason);
    }

    pub fn get(&self) -> Option<StopReason> {
        lock_or_recover(&self.reason).clone()
    }

    /// The user asked for the batch to stop after the clip it is at. Returns
    /// whether it holds between two clips, so that it ends with no other one.
    pub fn ask_after_clip(&self) -> bool {
        let mut ask = lock_or_recover(&self.after_clip);
        ask.asked = true;
        ask.due |= ask.at_a_clip || ask.held;
        ask.held
    }

    /// Nothing is left to stop: the clip was the batch's last, so it goes on
    /// to its end.
    pub fn drop_after_clip(&self) {
        let mut ask = lock_or_recover(&self.after_clip);
        ask.asked = false;
        ask.due = false;
    }

    /// The batch goes to its next clip, or the next demo.
    pub fn clip_announced(&self) {
        lock_or_recover(&self.after_clip).at_a_clip = false;
    }

    /// A clip started recording.
    pub fn clip_started(&self) {
        let mut ask = lock_or_recover(&self.after_clip);
        ask.at_a_clip = true;
        ask.held = false;
        ask.due |= ask.asked;
    }

    /// The game said that the batch holds (`true`), or that it goes on.
    pub fn batch_held(&self, held: bool) {
        lock_or_recover(&self.after_clip).held = held;
    }

    /// Whether a held batch may be told to go on: not when it is to end here.
    /// From a yes on it counts as gone on, so a stop asked for while the word
    /// is on its way to the game waits for the clip that comes.
    pub fn may_go_on(&self) -> bool {
        let mut ask = lock_or_recover(&self.after_clip);
        if !ask.due {
            ask.going = std::mem::take(&mut ask.held);
        }
        !ask.due
    }

    /// The word to go on did not reach the game, so a batch that held still
    /// does. A stop asked for meanwhile ends it here.
    pub fn still_held(&self) {
        let mut ask = lock_or_recover(&self.after_clip);
        if std::mem::take(&mut ask.going) {
            ask.held = true;
            ask.due |= ask.asked;
        }
    }

    /// Whether the batch is to end at the clip boundary it comes to.
    pub fn after_clip_due(&self) -> bool {
        lock_or_recover(&self.after_clip).due
    }

    /// A new batch starts without the last one's reason, or its stop.
    pub fn clear(&self) {
        *lock_or_recover(&self.reason) = None;
        *lock_or_recover(&self.after_clip) = AfterClipAsk::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(clip: usize) -> StopReason {
        StopReason::Room {
            clip,
            why: "no room".into(),
        }
    }

    #[test]
    fn a_cause_starts_empty_keeps_the_first_reason_and_clears() {
        let cause = StopCause::default();
        assert_eq!(cause.get(), None);
        cause.set(room(3));
        cause.set(room(9));
        assert_eq!(cause.get(), Some(room(3)));
        cause.clear();
        assert_eq!(cause.get(), None);
    }

    #[test]
    fn a_stop_asked_while_a_clip_records_is_due_at_once_and_stays_due() {
        let cause = StopCause::default();
        cause.clip_announced();
        cause.clip_started();
        assert!(!cause.after_clip_due());
        cause.ask_after_clip();
        assert!(cause.after_clip_due());
        assert_eq!(cause.get(), None, "asked for, not stopped yet");
        // The next clip is announced while the batch already holds.
        cause.clip_announced();
        assert!(cause.after_clip_due());
        cause.drop_after_clip();
        assert!(!cause.after_clip_due());
    }

    /// The page says "Capturing 5 of 9" from the run-up on: clip 5 is the one
    /// to finish, not clip 4.
    #[test]
    fn a_stop_asked_on_the_way_to_a_clip_waits_for_that_clip() {
        let cause = StopCause::default();
        cause.ask_after_clip();
        assert!(!cause.after_clip_due(), "nothing is recorded yet");
        cause.clip_announced();
        assert!(!cause.after_clip_due());
        cause.clip_started();
        assert!(cause.after_clip_due());
        cause.clear();
        assert!(!cause.after_clip_due(), "a new batch starts without it");
        cause.clip_started();
        assert!(!cause.after_clip_due());
    }

    /// A batch that waits for room before clip 2 is not made to record it.
    #[test]
    fn a_stop_asked_while_the_batch_holds_is_due_at_once() {
        let cause = StopCause::default();
        cause.clip_started();
        cause.clip_announced();
        cause.batch_held(true);
        assert!(cause.ask_after_clip(), "no other clip");
        assert!(cause.after_clip_due());
        assert!(!cause.may_go_on(), "room that opens up doesn't start it");
        assert!(cause.after_clip_due());
    }

    /// The game never took the word to go on, or it would wait for good for a
    /// clip to be finished.
    #[test]
    fn a_stop_asked_while_the_word_to_go_on_fails_is_due() {
        let cause = StopCause::default();
        cause.batch_held(true);
        assert!(cause.may_go_on());
        assert!(!cause.ask_after_clip());
        cause.still_held();
        assert!(cause.after_clip_due());
        let nobody_asked = StopCause::default();
        nobody_asked.batch_held(true);
        assert!(nobody_asked.may_go_on());
        nobody_asked.still_held();
        assert!(!nobody_asked.after_clip_due());
        assert!(nobody_asked.ask_after_clip());
    }

    /// Room can open up before the clip that records is done: the word that
    /// lifts the hold is then sent to a game that never held.
    #[test]
    fn a_word_to_go_on_that_fails_holds_no_batch_that_records() {
        let cause = StopCause::default();
        cause.clip_started();
        assert!(cause.may_go_on());
        cause.still_held();
        assert!(!cause.ask_after_clip());
        assert!(cause.after_clip_due());
    }

    /// The word to go on may be on its way to the game when the user asks: the
    /// clip it goes to is then finished, as on any run-up.
    #[test]
    fn a_stop_asked_as_a_held_batch_goes_on_waits_for_the_next_clip() {
        let told = StopCause::default();
        told.batch_held(true);
        assert!(told.may_go_on());
        let heard = StopCause::default();
        heard.batch_held(true);
        heard.batch_held(false);
        for cause in [told, heard] {
            assert!(!cause.ask_after_clip());
            assert!(!cause.after_clip_due());
            cause.clip_started();
            assert!(cause.after_clip_due());
        }
    }
}
