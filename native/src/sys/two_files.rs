//! Whether two paths are surely two files, asked before one of them is deleted
//! because the other stays. A NAS reached by its name and by its address, or a
//! local folder and its own share, show one file at two paths, and comparing
//! it with itself finds a perfect copy.
//!
//! Only a sure answer counts as two. The disks of this PC number their files,
//! and that settles most pairs. A server may number one file differently for
//! each of its shares, so there each file is held open for this program alone
//! for a moment: the server then refuses to open the other one if it is the
//! same. A server that shows one folder in two ways can miss that too, so when
//! two network files last changed at the same instant, their folders are told
//! apart by a file made in one and looked for in the other
//! (`sys/one_folder.rs`). That instant alone proves nothing: Windows gives a
//! copy its original's.

use std::fmt;
use std::io;
use std::path::Path;

use super::file_identity::{FileIdentity, is_same_file};
use super::one_folder::{self, Folders};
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
    let by_holding = || both_open_beside(a, b, opens_beside);
    match judge(&Side::of(a)?, &Side::of(b)?) {
        Judged::Two => Ok(true),
        Judged::One => Ok(false),
        Judged::MayBeOne => Err(Doubt::MayBeOne),
        Judged::AskByHolding => by_holding(),
        Judged::AskFoldersFirst { must_tell } => match (is_one_in_one_folder(a, b), must_tell) {
            (Some(true), _) => Ok(false),
            (None, true) => Err(Doubt::MayBeOne),
            (Some(false), _) | (None, false) => by_holding(),
        },
    }
}

/// Whether `a` and `b` are one name in one folder, however each is reached.
/// `None` when their folders can't be told apart. Two names in one folder are
/// two files, or links to one: a hold tells.
fn is_one_in_one_folder(a: &Path, b: &Path) -> Option<bool> {
    // Some drives of other programs can't resolve a path of theirs.
    let real = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let (a, b) = (real(a), real(b));
    let name = |path: &Path| Some(path.file_name()?.to_string_lossy().to_lowercase());
    match one_folder::compare(a.parent()?, b.parent()?) {
        Folders::One => Some(name(&a) == name(&b)),
        Folders::Apart => Some(false),
        Folders::CantTell => None,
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
    /// A volume of Google Drive's: those of two accounts can show one file.
    Cloud(String),
    /// Another program's drive, which can show a NAS or a pool of disks.
    Foreign(String),
    /// A Windows network folder (SMB), which keeps to one program's hold on a
    /// file.
    Share,
    /// A network folder that keeps to no hold (WebDAV, NFS), or that doesn't
    /// say what it is.
    Unguarded,
}

/// What the drive says of one file.
#[derive(Clone, Debug)]
struct Side {
    place: Place,
    identity: Option<FileIdentity>,
    /// When anything about the file last changed; FAT32 keeps no such time.
    /// One file has one, but a copy can have its original's.
    changed: Option<i64>,
}

impl Side {
    fn of(path: &Path) -> Result<Self, Doubt> {
        Ok(Self {
            place: system::place_of(path).map_err(Doubt::Unreadable)?,
            identity: FileIdentity::of(path),
            changed: system::changed_at(path).map_err(Doubt::Unreadable)?,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Judged {
    Two,
    One,
    MayBeOne,
    AskByHolding,
    /// Whether they are one name in one folder, then by holding. `must_tell`:
    /// a hold alone is no answer here.
    AskFoldersFirst {
        must_tell: bool,
    },
}

/// What two paths lead to, going by what the drives say.
fn judge(a: &Side, b: &Side) -> Judged {
    use Place::{Cloud, Disk, Foreign, Share, Unguarded};
    let numbered = a.identity.is_some() && b.identity.is_some();
    let same_number = numbered && a.identity == b.identity;
    // One file has one such time.
    let changed_apart = a.changed.is_some() && b.changed.is_some() && a.changed != b.changed;
    match (&a.place, &b.place) {
        // One volume: its numbers settle it.
        (Disk(one), Disk(other)) | (Cloud(one), Cloud(other)) | (Foreign(one), Foreign(other))
            if one == other =>
        {
            match (numbered, same_number) {
                (true, true) => Judged::One,
                (true, false) => Judged::Two,
                (false, _) => Judged::AskByHolding,
            }
        }
        (Cloud(_) | Foreign(_), Cloud(_) | Foreign(_)) => Judged::MayBeOne,
        // A pool of disks shows a file that one of its disks has too. A cloned
        // disk has its original's numbers and times.
        (Disk(_), Disk(_) | Foreign(_)) | (Foreign(_), Disk(_)) => match changed_apart {
            true => Judged::Two,
            false => Judged::AskFoldersFirst { must_tell: false },
        },
        // No file is made in someone's cloud for this.
        (Disk(_), Cloud(_)) | (Cloud(_), Disk(_)) => match changed_apart {
            true => Judged::Two,
            false => Judged::AskByHolding,
        },
        _ if same_number => Judged::One,
        (Unguarded, _) | (_, Unguarded) => Judged::MayBeOne,
        // It can be the same NAS by another protocol, which knows no holds.
        (Foreign(_), Share) | (Share, Foreign(_)) => Judged::MayBeOne,
        // A server can show one folder as two, each with holds of its own.
        (Share, Share) => match changed_apart {
            true => Judged::AskByHolding,
            false => Judged::AskFoldersFirst { must_tell: true },
        },
        // One file here means that this PC is the server, and then its hold on
        // the local one counts.
        (Share, Disk(_) | Cloud(_)) | (Disk(_) | Cloud(_), Share) => Judged::AskByHolding,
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
    use super::file_in_use::retry_while_in_use;
    use std::fs::{File, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt;

    // A virus scan may hold it for a moment.
    let hold = || retry_while_in_use(|| OpenOptions::new().read(true).share_mode(0).open(a));
    opens_while_held(hold, || File::open(b).map(drop))
}

/// Whether `open` works while what `hold` gives is there.
#[cfg(windows)]
fn opens_while_held<H>(
    hold: impl Fn() -> io::Result<H>,
    mut open: impl FnMut() -> io::Result<()>,
) -> Result<bool, Doubt> {
    use super::file_in_use::is_in_use;
    let doubt = |e: io::Error| match is_in_use(&e) {
        true => Doubt::InUse(e),
        false => Doubt::Unreadable(e),
    };
    // Refused twice, and free in between: another program's hold on the file
    // for a moment looks like the first refusal alone.
    for _ in 0..2 {
        let alone = hold().map_err(doubt)?;
        let beside = open();
        drop(alone);
        match beside {
            Ok(()) => return Ok(true),
            Err(e) if is_in_use(&e) => open().map_err(doubt)?,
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
    use crate::sys::streaming_drive::{DriveKind, StreamingDrives};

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
    unsafe fn ask<T: Default>(file: &File, class: i32) -> io::Result<T> {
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
        match answered {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(info),
        }
    }

    pub fn changed_at(path: &Path) -> io::Result<Option<i64>> {
        let file = open_to_ask(path)?;
        // SAFETY: `BasicInfo` is `FileBasicInfo`'s structure.
        let info: BasicInfo = unsafe { ask(&file, BASIC_INFO) }?;
        Ok((info.changed != 0).then_some(info.changed))
    }

    pub fn place_of(path: &Path) -> io::Result<Place> {
        static CLOUD: OnceLock<StreamingDrives> = OnceLock::new();
        place_among(path, CLOUD.get_or_init(StreamingDrives::installed))
    }

    pub(super) fn place_among(path: &Path, cloud: &StreamingDrives) -> io::Result<Place> {
        let file = open_to_ask(path)?;
        // Some drives of other programs can't resolve a path of theirs.
        let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        // SAFETY: `RemoteProtocol` is `FileRemoteProtocolInfo`'s structure. A
        // local file doesn't answer.
        let remote = unsafe { ask::<RemoteProtocol>(&file, REMOTE_PROTOCOL_INFO) };
        if remote.is_ok() || is_network_path(&real) {
            return Ok(network_place(remote.ok().map(|r| r.protocol)));
        }
        let volume = crate::sys::disk::volume_key(&real).unwrap_or_default();
        // Another program's drive can have a letter and no volume name.
        let has_volume_name = volume.starts_with(r"\\?\volume{");
        Ok(match cloud.kind_of(real.parent().unwrap_or(&real)) {
            Some(DriveKind::GoogleDrive) => Place::Cloud(volume),
            Some(DriveKind::Disk) if has_volume_name => Place::Disk(volume),
            Some(DriveKind::Disk | DriveKind::OtherProgram) | None => Place::Foreign(volume),
        })
    }

    /// A network folder by the protocol it answers with. One that gives no
    /// answer is another program's (SSHFS), whose files know no holds.
    pub(super) fn network_place(protocol: Option<u32>) -> Place {
        match protocol {
            Some(WNNC_NET_SMB) => Place::Share,
            Some(_) | None => Place::Unguarded,
        }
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

    pub fn changed_at(_: &Path) -> io::Result<Option<i64>> {
        Ok(None)
    }
}

#[cfg(test)]
#[path = "two_files_tests.rs"]
mod tests;
