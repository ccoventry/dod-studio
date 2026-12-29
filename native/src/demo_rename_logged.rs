//! One rename in Rename Demos' Undo log, with what tells its demo from
//! another that has its name when the Undo comes: a recording made over it, a
//! copy put in its place, or the same path on another USB stick.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::sys::file_presence::FilePresence;
use crate::sys::volume::serial_of;

use super::{NotDone, RenamePair, Retry};

/// A rename as the log and its journal hold it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct LoggedRename {
    #[serde(flatten)]
    pub pair: RenamePair,
    /// The demo's size when it was renamed. `None` in a log from before it
    /// was kept, and for a demo whose size couldn't be read. Not its modified
    /// time: a FAT stick's moves by an hour with the clocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// The serial number of the volume it is on: another USB stick can have
    /// the same letter and folders. `None` as for `size_bytes`, and where the
    /// drive tells none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<u32>,
}

impl LoggedRename {
    /// `pair`, just done, with its demo's size and volume read from its new
    /// name.
    pub fn of(pair: RenamePair) -> Self {
        let size_bytes = std::fs::metadata(&pair.to).ok().map(|m| m.len());
        let volume = serial_of(Path::new(&pair.to));
        Self {
            pair,
            size_bytes,
            volume,
        }
    }

    /// Whether its demo's drive is out, or another has its letter.
    pub fn waits_for_its_drive(&self) -> bool {
        self.undo_refusal()
            .is_some_and(|refused| refused.retry == Retry::WhenItEnds)
    }

    /// Why this rename must not be undone now, or `None`.
    pub fn undo_refusal(&self) -> Option<NotDone> {
        let now = Path::new(&self.pair.to);
        let drive_answers = FilePresence::new().drive_answers(now);
        self.refusal_on(drive_answers, now.parent().and_then(serial_of))
    }

    /// [`undo_refusal`](Self::undo_refusal), given whether the demo's drive is
    /// there and the serial number of the volume that has its letter. With the
    /// drive out, or another in its place, the rename waits for the right one
    /// however often Undo is pressed, as the reason given promises. A folder
    /// gone from a drive that is there, or another demo in its place, may be
    /// for good: the next Undo tries once more, so it can't hold back the
    /// batches before it for ever.
    pub(super) fn refusal_on(&self, drive_answers: bool, volume: Option<u32>) -> Option<NotDone> {
        use crate::messages::rename_undo as m;
        let now = Path::new(&self.pair.to);
        let not_done = |why: &str, retry| {
            Some(NotDone {
                why: why.to_string(),
                retry,
            })
        };
        if !drive_answers {
            return not_done(m::FOLDER_GONE, Retry::WhenItEnds);
        }
        if self
            .volume
            .zip(volume)
            .is_some_and(|(then, now)| then != now)
        {
            return not_done(m::OTHER_DRIVE, Retry::WhenItEnds);
        }
        if now.parent().is_some_and(|folder| !folder.is_dir()) {
            return not_done(m::FOLDER_GONE, Retry::Unknown);
        }
        let size = std::fs::metadata(now).ok()?.len();
        if self.size_bytes.is_some_and(|logged| logged != size) {
            return not_done(m::OTHER_DEMO, Retry::Unknown);
        }
        None
    }
}
