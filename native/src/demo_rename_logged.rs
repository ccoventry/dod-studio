//! One rename in Rename Demos' Undo log, with what tells its demo from
//! another that has its name when the Undo comes: a recording made over it, a
//! copy put in its place, or the same path on another USB stick.

use std::path::Path;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::sys::file_presence::FilePresence;
use crate::sys::volume::serial_of;

use super::{NotDone, RenamePair, Retry};

/// How long an Undo waits for a drive that is out: long enough to find the
/// stick again, and not for ever, as one that is lost would hold back every
/// batch before it.
const WAITS_FOR_ITS_DRIVE: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Whether a rename of the batch made at `created_unix_secs` waits while its
/// drive is out or another has its letter, however often Undo is pressed, as
/// the reason given promises. Past [`WAITS_FOR_ITS_DRIVE`] it is tried once
/// more, then given up.
pub(super) fn missing_drive_retry(created_unix_secs: u64, now: SystemTime) -> Retry {
    let created = SystemTime::UNIX_EPOCH + Duration::from_secs(created_unix_secs);
    match now.duration_since(created) {
        Ok(age) if age > WAITS_FOR_ITS_DRIVE => Retry::Unknown,
        // Within it, or the clock was set back since.
        _ => Retry::WhenItEnds,
    }
}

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

    /// Why this rename must not be undone now, or `None`. `drives` is one for
    /// the whole Undo, and `missing_drive` its [`missing_drive_retry`].
    pub fn undo_refusal(&self, drives: &mut FilePresence, missing_drive: Retry) -> Option<NotDone> {
        let now = Path::new(&self.pair.to);
        let drive_answers = drives.drive_answers(now);
        let volume = now.parent().filter(|_| drive_answers).and_then(serial_of);
        self.refusal_on(drive_answers, volume, missing_drive)
    }

    /// [`undo_refusal`](Self::undo_refusal), given whether the demo's drive is
    /// there and the serial number of the volume that has its letter. A folder
    /// gone from a drive that is there, or another demo in its place, may be
    /// for good: the next Undo tries once more, so it can't hold back the
    /// batches before it for ever.
    pub(super) fn refusal_on(
        &self,
        drive_answers: bool,
        volume: Option<u32>,
        missing_drive: Retry,
    ) -> Option<NotDone> {
        use crate::messages::rename_undo as m;
        let now = Path::new(&self.pair.to);
        let not_done = |why: &str, retry| {
            Some(NotDone {
                why: why.to_string(),
                retry,
            })
        };
        if !drive_answers {
            return not_done(m::FOLDER_GONE, missing_drive);
        }
        if self
            .volume
            .zip(volume)
            .is_some_and(|(then, now)| then != now)
        {
            return not_done(m::OTHER_DRIVE, missing_drive);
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
