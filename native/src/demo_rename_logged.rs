//! One rename in Rename Demos' Undo log, with what tells its demo from
//! another that has its name when the Undo comes: a recording made over it, a
//! copy put in its place, or the same path on another USB stick. And what that
//! Undo says of a demo whose old name is taken.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::sys::file_presence::FilePresence;
use crate::sys::subst_drive::path_behind;
use crate::sys::volume::serial_of;

use super::{NotDone, RenameOutcome, RenamePair, Retry, file_name};

/// How long after a rename its Undo waits for a drive that is out: long enough
/// to find the stick again, and not for ever, as one that is lost would hold
/// back every batch before it.
const WAITS_FOR_ITS_DRIVE_SECS: u64 = 30 * 24 * 60 * 60;

/// Whether a rename of the batch made at `created_unix_secs` waits while its
/// drive is out or another has its letter, however often Undo is pressed. Past
/// [`WAITS_FOR_ITS_DRIVE_SECS`] it is tried once more, then given up. A batch
/// from later than `now` (the clock was set back since) waits.
pub(super) fn missing_drive_retry(created_unix_secs: u64, now_unix_secs: u64) -> Retry {
    if now_unix_secs.saturating_sub(created_unix_secs) > WAITS_FOR_ITS_DRIVE_SECS {
        Retry::Unknown
    } else {
        Retry::WhenItEnds
    }
}

/// The retry for the undo `back` that was refused as `why`, and the reason to
/// show. One refused because a file has the demo's old name is tried once more
/// on the next Undo: the reason names that file, which the user can move.
/// Given up at once, the next press put an older batch back instead. One that
/// waits (`retry`) is held up by a demo of its own batch.
pub(super) fn undo_retry(retry: Retry, why: String, back: &RenamePair) -> (Retry, String) {
    use crate::messages::rename_undo as m;
    if why != crate::messages::RENAME_TARGET_EXISTS {
        return (retry, why);
    }
    let taken = file_name(Path::new(&back.to));
    match retry {
        Retry::Never => (Retry::Unknown, m::name_taken(&taken)),
        waits => (waits, m::name_taken_by_batch(&taken)),
    }
}

/// Says of each undo given up because its demo's old name is taken that it was:
/// the next Undo is of an older batch, so it must not ask for one.
pub(super) fn say_given_up(outcome: &mut RenameOutcome) {
    use crate::messages::rename_undo as m;
    for failure in &mut outcome.failed {
        let taken = file_name(Path::new(&failure.to));
        if !outcome.given_up.iter().any(|pair| pair.to == failure.from) {
            continue;
        }
        if failure.error == m::name_taken(&taken) {
            failure.error = m::name_taken_given_up(&taken);
        } else if failure.error == m::name_taken_by_batch(&taken) {
            failure.error = m::name_kept_by_batch(&taken);
        }
    }
}

/// What tells the drive a folder is on from another one at its letter.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct DriveSigns {
    /// The volume's serial number: another USB stick can have the same letter
    /// and folders. `None` where the drive tells none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<u32>,
    /// On a `subst` drive, the folder behind the demo's: another one on the
    /// same disk has its volume's number too. Without its drive letter, as a
    /// stick can come back at another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_behind: Option<String>,
}

impl DriveSigns {
    /// Those of the folder `demo` is in, there or not.
    fn of(demo: &Path) -> Self {
        let Some(folder) = demo.parent() else {
            return Self::default();
        };
        Self {
            volume: serial_of(folder),
            folder_behind: path_behind(folder).map(|f| without_letter(&f)),
        }
    }

    /// Why a demo logged on the drive `self` may not be on `now`, or `None`.
    fn differs_from(&self, now: &Self) -> Option<&'static str> {
        use crate::messages::rename_undo as m;
        match (self.volume, now.volume) {
            (Some(then), Some(now)) if then != now => Some(m::OTHER_DRIVE),
            (Some(_), None) | (None, Some(_)) => Some(m::DRIVE_NOT_TOLD),
            _ => (self.folder_behind != now.folder_behind).then_some(m::OTHER_DRIVE),
        }
    }
}

/// `folder` without the letter of its drive, in one case.
fn without_letter(folder: &Path) -> String {
    let folder = folder.to_string_lossy().to_lowercase();
    folder
        .split_once(':')
        .map_or(folder.as_str(), |(_, rest)| rest)
        .to_string()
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
    /// The drive it is on. Empty in a log from before it was kept.
    #[serde(flatten)]
    pub drive: DriveSigns,
    /// An Undo of it was refused for a cause not known to clear: the next one
    /// that puts nothing back gives it up.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tried: bool,
}

impl LoggedRename {
    /// `pair`, just done, with its demo's size and drive read from its new
    /// name.
    pub fn of(pair: RenamePair) -> Self {
        let size_bytes = std::fs::metadata(&pair.to).ok().map(|m| m.len());
        let drive = DriveSigns::of(Path::new(&pair.to));
        Self {
            pair,
            size_bytes,
            drive,
            tried: false,
        }
    }

    /// Why this rename must not be undone now, or `None`. `drives` is one for
    /// the whole Undo, and `missing_drive` its [`missing_drive_retry`].
    pub fn undo_refusal(&self, drives: &mut FilePresence, missing_drive: Retry) -> Option<NotDone> {
        let now = Path::new(&self.pair.to);
        let drive = drives.drive_answers(now).then(|| DriveSigns::of(now));
        self.refusal_on(drive.as_ref(), missing_drive)
    }

    /// [`undo_refusal`](Self::undo_refusal), given what the drive with the
    /// demo's letter tells of itself, `None` when none is there. A folder gone
    /// from the demo's own drive, or another demo in its place, may be for
    /// good: the next Undo tries once more, so it can't hold back the batches
    /// before it for ever.
    pub(super) fn refusal_on(
        &self,
        drive: Option<&DriveSigns>,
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
        let Some(drive) = drive else {
            return not_done(m::FOLDER_GONE, missing_drive);
        };
        // A log from before the size and the drive were kept says nothing of
        // its drive. One that never has a number is told by the demo's size
        // alone, or no rename on it could ever be undone.
        let logs_its_drive = self.size_bytes.is_some() || self.drive != DriveSigns::default();
        if logs_its_drive && let Some(why) = self.drive.differs_from(drive) {
            return not_done(why, missing_drive);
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
