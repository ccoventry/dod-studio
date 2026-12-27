//! A batch's capture folders that can't be used (#2446): the activity-log
//! line for each one left out, and the error when none is left.
//! `patch/capture_folders.rs`.

use std::fmt::Display;

/// A capture folder is left out of a batch that records to the others.
pub fn left_out(dir: impl Display, why: impl Display) -> String {
    format!("[capture] Capture folder {dir} can't be used, so this batch records without it: {why}")
}

/// No capture folder can be used, so the batch stops before it is planned.
/// `each` is one [`unusable`] per folder.
pub fn none_usable(each: &[String]) -> String {
    format!(
        "None of the Capture Output folders can be used. {}. Connect the drive or change the list in Configuration → Destinations.",
        each.join("; ")
    )
}

/// One folder and why it can't be used, for [`none_usable`].
pub fn unusable(dir: impl Display, why: impl Display) -> String {
    format!("{dir}: {why}")
}

pub const NOT_A_FULL_PATH: &str = "it is not a full path";
pub const NOT_A_VALID_PATH: &str = "it is not a valid path";
pub const A_FILE: &str = "it is a file, not a folder";
/// The drive reads as gone. A network drive reads the same while it is
/// connected: no capture link can point at one.
pub const DRIVE_NOT_FOUND: &str = "its drive isn't connected, or is a network drive";

/// The drive is there and the folder can't be made on it.
pub fn not_made(err: impl Display) -> String {
    format!("the folder couldn't be made ({err})")
}
