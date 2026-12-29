//! The activity log's line about a drive that counts as Google Drive's
//! streaming drive (`sys/streaming_drive.rs`). Drive letters only: a label or
//! a folder's name can hold an account's address.

use crate::sys::cloud_file::DriveMet;

/// A drive with no letter: a network share, or one Windows can't name.
pub const UNNAMED_DRIVE: &str = "A drive with no letter";

/// A volume mounted in a folder of the disk whose top folder is `top`.
pub fn mounted_folder(top: &str) -> String {
    format!("A folder on {top}")
}

/// What [`streaming_drive_line`] says of the files: a job that reads demos
/// passed them by.
pub const LEFT_UNREAD: &str = "left unread";
/// The game is about to play them from there (#1993).
pub const SLOW_IN_GAME: &str = "slow to load in the game";

/// One drive, what said it streams, and what its `files_are`.
pub fn streaming_drive_line(met: &DriveMet, files_are: &str) -> String {
    let yes_no = |yes| if yes { "yes" } else { "no" };
    let driver = match &met.signs.google_driver {
        Some(name) => format!("its driver {name}: yes"),
        None => "its driver: no".into(),
    };
    let disagree = if met.signs.google_driver.is_some() == met.signs.streaming_identity {
        ""
    } else {
        "; the two differ, so this version of Google Drive may have changed"
    };
    format!(
        "[cloud] {} counts as Google Drive's streaming drive ({driver}, volume FAT32 1983-1116: {}{disagree}); {} {files_are}",
        met.drive,
        yes_no(met.signs.streaming_identity),
        crate::utils::plural::counted(met.files, "file", "files"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::streaming_drive::VolumeSigns;

    #[test]
    fn the_line_says_which_sign_decided_and_when_they_differ() {
        let line = |driver: Option<&str>, streaming_identity| {
            let met = DriveMet {
                drive: "I:".into(),
                signs: VolumeSigns {
                    google_driver: driver.map(String::from),
                    streaming_identity,
                },
                files: 3,
            };
            streaming_drive_line(&met, LEFT_UNREAD)
        };
        assert_eq!(
            line(Some("googledrivefs32452"), true),
            "[cloud] I: counts as Google Drive's streaming drive (its driver googledrivefs32452: yes, volume FAT32 1983-1116: yes); 3 files left unread"
        );
        assert_eq!(
            line(None, true),
            "[cloud] I: counts as Google Drive's streaming drive (its driver: no, volume FAT32 1983-1116: yes; the two differ, so this version of Google Drive may have changed); 3 files left unread"
        );
        assert!(line(Some("googledrivefs40001"), false).contains("1983-1116: no; the two differ"));
    }
}
