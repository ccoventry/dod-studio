//! How a batch ended (#19, #1685): the footer's last line, the manifest's
//! outcome and what cut the last clip short, for one that reached the game
//! ([`BatchEnd`]) and one that stopped before it ([`PreGameEnd`], #1888).

use serde_json::{Value, json};

use crate::capture_manager::{CutBy, Records};
use crate::clip_verdicts::ClipEvidence;

/// How a batch that reached the game ended, for `capture_manager::finish_batch`.
pub(crate) struct BatchEnd<'a> {
    /// The footer's last line.
    pub(crate) status: &'a str,
    /// The manifest file's outcome (#19): "complete", "cancelled", "stopped"
    /// (the app stopped it, #1685, or the user did between two clips) or "error". Anything but "planned" keeps the next start's catch-up
    /// (#545) from checking the batch again.
    pub(crate) outcome: &'a str,
    /// The batch failed: the line and toasts say so.
    pub(crate) error: bool,
    /// The clip recordings the markers reported, for `clip_verdicts::mark_cut_short`.
    pub(crate) records: Records,
    pub(crate) cut_by: CutBy,
    /// Set when Render While Capturing stopped the batch before this clip
    /// (1-based), for lack of room or an unplugged drive (`cut_by` says
    /// which): the footer and toasts say so rather than "Cancelled".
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
            status: crate::messages::capture::STATUS_CANCELLED,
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

    /// The app stopped the batch because clip `clip`'s capture drive stayed
    /// unplugged (#2014): a warning like a stop for room, worded as the
    /// drive, so the player checks the cable rather than freeing space.
    pub(crate) fn stopped_drive_gone(records: Records, clip: usize, why: String) -> Self {
        BatchEnd {
            status: "Stopped: capture drive unplugged",
            outcome: "stopped",
            error: false,
            records,
            cut_by: CutBy::DriveGone,
            clips: ClipEvidence::default(),
            stopped_for: Some((clip, why)),
        }
    }

    /// The user pressed "Stop after this clip": every clip up to there is
    /// whole, so it is no Cancel, and nothing went wrong.
    pub(crate) fn stopped_after_clip(records: Records) -> Self {
        BatchEnd {
            status: "Stopped after a clip",
            outcome: "stopped",
            error: false,
            records,
            cut_by: CutBy::AfterClip,
            clips: ClipEvidence::default(),
            stopped_for: None,
        }
    }

    /// The footer's last `capture_status` event, with how many clips landed
    /// (`None` when no takes were checked). A stop for room adds its keys
    /// (#1685); the frontend reads them to say it was not a Cancel.
    pub(crate) fn status_event(
        &self,
        captured: Option<usize>,
        total: Option<usize>,
        short: Option<usize>,
    ) -> Value {
        let mut status = json!({
            "running": false,
            "status": self.status,
            "clips_captured": captured,
            "clips_total": total,
            "clips_short": short,
        });
        if self.error {
            status["error"] = Value::Bool(true);
        }
        // No manifest or no blocks to check: no `capture_takes_verified`
        // follows (#1899).
        if captured.is_none() {
            status["no_take_check"] = Value::Bool(true);
        }
        if self.outcome == "cancelled" {
            status["cancelled"] = Value::Bool(true);
        }
        if let Some((clip, why)) = &self.stopped_for {
            status["stopped_for"] = match self.cut_by {
                CutBy::DriveGone => "drive_gone",
                _ => "room",
            }
            .into();
            status["stopped_clip"] = (*clip).into();
            status["stopped_why"] = why.as_str().into();
        } else if self.cut_by == CutBy::AfterClip {
            status["stopped_for"] = "after_clip".into();
        }
        status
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

/// How a batch ended before its game started (#1888), told apart where it
/// happens: a copy that failed while Cancel was pressed is still the failure.
#[derive(Debug, PartialEq)]
pub(crate) enum PreGameEnd {
    /// Cancel was pressed: the step's line.
    Cancelled(String),
    /// The batch couldn't start: its error line.
    Failed(String),
}

impl PreGameEnd {
    /// The footer's last `capture_status` event. `cancelled` is what tells
    /// the frontend it was a cancel, whatever the line says. `no_take_check`
    /// tells it no `capture_takes_verified` follows (the game never ran), so
    /// Last Batch shows the line instead of waiting for the takes (#1899).
    pub(crate) fn status_event(&self) -> Value {
        match self {
            PreGameEnd::Cancelled(line) => {
                json!({ "running": false, "cancelled": true, "no_take_check": true, "status": line })
            }
            PreGameEnd::Failed(line) => {
                json!({ "running": false, "error": true, "no_take_check": true, "status": line })
            }
        }
    }

    /// The outcome the batch's manifest file is closed with, when it wrote
    /// one: anything but "planned" keeps the next start's catch-up (#545)
    /// from taking it for a batch that ran while Studio was closed.
    pub(crate) fn outcome(&self) -> &'static str {
        match self {
            PreGameEnd::Cancelled(_) => "cancelled",
            PreGameEnd::Failed(_) => "error",
        }
    }
}
