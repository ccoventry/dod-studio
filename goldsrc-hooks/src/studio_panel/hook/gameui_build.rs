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
            let build = BUILDS
                .iter()
                .find(|b| identity == Some((b.time_date_stamp, b.size_of_image)))
                .ok_or_else(unknown)?;
            // A cheap check that the table fits the image before the window
            // calls into it: one vftable it names carries its class's RTTI.
            // The 2017 build's entry was checked only offline.
            // Safety: a module the loader mapped; every read is bounded.
            if !unsafe { vftable_is(base, build.check_button_vftable, CHECK_BUTTON_RTTI) } {
                return Err(format!(
                    "GameUI.dll ({} build): +{:#x} is not CheckButton's vftable, so its table doesn't fit this file",
                    build.name, build.check_button_vftable
                ));
            }
            Ok((base, build))
        })
        .clone()
}

/// MSVC's type name for `vgui::CheckButton`.
const CHECK_BUTTON_RTTI: &[u8] = b".?AVCheckButton@vgui2@@\0";

/// Whether the vftable at `base + vftable` is `class`'s: the complete-object
/// locator just before it points at a type descriptor whose name (at +8) is
/// `class`.
///
/// # Safety
///
/// `base` is a mapped PE image.
unsafe fn vftable_is(base: usize, vftable: usize, class: &[u8]) -> bool {
    unsafe {
        let Some(size) = crate::pe::image_size(base as *mut u8) else {
            return false;
        };
        let read = |off: usize| {
            (off + 4 <= size).then(|| ((base + off) as *const u32).read_unaligned() as usize)
        };
        let Some(locator) = vftable.checked_sub(4).and_then(read) else {
            return false;
        };
        let Some(descriptor) = locator.checked_sub(base).and_then(|at| read(at + 12)) else {
            return false;
        };
        let Some(name) = descriptor.checked_sub(base).map(|at| at + 8) else {
            return false;
        };
        name + class.len() <= size
            && std::slice::from_raw_parts((base + name) as *const u8, class.len()) == class
    }
}

/// Why the window can't open for the rest of the session (GameUI.dll a
/// build it doesn't know), once [`gameui`] has checked it; None while it
/// can, or before then (`poll` checks it every 30th frame from the start).
pub(in super::super) fn lasting_reason() -> Option<String> {
    GAMEUI.get().and_then(|r| r.as_ref().err().cloned())
}
