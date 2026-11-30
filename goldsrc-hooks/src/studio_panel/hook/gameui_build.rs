//! Which GameUI.dll build the window is running on, checked once: every
//! offset in [`BUILDS`] belongs to one build, and on any other the window
//! can't open (`unavailable`, #1567).

use super::*;

/// GameUI.dll's build, checked once it has loaded: the module never
/// reloads, and the console key, `ds_ui_panel` and every 30th frame ask.
static GAMEUI: std::sync::OnceLock<Result<(usize, &'static Build), String>> =
    std::sync::OnceLock::new();
/// A diagnostic: `=1` makes the window treat GameUI.dll as a build it was
/// not checked against, to test the fallback to the game's own console
/// and VCR bar (`unavailable`) on an install whose build it knows. Only
/// this window: the other GameUI modules still install.
const DEBUG_UNKNOWN_GAMEUI: &str = "GOLDSRC_HOOKS_DEBUG_PANEL_UNKNOWN_GAMEUI";

/// GameUI.dll's base and build, or why the window can't use it.
pub(in super::super) fn gameui() -> Result<(usize, &'static Build), String> {
    if let Some(checked) = GAMEUI.get() {
        return checked.clone();
    }
    let base = module(c"GameUI.dll").ok_or("GameUI.dll is not loaded yet")?;
    GAMEUI
        .get_or_init(|| {
            // Safety: a module handle the loader gave us.
            let identity = unsafe { crate::pe::image_identity(base as *mut u8) };
            let unknown = || crate::pe::unknown_build("GameUI.dll", identity);
            if crate::env_flag(DEBUG_UNKNOWN_GAMEUI, false) {
                return Err(format!(
                    "{} -- forced by {DEBUG_UNKNOWN_GAMEUI}=1",
                    unknown()
                ));
            }
            BUILDS
                .iter()
                .find(|b| identity == Some((b.time_date_stamp, b.size_of_image)))
                .map(|b| (base, b))
                .ok_or_else(unknown)
        })
        .clone()
}

/// Why the window can't open for the rest of the session (GameUI.dll a
/// build it doesn't know), once [`gameui`] has checked it; None while it
/// can, or before then (`poll` checks it every 30th frame from the start).
pub(in super::super) fn lasting_reason() -> Option<String> {
    GAMEUI.get().and_then(|r| r.as_ref().err().cloned())
}
