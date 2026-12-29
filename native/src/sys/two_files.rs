//! Whether two paths are surely two files, asked before one of them is deleted
//! because the other stays. A NAS reached by its name and by its address, or a
//! local folder and its own share, show one file at two paths, and comparing
//! it with itself finds a perfect copy.
//!
//! Only a sure answer counts as two. The drives of this PC number their files,
//! and that settles it. A server may number one file differently for each of
//! its shares, so there each file is held open for this program alone for a
//! moment: the server then refuses to open the other one if it is the same.
//! A server that shows one folder in two ways can miss that too, so a file
//! that was last changed at the same instant as the other is not told apart.

use std::fmt;
use std::io;
use std::path::Path;

use super::file_identity::{FileIdentity, is_same_file};
use crate::messages::two_files as messages;

/// Why it can't be told whether two paths are two files.
#[derive(Debug)]
pub enum Doubt {
    /// Another program has one of them open, so it can't be asked.
    InUse(io::Error),
    /// One of them can't be opened.
    Unreadable(io::Error),
    /// Nothing the drives say tells them apart.
    MayBeOne,
}

impl fmt::Display for Doubt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InUse(e) => f.write_str(&messages::in_use(e)),
            Self::Unreadable(e) => e.fmt(f),
            Self::MayBeOne => f.write_str(messages::MAY_BE_ONE),
        }
    }
}

impl std::error::Error for Doubt {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InUse(e) | Self::Unreadable(e) => Some(e),
            Self::MayBeOne => None,
        }
    }
}

/// Whether `a` and `b` are two files, so that deleting one leaves the other.
/// A [`Doubt`] when that can't be told: treat it as no.
pub fn are_two_files(a: &Path, b: &Path) -> Result<bool, Doubt> {
    if is_same_file(a, b) {
        return Ok(false);
    }
    let sides = (Side::of(a)?, Side::of(b)?);
    match judge(&sides.0, &sides.1) {
        Judged::Two => Ok(true),
        Judged::MayBeOne => Err(Doubt::MayBeOne),
        // Each in turn: a file of this PC that something else serves is only
        // guarded by a hold on the file here.
        Judged::AskByHolding => Ok(opens_beside(a, b)? && opens_beside(b, a)?),
    }
}

/// What a file is kept on, as far as that says whether another path can lead
/// to it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    /// A disk of this PC, by its volume's name.
    Disk(String),
    /// A volume no disk is behind: a cloud service's drive, another program's.
    /// Two of them can show one file.
    Virtual(String),
    /// A Windows share, which keeps to one program's hold on a file.
    Share,
    /// Another network, or nothing known.
    Unknown,
}

/// What the drive says of one file.
#[derive(Clone, Debug)]
struct Side {
    place: Place,
    has_number: bool,
    /// When anything about the file last changed, which a copy never takes
    /// over from its original.
    changed: Option<i64>,
}

impl Side {
    fn of(path: &Path) -> Result<Self, Doubt> {
        Ok(Self {
            place: system::place_of(path).map_err(Doubt::Unreadable)?,
            has_number: FileIdentity::of(path).is_some(),
            changed: system::changed_at(path),
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Judged {
    Two,
    MayBeOne,
    AskByHolding,
}

/// What two files with different numbers are, going by where they are kept.
fn judge(a: &Side, b: &Side) -> Judged {
    use Place::{Disk, Share, Unknown, Virtual};
    let numbered = a.has_number && b.has_number;
    match (&a.place, &b.place) {
        (Unknown, _) | (_, Unknown) => Judged::MayBeOne,
        (Disk(one), Disk(other)) if one != other || numbered => Judged::Two,
        (Virtual(one), Virtual(other)) if one == other && numbered => Judged::Two,
        (Disk(_), Virtual(_)) | (Virtual(_), Disk(_)) => Judged::Two,
        (Virtual(_), Virtual(_)) => Judged::MayBeOne,
        (Share | Disk(_) | Virtual(_), Share | Disk(_) | Virtual(_)) => {
            match (a.changed, b.changed) {
                (Some(one), Some(other)) if one != other => Judged::AskByHolding,
                _ => Judged::MayBeOne,
            }
        }
    }
}

/// Whether `b` still opens while nobody else may open `a`.
#[cfg(windows)]
fn opens_beside(a: &Path, b: &Path) -> Result<bool, Doubt> {
    use super::file_in_use::{is_in_use, retry_while_in_use};
    use std::fs::{File, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt;

    let doubt = |e: io::Error| match is_in_use(&e) {
        true => Doubt::InUse(e),
        false => Doubt::Unreadable(e),
    };
    // A virus scan may hold it for a moment.
    let hold = || retry_while_in_use(|| OpenOptions::new().read(true).share_mode(0).open(a));
    // Refused twice, and free in between: another program's hold on `b` for a
    // moment looks like the first refusal alone.
    for _ in 0..2 {
        let alone = hold().map_err(doubt)?;
        let beside = File::open(b);
        drop(alone);
        match beside {
            Ok(_) => return Ok(true),
            Err(e) if is_in_use(&e) => drop(File::open(b).map_err(doubt)?),
            Err(e) => return Err(doubt(e)),
        }
    }
    Ok(false)
}

/// Without Windows' holds nothing more can be asked.
#[cfg(not(windows))]
fn opens_beside(_: &Path, _: &Path) -> Result<bool, Doubt> {
    Err(Doubt::MayBeOne)
}

#[cfg(windows)]
mod system {
    use std::ffi::c_void;
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;

    use super::Place;

    /// Leaves a file that is only in the cloud there.
    const FILE_FLAG_OPEN_NO_RECALL: u32 = 0x0010_0000;
    /// `FileBasicInfo` and `FileRemoteProtocolInfo`.
    const BASIC_INFO: i32 = 0;
    const REMOTE_PROTOCOL_INFO: i32 = 13;
    const WNNC_NET_SMB: u32 = 0x0002_0000;
    const IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = 0x0056_0000;

    /// `FILE_BASIC_INFO`.
    #[repr(C)]
    #[derive(Default)]
    struct BasicInfo {
        created: i64,
        accessed: i64,
        written: i64,
        changed: i64,
        attributes: u32,
    }

    /// `FILE_REMOTE_PROTOCOL_INFO`.
    #[repr(C)]
    #[derive(Default)]
    struct RemoteProtocol {
        version_and_size: u32,
        protocol: u32,
        _rest: [u32; 27],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            file: *mut c_void,
            class: i32,
            info: *mut c_void,
            size: u32,
        ) -> i32;
        fn DeviceIoControl(
            device: *mut c_void,
            io_control_code: u32,
            in_buffer: *const c_void,
            in_buffer_size: u32,
            out_buffer: *mut c_void,
            out_buffer_size: u32,
            bytes_returned: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
    }

    /// Opened to ask about, not to read.
    fn open_to_ask(path: &Path) -> io::Result<File> {
        OpenOptions::new()
            .access_mode(0)
            .custom_flags(FILE_FLAG_OPEN_NO_RECALL)
            .open(path)
    }

    /// `T` as Windows fills it in for `class`.
    ///
    /// # Safety
    /// `T` is the plain structure Windows documents for `class`.
    unsafe fn ask<T: Default>(file: &File, class: i32) -> Option<T> {
        let mut info = T::default();
        // SAFETY: `file` is open for the whole call, and `info` is `class`'s
        // structure, of the size given.
        let answered = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                class,
                (&raw mut info).cast(),
                size_of::<T>() as u32,
            )
        };
        (answered != 0).then_some(info)
    }

    pub fn changed_at(path: &Path) -> Option<i64> {
        let file = open_to_ask(path).ok()?;
        // SAFETY: `BasicInfo` is `FileBasicInfo`'s structure.
        let info: BasicInfo = unsafe { ask(&file, BASIC_INFO) }?;
        (info.changed != 0).then_some(info.changed)
    }

    pub fn place_of(path: &Path) -> io::Result<Place> {
        let file = open_to_ask(path)?;
        // Only a file on a network has an answer.
        // SAFETY: `RemoteProtocol` is `FileRemoteProtocolInfo`'s structure.
        if let Some(remote) = unsafe { ask::<RemoteProtocol>(&file, REMOTE_PROTOCOL_INFO) } {
            return Ok(match remote.protocol {
                WNNC_NET_SMB => Place::Share,
                _ => Place::Unknown,
            });
        }
        let real = std::fs::canonicalize(path)?;
        let volume = crate::sys::disk::volume_key(&real);
        Ok(match volume {
            Some(name) if name.starts_with(r"\\?\volume{") => match is_on_a_disk(&name) {
                true => Place::Disk(name),
                false => Place::Virtual(name),
            },
            _ => Place::Unknown,
        })
    }

    /// Whether a disk is behind the volume `name` (`\\?\volume{..}\`).
    fn is_on_a_disk(name: &str) -> bool {
        // Without its last backslash the name is the volume, not its top
        // folder. Asked with no access rights, which needs no admin.
        let Ok(volume) = OpenOptions::new()
            .access_mode(0)
            .open(name.trim_end_matches('\\'))
        else {
            return false;
        };
        // VOLUME_DISK_EXTENTS: a count, then 24 bytes for each disk. A volume
        // over many disks doesn't fit, and says so (ERROR_MORE_DATA).
        const ERROR_MORE_DATA: i32 = 234;
        let mut extents = [0u64; 1 + 3 * 8];
        let mut returned = 0u32;
        // SAFETY: the buffer is live and of the size given, and the volume is
        // open for the whole call.
        let ok = unsafe {
            DeviceIoControl(
                volume.as_raw_handle(),
                IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
                std::ptr::null(),
                0,
                extents.as_mut_ptr().cast(),
                size_of_val(&extents) as u32,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        ok != 0 || io::Error::last_os_error().raw_os_error() == Some(ERROR_MORE_DATA)
    }
}

/// Other systems number every file, whatever it is on.
#[cfg(not(windows))]
mod system {
    use super::Place;
    use std::io;
    use std::path::Path;

    pub fn place_of(path: &Path) -> io::Result<Place> {
        std::fs::metadata(path).map(|_| Place::Disk(String::new()))
    }

    pub fn changed_at(_: &Path) -> Option<i64> {
        None
    }
}

#[cfg(test)]
#[path = "two_files_tests.rs"]
mod tests;
