//! Why Rename Demos' Undo leaves a demo as it is (`demo_rename_logged.rs`).

/// An Undo whose demo's folder isn't there now, such as on a stick not
/// plugged in.
pub const FOLDER_GONE: &str = "its folder isn't there now; if it is on a drive that isn't connected, connect it and Undo again";

/// An Undo that found another drive under the letter of the demo's own.
pub const OTHER_DRIVE: &str =
    "another drive has that letter now; connect the one the demo is on and Undo again";

/// An Undo that found another demo under the name it gave.
pub const OTHER_DEMO: &str =
    "another demo has that name now (its size is different), so it was left alone";
