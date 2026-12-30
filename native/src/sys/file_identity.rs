//! Whether two paths lead to the same file or folder (#1331). A mapped drive
//! and its network name, a hard link and a junction all give one file a second
//! path that no comparison of the text can see through.

use std::path::Path;

/// A file or folder as its drive knows it, whatever path led there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileIdentity {
    volume: u64,
    file: u64,
}

impl FileIdentity {
    /// `path`'s identity, links followed. Reads none of its data, so a file
    /// only in the cloud stays there. `None` when it isn't there or its drive
    /// gives no answer to go by.
    pub fn of(path: &Path) -> Option<Self> {
        let (volume, file) = system::volume_and_file(path)?;
        Self::from_numbers(volume, file)
    }

    /// A drive with no number to give a file says 0, or all ones (a file of
    /// ReFS whose own number is longer).
    fn from_numbers(volume: u64, file: u64) -> Option<Self> {
        let is_number = |n: u64| n != 0 && n != u64::MAX;
        (is_number(volume) && is_number(file)).then_some(Self { volume, file })
    }

    /// The drive it is on; two files on different drives are never one.
    pub fn volume(self) -> u64 {
        self.volume
    }

    /// Whether `path` leads to this file or folder too, which is at `known`.
    pub fn is_at(self, known: &Path, path: &Path) -> bool {
        // The numbers of a cloned drive are its original's.
        Self::of(path) == Some(self) && !are_two_volumes(volume_of(known), volume_of(path))
    }
}

/// Whether `a` and `b` are one file or folder. False when that can't be told.
pub fn is_same_file(a: &Path, b: &Path) -> bool {
    FileIdentity::of(a).is_some_and(|id| id.is_at(a, b))
}

/// Whether `a` and `b` are on one drive. False when that can't be told.
pub fn share_a_drive(a: &Path, b: &Path) -> bool {
    match (FileIdentity::of(a), FileIdentity::of(b)) {
        (Some(of_a), Some(of_b)) => {
            // Every Google Drive has one number, and a cloned drive its
            // original's.
            of_a.volume() == of_b.volume() && !are_two_volumes(volume_of(a), volume_of(b))
        }
        _ => false,
    }
}

/// The volume `path` is on, by Windows' name for it, links followed.
fn volume_of(path: &Path) -> Option<String> {
    let path = std::fs::canonicalize(path).ok()?;
    crate::sys::disk::volume_key(&path)
}

/// Whether two volume keys name two volumes. A share, or a letter mapped to
/// one, has no volume name, and can be any volume.
fn are_two_volumes(a: Option<String>, b: Option<String>) -> bool {
    let is_name = |key: &String| key.starts_with(r"\\?\volume{");
    match (a.filter(is_name), b.filter(is_name)) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::c_void;
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;

    /// Needed to open a folder.
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    /// Leaves a file that is only in the cloud there.
    const FILE_FLAG_OPEN_NO_RECALL: u32 = 0x0010_0000;

    /// `BY_HANDLE_FILE_INFORMATION`.
    #[repr(C)]
    #[derive(Default)]
    struct FileInformation {
        attributes: u32,
        created: [u32; 2],
        accessed: [u32; 2],
        written: [u32; 2],
        volume_serial: u32,
        size: [u32; 2],
        links: u32,
        index_high: u32,
        index_low: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandle(file: *mut c_void, info: *mut FileInformation) -> i32;
    }

    pub fn volume_and_file(path: &Path) -> Option<(u64, u64)> {
        // No access to its data is asked for, so a file open elsewhere answers.
        let file = OpenOptions::new()
            .access_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_NO_RECALL)
            .open(path)
            .ok()?;
        let mut info = FileInformation::default();
        // SAFETY: `file` is open for the whole call and `info` is a
        // BY_HANDLE_FILE_INFORMATION for Windows to fill in.
        let answered = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) };
        (answered != 0).then(|| {
            let index = (u64::from(info.index_high) << 32) | u64::from(info.index_low);
            (u64::from(info.volume_serial), index)
        })
    }
}

#[cfg(unix)]
mod system {
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    pub fn volume_and_file(path: &Path) -> Option<(u64, u64)> {
        let meta = std::fs::metadata(path).ok()?;
        Some((meta.dev(), meta.ino()))
    }
}

#[cfg(not(any(windows, unix)))]
mod system {
    pub fn volume_and_file(_: &std::path::Path) -> Option<(u64, u64)> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use std::fs;

    #[test]
    fn a_hard_link_is_the_same_file_and_a_copy_is_not() {
        let dir = Scratch::new("file_identity");
        let file = dir.join("a.dem");
        fs::write(&file, b"HLDEMO").unwrap();
        fs::hard_link(&file, dir.join("link.dem")).unwrap();
        fs::copy(&file, dir.join("copy.dem")).unwrap();
        assert!(is_same_file(&file, &dir.join("link.dem")));
        assert!(!is_same_file(&file, &dir.join("copy.dem")));
        assert!(!is_same_file(&dir.join("gone"), &dir.join("gone")));
    }

    #[test]
    fn a_number_that_means_none_is_no_identity() {
        assert!(FileIdentity::from_numbers(1, 2).is_some());
        for (volume, file) in [(0, 2), (1, 0), (1, u64::MAX)] {
            assert_eq!(FileIdentity::from_numbers(volume, file), None);
        }
    }

    #[test]
    fn a_cloned_drive_is_a_drive_of_its_own() {
        let name = |id: &str| Some(format!(r"\\?\volume{{{id}}}\"));
        assert!(are_two_volumes(name("1"), name("2")));
        assert!(!are_two_volumes(name("1"), name("1")));
        // A mapped drive or a share can be a folder of a local one.
        for share in [Some("z:".to_string()), Some(r"\\nas\demos".into()), None] {
            assert!(!are_two_volumes(name("1"), share));
        }
    }

    #[test]
    fn a_folder_is_itself_by_any_path() {
        let dir = Scratch::new("file_identity_folder");
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        assert!(is_same_file(&sub, &sub.join("..").join("sub")));
        assert!(!is_same_file(&sub, &dir.join("")));
    }
}
