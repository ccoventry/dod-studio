//! How a batch that reached the game ended (#19, #1685): the footer's last
//! line, the manifest's outcome and what cut the last clip short.

use crate::capture_manager::{CutBy, Records};
use crate::clip_verdicts::ClipEvidence;

/// How a batch that reached the game ended, for [`finish_batch`].
pub(crate) struct BatchEnd<'a> {
    /// The footer's last line.
    pub(crate) status: &'a str,
    /// The manifest file's outcome (#19): "complete", "cancelled" or
    /// "error". Anything but "planned" keeps the next start's catch-up
    /// (#545) from checking the batch again.
    pub(crate) outcome: &'a str,
    /// The batch failed: the line and toasts say so.
    pub(crate) error: bool,
    /// The clip recordings the markers reported, for [`mark_cut_short`].
    pub(crate) records: Records,
    pub(crate) cut_by: CutBy,
    /// Set when Render While Capturing stopped the batch before this clip
    /// (1-based): the footer and toasts say so rather than "Cancelled".
    pub(crate) stopped_for: Option<(usize, String)>,
    /// What the game and OBS said about each clip (#1109, #1401).
    pub(crate) clips: ClipEvidence,
}

impl<'a> BatchEnd<'a> {
    pub(crate) fn complete() -> Self {
        BatchEnd {
            status: "Complete",
            outcome: "complete",
            error: false,
            records: Records::default(),
            cut_by: CutBy::Cancel,
            clips: ClipEvidence::default(),
            stopped_for: None,
        }
    }

    pub(crate) fn cancelled(records: Records) -> Self {
        BatchEnd {
            status: "Cancelled",
            outcome: "cancelled",
            error: false,
            records,
            cut_by: CutBy::Cancel,
            clips: ClipEvidence::default(),
            stopped_for: None,
        }
    }

    /// The app stopped the batch because Render While Capturing could not
    /// make room before clip `clip` (#1685). Not a Cancel and not an error: a
    /// warning the player acts on, so the status and toast say it.
    pub(crate) fn stopped_for_room(records: Records, clip: usize, why: String) -> Self {
        BatchEnd {
            status: "Stopped for room",
            outcome: "stopped",
            error: false,
            records,
            cut_by: CutBy::Room,
            clips: ClipEvidence::default(),
            stopped_for: Some((clip, why)),
        }
    }

    /// What ended a batch that stopped early; `None` for a complete one,
    /// whose `cut_by` is only a default.
    pub(crate) fn ended_by(&self) -> Option<CutBy> {
        (self.outcome != "complete").then_some(self.cut_by)
    }

    pub(crate) fn with_clips(self, clips: ClipEvidence) -> BatchEnd<'a> {
        BatchEnd { clips, ..self }
    }

    /// The engine stopped the batch with `message`. `game_closed`: the game
    /// went away by itself rather than being ended by the engine.
    pub(crate) fn failed(message: &str, records: Records, game_closed: bool) -> BatchEnd<'_> {
        BatchEnd {
            status: message,
            outcome: "error",
            error: true,
            records,
            cut_by: if game_closed {
                CutBy::GameClosed
            } else {
                CutBy::Stopped
            },
            clips: ClipEvidence::default(),
            stopped_for: None,
        }
    }
}
