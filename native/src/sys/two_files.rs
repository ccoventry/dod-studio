//! Whether two paths are surely two files, asked before one of them is deleted
//! because the other stays. A NAS reached by its name and by its address, or a
//! local folder and its own share, show one file at two paths, and comparing
//! it with itself finds a perfect copy.
//!
//! Only a sure answer counts as two. The disks of this PC number their files,
//! and that settles most pairs. A server may number one file differently for
//! each of its shares, so there each file is held open for this program alone
//! for a moment: the server then refuses to open the other one if it is the
//! same. A server that shows one folder in two ways can miss that too, so two
//! network files that last changed at the same instant are not told apart (nor
//! are true copies on a FAT or exFAT disk behind a server, which passes on the
//! copy's old date as that instant).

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
    match judge(&Side::of(a)?, &Side::of(b)?) {
        Judged::Two => Ok(true),
        Judged::One => Ok(false),
        Judged::MayBeOne => Err(Doubt::MayBeOne),
        Judged::AskByHolding => both_open_beside(a, b, opens_beside),
    }
}

/// Which of `paths` lead to a file that an earlier one leads to: a hard link,
/// or one share under two names. Each file is asked about once.
pub fn repeated_files(paths: &[&Path]) -> Vec<bool> {
    let known: Vec<_> = paths.iter().map(|path| FileIdentity::of(path)).collect();
    let repeats = |i: usize| {
        let same_number = |&j: &usize| known[i].is_some() && known[i] == known[j];
        (0..i)
            .filter(same_number)
            .any(|j| is_same_file(paths[i], paths[j]))
    };
    (0..paths.len()).map(repeats).collect()
}

/// What a file is kept on, as far as that says whether another path can lead
/// to it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    /// A volume of this PC, by its name.
    Disk(String),
    /// A cloud service's drive, or another program's: two of them can show one
    /// file.
    Virtual(String),
    /// A network folder, which keeps to one program's hold on a file.
    Share,
    /// A network folder that keeps to no hold: WebDAV, NFS.
    Unguarded,
}

/// What the drive says of one file.
#[derive(Clone, Debug)]
struct Side {
    place: Place,
    identity: Option<FileIdentity>,
    /// When anything about the file last changed. A copy gets a time of its
    /// own; FAT32 keeps none.
    changed: Option<i64>,
}

impl Side {
    fn of(path: &Path) -> Result<Self, Doubt> {
        Ok(Self {
            place: system::place_of(path).map_err(Doubt::Unreadable)?,
            identity: FileIdentity::of(path),
            changed: system::changed_at(path),
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Judged {
    Two,
    One,
    MayBeOne,
    AskByHolding,
}

/// What two paths lead to, going by what the drives say.
fn judge(a: &Side, b: &Side) -> Judged {
    use Place::{Disk, Share, Unguarded, Virtual};
    let numbered = a.identity.is_some() && b.identity.is_some();
    let same_number = numbered && a.identity == b.identity;
    let changed_together = a.changed.is_some() && a.changed == b.changed;
    match (&a.place, &b.place) {
        // One volume: its numbers settle it.
        (Disk(one), Disk(other)) | (Virtual(one), Virtual(other)) if one == other => {
            match (numbered, same_number) {
                (true, true) => Judged::One,
                (true, false) => Judged::Two,
                (false, _) => Judged::AskByHolding,
            }
        }
        // A pool of disks shows a file that one of its disks has too. A cloned
        // disk has its original's numbers and times, and passes the hold.
        (Disk(_), Disk(_) | Virtual(_)) | (Virtual(_), Disk(_)) => match changed_together {
            true => Judged::AskByHolding,
            false => Judged::Two,
        },
        (Virtual(_), Virtual(_)) => Judged::MayBeOne,
        _ if same_number => Judged::One,
        (Unguarded, _) | (_, Unguarded) => Judged::MayBeOne,
        // A server can show one folder as two, each with holds of its own.
        (Share, _) | (_, Share) => match changed_together {
            true => Judged::MayBeOne,
            false => Judged::AskByHolding,
        },
    }
}

/// Whether each of `a` and `b` opens while the other is held, going by
/// `opens_beside(held, other)`. Both ways: only the PC a file is on keeps to a
/// hold on it when something else serves it.
fn both_open_beside(
    a: &Path,
    b: &Path,
    opens_beside: impl Fn(&Path, &Path) -> Result<bool, Doubt>,
) -> Result<bool, Doubt> {
    Ok(opens_beside(a, b)? && opens_beside(b, a)?)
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
    use std::sync::OnceLock;

    use super::Place;
    use crate::sys::streaming_drive::StreamingDrives;

    /// Leaves a file that is only in the cloud there.
    const FILE_FLAG_OPEN_NO_RECALL: u32 = 0x0010_0000;
    /// `FileBasicInfo` and `FileRemoteProtocolInfo`.
    const BASIC_INFO: i32 = 0;
    const REMOTE_PROTOCOL_INFO: i32 = 13;
    const WNNC_NET_SMB: u32 = 0x0002_0000;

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
        static CLOUD: OnceLock<StreamingDrives> = OnceLock::new();
        place_among(path, CLOUD.get_or_init(StreamingDrives::installed))
    }

    pub(super) fn place_among(path: &Path, cloud: &StreamingDrives) -> io::Result<Place> {
        let file = open_to_ask(path)?;
        // Some drives of other programs can't resolve a path of theirs.
        let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        // SAFETY: `RemoteProtocol` is `FileRemoteProtocolInfo`'s structure.
        let remote: Option<RemoteProtocol> = unsafe { ask(&file, REMOTE_PROTOCOL_INFO) };
        // Not every server's files answer.
        if remote.is_some() || is_network_path(&real) {
            let guarded = remote.is_none_or(|r| r.protocol == WNNC_NET_SMB);
            return Ok(if guarded {
                Place::Share
            } else {
                Place::Unguarded
            });
        }
        let volume = crate::sys::disk::volume_key(&real).unwrap_or_default();
        let folder = real.parent().unwrap_or(&real);
        let is_cloud = cloud.signs(folder).is_some_and(|s| s.is_streaming());
        // A drive of another program can have a letter and no volume name.
        let is_disk = volume.starts_with(r"\\?\volume{") && !is_cloud;
        Ok(if is_disk {
            Place::Disk(volume)
        } else {
            Place::Virtual(volume)
        })
    }

    fn is_network_path(real: &Path) -> bool {
        use std::path::{Component, Prefix};
        matches!(
            real.components().next(),
            Some(Component::Prefix(prefix))
                if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
        )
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
