//! Why a batch was told to stop by something other than the user's Cancel.
//!
//! Render While Capturing ends a batch it can never give room to by raising
//! the same cancel flag Cancel Batch raises (#1685). The flag only says "stop",
//! so the reason travels beside it: the room watch sets it before it raises
//! the flag, and the engine reads it when it ends the batch, to log and report
//! what happened instead of a Cancel nobody pressed.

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
}

/// The batch's stop reason, shared by the code that raises the cancel flag
/// and the engine that ends the batch.
#[derive(Debug, Default)]
pub struct StopCause(Mutex<Option<StopReason>>);

impl StopCause {
    /// Records the reason. Call it before raising the cancel flag, so a reader
    /// that sees the flag sees the reason. The first reason stands.
    pub fn set(&self, reason: StopReason) {
        lock_or_recover(&self.0).get_or_insert(reason);
    }

    pub fn get(&self) -> Option<StopReason> {
        lock_or_recover(&self.0).clone()
    }

    /// A new batch starts without the last one's reason.
    pub fn clear(&self) {
        *lock_or_recover(&self.0) = None;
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
}
