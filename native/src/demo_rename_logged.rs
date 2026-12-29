//! One rename in Rename Demos' Undo log, with what tells its demo from
//! another that has its name when the Undo comes: a recording made over it, a
//! copy put in its place, or the same path on another USB stick.

use std::path::Path;

use serde::{Deserialize, Serialize};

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
}

impl LoggedRename {
    /// `pair`, just done, with its demo's size read from its new name.
    pub fn of(pair: RenamePair) -> Self {
        let size_bytes = std::fs::metadata(&pair.to).ok().map(|m| m.len());
        Self { pair, size_bytes }
    }

    /// Why this rename must not be undone now, or `None`. Both causes can
    /// clear (the stick plugged back in, the other demo moved away), so the
    /// next Undo tries once more rather than losing the rename.
    pub fn undo_refusal(&self) -> Option<NotDone> {
        let now = Path::new(&self.pair.to);
        let not_done = |why: &str| {
            Some(NotDone {
                why: why.to_string(),
                retry: Retry::Unknown,
            })
        };
        if now.parent().is_some_and(|folder| !folder.is_dir()) {
            return not_done(crate::messages::RENAME_UNDO_FOLDER_GONE);
        }
        let size = std::fs::metadata(now).ok()?.len();
        if self.size_bytes.is_some_and(|logged| logged != size) {
            return not_done(crate::messages::RENAME_UNDO_OTHER_DEMO);
        }
        None
    }
}
