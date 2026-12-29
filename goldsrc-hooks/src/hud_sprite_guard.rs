//! Skips a HUD sprite the game has already unloaded, which crashes the
//! engine (#2480).
//!
//! ## The bug
//!
//! DoD's `CHudDodIcons::Draw` draws the item a player carries (the TNT)
//! from a sprite number it keeps. A demo loading over another one empties the
//! engine's sprite list, and the HUD draws once more before it loads its
//! sheets again. `SPR_Set` then takes the old number, finds an entry with no
//! model and reads `model + 0x184` anyway:
//!
//! ```text
//! CRASH: access violation (0xc0000005) at hw.dll+0x11938 -- reading 0x184
//! ```
//!
//! (pre-Anniversary; `hw.dll+0x19d0d1` on the 25th Anniversary build.) It is
//! the game's own: it does the same with neither HLAE nor this DLL in it.
//!
//! ## The fix
//!
//! `hud_sprites` already stands in front of client.dll's `SPR_Set` and its
//! three draws. For a number `SPR_Load` handed out it asks the engine's own
//! `GetSpritePointer` (`cl_enginefunc_t` slot 62), which gives the model, or
//! null when there is none. With none, `SPR_Set` is not called and the draws
//! up to the next `SPR_Set` are dropped, the way `ds_map_hide_asset` drops a
//! hidden sheet's. Every other sprite, and any number `SPR_Load` never handed
//! out, goes to the engine as before, so nothing else looks different.
//!
//! No engine address is involved, so both builds use the same code.
//! `GOLDSRC_HOOKS_HUD_SPRITE_GUARD=0` turns it off for a session.

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the hooks are 32-bit only")
)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};

/// `GetSpritePointer`'s index in `cl_enginefunc_t`, counted in the SDK's
/// `cdll_int.h`; client.dll's particles call it
/// (`tools/verify_hud_sprite_slots.py`).
pub const ENGFUNCS_SLOT_GET_SPRITE_POINTER: usize = 62;

type GetSpritePointerFn = unsafe extern "C" fn(i32) -> *const c_void;

/// Off with `GOLDSRC_HOOKS_HUD_SPRITE_GUARD=0`.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// The engine's `GetSpritePointer`; null until [`install`].
static GET_SPRITE_POINTER: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

/// How many times a HUD draw picked an unloaded sprite.
static SKIPPED: AtomicU32 = AtomicU32::new(0);

/// The HUD load ([`crate::hud_sprites::hud_generation`]) the last log line
/// was for: one line per demo load, however many frames draw meanwhile.
static LOGGED_FOR: AtomicU32 = AtomicU32::new(u32::MAX);

/// Reads the engine's function from client.dll's `gEngfuncs` copy, once
/// `hud_sprites` has its hooks in that copy.
///
/// # Safety
///
/// `gengfuncs` is the live copy from [`crate::engine::client_gengfuncs`].
#[cfg(target_arch = "x86")]
pub unsafe fn install(gengfuncs: *mut *mut c_void) {
    if !ENABLED.load(Ordering::Relaxed) {
        unsafe { crate::debug::report("hud_sprite_guard: off (GOLDSRC_HOOKS_HUD_SPRITE_GUARD=0)") };
        return;
    }
    // Safety: a slot of the live copy, read only.
    let get = unsafe { *gengfuncs.add(ENGFUNCS_SLOT_GET_SPRITE_POINTER) };
    GET_SPRITE_POINTER.store(get, Ordering::Release);
    unsafe {
        crate::debug::report(if get.is_null() {
            "hud_sprite_guard: not installed -- the engine gave no GetSpritePointer; loading a demo while an objective icon shows can crash the game (#2480)"
        } else {
            "hud_sprite_guard: installed (a HUD sprite the game has unloaded is not drawn) (#2480)"
        })
    };
}

/// Whether the engine no longer has a model for `handle`, a number
/// `SPR_Load` handed out for the sheet `path`; counts and logs it. `false`
/// while the guard is off or not in.
pub fn unloaded(handle: i32, path: &str) -> bool {
    let get = GET_SPRITE_POINTER.load(Ordering::Acquire);
    if get.is_null() {
        return false;
    }
    // Safety: the engine's function, on its own thread from a HUD draw, with
    // a number the engine itself handed out.
    let model = unsafe {
        let get: GetSpritePointerFn = std::mem::transmute(get);
        get(handle)
    };
    if !model.is_null() {
        return false;
    }
    SKIPPED.fetch_add(1, Ordering::Relaxed);
    let load = crate::hud_sprites::hud_generation();
    if LOGGED_FOR.swap(load, Ordering::Relaxed) != load {
        unsafe {
            crate::debug::report(&format!(
                "hud_sprite_guard: skipped {path}, which the game had already unloaded and still wanted to draw (#2480)"
            ))
        };
    }
    true
}

/// The `ds_debug_status` line, or `None` when the guard isn't in.
pub fn status_line() -> Option<String> {
    if GET_SPRITE_POINTER.load(Ordering::Relaxed).is_null() {
        return None;
    }
    let skipped = SKIPPED.load(Ordering::Relaxed);
    Some(format!(
        "HUD sprite guard: {skipped} unloaded sprite{} skipped",
        if skipped == 1 { "" } else { "s" }
    ))
}

/// Puts `get` in as the engine's `GetSpritePointer`, for a test.
#[cfg(test)]
pub(crate) fn set_for_test(get: *mut c_void) {
    GET_SPRITE_POINTER.store(get, Ordering::Release);
}
