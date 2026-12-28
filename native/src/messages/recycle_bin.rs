// messages/recycle_bin.rs
// Text of `sys/recycle_bin.rs`. Each reason a file or folder isn't in the
// Recycle Bin reads on after "Couldn't move <path> to the Recycle Bin: ".

use std::fmt::Display;

pub const NO_BIN: &str = "its drive has no Recycle Bin, so it would be deleted for good";

pub const BIN_TOO_SMALL: &str =
    "the Recycle Bin on its drive has no room for it, so it would be deleted for good";

pub const PATH_TOO_LONG: &str =
    "a path in it is too long for the Recycle Bin or can't be read, so it could be deleted for good";

/// Windows asked all the same, and the user kept it.
pub const SAID_NO: &str = "Windows asked whether to delete it for good, and the answer was No";

/// The thread that calls Windows ended without an answer.
pub const STOPPED: &str = "the Recycle Bin call stopped unexpectedly";

/// The activity log's line when nothing tells a delete for good from a move.
pub fn bin_not_listed(error: impl Display) -> String {
    format!(
        "[recycle bin] it can't be listed ({error}), so a delete for good that Windows asked about reads as moved there"
    )
}
