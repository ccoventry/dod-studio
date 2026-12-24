//! Whether Windows puts a deleted file in the Recycle Bin or deletes it for
//! good (#872). It keeps no bin for a network drive, a USB stick or a memory
//! card, and none where the user turned it off or the file is larger than the
//! whole bin, and it empties the oldest out of a bin that is full. Asked not
//! to show a question, it then deletes without a word.
//!
//! What can't be told counts as no bin: the file is left where it is.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::file_identity::is_network_path;

/// What becomes of a file deleted to the Recycle Bin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinAnswer {
    /// It can be put back.
    Kept,
    /// Its drive has no bin: Windows deletes it for good.
    NoBin,
    /// The drive's bin can't hold it with the files counted before it:
    /// Windows deletes it, or the oldest of them, for good.
    BinTooSmall,
}

/// The bin of one drive.
struct Bin {
    /// The drive's volume: its folders share the bin.
    volume: String,
    max_bytes: u64,
}

/// Tells for each file whether its drive's bin would keep it, together with
/// the ones it said yes to before. Asks about each folder once, so it is made
/// for one job and dropped after.
#[derive(Default)]
pub struct BinCheck {
    /// Each folder's bin; `None` for none.
    folders: HashMap<PathBuf, Option<Bin>>,
    /// The bytes said yes to, by volume.
    counted: HashMap<String, u64>,
}

impl BinCheck {
    /// What becomes of `file` (`size` bytes) in the Recycle Bin once the ones
    /// before it are there. One that is kept is counted as in it.
    pub fn count_in(&mut self, file: &Path, size: u64) -> BinAnswer {
        // Not asked about: a share that is offline waits on the network.
        if is_network_path(file) {
            return BinAnswer::NoBin;
        }
        let Some(folder) = file.parent() else {
            return BinAnswer::NoBin;
        };
        let bin = self
            .folders
            .entry(folder.to_path_buf())
            .or_insert_with(|| bin_of(folder));
        let Some(bin) = bin else {
            return BinAnswer::NoBin;
        };
        let counted = self.counted.entry(bin.volume.clone()).or_default();
        let total = counted.saturating_add(size);
        if total > bin.max_bytes {
            return BinAnswer::BinTooSmall;
        }
        *counted = total;
        BinAnswer::Kept
    }
}

/// What Windows says of a drive's bin.
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy)]
struct BinFacts {
    /// A disk fixed in the PC or a USB hard disk, not a stick, a card or a
    /// share.
    fixed_drive: bool,
    /// "Don't move files to the Recycle Bin", on this drive or by policy.
    turned_off: bool,
    /// The bin's maximum size, once one was set.
    max_size_mb: Option<u32>,
}

#[cfg(any(windows, test))]
impl BinFacts {
    /// How much the bin holds, `None` for no bin.
    fn max_bytes(self) -> Option<u64> {
        if !self.fixed_drive || self.turned_off {
            return None;
        }
        Some(
            self.max_size_mb
                .map_or(u64::MAX, |mb| u64::from(mb) * 1024 * 1024),
        )
    }
}

/// The bin of `folder`'s drive, `None` for no bin.
#[cfg(windows)]
fn bin_of(folder: &Path) -> Option<Bin> {
    let (volume, facts) = win::facts(folder)?;
    let max_bytes = facts.max_bytes()?;
    Some(Bin { volume, max_bytes })
}

/// The desktop's own trash, which has none of these limits.
#[cfg(not(windows))]
fn bin_of(_: &Path) -> Option<Bin> {
    Some(Bin {
        volume: String::new(),
        max_bytes: u64::MAX,
    })
}

#[cfg(windows)]
mod win {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    use super::BinFacts;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetVolumePathNameW(file_name: *const u16, volume_path: *mut u16, length: u32) -> i32;
        fn GetDriveTypeW(root_path: *const u16) -> u32;
    }
    const DRIVE_FIXED: u32 = 3;

    const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer";
    const POLICIES: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";

    /// The volume `folder` is on and its bin's facts. `None` when Windows doesn't
    /// tell which volume that is: its bin's settings can't be read then.
    pub fn facts(folder: &Path) -> Option<(String, BinFacts)> {
        // Not every volume call takes a path that starts with `\\?\`.
        let folder = hl_demo_auditor::shown_path(folder);
        let folder = Path::new(&folder);
        let name: Vec<u16> = folder.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut root = vec![0u16; name.len().max(4) + 1];
        // SAFETY: `name` is NUL-terminated and `root` is valid for its length.
        if unsafe { GetVolumePathNameW(name.as_ptr(), root.as_mut_ptr(), root.len() as u32) } == 0 {
            return None;
        }
        // SAFETY: the call above left `root` NUL-terminated.
        let fixed_drive = unsafe { GetDriveTypeW(root.as_ptr()) } == DRIVE_FIXED;
        let volume = crate::sys::disk::volume_key(folder)?;
        let settings = bin_settings(&volume)?;
        let facts = BinFacts {
            fixed_drive,
            turned_off: settings.turned_off || off_by_policy(),
            max_size_mb: settings.max_size_mb,
        };
        Some((volume, facts))
    }

    struct Settings {
        turned_off: bool,
        max_size_mb: Option<u32>,
    }

    /// The Recycle Bin's own Properties for `volume`, which has none until
    /// something was deleted there.
    fn bin_settings(volume: &str) -> Option<Settings> {
        let guid = &volume[volume.find('{')?..=volume.find('}')?];
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(format!(r"{EXPLORER}\BitBucket\Volume\{guid}"));
        let number = |name| {
            let key = key.as_ref().ok()?;
            key.get_value::<u32, _>(name).ok()
        };
        Some(Settings {
            turned_off: number("NukeOnDelete").is_some_and(|on| on != 0),
            max_size_mb: number("MaxCapacity"),
        })
    }

    fn off_by_policy() -> bool {
        [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
            .into_iter()
            .filter_map(|hive| RegKey::predef(hive).open_subkey(POLICIES).ok())
            .filter_map(|key| key.get_value::<u32, _>("NoRecycleFiles").ok())
            .any(|on| on != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_fixed_drive_with_its_bin_on_keeps_files_up_to_its_size() {
        let on = BinFacts {
            fixed_drive: true,
            turned_off: false,
            max_size_mb: Some(1),
        };
        assert_eq!(on.max_bytes(), Some(1024 * 1024));
        let unset = BinFacts {
            max_size_mb: None,
            ..on
        };
        assert_eq!(unset.max_bytes(), Some(u64::MAX));
        let stick = BinFacts {
            fixed_drive: false,
            ..on
        };
        assert_eq!(stick.max_bytes(), None);
        let off = BinFacts {
            turned_off: true,
            ..on
        };
        assert_eq!(off.max_bytes(), None);
    }

    /// Two folders of one drive share its bin; another drive has its own.
    #[test]
    fn files_are_kept_until_their_drives_bin_is_full() {
        let mut check = BinCheck::default();
        for (folder, volume) in [("one", "c"), ("two", "c"), ("three", "d")] {
            let bin = Bin {
                volume: volume.into(),
                max_bytes: 10,
            };
            check.folders.insert(folder.into(), Some(bin));
        }
        let mut count = |file: &str, size| check.count_in(Path::new(file), size);
        assert_eq!(count("one/larger.dem", 11), BinAnswer::BinTooSmall);
        assert_eq!(count("one/a.dem", 6), BinAnswer::Kept);
        assert_eq!(count("two/b.dem", 6), BinAnswer::BinTooSmall);
        // One left out takes no room.
        assert_eq!(count("two/c.dem", 4), BinAnswer::Kept);
        assert_eq!(count("three/d.dem", 6), BinAnswer::Kept);
    }

    #[cfg(windows)]
    #[test]
    fn a_network_drive_has_no_bin() {
        let mut check = BinCheck::default();
        for share in [r"\\?\UNC\nas\demos\a.dem", r"\\nas\demos\a.dem"] {
            assert_eq!(
                check.count_in(Path::new(share), 1),
                BinAnswer::NoBin,
                "{share}"
            );
        }
    }

    /// Windows answers for a real folder: its volume is known.
    #[cfg(windows)]
    #[test]
    fn a_local_folders_bin_can_be_asked_about() {
        let dir = crate::test_support::Scratch::new("bin_check");
        let real = std::fs::canonicalize(dir.path()).unwrap();
        assert!(win::facts(dir.path()).is_some());
        assert!(win::facts(&real).is_some(), "{}", real.display());
    }
}
