//! Which folder a `subst` drive letter stands for (#2274). Such a drive is no
//! volume of its own: Windows lists none for it, so its free space, and which
//! disk it shares that space with, are those of the folder behind it.
//!
//! A network drive's letter is left alone: a capture's folder links can only
//! point at a local drive (`sys::folder_link`).

use std::path::{Path, PathBuf};

/// How many `subst` drives set up on top of each other are followed.
const MAX_NESTED: usize = 8;

/// `path` with its `subst` drive letter replaced by the folder that drive
/// stands for, whether or not `path` exists; `None` when its letter is not a
/// `subst` drive's, or it has none. Reads no disk, so it never waits on a
/// drive that is asleep or gone.
pub fn path_behind(path: &Path) -> Option<PathBuf> {
    path_behind_with(path, dos_device)
}

/// Whether `path` is on a `subst` drive whose folder isn't there: the letter is
/// still listed, but the drive can't be opened. Asks the disk.
pub fn is_dead(path: &Path) -> bool {
    path_behind(path).is_some() && path.ancestors().last().is_some_and(|root| !root.is_dir())
}

/// [`path_behind`] with `device_of` answering what a drive letter's device is.
fn path_behind_with(path: &Path, device_of: impl Fn(char) -> Option<String>) -> Option<PathBuf> {
    let mut behind: Option<PathBuf> = None;
    for _ in 0..MAX_NESTED {
        let current = behind.as_deref().unwrap_or(path);
        let Some(next) = one_step(current, &device_of) else {
            break;
        };
        behind = Some(next);
    }
    behind
}

/// One `subst` drive undone, or `None` when `path` is on none.
fn one_step(path: &Path, device_of: &impl Fn(char) -> Option<String>) -> Option<PathBuf> {
    let text = path.to_str()?;
    let text = text.strip_prefix(r"\\?\").unwrap_or(text);
    let (letter, rest) = text.split_once(':')?;
    let mut letter = letter.chars();
    let (Some(drive), None) = (letter.next(), letter.next()) else {
        return None;
    };
    if !drive.is_ascii_alphabetic() || !rest.starts_with(['\\', '/']) {
        return None;
    }
    let mut folder = PathBuf::from(substituted_folder(&device_of(drive)?)?);
    folder.push(rest.trim_start_matches(['\\', '/']));
    Some(folder)
}

/// The folder a drive letter's device names when `subst` made it
/// (`\??\D:\captures`). `None` for a disk (`\Device\HarddiskVolume3`), a
/// network drive (`\Device\LanmanRedirector\...`) or a letter that stands
/// for a share (`\??\UNC\nas\takes`).
fn substituted_folder(device: &str) -> Option<String> {
    let folder = device.strip_prefix(r"\??\")?;
    let on_a_drive = folder.as_bytes().get(1) == Some(&b':');
    // `subst X: D:\` is reported as `\??\D:\` or `\??\D:`, and a bare `D:`
    // would mean the current folder there.
    on_a_drive.then(|| format!("{}\\", folder.trim_end_matches('\\')))
}

/// What Windows says the drive letter's device is (`QueryDosDeviceW`).
#[cfg(windows)]
fn dos_device(letter: char) -> Option<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryDosDeviceW(device_name: *const u16, target_path: *mut u16, max: u32) -> u32;
    }
    /// Longer than any path a `subst` drive can stand for.
    const MAX_CHARS: usize = 33_000;
    let name: Vec<u16> = format!("{letter}:\0").encode_utf16().collect();
    let mut target = vec![0u16; MAX_CHARS];
    // SAFETY: `name` is NUL-terminated and `target` is valid for its length.
    if unsafe { QueryDosDeviceW(name.as_ptr(), target.as_mut_ptr(), target.len() as u32) } == 0 {
        return None;
    }
    // A list of names, the current one first, each NUL-terminated.
    let len = target.iter().position(|&c| c == 0)?;
    Some(String::from_utf16_lossy(&target[..len]))
}

#[cfg(not(windows))]
fn dos_device(_: char) -> Option<String> {
    None
}

#[cfg(test)]
#[cfg(windows)]
pub(crate) mod test_drive {
    use super::dos_device;
    use std::path::{Path, PathBuf};

    /// A `subst` drive for a test, removed when dropped.
    pub(crate) struct TestDrive {
        letter: char,
        folder: PathBuf,
    }

    impl TestDrive {
        /// Puts `folder` behind a free letter, a different one each time, as tests
        /// run side by side. Not `X:` or `Z:`, which other tests use as drives that
        /// are not there, nor one from the start of the alphabet, where they look
        /// for such a drive.
        pub(crate) fn over(folder: &Path) -> Self {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static TRIED: AtomicUsize = AtomicUsize::new(0);
            const LETTERS: [char; 11] = ['Y', 'W', 'V', 'U', 'T', 'S', 'R', 'Q', 'P', 'O', 'N'];
            let letter = std::iter::from_fn(|| LETTERS.get(TRIED.fetch_add(1, Ordering::SeqCst)))
                .copied()
                .find(|letter| dos_device(*letter).is_none())
                .expect("a free drive letter");
            let drive = Self {
                letter,
                folder: folder.to_path_buf(),
            };
            assert!(drive.define(0), "subst {letter}: {}", folder.display());
            drive
        }

        pub(crate) fn root(&self) -> PathBuf {
            PathBuf::from(format!("{}:\\", self.letter))
        }

        fn define(&self, flags: u32) -> bool {
            use std::os::windows::ffi::OsStrExt;
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn DefineDosDeviceW(flags: u32, device: *const u16, target: *const u16) -> i32;
            }
            let device: Vec<u16> = format!("{}:\0", self.letter).encode_utf16().collect();
            let target: Vec<u16> = self
                .folder
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect();
            // SAFETY: both names are NUL-terminated.
            unsafe { DefineDosDeviceW(flags, device.as_ptr(), target.as_ptr()) != 0 }
        }
    }

    impl Drop for TestDrive {
        fn drop(&mut self) {
            const DDD_REMOVE_DEFINITION: u32 = 2;
            self.define(DDD_REMOVE_DEFINITION);
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// `X:` stands for `D:\captures`, `W:` for a folder on `X:`, `V:` for a
    /// whole drive, `N:` is a network drive, `S:` a share, `D:` a disk.
    fn device(letter: char) -> Option<String> {
        let device = match letter.to_ascii_uppercase() {
            'X' => r"\??\D:\captures",
            'W' => r"\??\X:\week 1",
            'V' => r"\??\D:\",
            'N' => r"\Device\LanmanRedirector\;N:0000000000012345\nas\takes",
            'S' => r"\??\UNC\nas\takes",
            'D' => r"\Device\HarddiskVolume3",
            _ => return None,
        };
        Some(device.to_string())
    }

    fn behind(path: &str) -> Option<PathBuf> {
        path_behind_with(Path::new(path), device)
    }

    #[test]
    fn a_subst_letter_gives_way_to_its_folder() {
        for typed in [r"X:\takes\b1", "x:/takes/b1", r"\\?\X:\takes\b1"] {
            assert_eq!(
                behind(typed),
                Some(PathBuf::from(r"D:\captures\takes\b1")),
                "{typed}"
            );
        }
        assert_eq!(behind(r"X:\"), Some(PathBuf::from(r"D:\captures")));
        assert_eq!(behind(r"V:\takes"), Some(PathBuf::from(r"D:\takes")));
    }

    #[test]
    fn a_subst_drive_on_another_is_followed_to_the_disk() {
        assert_eq!(
            behind(r"W:\b1"),
            Some(PathBuf::from(r"D:\captures\week 1\b1"))
        );
    }

    #[test]
    fn any_other_path_is_on_no_subst_drive() {
        for path in [
            r"D:\captures",
            r"N:\takes",
            r"S:\takes",
            r"Q:\gone",
            r"\\nas\takes\b1",
            "relative/folder",
            "X:relative",
        ] {
            assert_eq!(behind(path), None, "{path}");
        }
    }

    #[test]
    fn a_real_subst_drive_is_read_from_windows() {
        let folder = crate::test_support::Scratch::new("subst_drive");
        let drive = test_drive::TestDrive::over(&folder);
        assert_eq!(
            path_behind(&drive.root().join("takes")),
            Some(folder.join("takes"))
        );
    }

    #[test]
    fn a_subst_drive_is_dead_only_while_its_folder_is_not_there() {
        let folder = crate::test_support::Scratch::new("subst_drive_dead");
        let behind = folder.join("captures");
        std::fs::create_dir(&behind).unwrap();
        let drive = test_drive::TestDrive::over(&behind);
        let not_made_yet = drive.root().join("takes").join("b1");
        assert!(!is_dead(&not_made_yet));
        std::fs::remove_dir(&behind).unwrap();
        assert!(is_dead(&not_made_yet));
        assert!(is_dead(&drive.root()));
        // Not a `subst` drive: only not made yet.
        assert!(!is_dead(&behind));
    }
}
