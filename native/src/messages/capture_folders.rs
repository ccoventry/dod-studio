//! A batch's capture folders that can't be used (#2446): the activity-log
//! line for each one left out, and the error when none is left
//! (`patch/capture_folders.rs`). And the drives short of room for the batch
//! (`patch/builder/alloc.rs`, `capture_engine/preflight.rs`).

use std::fmt::Display;

/// A capture folder is left out of a batch that records to the others.
pub fn left_out(dir: impl Display, why: impl Display) -> String {
    format!("[capture] Capture folder {dir} can't be used, so this batch records without it: {why}")
}

/// No capture folder can be used, so the batch stops before it is planned.
/// `each` is one [`unusable`] per folder.
pub fn none_usable(each: &[String]) -> String {
    format!(
        "None of the Capture Output folders can be used. {}. Fix one of them, or change the list in Configuration → Destinations.",
        each.join("; ")
    )
}

/// One folder and why it can't be used, for [`none_usable`].
pub fn unusable(dir: impl Display, why: impl Display) -> String {
    format!("{dir}: {why}")
}

/// No drive has room for one of the batch's clips: `note` names what is kept
/// free on the Windows drive, if that counts.
pub fn no_room_for_a_clip(needed: impl Display, best: impl Display, note: impl Display) -> String {
    format!(
        "Not enough free space on any capture drive for this batch: a clip needs {needed} free on one drive, and the most any one has is {best}.{note}"
    )
}

/// A capture drive is nearly full before the game starts.
pub fn drive_nearly_full(drive: impl Display, required_gb: f64) -> String {
    format!(
        "{drive} has less than {required_gb:.1} GB free space. Free some space or pick another capture directory."
    )
}

/// hl.exe's drive has no room for the patched demos.
pub fn no_room_for_patched_demos(drive: impl Display, required_gb: f64) -> String {
    format!(
        "{drive} (hl.exe's own drive) has less than {required_gb:.1} GB free space for the patched demos."
    )
}

pub const NOT_A_FULL_PATH: &str = "it is not a full path";
pub const NOT_A_VALID_PATH: &str = "it is not a valid path";
pub const A_FILE: &str = "it is a file, or has one where a folder should be";
/// Nothing is found there. A folder not made yet on a connected network drive
/// reads the same.
pub const DRIVE_NOT_FOUND: &str = "its drive isn't connected, or is a network drive";
/// The folder is there on a drive Windows doesn't list among its disks.
pub const FREE_SPACE_UNKNOWN: &str =
    "how much space its drive has free can't be read (a network drive, for example)";

/// The drive is there and the folder can't be made on it.
pub fn not_made(err: impl Display) -> String {
    format!("the folder couldn't be made ({err})")
}

/// The folder is there and nothing can be made in it.
pub fn not_writable(err: impl Display) -> String {
    format!("nothing can be written there ({err})")
}
