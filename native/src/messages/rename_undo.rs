//! Why Rename Demos leaves a demo as it is (`demo_rename_listed.rs`), or its
//! Undo does (`demo_rename_logged.rs`).

/// `record` or a copy put another demo under a listed one's name.
pub const CHANGED_SINCE_LISTED: &str =
    "the file changed since it was listed; click List Demos again";

/// An Undo whose demo's folder isn't there now, such as on a stick not
/// plugged in.
pub const FOLDER_GONE: &str = "its folder isn't there now (is its drive connected?)";

/// An Undo that found another drive under the letter of the demo's own.
pub const OTHER_DRIVE: &str = "another drive has that letter now, not the one the demo is on";

/// An Undo that found another demo under the name it gave.
pub const OTHER_DEMO: &str =
    "another demo has that name now (its size is different), so it was left alone";

/// An Undo whose demo's old name, `name`, a file has now.
pub fn name_taken(name: &str) -> String {
    format!("a file named {name} is there now; move it and click Undo Last Rename again")
}

/// The same once the Undo has given that rename up.
pub fn name_taken_given_up(name: &str) -> String {
    format!("a file named {name} is still there, so it keeps its new name")
}

/// An Undo whose demo's old name, `name`, another demo of the same batch has
/// until it goes back itself.
pub fn name_taken_by_batch(name: &str) -> String {
    format!(
        "another demo of this batch is named {name} until it goes back too; click Undo Last Rename again"
    )
}

/// The same once the Undo has given both up.
pub fn name_kept_by_batch(name: &str) -> String {
    format!("another demo of this batch keeps the name {name}, so it keeps its new name")
}
