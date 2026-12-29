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
    /// gives no answer to go by (a zero, as some virtual drives do).
    pub fn of(path: &Path) -> Option<Self> {
        let (volume, file) = system::volume_and_file(path)?;
        (volume != 0 && file != 0).then_some(Self { volume, file })
    }

    /// The drive it is on; two files on different drives are never one.
    pub fn volume(self) -> u64 {
        self.volume
    }
}

/// Whether `a` and `b` are one file or folder. False when that can't be told.
pub fn is_same_file(a: &Path, b: &Path) -> bool {
    FileIdentity::of(a).is_some_and(|id| FileIdentity::of(b) == Some(id))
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
    fn a_folder_is_itself_by_any_path() {
        let dir = Scratch::new("file_identity_folder");
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        assert!(is_same_file(&sub, &sub.join("..").join("sub")));
        assert!(!is_same_file(&sub, &dir.join("")));
    }
}
