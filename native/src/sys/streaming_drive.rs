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
//! Measured 2026-12-09 with driver 3.2452 and three accounts signed in: both
//! signs on all three volumes, neither on NTFS and exFAT disks.

use std::path::Path;

/// The start of the driver's service name; the driver's version follows
/// (`googledrivefs32452`).
const DRIVER_PREFIX: &str = "googledrivefs";

/// The serial number and file system every streaming volume reports.
const STREAMING_SERIAL: u32 = 0x1983_1116;
const STREAMING_FILE_SYSTEM: &str = "FAT32";

/// Tells streaming folders from others by the drivers installed when it was
/// made.
pub struct StreamingDrives {
    /// Google Drive's driver services. An update can leave an older one.
    drivers: Vec<String>,
}

/// What Windows says of the volume a folder is on.
#[derive(Debug, PartialEq)]
struct VolumeSigns {
    google_driver: bool,
    streaming_identity: bool,
}

impl VolumeSigns {
    fn say_streaming(&self) -> bool {
        self.google_driver || self.streaming_identity
    }
}

impl StreamingDrives {
    pub fn installed() -> Self {
        Self {
            drivers: win::driver_services()
                .into_iter()
                .filter(|name| is_google_drive_driver(name))
                .collect(),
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
        }
    }

    /// Whether `folder` is on a streaming drive. Opens the folder, never a
    /// file. False when it can't be opened.
    pub fn hold(&self, folder: &Path) -> bool {
        self.signs(folder)
            .is_some_and(|signs| signs.say_streaming())
    }

    fn signs(&self, folder: &Path) -> Option<VolumeSigns> {
        let folder = win::Folder::open(folder)?;
        Some(VolumeSigns {
            google_driver: self.drivers.iter().any(|d| folder.is_served_by(d)),
            streaming_identity: folder
                .volume_identity()
                .is_some_and(|(serial, file_system)| is_streaming_identity(serial, &file_system)),
        })
    }
}

fn is_google_drive_driver(service: &str) -> bool {
    service
        .get(..DRIVER_PREFIX.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(DRIVER_PREFIX))
}

/// Both parts are needed: other programs' virtual drives share the serial
/// number, a default of the library they are built on.
fn is_streaming_identity(serial: u32, file_system: &str) -> bool {
    serial == STREAMING_SERIAL && file_system.eq_ignore_ascii_case(STREAMING_FILE_SYSTEM)
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::fs::{File, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;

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
        pub fn volume_identity(&self) -> Option<(u32, String)> {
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
            (ok != 0).then(|| (serial, String::from_utf16_lossy(&file_system[..end])))
        }
    }
}

#[cfg(not(windows))]
mod win {
    use std::path::Path;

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

        pub fn volume_identity(&self) -> Option<(u32, String)> {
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
        assert!(is_streaming_identity(0x1983_1116, "FAT32"));
        // A FAT32 stick, and another program's virtual drive.
        assert!(!is_streaming_identity(0x321A_42D6, "FAT32"));
        assert!(!is_streaming_identity(0x1983_1116, "NTFS"));
    }

    #[test]
    fn either_sign_is_enough() {
        for (google_driver, streaming_identity) in [(true, true), (true, false), (false, true)] {
            let signs = VolumeSigns {
                google_driver,
                streaming_identity,
            };
            assert!(signs.say_streaming(), "{signs:?}");
        }
        let local = VolumeSigns {
            google_driver: false,
            streaming_identity: false,
        };
        assert!(!local.say_streaming());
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
        let (_, file_system) = folder.volume_identity().unwrap();
        assert!(!file_system.is_empty());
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
        assert!(stand_in.hold(dir.path()));
        assert!(!stand_in.hold(&dir.join("not there")));
        assert!(!StreamingDrives::installed().hold(dir.path()));
        assert!(!StreamingDrives::installed().hold(&dir.join("My Drive")));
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
        let mut cloud = crate::sys::cloud_file::CloudCheck::new();
        let mut wrong = Vec::new();
        for (var, streaming) in [
            ("DOD_STREAMING_FOLDERS", true),
            ("DOD_LOCAL_FOLDERS", false),
        ] {
            for folder in folders(var) {
                let signs = drives.signs(Path::new(&folder));
                let in_cloud = cloud.is_online_only(&Path::new(&folder).join("no-such-file.dem"));
                println!("{folder}: in the cloud {in_cloud}, {signs:?}");
                let expected = VolumeSigns {
                    google_driver: streaming,
                    streaming_identity: streaming,
                };
                if in_cloud != streaming || signs != Some(expected) {
                    wrong.push(folder);
                }
            }
        }
        assert!(wrong.is_empty(), "wrong for {wrong:?}");
    }
}
