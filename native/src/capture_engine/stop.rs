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
//! with [`StopReason::AfterClip`], so no clip is cut short.

use lock_recover::lock_or_recover;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// What stopped a batch that nobody cancelled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// Render While Capturing found no way to make room for clip `clip`
    /// (1-based); `why` is its full sentence, with the drive and the
    /// shortfall.
    Room { clip: usize, why: String },
    /// The user asked for the batch to stop once its clip was recorded.
    AfterClip,
}

/// The batch's stop reason, shared by the code that raises the cancel flag
/// and the engine that ends the batch.
#[derive(Debug, Default)]
pub struct StopCause {
    reason: Mutex<Option<StopReason>>,
    /// The batch is to hold at the next clip boundary, to be stopped there.
    after_clip: AtomicBool,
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

    /// The user asked for the batch to stop after the clip it records.
    pub fn ask_after_clip(&self) {
        self.after_clip.store(true, Ordering::Relaxed);
    }

    /// Nothing is left to stop: the clip was the batch's last, so it goes on
    /// to its end.
    pub fn drop_after_clip(&self) {
        self.after_clip.store(false, Ordering::Relaxed);
    }

    /// Whether the batch is to stop after the clip it records.
    pub fn after_clip_asked(&self) -> bool {
        self.after_clip.load(Ordering::Relaxed)
    }

    /// A new batch starts without the last one's reason, or its stop.
    pub fn clear(&self) {
        *lock_or_recover(&self.reason) = None;
        self.drop_after_clip();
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
    fn a_stop_after_the_clip_is_asked_dropped_and_cleared() {
        let cause = StopCause::default();
        assert!(!cause.after_clip_asked());
        cause.ask_after_clip();
        assert!(cause.after_clip_asked());
        assert_eq!(cause.get(), None, "asked for, not stopped yet");
        cause.drop_after_clip();
        assert!(!cause.after_clip_asked());
        cause.ask_after_clip();
        cause.clear();
        assert!(!cause.after_clip_asked(), "a new batch starts without it");
    }
}
