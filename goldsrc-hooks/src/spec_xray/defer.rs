//! X-ray behind brush entities (#1603): a player who glows is drawn after
//! every other solid entity, not where the engine's list puts him.
//!
//! The engine draws the solid entities in one pass over its visible list
//! (`R_DrawEntitiesOnList`, PRE `hw+0x44860`, inlined at POST `hw+0x244354`),
//! brush entities and players mixed in list order. The glow only lands where
//! something already drawn hides the player (`GL_GREATER`), so a crate, door
//! or `func_wall` later in the list was not there yet and hid him without a
//! glow. Right after that pass, with fog turned off for it, the engine calls
//! the client's `HUD_DrawNormalTriangles` (PRE call at `hw+0x463cc`, POST
//! `hw+0x244590`), before the transparent entities and the view model.
//!
//! So during the solid pass [`defer`] takes each player who will glow off the
//! list and keeps his draw call; [`flush`], at the start of
//! `HUD_DrawNormalTriangles`, makes the same calls with fog as it was in the
//! pass. The glow is still drawn just before the player himself (his own body
//! never hides his other limbs, and `2`'s outline is unchanged), but now with
//! every solid entity already in the depth buffer.
//!
//! The renderer reads the player from the engine's `currententity`, which the
//! entity pass sets before each draw. Its address comes from the engine's own
//! `GetCurrentEntity` (studio API slot 0), which is `mov eax, [currententity];
//! ret` on both builds (PRE `hw+0x87d60`, POST `hw+0x1f3840`): read from its
//! bytes at run time, so no per-build table, and nothing is deferred when they
//! are anything else (another build, or someone else's hook there): x-ray then
//! draws as it did before, behind world walls and earlier entities only.
//! Only that data global is written, put back after the flush; no code.
//! `tools/verify_xray_draw_order.py` checks these facts on both builds.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, AtomicUsize, Ordering};

use crate::engine::{ClEntityS, EngineStudioApiPartial};

use super::DrawPlayerFn;

/// GoldSrc's player slots: no frame draws more players than this.
const MAX_DEFERRED: usize = 32;
/// `kRenderNormal`: drawn in the solid pass. Any other mode is drawn later,
/// with the transparent entities, after every solid one.
const RENDER_NORMAL: i32 = 0;

/// The players held back this pass: the entity, the `entity_state_t` the
/// engine passed, and the flags, in the order the engine drew them.
static ENTITIES: [AtomicPtr<ClEntityS>; MAX_DEFERRED] =
    [const { AtomicPtr::new(std::ptr::null_mut()) }; MAX_DEFERRED];
static STATES: [AtomicPtr<c_void>; MAX_DEFERRED] =
    [const { AtomicPtr::new(std::ptr::null_mut()) }; MAX_DEFERRED];
static FLAGS: [AtomicI32; MAX_DEFERRED] = [const { AtomicI32::new(0) }; MAX_DEFERRED];
static COUNT: AtomicUsize = AtomicUsize::new(0);
/// The `StudioDrawPlayer` the deferred calls go back through (the renderer
/// interface's slot, so every wrapper on it runs as it would have).
static DRAW: AtomicUsize = AtomicUsize::new(0);
/// Whether fog was on during the solid pass (the engine turns it off for
/// `HUD_DrawNormalTriangles`).
static FOG: AtomicBool = AtomicBool::new(false);
/// Set while [`flush`] draws, so those calls draw instead of deferring.
static FLUSHING: AtomicBool = AtomicBool::new(false);
/// Whether `HUD_DrawNormalTriangles` is hooked: without the flush a deferred
/// player would never be drawn.
static FLUSH_HOOKED: AtomicBool = AtomicBool::new(false);
/// `currententity`'s address: 0 not looked up yet, 1 not found.
static CURRENT_ENTITY: AtomicUsize = AtomicUsize::new(0);
const NOT_FOUND: usize = 1;
/// Players drawn after the solid entities so far, for `ds_debug_status`.
static DEFERRED: AtomicU32 = AtomicU32::new(0);

/// Called once `HUD_DrawNormalTriangles` is hooked: deferring may start.
pub fn flush_hooked() {
    FLUSH_HOOKED.store(true, Ordering::Release);
}

/// The global a `mov eax, [imm32]; ret` getter reads, or `None` for any
/// other code.
fn getter_global(code: [u8; 6]) -> Option<usize> {
    if code[0] != 0xa1 || code[5] != 0xc3 {
        return None;
    }
    let address = u32::from_le_bytes([code[1], code[2], code[3], code[4]]) as usize;
    (address > NOT_FOUND).then_some(address)
}

/// `currententity`'s address, read once from `GetCurrentEntity`'s code.
fn current_entity_global(studio: &EngineStudioApiPartial) -> Option<*mut *mut ClEntityS> {
    let known = CURRENT_ENTITY.load(Ordering::Relaxed);
    if known == NOT_FOUND {
        return None;
    }
    if known != 0 {
        return Some(known as *mut *mut ClEntityS);
    }
    let getter = studio.slots_before_view_info()[0] as *const [u8; 6];
    // Safety: the engine's (or a hook's) function in the studio API; its first
    // six bytes are readable code.
    let found = (!getter.is_null())
        .then(|| unsafe { getter.read_unaligned() })
        .and_then(getter_global);
    CURRENT_ENTITY.store(found.unwrap_or(NOT_FOUND), Ordering::Relaxed);
    let note = match found {
        Some(address) => format!(
            "x-ray: currententity at {address:#x}; glowing players draw after the solid entities"
        ),
        None => "x-ray: GetCurrentEntity is not the engine's getter; players behind brush \
                 entities won't glow"
            .to_string(),
    };
    unsafe { crate::debug::report(&note) };
    found.map(|address| address as *mut *mut ClEntityS)
}

/// Whether the player the renderer is about to draw is held back for
/// [`flush`]: `true` when the caller must not draw him now. `draw` is the
/// caller itself, which [`flush`] calls with the same arguments.
///
/// Safety: on the engine's thread, inside the renderer's `StudioDrawPlayer`,
/// with its arguments.
pub unsafe fn defer(draw: DrawPlayerFn, flags: i32, pplayer: *mut c_void) -> bool {
    if FLUSHING.load(Ordering::Relaxed)
        || !FLUSH_HOOKED.load(Ordering::Acquire)
        || pplayer.is_null()
    {
        return false;
    }
    let Some((ent, studio)) = (unsafe { super::will_glow(flags) }) else {
        return false;
    };
    // Safety: the entity being drawn, valid for this call.
    if unsafe { (*ent).curstate.rendermode } != RENDER_NORMAL {
        return false;
    }
    let Some(global) = current_entity_global(studio) else {
        return false;
    };
    // Safety: the engine's `currententity`; it must be the entity being drawn,
    // or the address is not what it seemed.
    if unsafe { global.read_volatile() } != ent {
        return false;
    }
    let slot = COUNT.load(Ordering::Relaxed);
    if slot >= MAX_DEFERRED {
        return false;
    }
    if slot == 0 {
        // Safety: on the engine's thread, with its GL context current.
        FOG.store(unsafe { super::gl::fog_enabled() }, Ordering::Relaxed);
    }
    ENTITIES[slot].store(ent, Ordering::Relaxed);
    STATES[slot].store(pplayer, Ordering::Relaxed);
    FLAGS[slot].store(flags, Ordering::Relaxed);
    DRAW.store(draw as usize, Ordering::Relaxed);
    COUNT.store(slot + 1, Ordering::Relaxed);
    true
}

/// Draws the players [`defer`] held back this pass, each with the engine's
/// `currententity` set to him, then puts it back.
///
/// Safety: on the engine's thread, from `HUD_DrawNormalTriangles`, with its
/// GL context current.
pub unsafe fn flush() {
    let count = COUNT.swap(0, Ordering::Relaxed).min(MAX_DEFERRED);
    let draw = DRAW.load(Ordering::Relaxed);
    let global = CURRENT_ENTITY.load(Ordering::Relaxed);
    if count == 0 || draw == 0 || global <= NOT_FOUND {
        return;
    }
    // Safety: `draw` is the `StudioDrawPlayer` wrapper `defer` was given.
    let draw: DrawPlayerFn = unsafe { std::mem::transmute(draw) };
    let global = global as *mut *mut ClEntityS;
    FLUSHING.store(true, Ordering::Relaxed);
    // Safety: the engine's `currententity`, checked in `defer`.
    let saved = unsafe { global.read_volatile() };
    let fog = FOG.load(Ordering::Relaxed);
    // Safety: on the engine's thread, with its GL context current; each
    // entity and state is the engine's for this frame, as it passed them.
    unsafe {
        super::gl::with_fog(fog, || {
            for i in 0..count {
                global.write_volatile(ENTITIES[i].load(Ordering::Relaxed));
                draw(
                    FLAGS[i].load(Ordering::Relaxed),
                    STATES[i].load(Ordering::Relaxed),
                );
            }
        });
        global.write_volatile(saved);
    }
    FLUSHING.store(false, Ordering::Relaxed);
    DEFERRED.fetch_add(count as u32, Ordering::Relaxed);
}

/// Forgets anything held back from a view whose `HUD_DrawNormalTriangles`
/// never came (the engine always calls it, so this should drop nothing).
/// Called as the next view is set up, before its entity pass.
pub fn forget() {
    COUNT.store(0, Ordering::Relaxed);
}

/// For `ds_debug_status`.
pub fn status() -> String {
    match CURRENT_ENTITY.load(Ordering::Relaxed) {
        NOT_FOUND => "not after brush entities (GetCurrentEntity not recognised)".to_string(),
        _ if !FLUSH_HOOKED.load(Ordering::Acquire) => {
            "not after brush entities (HUD_DrawNormalTriangles not hooked)".to_string()
        }
        _ => format!(
            "{} drawn after the solid entities",
            DEFERRED.load(Ordering::Relaxed)
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_global_comes_from_a_mov_eax_ret_getter_only() {
        // PRE hw+0x87d60: mov eax, [0x2bc98fc]; ret.
        assert_eq!(
            getter_global([0xa1, 0xfc, 0x98, 0xbc, 0x02, 0xc3]),
            Some(0x02bc_98fc)
        );
        // A jump someone hooked in, a different instruction, no ret.
        assert_eq!(getter_global([0xe9, 0xfc, 0x98, 0xbc, 0x02, 0xc3]), None);
        assert_eq!(getter_global([0x8b, 0x05, 0x98, 0xbc, 0x02, 0xc3]), None);
        assert_eq!(getter_global([0xa1, 0xfc, 0x98, 0xbc, 0x02, 0x90]), None);
        assert_eq!(getter_global([0xa1, 0, 0, 0, 0, 0xc3]), None, "null");
    }
}
