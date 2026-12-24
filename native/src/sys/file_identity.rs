//! Whether two open files are one file on the disk (#872). A path can't
//! tell: `C:\Demos\a.dem` and `\\MYPC\Demos\a.dem` are two paths that no
//! resolving makes equal, and one file. The volume and the number its file
//! system gives the file are the same whichever path opened it.

use std::fs::File;
use std::path::{Component, Path, Prefix};

/// The volume a file is on and the file's number there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileIdentity {
    volume: u64,
    file: u64,
}

/// The identity of an open file, or `None` when the system won't say or the
/// file system numbers no files. Only good while the file is open: some file
/// systems hand a number on.
#[cfg(windows)]
pub fn identity_of(file: &File) -> Option<FileIdentity> {
    use std::os::windows::io::AsRawHandle;
    /// `BY_HANDLE_FILE_INFORMATION`.
    #[repr(C)]
    #[derive(Default)]
    struct Information {
        attributes: u32,
        times: [u32; 6],
        volume_serial: u32,
        size: [u32; 2],
        links: u32,
        index_high: u32,
        index_low: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandle(
            file: *mut std::ffi::c_void,
            information: *mut Information,
        ) -> i32;
    }
    let mut info = Information::default();
    // SAFETY: the handle is open, and `info` has the call's own layout and
    // outlives it.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return None;
    }
    let number = u64::from(info.index_high) << 32 | u64::from(info.index_low);
    (number != 0).then_some(FileIdentity {
        volume: info.volume_serial.into(),
        file: number,
    })
}

#[cfg(unix)]
pub fn identity_of(file: &File) -> Option<FileIdentity> {
    use std::os::unix::fs::MetadataExt;
    let info = file.metadata().ok()?;
    Some(FileIdentity {
        volume: info.dev(),
        file: info.ino(),
    })
}

/// Whether two paths open one file, as far as the system says: `false` too
/// when either can't be opened or has no identity.
pub fn is_same_file(a: &Path, b: &Path) -> bool {
    let (Ok(a), Ok(b)) = (File::open(a), File::open(b)) else {
        return false;
    };
    matches!((identity_of(&a), identity_of(&b)), (Some(a), Some(b)) if a == b)
}

/// Whether `path` is written as a network path (`\\server\share\…`, `\\?\`
/// or not). A mapped drive letter is one only once it is resolved.
pub fn is_network_path(path: &Path) -> bool {
    matches!(
        path.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    #[test]
    fn one_file_has_one_identity_by_any_name_and_a_copy_another() {
        let dir = Scratch::new("file_identity");
        let (a, link, copy) = (
            dir.join("a.dem"),
            dir.join("link.dem"),
            dir.join("copy.dem"),
        );
        std::fs::write(&a, b"demo").unwrap();
        std::fs::hard_link(&a, &link).unwrap();
        std::fs::copy(&a, &copy).unwrap();
        let open = |p: &Path| File::open(p).unwrap();
        let (a, link, copy) = (open(&a), open(&link), open(&copy));
        assert!(identity_of(&a).is_some());
        assert_eq!(identity_of(&a), identity_of(&link));
        assert_ne!(identity_of(&a), identity_of(&copy));
    }

    #[cfg(windows)]
    #[test]
    fn a_share_is_a_network_path_and_a_letter_is_not() {
        for share in [r"\\nas\demos\a.dem", r"\\?\UNC\nas\demos\a.dem"] {
            assert!(is_network_path(Path::new(share)), "{share}");
        }
        for local in [r"C:\demos\a.dem", r"\\?\C:\demos\a.dem", "a.dem"] {
            assert!(!is_network_path(Path::new(local)), "{local}");
        }
    }
}
