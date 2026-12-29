//! Which drive a remembered file was on. A drive letter names whatever is
//! plugged in: another USB stick at `E:` has the same paths, and a copy keeps
//! its date, so nothing but the drive's serial number tells that a file
//! remembered at `E:\a.dem` isn't the one there now (#1331).

use lock_recover::lock_or_recover;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Asks which drive a path is on, once for each folder.
#[derive(Debug, Default)]
pub(crate) struct Volumes {
    /// `None` for a cache nobody told how to ask: it goes by the path alone.
    serial_of: Option<fn(&Path) -> Option<u32>>,
    known: Mutex<HashMap<PathBuf, Option<u32>>>,
}

impl Volumes {
    pub(crate) fn asked_by(serial_of: fn(&Path) -> Option<u32>) -> Self {
        Self {
            serial_of: Some(serial_of),
            known: Mutex::default(),
        }
    }

    /// The serial number of the drive `path` is on; `None` when it can't be
    /// told.
    pub(crate) fn of(&self, path: &Path) -> Option<u32> {
        let serial_of = self.serial_of?;
        let folder = path.parent().unwrap_or(path);
        let mut known = lock_or_recover(&self.known);
        if let Some(&serial) = known.get(folder) {
            return serial;
        }
        let serial = serial_of(folder);
        known.insert(folder.to_path_buf(), serial);
        serial
    }

    /// Whether a file remembered on the drive `then` can be the one at `path`
    /// now. One remembered without its drive, by a Studio before #1331, can.
    pub(crate) fn may_be_on(&self, path: &Path, then: Option<u32>) -> bool {
        self.serial_of.is_none() || then.is_none() || self.of(path) == then
    }
}
