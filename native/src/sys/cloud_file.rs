//! Whether reading a file would download it from a cloud drive first (#992).
//!
//! Reading a folder's players analyses every demo the analyzer cache lacks.
//! On OneDrive, Dropbox or Google Drive that downloads each one (60-100 MB),
//! so those demos wait for the user to ask (Cache all, or opening one).
//!
//! A symbolic link is judged by the file it leads to.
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

use hl_demo_auditor::Md5;

use crate::log_markdown;
use crate::messages::cloud::{LEFT_UNREAD, SLOW_IN_GAME, streaming_drive_line};
use crate::sys::cloud_checksum::google_drive_md5;
use crate::sys::streaming_drive::{StreamingDrives, VolumeSigns};

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;
const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x4_0000;
const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;

/// The most links followed from one to the next, as Windows itself does.
const MAX_LINKS: usize = 63;

/// Whether `attributes` (a file's Win32 attributes) mark its data as not on
/// this PC.
pub fn attributes_say_online_only(attributes: u32) -> bool {
    attributes
        & (FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
        != 0
}

/// A streaming drive whose files were asked about.
#[derive(Debug, Clone, PartialEq)]
pub struct DriveMet {
    /// [`StreamingDrives::drive_name`].
    pub drive: String,
    pub signs: VolumeSigns,
    /// How many of its files were asked about.
    pub files: usize,
}

/// Answers "is this file in the cloud" for many files, asking about each
/// folder's drive once.
#[derive(Default)]
pub struct CloudCheck {
    /// Looked up with the first folder.
    streaming_drives: Option<StreamingDrives>,
    /// Each folder's place in `met`; none for one on another drive.
    streaming_folders: HashMap<PathBuf, Option<usize>>,
    met: Vec<DriveMet>,
}

impl CloudCheck {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether reading `path` would download it first. False when that can't
    /// be told (the file is then read as before). Counts a streaming drive's
    /// file for [`Self::log_drives_met`].
    pub fn is_online_only(&mut self, path: &Path) -> bool {
        let (file, attributes) = linked_file(path);
        attributes.is_some_and(attributes_say_online_only) || self.count_streaming(&file)
    }

    /// Whether `path` is on Google Drive's streaming drive, where the game
    /// reads a demo slowly whether or not it is available offline (#1993). A
    /// placeholder of another cloud service is not: once downloaded it reads
    /// as any local file.
    pub fn is_on_streaming_drive(&mut self, path: &Path) -> bool {
        let (file, _) = linked_file(path);
        self.count_streaming(&file)
    }

    /// The checksum of all of `path` that the cloud drive it is on keeps, if it
    /// tells one: only Google Drive's streaming drive does. Downloads nothing.
    pub fn checksum(&mut self, path: &Path) -> Option<Md5> {
        let (file, _) = linked_file(path);
        self.streaming_drive_of(file.parent().unwrap_or(&file))?;
        google_drive_md5(&file)
    }

    /// Whether `file` (no link) is on a streaming drive, counting it in `met`.
    fn count_streaming(&mut self, file: &Path) -> bool {
        let folder = file.parent().unwrap_or(file);
        match self.streaming_drive_of(folder) {
            Some(drive) => {
                self.met[drive].files += 1;
                true
            }
            None => false,
        }
    }

    /// `folder`'s streaming drive, by its place in `met`.
    fn streaming_drive_of(&mut self, folder: &Path) -> Option<usize> {
        // A folder's demos share a drive: one question per folder, not per
        // demo.
        if let Some(&known) = self.streaming_folders.get(folder) {
            return known;
        }
        let drives = self
            .streaming_drives
            .get_or_insert_with(StreamingDrives::installed);
        let signs = drives.signs(folder).filter(VolumeSigns::is_streaming);
        let place = signs.map(|signs| {
            let drive = drives.drive_name(folder);
            let known = self
                .met
                .iter()
                .position(|m| m.drive == drive && m.signs == signs);
            known.unwrap_or_else(|| {
                self.met.push(DriveMet {
                    drive,
                    signs,
                    files: 0,
                });
                self.met.len() - 1
            })
        });
        self.streaming_folders.insert(folder.to_path_buf(), place);
        place
    }

    /// The streaming drives met so far, each once.
    pub fn drives_met(&self) -> &[DriveMet] {
        &self.met
    }

    /// Writes a line to the activity log for each streaming drive met, with
    /// what said it is one. For the end of a job that left their files unread.
    pub fn log_drives_met(&self) {
        self.log_met(LEFT_UNREAD);
    }

    /// [`Self::log_drives_met`] for demos the game is about to read from
    /// there (#1993).
    pub fn log_slow_drives_met(&self) {
        self.log_met(SLOW_IN_GAME);
    }

    fn log_met(&self, files_are: &str) {
        for met in &self.met {
            log_markdown(&streaming_drive_line(met, files_are));
        }
    }
}

/// The file `path` reads, and its attributes: `path` itself, or where it
/// leads when it is a symbolic link. Opens no file's data.
fn linked_file(path: &Path) -> (PathBuf, Option<u32>) {
    let mut file = path.to_path_buf();
    let mut attributes = win::attributes(&file);
    for _ in 0..MAX_LINKS {
        let may_be_link = attributes.is_some_and(|a| {
            a & FILE_ATTRIBUTE_REPARSE_POINT != 0 && !attributes_say_online_only(a)
        });
        if !may_be_link {
            break;
        }
        // A cloud file that is on this PC is a reparse point and no link.
        let Ok(target) = std::fs::read_link(&file) else {
            break;
        };
        file = file.parent().unwrap_or(&file).join(target);
        attributes = win::attributes(&file);
    }
    (file, attributes)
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
        // A file whose attributes can't be asked for would be read, and so
        // downloaded.
        let path = crate::sys::file_move::long_path_form(path);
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
        // A stream or file of the checksum's name on another disk says nothing.
        let md5 = "d41d8cd98f00b204e9800998ecf8427e";
        std::fs::write(dir.join("x.dem:user.drive.md5"), md5).unwrap();
        assert_eq!(check.checksum(&file), None);
        // A path that doesn't exist reads as local too: the walk reports its error.
        assert!(!check.is_online_only(&dir.join("missing.dem")));
        // Both share a folder: its drive was asked about once.
        assert_eq!(check.streaming_folders.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Windows takes no longer path than 260 characters in its plain form.
    #[cfg(windows)]
    #[test]
    fn a_file_with_a_long_path_has_its_attributes_too() {
        let dir = crate::test_support::Scratch::new("cloud_file_long");
        let folder = (0..6).fold(dir.join(""), |p, _| p.join("a".repeat(60)));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("x.dem");
        std::fs::write(&file, b"demo").unwrap();
        assert!(file.as_os_str().len() > 260);
        assert!(win::attributes(&file).is_some());
    }

    /// A file on a streaming drive has the attributes of any local file.
    #[cfg(windows)]
    #[test]
    fn every_file_on_a_streaming_drive_is_online_only() {
        let dir = crate::test_support::Scratch::new("cloud_file_streaming");
        let file = dir.join("x.dem");
        std::fs::write(&file, b"demo").unwrap();
        assert!(!win::attributes(&file).is_some_and(attributes_say_online_only));
        let mut check = on_stand_in_drives();
        assert!(check.is_online_only(&file));
        assert!(check.is_online_only(&dir.join("y.dem")));
        assert!(check.is_on_streaming_drive(&file));
    }

    /// A OneDrive or Dropbox placeholder, or a plain file: the game reads it
    /// at full speed once it is on this PC (#1993).
    #[cfg(windows)]
    #[test]
    fn a_placeholder_on_a_local_disk_is_online_only_but_on_no_streaming_drive() {
        let dir = crate::test_support::Scratch::new("cloud_file_placeholder");
        let file = dir.join("x.dem");
        std::fs::write(&file, b"demo").unwrap();
        let status = std::process::Command::new("attrib")
            .arg("+O")
            .arg(&file)
            .status()
            .unwrap();
        assert!(status.success());
        let mut check = CloudCheck::new();
        assert!(check.is_online_only(&file));
        assert!(!check.is_on_streaming_drive(&file));
    }

    #[cfg(windows)]
    fn on_stand_in_drives() -> CloudCheck {
        CloudCheck {
            streaming_drives: Some(StreamingDrives::standing_in()),
            ..CloudCheck::default()
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_streaming_drive_is_reported_once_for_many_files() {
        let dir = crate::test_support::Scratch::new("cloud_file_met");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let mut check = on_stand_in_drives();
        assert_eq!(check.drives_met(), []);
        for file in ["a.dem", "b.dem", "sub/c.dem"] {
            assert!(check.is_online_only(&dir.join(file)));
        }
        let [met] = check.drives_met() else {
            panic!("one drive, not {:?}", check.drives_met());
        };
        assert_eq!(met.files, 3);
        assert!(met.signs.google_driver.is_some());
    }

    /// Making a file symlink needs developer mode or admin rights. CI has
    /// them, so only there must it work.
    #[cfg(windows)]
    #[test]
    fn a_link_is_judged_by_the_file_it_leads_to() {
        use std::os::windows::fs::symlink_file;
        let dir = crate::test_support::Scratch::new("cloud_file_link");
        for folder in ["local", "far"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        let target = dir.join("far").join("x.dem");
        std::fs::write(&target, b"demo").unwrap();
        let link = dir.join("local").join("link.dem");
        let second = dir.join("local").join("second.dem");
        if symlink_file("../far/x.dem", &link).is_err() {
            assert!(std::env::var_os("CI").is_none(), "no symbolic link in CI");
            eprintln!("skipped: this user can't make a symbolic link");
            return;
        }
        symlink_file("link.dem", &second).unwrap();
        let more_link = |name: &str, target: &str| {
            let link = dir.join("local").join(name);
            symlink_file(target, &link).unwrap();
            link
        };
        let round_and_round = more_link("a.dem", "b.dem");
        more_link("b.dem", "a.dem");
        let to_gone_far = more_link("gone_far.dem", "../far/gone.dem");
        let to_gone_here = more_link("gone_here.dem", "gone.dem");
        // "far" is on a streaming drive, "local" is not.
        let mut check = CloudCheck {
            met: vec![DriveMet {
                drive: "I:".into(),
                signs: VolumeSigns {
                    google_driver: None,
                    streaming_identity: true,
                },
                files: 0,
            }],
            ..CloudCheck::default()
        };
        let far = dir.join("local").join("../far");
        check.streaming_folders.insert(far, Some(0));
        check.streaming_folders.insert(dir.join("local"), None);
        assert!(check.is_online_only(&link));
        assert!(check.is_online_only(&second));
        assert!(!check.is_online_only(&dir.join("local").join("plain.dem")));
        // Links that lead back to themselves end, as a local file.
        assert!(!check.is_online_only(&round_and_round));
        // A link to a file that is gone goes by the folder it would be in.
        assert!(check.is_online_only(&to_gone_far));
        assert!(!check.is_online_only(&to_gone_here));
    }
}
