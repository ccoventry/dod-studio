//! Whether a folder is on Google Drive for desktop's streaming drive (#1964),
//! where reading a file may download it.
//!
//! That drive looks like a local disk (a fixed FAT32 volume) and marks none of
//! its files as online only. Its label can't tell it: "Google Drive" with one
//! account signed in, but with several it starts with the account's address
//! and is cut to 32 characters, so a long address leaves nothing of "Google
//! Drive". Nor can the folders at its top: a backup of the drive has them too.
//!
//! Two signs that depend on neither, both asked of the open folder, so one
//! reached through a junction, `subst` or a mounted folder is judged by the
//! volume it is really on. Either is enough:
//! - Windows says one of Google Drive's file system drivers serves it.
//! - The volume calls itself FAT32 with the serial number 1983-1116, the same
//!   on every account's volume, where a formatted disk gets one of its own.
//!   This holds should a later version name its driver otherwise.
//!
//! Measured 2026-12-09 with Google Drive for desktop 134.0 (driver 3.2452) on
//! Windows 11 and three accounts signed in: both signs on all three volumes,
//! neither on NTFS and exFAT disks. Other versions were not at hand, so the
//! activity log says which sign decided (`messages/cloud.rs`).

use std::path::{Component, Path, Prefix};

use crate::messages::cloud;

/// The start of the driver's service name; the driver's version follows
/// (`googledrivefs32452`).
const DRIVER_PREFIX: &str = "googledrivefs";

/// Which volume a folder is on, as the volume tells it.
#[derive(Debug, Clone, PartialEq)]
struct VolumeIdentity {
    serial: u32,
    file_system: String,
}

impl VolumeIdentity {
    /// What every streaming volume reports. Both parts are needed: other
    /// programs' virtual drives share the serial number, a default of the
    /// library they are built on.
    fn of_streaming_volumes() -> Self {
        Self {
            serial: 0x1983_1116,
            file_system: "FAT32".into(),
        }
    }
}

/// Tells streaming folders from others by the drivers installed when it was
/// made.
pub struct StreamingDrives {
    /// Google Drive's driver services. An update can leave an older one.
    drivers: Vec<String>,
    identity: VolumeIdentity,
}

/// What Windows says of the volume a folder is on.
#[derive(Debug, Clone, PartialEq)]
pub struct VolumeSigns {
    /// The driver of Google Drive's that serves it.
    pub google_driver: Option<String>,
    /// It has the streaming volumes' serial number and file system.
    pub streaming_identity: bool,
}

/// What kind of drive a folder is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveKind {
    Disk,
    GoogleDrive,
    /// Another program's virtual drive, which can show anything: a NAS, a
    /// pool of disks.
    OtherProgram,
}

impl VolumeSigns {
    pub fn is_streaming(&self) -> bool {
        self.google_driver.is_some() || self.streaming_identity
    }
}

impl StreamingDrives {
    pub fn installed() -> Self {
        Self {
            drivers: win::driver_services()
                .into_iter()
                .filter(|name| is_google_drive_driver(name))
                .collect(),
            identity: VolumeIdentity::of_streaming_volumes(),
        }
    }

    /// Takes every local disk for a streaming drive: its own file system
    /// driver stands in for Google's.
    #[cfg(all(test, windows))]
    pub fn standing_in() -> Self {
        Self {
            drivers: ["Ntfs", "ReFS", "exfat", "fastfat"]
                .map(String::from)
                .to_vec(),
            identity: VolumeIdentity::of_streaming_volumes(),
        }
    }

    /// What says whether `folder` is on a streaming drive. Opens the folder,
    /// never a file. `None` when it can't be opened.
    pub fn signs(&self, folder: &Path) -> Option<VolumeSigns> {
        let folder = win::Folder::open(folder)?;
        Some(VolumeSigns {
            google_driver: self
                .drivers
                .iter()
                .find(|d| folder.is_served_by(d))
                .cloned(),
            streaming_identity: folder.volume_identity().as_ref() == Some(&self.identity),
        })
    }

    /// What kind of drive `folder` is on, going by who serves it. `None` when
    /// it can't be opened. A program built on another library than Google
    /// Drive's can still pass for a disk.
    pub fn kind_of(&self, folder: &Path) -> Option<DriveKind> {
        let signs = self.signs(folder)?;
        let volume = win::Folder::open(folder)?.volume_identity();
        Some(if signs.is_streaming() {
            DriveKind::GoogleDrive
        } else if volume.is_none_or(|v| v.serial == self.identity.serial) {
            DriveKind::OtherProgram
        } else {
            DriveKind::Disk
        })
    }

    /// A name for the drive `folder` is really on, for the activity log: its
    /// letter, also for a folder reached through a junction or `subst`. Never
    /// more of the path, and never the label: either can hold an account's
    /// address.
    pub fn drive_name(&self, folder: &Path) -> String {
        let letter = std::fs::canonicalize(folder)
            .ok()
            .and_then(|real| drive_letter(&real));
        let Some(letter) = letter else {
            return cloud::UNNAMED_DRIVE.into();
        };
        let top = format!("{letter}:{}", std::path::MAIN_SEPARATOR);
        if self
            .signs(Path::new(&top))
            .is_some_and(|signs| signs.is_streaming())
        {
            top
        } else {
            cloud::mounted_folder(&top)
        }
    }
}

/// The letter of the drive `path` starts with; none for a network share.
fn drive_letter(path: &Path) -> Option<char> {
    match path.components().next()? {
        Component::Prefix(prefix) => match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Some(letter.into()),
            _ => None,
        },
        _ => None,
    }
}

fn is_google_drive_driver(service: &str) -> bool {
    service
        .get(..DRIVER_PREFIX.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(DRIVER_PREFIX))
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::fs::{File, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;

    use super::VolumeIdentity;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetVolumeInformationByHandleW(
            file: *mut c_void,
            volume_name: *mut u16,
            volume_name_size: u32,
            serial_number: *mut u32,
            max_component_length: *mut u32,
            file_system_flags: *mut u32,
            file_system_name: *mut u16,
            file_system_name_size: u32,
        ) -> i32;
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryVolumeInformationFile(
            file: *mut c_void,
            io_status: *mut [usize; 2],
            information: *mut c_void,
            length: u32,
            class: i32,
        ) -> i32;
    }

    /// Lets a folder be opened.
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    /// `FileFsDriverPathInformation`: is this driver among those that serve
    /// the open file.
    const DRIVER_PATH_INFORMATION: i32 = 9;

    /// The names of the services registered on this PC, drivers included.
    pub fn driver_services() -> Vec<String> {
        winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
            .open_subkey(r"SYSTEM\CurrentControlSet\Services")
            .map(|services| services.enum_keys().flatten().collect())
            .unwrap_or_default()
    }

    /// A folder open for questions about its volume, not for reading.
    pub struct Folder(File);

    impl Folder {
        pub fn open(path: &Path) -> Option<Self> {
            OpenOptions::new()
                .access_mode(0)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(path)
                .ok()
                .map(Self)
        }

        /// Whether the file system driver with this service name serves the
        /// folder.
        pub fn is_served_by(&self, service: &str) -> bool {
            let name: Vec<u16> = format!(r"\FileSystem\{service}").encode_utf16().collect();
            let name_bytes = name.len() * 2;
            // FILE_FS_DRIVER_PATH_INFORMATION as u32s, for its alignment: the
            // answer (one byte), the name's length in bytes, the name.
            let mut query = vec![0u32, name_bytes as u32];
            query.extend(
                name.chunks(2)
                    .map(|c| u32::from(c[0]) | u32::from(c.get(1).copied().unwrap_or(0)) << 16),
            );
            let mut io_status = [0usize; 2];
            // SAFETY: the handle is open, and `query` and `io_status` are
            // valid for the sizes the call is given.
            let status = unsafe {
                NtQueryVolumeInformationFile(
                    self.0.as_raw_handle(),
                    &mut io_status,
                    query.as_mut_ptr().cast(),
                    (8 + name_bytes) as u32,
                    DRIVER_PATH_INFORMATION,
                )
            };
            status >= 0 && query[0] & 0xFF != 0
        }

        /// The volume's serial number and the name of its file system.
        pub fn volume_identity(&self) -> Option<VolumeIdentity> {
            let mut serial = 0u32;
            let mut file_system = [0u16; 64];
            // SAFETY: the handle is open, `serial` and `file_system` are valid
            // for their sizes, and the other outputs are optional.
            let ok = unsafe {
                GetVolumeInformationByHandleW(
                    self.0.as_raw_handle(),
                    std::ptr::null_mut(),
                    0,
                    &mut serial,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    file_system.as_mut_ptr(),
                    file_system.len() as u32,
                )
            };
            let end = file_system.iter().position(|&c| c == 0)?;
            (ok != 0).then(|| VolumeIdentity {
                serial,
                file_system: String::from_utf16_lossy(&file_system[..end]),
            })
        }
    }
}

#[cfg(not(windows))]
mod win {
    use std::path::Path;

    use super::VolumeIdentity;

    pub fn driver_services() -> Vec<String> {
        Vec::new()
    }

    pub struct Folder;

    impl Folder {
        pub fn open(_: &Path) -> Option<Self> {
            None
        }

        pub fn is_served_by(&self, _: &str) -> bool {
            false
        }

        pub fn volume_identity(&self) -> Option<VolumeIdentity> {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_drives_driver_is_known_in_any_version() {
        assert!(is_google_drive_driver("googledrivefs32452"));
        assert!(is_google_drive_driver("GoogleDriveFS40001"));
        for other in ["Ntfs", "exfat", "google", "", "gupdate", "mygoogledrivefs1"] {
            assert!(!is_google_drive_driver(other), "{other}");
        }
    }

    #[test]
    fn a_streaming_volume_has_both_the_serial_and_the_file_system() {
        let streaming = VolumeIdentity::of_streaming_volumes();
        let volume = |serial, file_system: &str| VolumeIdentity {
            serial,
            file_system: file_system.into(),
        };
        assert_eq!(volume(0x1983_1116, "FAT32"), streaming);
        // A FAT32 stick, and another program's virtual drive.
        assert_ne!(volume(0x321A_42D6, "FAT32"), streaming);
        assert_ne!(volume(0x1983_1116, "NTFS"), streaming);
    }

    #[test]
    fn either_sign_is_enough() {
        let signs = |driver: Option<&str>, streaming_identity| VolumeSigns {
            google_driver: driver.map(String::from),
            streaming_identity,
        };
        let driver = Some("googledrivefs32452");
        assert!(signs(driver, true).is_streaming());
        assert!(signs(driver, false).is_streaming());
        assert!(signs(None, true).is_streaming());
        assert!(!signs(None, false).is_streaming());
    }

    /// With no driver of Google's known, as after a version that names it
    /// otherwise. The scratch disk's own identity stands in.
    #[cfg(windows)]
    #[test]
    fn a_folder_is_streaming_by_its_volumes_identity_alone() {
        let dir = crate::test_support::Scratch::new("streaming_drive_identity");
        let own = win::Folder::open(dir.path())
            .unwrap()
            .volume_identity()
            .unwrap();
        let other = VolumeIdentity {
            serial: !own.serial,
            ..own.clone()
        };
        let is_streaming = |identity| {
            let drives = StreamingDrives {
                drivers: Vec::new(),
                identity,
            };
            drives.signs(dir.path()).unwrap().is_streaming()
        };
        assert!(is_streaming(own.clone()));
        assert!(!is_streaming(other.clone()));
        // The library's serial number with another file system: a drive of
        // another program.
        let kind = |identity| {
            let drives = StreamingDrives {
                drivers: Vec::new(),
                identity,
            };
            drives.kind_of(dir.path()).unwrap()
        };
        let same_library = VolumeIdentity {
            file_system: "FAT32".into(),
            ..own.clone()
        };
        assert_eq!(kind(own), DriveKind::GoogleDrive);
        assert_eq!(kind(same_library), DriveKind::OtherProgram);
        assert_eq!(kind(other), DriveKind::Disk);
    }

    #[cfg(windows)]
    #[test]
    fn a_drive_is_named_by_its_letter_and_nothing_else_of_the_path() {
        let dir = crate::test_support::Scratch::new("streaming_drive_name");
        let account = dir.join("someone@example.com");
        std::fs::create_dir_all(&account).unwrap();
        let letter = drive_letter(&account).unwrap();
        let top = format!(r"{letter}:\");
        assert_eq!(StreamingDrives::standing_in().drive_name(&account), top);
        // A streaming volume mounted in a folder of a local disk.
        assert_eq!(
            StreamingDrives::installed().drive_name(&account),
            cloud::mounted_folder(&top)
        );
        assert_eq!(
            StreamingDrives::standing_in().drive_name(&dir.join("not there")),
            cloud::UNNAMED_DRIVE
        );
        assert_eq!(drive_letter(Path::new(r"\\pc\share\x")), None);
        assert_eq!(drive_letter(Path::new(r"\\?\I:\My Drive")), Some('I'));
    }

    /// The question itself works: a folder on a disk is served by one of
    /// Windows' own drivers, and by no driver that isn't there.
    #[cfg(windows)]
    #[test]
    fn windows_names_the_driver_that_serves_a_folder() {
        let dir = crate::test_support::Scratch::new("streaming_drive_driver");
        let folder = win::Folder::open(dir.path()).unwrap();
        let disk = StreamingDrives::standing_in().drivers;
        let serving = disk.iter().filter(|d| folder.is_served_by(d));
        assert_eq!(serving.count(), 1);
        assert!(!folder.is_served_by("googledrivefs0"));
        assert!(!folder.is_served_by(""));
        assert!(!folder.volume_identity().unwrap().file_system.is_empty());
        assert!(
            win::driver_services()
                .iter()
                .any(|s| s.eq_ignore_ascii_case("Ntfs"))
        );
    }

    /// The driver alone makes a folder a streaming one: here the disk's own
    /// stands in for Google's. Without it the same folder is local,
    /// whatever folders of Google Drive's were copied into it.
    #[cfg(windows)]
    #[test]
    fn a_folder_is_streaming_by_its_driver_not_by_what_is_in_it() {
        let dir = crate::test_support::Scratch::new("streaming_drive_copy");
        for copied in ["My Drive", ".shortcut-targets-by-id"] {
            std::fs::create_dir_all(dir.join(copied)).unwrap();
        }
        let stand_in = StreamingDrives::standing_in();
        assert!(stand_in.signs(dir.path()).unwrap().is_streaming());
        assert_eq!(stand_in.signs(&dir.join("not there")), None);
        let installed = StreamingDrives::installed();
        for folder in [dir.path().to_path_buf(), dir.join("My Drive")] {
            assert!(!installed.signs(&folder).unwrap().is_streaming());
        }
    }

    /// Run by hand where Google Drive streams: `DOD_STREAMING_FOLDERS` and
    /// `DOD_LOCAL_FOLDERS` list folders, `;` between them. Opens the folders
    /// and no file, and prints no label (it holds an account's address).
    #[cfg(windows)]
    #[test]
    #[ignore = "needs Google Drive for desktop; set DOD_STREAMING_FOLDERS and DOD_LOCAL_FOLDERS"]
    fn real_streaming_drives_are_told_from_local_ones() {
        let folders = |var: &str| -> Vec<String> {
            let list = std::env::var(var).unwrap_or_else(|_| panic!("{var} is not set"));
            list.split(';').map(String::from).collect()
        };
        let drives = StreamingDrives::installed();
        let mut check = crate::sys::cloud_file::CloudCheck::new();
        let mut wrong = Vec::new();
        for (var, streaming) in [
            ("DOD_STREAMING_FOLDERS", true),
            ("DOD_LOCAL_FOLDERS", false),
        ] {
            for folder in folders(var) {
                let signs = drives.signs(Path::new(&folder));
                let in_cloud = check.is_online_only(&Path::new(&folder).join("no-such-file.dem"));
                println!("{folder}: in the cloud {in_cloud}, {signs:?}");
                let both_agree = signs.is_some_and(|s| {
                    s.google_driver.is_some() == streaming && s.streaming_identity == streaming
                });
                if in_cloud != streaming || !both_agree {
                    wrong.push(folder);
                }
            }
        }
        check
            .drives_met()
            .iter()
            .for_each(|d| println!("{}", cloud::streaming_drive_line(d, cloud::LEFT_UNREAD)));
        assert!(wrong.is_empty(), "wrong for {wrong:?}");
    }
}
