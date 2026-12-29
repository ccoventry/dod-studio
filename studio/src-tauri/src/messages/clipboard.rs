// messages/clipboard.rs
// Errors of reading the clipboard for a text box's Paste (`clipboard_text.rs`,
// #1111). `text_box_menu.js` puts "Could not read the clipboard: " in front.

use std::fmt::Display;

/// Studio reads the clipboard through Win32 only.
#[cfg(not(windows))]
pub const CLIPBOARD_WINDOWS_ONLY: &str = "reading it is Windows-only";

#[cfg(windows)]
pub fn in_use_by_another_program(err: impl Display) -> String {
    format!("another program is using it ({err})")
}

#[cfg(windows)]
pub fn could_not_read_text(err: impl Display) -> String {
    format!("its text could not be read ({err})")
}
