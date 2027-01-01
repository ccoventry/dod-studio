//! Errors of the demo bar layout (`demo_bar_res.rs`): the loading controls
//! Studio adds to the game's `DemoPlayerDialog.res` in its own addon folder.

use std::fmt::Display;

/// Neither the game folder nor `valve` holds the layout to build from.
pub fn no_layout_file(file_name: &str, game_dir: impl Display, valve_dir: impl Display) -> String {
    format!("no {file_name} in {game_dir} or {valve_dir}")
}

/// A UTF-16 layout can't take the ASCII controls Studio splices in.
pub fn utf16_cannot_add(path: impl Display) -> String {
    format!("{path} is UTF-16 text, which this can't add to")
}

/// [`utf16_cannot_add`] for the user's own edit, which is not touched.
pub fn utf16_left_as_it_is(path: impl Display) -> String {
    format!("{path} is UTF-16 text, which this can't add to; it was left as it is")
}

/// The file has no dialog block to add the controls to.
pub fn holds_no_layout(path: impl Display) -> String {
    format!("{path} holds no layout to add to")
}
