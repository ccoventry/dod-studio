//! Whether Windows puts a deleted file in the Recycle Bin or deletes it for
//! good (#872). It keeps no bin for a network drive, a USB stick or a memory
//! card, and none where the user turned it off or the file is larger than the
//! whole bin, and it empties the oldest out of a bin that is full. It then
//! asks whether to delete for good, so callers ask here first.
//!
//! A drive whose bin can't be told counts as having none. What isn't seen here
//! (a path too long for the bin, a drive whose own size can't be read) is left
//! to Windows, which asks, and `recycle_bin` looks afterwards whether the file
//! is in the bin. With nobody there to answer, callers leave those out too:
//! [`BinCheck::unattended`] and [`path_too_long`]. A bin that is damaged or
//! can't be written to isn't seen by either, so there Windows still asks.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf, Prefix};

use super::recycle_bin::NotRecycled;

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

impl BinAnswer {
    /// Why a file with this answer isn't sent to the bin, `None` when it can be.
    pub fn refusal(self) -> Option<NotRecycled> {
        match self {
            Self::Kept => None,
            Self::NoBin => Some(NotRecycled::NoBin),
            Self::BinTooSmall => Some(NotRecycled::BinTooSmall),
        }
    }
}

/// The bin of one drive.
struct Bin {
    /// The drive's volume: its folders share the bin.
    volume: String,
    /// `None` when Windows doesn't tell.
    max_bytes: Option<u64>,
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
    /// A bin of unknown size counts as too small, and a path is asked about
    /// where it really is.
    unattended: bool,
}

impl BinCheck {
    /// For a delete with nobody there to answer Windows' question: a file is
    /// kept only in a bin known to hold it.
    pub fn unattended() -> Self {
        Self {
            unattended: true,
            ..Self::default()
        }
    }

    /// What becomes of `file` (`size` bytes) in the Recycle Bin once the ones
    /// before it are there. One that is kept is counted as in it.
    pub fn count_in(&mut self, file: &Path, size: u64) -> BinAnswer {
        // Not asked about: a share that is offline waits on the network.
        if is_network_path(file) {
            return BinAnswer::NoBin;
        }
        let real = self.unattended.then(|| std::fs::canonicalize(file).ok());
        let file = real.as_ref().and_then(Option::as_deref).unwrap_or(file);
        // A link can lead to a share.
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
        let max_bytes = bin
            .max_bytes
            .unwrap_or(if self.unattended { 0 } else { u64::MAX });
        if total > max_bytes {
            return BinAnswer::BinTooSmall;
        }
        *counted = total;
        BinAnswer::Kept
    }
}

/// Windows' longest path to a file and to a folder, in UTF-16 units: `MAX_PATH`
/// less the end mark, and less a file name of 8.3 for a folder.
const LONGEST_FILE: usize = 259;
const LONGEST_FOLDER: usize = 247;

/// Whether `path`, or anything in it, has a path too long for the Recycle Bin:
/// Windows asks whether to delete that for good. Measured on the real folder,
/// which a junction or a `subst` drive can make longer than it is written. A
/// path that is gone has nothing to move; one that is there but can't be
/// opened, or holds a folder that can't be listed, counts as too long.
pub fn path_too_long(path: &Path) -> bool {
    let Ok(real) = std::fs::canonicalize(path) else {
        return path.symlink_metadata().is_ok();
    };
    walkdir::WalkDir::new(real).into_iter().any(|entry| {
        let Ok(entry) = entry else {
            return true;
        };
        let length = hl_demo_auditor::shown_path(entry.path())
            .encode_utf16()
            .count();
        length
            > if entry.file_type().is_dir() {
                LONGEST_FOLDER
            } else {
                LONGEST_FILE
            }
    })
}

/// Whether `path` is written as a network path (`\\server\share\…`, `\\?\`
/// or not). A mapped drive letter is told by its drive's type instead.
fn is_network_path(path: &Path) -> bool {
    matches!(
        path.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
    )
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
    /// The policy "Maximum allowed Recycle Bin size", in percent of the drive.
    policy_percent: Option<u32>,
    /// The size of the drive, `None` when it can't be read.
    drive_bytes: Option<u64>,
}

/// How much a bin holds when nobody set it: a tenth of the drive's first
/// 40 GiB and a twentieth of the rest, in whole MiB. It gives the 49,741 MB
/// Windows had set on the 1 TB drive this was tried on.
#[cfg(any(windows, test))]
fn default_max_mb(drive_bytes: u64) -> u64 {
    const FIRST_MB: u64 = 40 * 1024;
    let drive_mb = drive_bytes / MB;
    drive_mb.min(FIRST_MB) / 10 + drive_mb.saturating_sub(FIRST_MB) / 20
}

#[cfg(any(windows, test))]
const MB: u64 = 1024 * 1024;

#[cfg(any(windows, test))]
impl BinFacts {
    /// Whether there is a bin.
    fn has_bin(self) -> bool {
        self.fixed_drive && !self.turned_off
    }

    /// How much the bin holds, the smaller of its own size and the policy's,
    /// `None` when that can't be told.
    fn max_bytes(self) -> Option<u64> {
        let own = self
            .max_size_mb
            .map(u64::from)
            .or_else(|| self.drive_bytes.map(default_max_mb))
            .map(|mb| mb * MB);
        let Some(percent) = self.policy_percent else {
            return own;
        };
        let policy = self.drive_bytes? / 100 * u64::from(percent.min(100));
        Some(own.map_or(policy, |own| own.min(policy)))
    }
}

/// The bin of `folder`'s drive, `None` for no bin.
#[cfg(windows)]
fn bin_of(folder: &Path) -> Option<Bin> {
    let (volume, facts) = win::facts(folder)?;
    facts.has_bin().then(|| Bin {
        volume,
        max_bytes: facts.max_bytes(),
    })
}

/// The desktop's own trash, which has none of these limits.
#[cfg(not(windows))]
fn bin_of(_: &Path) -> Option<Bin> {
    Some(Bin {
        volume: String::new(),
        max_bytes: Some(u64::MAX),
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
        fn GetDiskFreeSpaceExW(
            folder: *const u16,
            free_to_caller: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }
    const DRIVE_FIXED: u32 = 3;

    const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer";
    const POLICIES: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
    /// Where Windows' own list of policies has the bin's size; both are read.
    const SIZE_POLICIES: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Network";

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
            turned_off: settings.turned_off
                || policies(POLICIES, "NoRecycleFiles").any(|on| on != 0),
            max_size_mb: settings.max_size_mb,
            policy_percent: [POLICIES, SIZE_POLICIES]
                .into_iter()
                .flat_map(|key| policies(key, "RecycleBinSize"))
                .min(),
            drive_bytes: drive_bytes(&root),
        };
        Some((volume, facts))
    }

    /// The size of the drive at `root`, which ends in a NUL.
    fn drive_bytes(root: &[u16]) -> Option<u64> {
        let mut total = 0u64;
        // SAFETY: `root` is NUL-terminated, `total` outlives the call, and the
        // call takes a null for a figure nobody wants.
        let read = unsafe {
            GetDiskFreeSpaceExW(
                root.as_ptr(),
                std::ptr::null_mut(),
                &mut total,
                std::ptr::null_mut(),
            )
        };
        (read != 0 && total > 0).then_some(total)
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

    /// What the policies in `key`, the user's and the PC's, set `name` to.
    fn policies(key: &'static str, name: &'static str) -> impl Iterator<Item = u32> {
        [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
            .into_iter()
            .filter_map(move |hive| RegKey::predef(hive).open_subkey(key).ok())
            .filter_map(move |key| key.get_value::<u32, _>(name).ok())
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
            policy_percent: None,
            drive_bytes: Some(1000 * MB),
        };
        assert!(on.has_bin());
        assert_eq!(on.max_bytes(), Some(1024 * 1024));
        let unset = BinFacts {
            max_size_mb: None,
            ..on
        };
        assert_eq!(unset.max_bytes(), Some(100 * MB));
        let unknown = BinFacts {
            drive_bytes: None,
            ..unset
        };
        assert_eq!(unknown.max_bytes(), None);
        let stick = BinFacts {
            fixed_drive: false,
            ..on
        };
        assert!(!stick.has_bin());
        let off = BinFacts {
            turned_off: true,
            ..on
        };
        assert!(!off.has_bin());
    }

    #[test]
    fn a_size_set_by_policy_counts_where_it_is_the_smaller() {
        let facts = |max_size_mb, policy_percent| BinFacts {
            fixed_drive: true,
            turned_off: false,
            max_size_mb,
            policy_percent: Some(policy_percent),
            drive_bytes: Some(1000 * MB),
        };
        assert_eq!(facts(Some(50), 2).max_bytes(), Some(20 * MB));
        assert_eq!(facts(Some(50), 10).max_bytes(), Some(50 * MB));
        assert_eq!(facts(None, 2).max_bytes(), Some(20 * MB));
        let no_sense = BinFacts {
            drive_bytes: Some(1024 * 1024 * MB),
            ..facts(Some(50), u32::MAX)
        };
        assert_eq!(no_sense.max_bytes(), Some(50 * MB));
        let unknown = BinFacts {
            drive_bytes: None,
            ..facts(Some(50), 2)
        };
        assert_eq!(unknown.max_bytes(), None);
    }

    /// Nobody is there to answer Windows, so only a bin known to hold it will do.
    #[test]
    fn a_bin_of_unknown_size_is_left_alone_when_unattended() {
        let answer = |mut check: BinCheck| {
            let bin = Bin {
                volume: "c".into(),
                max_bytes: None,
            };
            check.folders.insert("one".into(), Some(bin));
            check.count_in(Path::new("one/a.dem"), 1)
        };
        assert_eq!(answer(BinCheck::default()), BinAnswer::Kept);
        assert_eq!(answer(BinCheck::unattended()), BinAnswer::BinTooSmall);
    }

    /// The folder and a file in it, each at the limit and one past it.
    #[test]
    fn a_path_past_windows_limits_is_too_long_for_the_bin() {
        let dir = crate::test_support::Scratch::new("bin_path_length");
        let root = std::fs::canonicalize(dir.path()).unwrap();
        // The `\\?\` form of `root` makes paths past the limit too.
        let used = hl_demo_auditor::shown_path(&root).encode_utf16().count() + 1;
        let folder = |length: usize| root.join("d".repeat(length - used));

        let longest = folder(LONGEST_FOLDER);
        std::fs::create_dir(&longest).unwrap();
        assert!(!path_too_long(&longest));
        std::fs::write(
            longest.join("f".repeat(LONGEST_FILE - LONGEST_FOLDER - 1)),
            b"",
        )
        .unwrap();
        assert!(!path_too_long(&longest));
        std::fs::write(longest.join("f".repeat(LONGEST_FILE - LONGEST_FOLDER)), b"").unwrap();
        assert!(path_too_long(&longest));

        let longer = folder(LONGEST_FOLDER + 1);
        std::fs::create_dir(&longer).unwrap();
        assert!(path_too_long(&longer));
        assert!(!path_too_long(&root.join("gone")));
    }

    #[test]
    fn a_bin_nobody_set_is_sized_by_its_drive() {
        assert_eq!(default_max_mb(20 * 1024 * MB), 2048);
        assert_eq!(default_max_mb(1_000_204_886_016), 49_741);
    }

    /// Two folders of one drive share its bin; another drive has its own.
    #[test]
    fn files_are_kept_until_their_drives_bin_is_full() {
        let mut check = BinCheck::default();
        for (folder, volume) in [("one", "c"), ("two", "c"), ("three", "d")] {
            let bin = Bin {
                volume: volume.into(),
                max_bytes: Some(10),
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
