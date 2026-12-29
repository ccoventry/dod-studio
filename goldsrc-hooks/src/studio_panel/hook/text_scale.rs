//! How much bigger GameUI draws its text than the layout files are made for.
//!
//! The 25th Anniversary engine grows it with the screen: by the screen's
//! height over a base, `ProportionalBaseHeightHD` in the game's
//! `TrackerScheme.res`, 720 lines as shipped (#985). Studio's setting for the
//! menus' size, or the player's own scheme, gives another base, so it is read
//! from the engine's surface, which keeps the one it goes by.

use super::*;

/// `BaseUISurface::GetProportionalBaseHD`, the 25th Anniversary `hw.dll`'s
/// only: its vftable slot and its address, by which that build is known here,
/// and the height it hands out (`tools/verify_window_layout.py`).
const SURFACE_SLOT_GET_BASE_HD: usize = 104;
const GET_BASE_HD: usize = 0x22_ded0;
const SURFACE_BASE_TALL_HD: usize = 0xa0;

/// The text's size next to what the layouts are drawn for, as a fraction.
pub(super) unsafe fn text_scale(vgui: &Vgui) -> (i32, i32) {
    unsafe {
        let Ok((_, build)) = gameui() else {
            return (1, 1);
        };
        if !build.font_scales_with_screen {
            return (1, 1);
        }
        let screen_tall = review_form::root(vgui).map_or(0, |root| vgui.rect(root).3);
        crate::studio_panel::text_scale::layout_scale(screen_tall, base_tall(vgui))
    }
}

/// The base height the engine goes by, `None` on a `hw.dll` that isn't the
/// one this was read from.
unsafe fn base_tall(vgui: &Vgui) -> Option<i32> {
    let hw = module(c"hw.dll")?;
    // Safety: the surface is a static object of hw.dll. Its slot holds that
    // function on one build only, whose object has the field.
    unsafe {
        let vftable = *(vgui.surface as *const *const usize);
        (*vftable.add(SURFACE_SLOT_GET_BASE_HD) == hw + GET_BASE_HD)
            .then(|| *((vgui.surface as usize + SURFACE_BASE_TALL_HD) as *const i32))
    }
}
