//! Whether reading a file would download it from a cloud drive first (#992).
//!
//! Reading a folder's players analyses every demo the analyzer cache lacks.
//! On OneDrive, Dropbox or Google Drive that downloads each one (60-100 MB),
//! so those demos wait for the user to ask (Cache all, or opening one).
//!
//! Two signs, neither of which opens the file:
//! - Windows' cloud-files placeholders (OneDrive, Dropbox, Box, Google Drive's
//!   mirror mode) carry `RECALL_ON_DATA_ACCESS`, `RECALL_ON_OPEN` or `OFFLINE`
//!   in their attributes while their data is not on this PC.
//! - Google Drive for desktop's streaming drive (`G:\My Drive`, or another
//!   letter) is its own file system that sets none of those, so every file on
//!   it ([`StreamingDrives`]) counts as in the cloud, cached or not.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::sys::streaming_drive::StreamingDrives;

const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;
const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x4_0000;
const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;

/// Whether `attributes` (a file's Win32 attributes) mark its data as not on
/// this PC.
pub fn attributes_say_online_only(attributes: u32) -> bool {
    attributes
        & (FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
        != 0
}

/// Answers "is this file in the cloud" for many files, asking about each
/// folder's drive once.
#[derive(Default)]
pub struct CloudCheck {
    /// Looked up with the first folder.
    streaming_drives: Option<StreamingDrives>,
    streaming_folders: HashMap<PathBuf, bool>,
}

impl CloudCheck {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether reading `path` would download it first. False when that can't
    /// be told (the file is then read as before).
    pub fn is_online_only(&mut self, path: &Path) -> bool {
        if win::attributes(path).is_some_and(attributes_say_online_only) {
            return true;
        }
        // A folder's demos share a drive: one question per folder, not per
        // demo.
        let folder = path.parent().unwrap_or(path).to_path_buf();
        if let Some(&streaming) = self.streaming_folders.get(&folder) {
            return streaming;
        }
        let streaming = self
            .streaming_drives
            .get_or_insert_with(StreamingDrives::installed)
            .hold(&folder);
        self.streaming_folders.insert(folder, streaming);
        streaming
    }
}

#[cfg(windows)]
mod win {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileAttributesW(file_name: *const u16) -> u32;
    }

    const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;

    pub fn attributes(path: &Path) -> Option<u32> {
        let name: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: `name` is NUL-terminated and outlives the call.
        let attributes = unsafe { GetFileAttributesW(name.as_ptr()) };
        (attributes != INVALID_FILE_ATTRIBUTES).then_some(attributes)
    }
}

#[cfg(not(windows))]
mod win {
    use std::path::Path;

    pub fn attributes(_: &Path) -> Option<u32> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_attributes_are_online_only() {
        // A OneDrive "online-only" file: archive, reparse point, unpinned,
        // recall on data access.
        assert!(attributes_say_online_only(0x0040_0420 | 0x0010_0000));
        assert!(attributes_say_online_only(FILE_ATTRIBUTE_OFFLINE));
        assert!(attributes_say_online_only(FILE_ATTRIBUTE_RECALL_ON_OPEN));
        // "Always keep on this device" (pinned) and a plain local file.
        assert!(!attributes_say_online_only(0x0008_0420));
        assert!(!attributes_say_online_only(0x20));
    }

    #[test]
    fn a_local_file_is_not_online_only() {
        let dir = std::env::temp_dir().join(format!("cloud_file_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("x.dem");
        std::fs::write(&file, b"demo").unwrap();
        let mut check = CloudCheck::new();
        assert!(!check.is_online_only(&file));
        // A path that doesn't exist reads as local too: the walk reports its error.
        assert!(!check.is_online_only(&dir.join("missing.dem")));
        // Both share a folder: its drive was asked about once.
        assert_eq!(check.streaming_folders.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file on a streaming drive has the attributes of any local file.
    #[cfg(windows)]
    #[test]
    fn every_file_on_a_streaming_drive_is_online_only() {
        let dir = crate::test_support::Scratch::new("cloud_file_streaming");
        let file = dir.join("x.dem");
        std::fs::write(&file, b"demo").unwrap();
        assert!(!win::attributes(&file).is_some_and(attributes_say_online_only));
        let mut check = CloudCheck {
            streaming_drives: Some(StreamingDrives::standing_in()),
            ..CloudCheck::default()
        };
        assert!(check.is_online_only(&file));
        assert!(check.is_online_only(&dir.join("y.dem")));
    }
}
