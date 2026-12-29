//! Skips a HUD sprite the game has already unloaded, which crashes the
//! engine (#2480).
//!
//! ## The bug
//!
//! DoD's `CHudDodIcons::Draw` draws the item a player carries (the TNT)
//! from a sprite number it keeps. A demo loading over another one empties the
//! engine's sprite list, and at least once after that the icon is still drawn
//! by its old number. `SPR_Set` finds an entry with no model and reads
//! `model + 0x184` anyway:
//!
//! ```text
//! CRASH: access violation (0xc0000005) at hw.dll+0x11938 -- reading 0x184
//! ```
//!
//! (pre-Anniversary; `hw.dll+0x19d0d1` on the 25th Anniversary build.) It is
//! the game's own: it does the same with neither HLAE nor this DLL in it. A
//! load with no such icon on screen doesn't crash, so the HUD's other sheets
//! seem to be back by then; the order is not measured.
//!
//! ## The fix
//!
//! `hud_sprites` already stands in front of client.dll's `SPR_Set` and its
//! three draws. For a number `SPR_Load` handed out it asks the engine's own
//! `GetSpritePointer` (`cl_enginefunc_t` slot 62), which gives the model, or
//! null when there is none. With none, `SPR_Set` is not called and the draws
//! up to the next `SPR_Set` are dropped, the way `ds_map_hide_asset` drops a
//! hidden sheet's. Every other sprite, and any number `SPR_Load` never handed
//! out, goes to the engine as before, so nothing else looks different. The
//! hook's own kill-feed draw (`hud_sprites::draw_holes_instead`) asks too.
//!
//! Not covered: `SPR_Height` and `SPR_Width`, which read a missing model the
//! same way, and `SPR_Frames`, which was not looked at. The icon's draw calls
//! none of them; whether another HUD part does after a load is not known.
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
/// `cdll_int.h`: four slots before `pfnWeaponAnim`, whose place is known from
/// a call in client.dll.
pub const ENGFUNCS_SLOT_GET_SPRITE_POINTER: usize = 62;

const _: () = assert!(
    std::mem::offset_of!(crate::engine::ClEngineFuncsPartial, pfn_weapon_anim)
        == (ENGFUNCS_SLOT_GET_SPRITE_POINTER + 4) * std::mem::size_of::<usize>(),
    "GetSpritePointer is not four slots before pfnWeaponAnim"
);

type GetSpritePointerFn = unsafe extern "C" fn(i32) -> *const c_void;

/// Off with `GOLDSRC_HOOKS_HUD_SPRITE_GUARD=0`.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// The engine's `GetSpritePointer`; null until [`install`].
static GET_SPRITE_POINTER: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

/// How many times a HUD draw picked (`SPR_Set`) an unloaded sprite.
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

/// Logs why the guard isn't in when `hud_sprites` could not put its hooks in.
pub fn report_not_installed(why: &str) {
    unsafe { crate::debug::report(&format!("hud_sprite_guard: not installed -- {why} (#2480)")) };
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

/// A stand-in engine for a test: `get` as its `GetSpritePointer`, taken out
/// again when dropped. One at a time, since the state is the process's.
#[cfg(test)]
pub(crate) struct TestEngine(
    #[allow(dead_code, reason = "held for its Drop")] std::sync::MutexGuard<'static, ()>,
);

#[cfg(test)]
impl TestEngine {
    pub(crate) fn new(get: *mut c_void) -> TestEngine {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let lock = lock_recover::lock_or_recover(&ONE);
        GET_SPRITE_POINTER.store(get, Ordering::Release);
        TestEngine(lock)
    }
}

#[cfg(test)]
impl Drop for TestEngine {
    fn drop(&mut self) {
        GET_SPRITE_POINTER.store(std::ptr::null_mut(), Ordering::Release);
        ENABLED.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn no_sprite(_: i32) -> *const c_void {
        std::ptr::null()
    }

    /// The engine's table with `no_sprite` in slot 62 and nothing else.
    fn table() -> [*mut c_void; 89] {
        let mut slots = [std::ptr::null_mut(); 89];
        slots[62] = no_sprite as *mut c_void;
        slots
    }

    #[test]
    fn install_takes_the_engines_sprite_lookup_from_its_slot() {
        let _engine = TestEngine::new(std::ptr::null_mut());
        assert!(!unloaded(1, "sprites/test.spr"), "nothing to ask yet");
        // Safety: a table as long as the engine's.
        unsafe { install(table().as_mut_ptr()) };
        assert!(unloaded(1, "sprites/test.spr"));
    }

    #[test]
    fn the_off_switch_keeps_the_guard_out() {
        let _engine = TestEngine::new(std::ptr::null_mut());
        ENABLED.store(false, Ordering::Relaxed);
        // Safety: as above.
        unsafe { install(table().as_mut_ptr()) };
        assert!(!unloaded(1, "sprites/test.spr"));
        assert_eq!(status_line(), None);
    }
}
