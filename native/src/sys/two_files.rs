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
//! apart by a file made in one and then in the other (`sys/one_folder.rs`).
//! That instant alone proves nothing: Windows gives a copy its original's.

use std::fmt;
use std::io;
use std::path::Path;

use super::file_identity::{FileIdentity, is_same_file};
use super::one_folder::{Folders, KnownFolders};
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
/// A [`Doubt`] when that can't be told: treat it as no. `folders` keeps what
/// was asked about the folders, for the pairs after this one.
pub fn are_two_files(a: &Path, b: &Path, folders: &mut KnownFolders) -> Result<bool, Doubt> {
    let by_holding = || both_open_beside(a, b, opens_beside);
    match judge(&Side::of(a)?, &Side::of(b)?) {
        Judged::Two => Ok(true),
        Judged::One => Ok(false),
        Judged::MayBeOne => Err(Doubt::MayBeOne),
        Judged::AskByHolding => by_holding(),
        Judged::AskFoldersFirst { must_tell } => {
            match (is_one_in_one_folder(a, b, folders), must_tell) {
                (Some(true), _) => Ok(false),
                (None, true) => Err(Doubt::MayBeOne),
                (Some(false), _) | (None, false) => by_holding(),
            }
        }
    }
}

/// Whether `a` and `b` are one name in one folder, however each is reached.
/// `None` when their folders can't be told apart. Two names in one folder are
/// two files, or links to one: a hold tells.
fn is_one_in_one_folder(a: &Path, b: &Path, folders: &mut KnownFolders) -> Option<bool> {
    // Some drives of other programs can't resolve a path of theirs.
    let real = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let (a, b) = (real(a), real(b));
    let name = |path: &Path| Some(path.file_name()?.to_string_lossy().to_lowercase());
    match folders.compare(a.parent()?, b.parent()?) {
        Folders::One => Some(name(&a) == name(&b)),
        Folders::Apart => Some(false),
        Folders::CantTell => None,
    }
}

/// Whether `folder` is on a Windows network folder (SMB), links and mapped
/// letters followed. Not for one on another program's network (WebDAV, NFS, a
/// cloud), nor for one that doesn't say.
pub fn is_on_windows_share(folder: &Path) -> bool {
    matches!(system::network_place_of(folder), Some(Place::Share))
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
    /// Another program's drive. It can show what another place shows, and
    /// answers for a file whatever that program makes up.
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
        (Disk(one), Disk(other)) | (Cloud(one), Cloud(other)) if one == other => {
            match (numbered, same_number) {
                (true, true) => Judged::One,
                (true, false) => Judged::Two,
                (false, _) => Judged::AskByHolding,
            }
        }
        // A program can number one file by each path to it, make up its times
        // and keep a hold on the path alone.
        (Foreign(one), Foreign(other)) if one == other && same_number => Judged::One,
        (Cloud(_), Cloud(_)) => Judged::MayBeOne,
        // It can show that very place.
        (Foreign(_), _) | (_, Foreign(_)) => Judged::MayBeOne,
        // A copy can have its original's time, and FAT32 keeps none.
        (Disk(_), Disk(_)) => match changed_apart {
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
    use std::ffi::{OsStr, OsString, c_void};
    use std::fs::OpenOptions;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use std::sync::OnceLock;

    use super::Place;
    use crate::sys::streaming_drive::{DriveKind, StreamingDrives};

    /// Needed to open a folder.
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    /// Leaves a file that is only in the cloud there.
    const FILE_FLAG_OPEN_NO_RECALL: u32 = 0x0010_0000;
    /// `FileBasicInfo` and `FileRemoteProtocolInfo`.
    const BASIC_INFO: i32 = 0;
    const REMOTE_PROTOCOL_INFO: i32 = 13;
    /// Windows' own network folders (SMB), by the number `WNNC_NET_*` has in
    /// its high word.
    pub(super) const SMB: u16 = 0x0002;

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
    #[repr(C, align(8))]
    struct RemoteProtocol {
        version_and_size: u32,
        /// A `WNNC_NET_*`.
        protocol: u32,
        rest: [u32; 27],
    }

    /// `NETRESOURCEW`.
    #[repr(C)]
    struct NetResource {
        scope: u32,
        kind: u32,
        display: u32,
        usage: u32,
        local_name: *mut u16,
        remote_name: *mut u16,
        comment: *mut u16,
        provider: *mut u16,
    }

    /// `NETINFOSTRUCT`.
    #[repr(C)]
    #[derive(Default)]
    struct NetInfo {
        size: u32,
        version: u32,
        status: u32,
        characteristics: u32,
        handle: usize,
        net_type: u16,
        printers: u32,
        drives: u32,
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

    #[link(name = "mpr")]
    unsafe extern "system" {
        fn WNetGetResourceInformationW(
            resource: *const NetResource,
            buffer: *mut c_void,
            buffer_size: *mut u32,
            rest: *mut *mut u16,
        ) -> u32;
        fn WNetGetNetworkInformationW(provider: *const u16, info: *mut NetInfo) -> u32;
    }

    /// Fills in `info`, of `size` bytes, as Windows does for `class`.
    ///
    /// # Safety
    /// `info` is the structure Windows documents for `class`, and `size` is no
    /// more than it holds.
    unsafe fn ask(path: &Path, class: i32, info: *mut c_void, size: usize) -> io::Result<()> {
        // Opened to ask about, not to read.
        let file = OpenOptions::new()
            .access_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_NO_RECALL)
            .open(path)?;
        // SAFETY: `file` is open for the whole call; the rest is the caller's.
        match unsafe {
            GetFileInformationByHandleEx(file.as_raw_handle(), class, info, size as u32)
        } {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        }
    }

    pub fn changed_at(path: &Path) -> io::Result<Option<i64>> {
        let mut info = BasicInfo::default();
        // SAFETY: `BasicInfo` is this class's structure.
        unsafe {
            ask(
                path,
                BASIC_INFO,
                (&raw mut info).cast(),
                size_of::<BasicInfo>(),
            )
        }?;
        Ok((info.changed != 0).then_some(info.changed))
    }

    /// The type of the network that serves `path`, as the open file says.
    pub(super) fn network_of_file(path: &Path) -> io::Result<u16> {
        /// Windows' size of the structure; the alignment here adds 4 bytes.
        const SIZE: usize = 116;
        let mut info = RemoteProtocol {
            version_and_size: 0,
            protocol: 0,
            rest: [0; 27],
        };
        // SAFETY: `RemoteProtocol` is this class's structure.
        unsafe { ask(path, REMOTE_PROTOCOL_INFO, (&raw mut info).cast(), SIZE) }?;
        Ok((info.protocol >> 16) as u16)
    }

    pub fn place_of(path: &Path) -> io::Result<Place> {
        static CLOUD: OnceLock<StreamingDrives> = OnceLock::new();
        place_among(path, CLOUD.get_or_init(StreamingDrives::installed))
    }

    pub(super) fn place_among(path: &Path, cloud: &StreamingDrives) -> io::Result<Place> {
        std::fs::symlink_metadata(path)?;
        if let Some(place) = network_place_of(path) {
            return Ok(place);
        }
        let real = real_path(path);
        let volume = crate::sys::disk::volume_key(&real).unwrap_or_default();
        let kind = cloud.kind_of(real.parent().unwrap_or(&real));
        Ok(drive_place(kind, volume))
    }

    /// Some drives of other programs can't resolve a path of theirs.
    fn real_path(path: &Path) -> std::path::PathBuf {
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    }

    /// What a file or folder is on when that is a network folder.
    pub(super) fn network_place_of(path: &Path) -> Option<Place> {
        let share = share_of(&real_path(path))?;
        let by_file = network_of_file(path).ok();
        Some(network_place(by_file, || network_type(&share).ok()))
    }

    /// A drive of this PC by its kind; one that doesn't answer is no disk.
    pub(super) fn drive_place(kind: Option<DriveKind>, volume: String) -> Place {
        match kind {
            Some(DriveKind::Disk) => Place::Disk(volume),
            Some(DriveKind::GoogleDrive) => Place::Cloud(volume),
            Some(DriveKind::OtherProgram) | None => Place::Foreign(volume),
        }
    }

    /// A network folder by the type of network it is on: as its open file
    /// says, or else as its name does, since not every file answers (one on
    /// this PC's own share didn't, #2522). One of no known type is another
    /// program's, whose files may know no holds.
    pub(super) fn network_place(
        by_file: Option<u16>,
        by_name: impl FnOnce() -> Option<u16>,
    ) -> Place {
        match by_file.or_else(by_name) {
            Some(SMB) => Place::Share,
            Some(_) | None => Place::Unguarded,
        }
    }

    /// The share a network path is in, as `\\server\share`.
    pub(super) fn share_of(real: &Path) -> Option<OsString> {
        use std::path::{Component, Prefix};
        let Some(Component::Prefix(prefix)) = real.components().next() else {
            return None;
        };
        let (Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share)) = prefix.kind()
        else {
            return None;
        };
        let mut name = OsString::from(r"\\");
        name.push(server);
        name.push(r"\");
        name.push(share);
        Some(name)
    }

    /// The type of the network that `share` is on, going by its name.
    pub(super) fn network_type(share: &OsStr) -> io::Result<u16> {
        let failed = |code: u32| io::Error::from_raw_os_error(code as i32);
        let mut name: Vec<u16> = share.encode_wide().chain([0]).collect();
        let resource = NetResource {
            scope: 0,
            kind: 0,
            display: 0,
            usage: 0,
            local_name: std::ptr::null_mut(),
            remote_name: name.as_mut_ptr(),
            comment: std::ptr::null_mut(),
            provider: std::ptr::null_mut(),
        };
        // As u64s, for the answer's alignment; its texts lie behind it.
        let mut answer = vec![0u64; 2048];
        let mut size = (answer.len() * size_of::<u64>()) as u32;
        let mut rest = std::ptr::null_mut();
        // SAFETY: `resource` and the name it points to live for the call, and
        // `answer` is as large as `size` says.
        let code = unsafe {
            WNetGetResourceInformationW(&resource, answer.as_mut_ptr().cast(), &mut size, &mut rest)
        };
        if code != 0 {
            return Err(failed(code));
        }
        // SAFETY: the call filled in a `NETRESOURCEW` at the start.
        let provider = unsafe { (*answer.as_ptr().cast::<NetResource>()).provider };
        if provider.is_null() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let mut info = NetInfo {
            size: size_of::<NetInfo>() as u32,
            ..NetInfo::default()
        };
        // SAFETY: `provider` is a text in `answer`, and `info` has its size.
        match unsafe { WNetGetNetworkInformationW(provider, &mut info) } {
            0 => Ok(info.net_type),
            code => Err(failed(code)),
        }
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

    pub fn network_place_of(_: &Path) -> Option<Place> {
        None
    }

    pub fn changed_at(_: &Path) -> io::Result<Option<i64>> {
        Ok(None)
    }
}

#[cfg(test)]
#[path = "two_files_tests.rs"]
mod tests;
