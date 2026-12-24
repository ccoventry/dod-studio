//! Whether Windows puts a deleted file in the Recycle Bin or deletes it for
//! good (#872). It keeps no bin for a network drive, a USB stick or a memory
//! card, and none where the user turned it off or the file is larger than the
//! whole bin. Asked not to show a question, it then deletes without a word.
//!
//! What can't be told counts as no bin: the file is left where it is.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::file_identity::is_network_path;

/// Tells for each file whether its drive's bin would take it. Asks about each
/// folder once, so it is made for one job and dropped after.
#[derive(Default)]
pub struct BinCheck {
    /// The largest file each folder's bin takes; `None` for no bin.
    folders: HashMap<PathBuf, Option<u64>>,
}

impl BinCheck {
    /// Whether deleting `file` (`size` bytes) to the Recycle Bin can be undone.
    pub fn takes(&mut self, file: &Path, size: u64) -> bool {
        // Not asked about: a share that is offline waits on the network.
        if is_network_path(file) {
            return false;
        }
        let Some(folder) = file.parent() else {
            return false;
        };
        let largest = match self.folders.get(folder) {
            Some(known) => *known,
            None => {
                let largest = largest_file(folder);
                self.folders.insert(folder.to_path_buf(), largest);
                largest
            }
        };
        largest.is_some_and(|largest| size <= largest)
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
    fn largest_file(self) -> Option<u64> {
        if !self.fixed_drive || self.turned_off {
            return None;
        }
        Some(
            self.max_size_mb
                .map_or(u64::MAX, |mb| u64::from(mb) * 1024 * 1024),
        )
    }
}

/// The largest file the bin of `folder`'s drive takes, `None` for no bin.
#[cfg(windows)]
fn largest_file(folder: &Path) -> Option<u64> {
    win::facts(folder)?.largest_file()
}

/// The desktop's own trash, which has none of these limits.
#[cfg(not(windows))]
fn largest_file(_: &Path) -> Option<u64> {
    Some(u64::MAX)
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

    /// The facts for the drive `folder` is on. `None` when Windows doesn't
    /// tell which volume that is: its bin's settings can't be read then.
    pub fn facts(folder: &Path) -> Option<BinFacts> {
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
        let settings = bin_settings(folder)?;
        Some(BinFacts {
            fixed_drive,
            turned_off: settings.turned_off || off_by_policy(),
            max_size_mb: settings.max_size_mb,
        })
    }

    struct Settings {
        turned_off: bool,
        max_size_mb: Option<u32>,
    }

    /// The Recycle Bin's own Properties for the volume, which has none until
    /// something was deleted there.
    fn bin_settings(folder: &Path) -> Option<Settings> {
        let volume = crate::sys::disk::volume_key(folder)?;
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
    fn only_a_fixed_drive_with_its_bin_on_takes_files_up_to_its_size() {
        let on = BinFacts {
            fixed_drive: true,
            turned_off: false,
            max_size_mb: Some(1),
        };
        assert_eq!(on.largest_file(), Some(1024 * 1024));
        let unset = BinFacts {
            max_size_mb: None,
            ..on
        };
        assert_eq!(unset.largest_file(), Some(u64::MAX));
        let stick = BinFacts {
            fixed_drive: false,
            ..on
        };
        assert_eq!(stick.largest_file(), None);
        let off = BinFacts {
            turned_off: true,
            ..on
        };
        assert_eq!(off.largest_file(), None);
    }

    #[test]
    fn a_file_larger_than_the_bin_is_not_taken() {
        let folder = PathBuf::from("demos");
        let mut check = BinCheck::default();
        check.folders.insert(folder.clone(), Some(10));
        assert!(check.takes(&folder.join("a.dem"), 10));
        assert!(!check.takes(&folder.join("a.dem"), 11));
    }

    #[cfg(windows)]
    #[test]
    fn a_network_drive_has_no_bin() {
        let mut check = BinCheck::default();
        for share in [r"\\?\UNC\nas\demos\a.dem", r"\\nas\demos\a.dem"] {
            assert!(!check.takes(Path::new(share), 1), "{share}");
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
