// messages/mouse.rs
// What the activity log says of the mouse a closed game left behind
// (`sys::cursor_clip`, `sys::mouse_acceleration`).

use std::fmt::Display;

pub const RELEASED_LOG: &str =
    "[capture] Released the mouse the closed game had confined to its window.";

pub const ACCELERATION_PUT_BACK_LOG: &str = "[capture] Put Windows' mouse acceleration back to your setting: the closed game had left its own.";

pub fn acceleration_not_put_back(error: impl Display) -> String {
    format!(
        "[capture] The closed game left its own mouse acceleration on, and Windows didn't let \
         Studio put yours back ({error}). Signing out of Windows and in again does."
    )
}
