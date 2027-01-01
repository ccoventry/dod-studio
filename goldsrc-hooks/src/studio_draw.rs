//! The engine's drawing of one part of a model (`StudioDrawPoints`), wrapped
//! for everything that draws a model another way or leaves it out: x-ray's
//! silhouettes (`spec_xray`) and the grenade camera (`spectator_grenade`).
//!
//! The client copies the engine's `engine_studio_api_t` and calls through the
//! copy, so [`install`] puts ours in three of its slots before that:
//! `StudioDrawPoints`, `StudioSetHeader`, which says whose part comes next,
//! and `StudioCheckBBox`, which says whether a model is in the view at all.
//! With neither feature in use, a model is drawn as the engine does.

use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

use crate::engine::{self, ClEntityS, EngineStudioApiPartial};

/// The three slots in `engine_studio_api_t` (`r_studioint.h`).
const SLOT_STUDIO_CHECK_BBOX: usize = 21;
const SLOT_STUDIO_DRAW_POINTS: usize = 25;
const SLOT_STUDIO_SET_HEADER: usize = 35;

/// `int StudioCheckBBox(void)`.
type CheckBboxFn = unsafe extern "C" fn() -> i32;
/// `void StudioDrawPoints(void)`.
type DrawPointsFn = unsafe extern "C" fn();
/// `void StudioSetHeader(void *header)`.
type SetHeaderFn = unsafe extern "C" fn(*mut c_void);
/// `cl_entity_t *GetCurrentEntity(void)`.
type CurrentEntityFn = unsafe extern "C" fn() -> *mut ClEntityS;

static REAL_CHECK_BBOX: AtomicUsize = AtomicUsize::new(0);
static REAL_DRAW_POINTS: AtomicUsize = AtomicUsize::new(0);
static REAL_SET_HEADER: AtomicUsize = AtomicUsize::new(0);
/// The model header the client last handed the engine ([`set_header`]): the
/// one the next `StudioDrawPoints` draws.
static HEADER: AtomicPtr<u8> = AtomicPtr::new(std::ptr::null_mut());

/// Whether [`install`] has put ours in.
pub fn installed() -> bool {
    REAL_DRAW_POINTS.load(Ordering::Acquire) != 0
}

/// Puts [`draw_points`] in `StudioDrawPoints`' slot of the engine's studio
/// API, [`set_header`] in `StudioSetHeader`'s and [`check_bbox`] in
/// `StudioCheckBBox`'s, before `HUD_GetStudioModelInterface` hands it to the
/// client (which copies it).
///
/// Safety: `pstudio` must be the engine's `engine_studio_api_t`.
pub unsafe fn install(pstudio: *mut EngineStudioApiPartial) {
    if pstudio.is_null() || installed() {
        return;
    }
    let ours = draw_points as *const () as usize;
    if unsafe { swap_slot(pstudio, SLOT_STUDIO_DRAW_POINTS, ours, &REAL_DRAW_POINTS) } {
        let ours = set_header as *const () as usize;
        unsafe { swap_slot(pstudio, SLOT_STUDIO_SET_HEADER, ours, &REAL_SET_HEADER) };
        let ours = check_bbox as *const () as usize;
        unsafe { swap_slot(pstudio, SLOT_STUDIO_CHECK_BBOX, ours, &REAL_CHECK_BBOX) };
    }
}

/// Puts `ours` in slot `index` of the studio API, the slot's function saved
/// in `real`. `false` (and `real` 0) when it could not.
///
/// Safety: as [`install`]; `ours` has the slot's signature.
unsafe fn swap_slot(
    pstudio: *mut EngineStudioApiPartial,
    index: usize,
    ours: usize,
    real: &AtomicUsize,
) -> bool {
    // Safety: the struct is a table of function pointers; all three slots are
    // inside it.
    let slot = unsafe { (pstudio as *mut *mut c_void).add(index) };
    if unsafe { *slot }.is_null() {
        return false;
    }
    match unsafe { crate::patch::swap_vftable_slot(slot as usize, ours, real) } {
        Ok(()) => true,
        Err(why) => {
            real.store(0, Ordering::Release);
            unsafe {
                crate::debug::report(&format!("studio_draw: slot {index} not installed: {why}"))
            };
            false
        }
    }
}

/// The entity the renderer is drawing, or null.
pub fn current_entity(studio: &EngineStudioApiPartial) -> *mut ClEntityS {
    let slot = studio.get_current_entity();
    if slot.is_null() {
        return std::ptr::null_mut();
    }
    // Safety: the engine's own accessor, called on its render thread.
    let current: CurrentEntityFn = unsafe { std::mem::transmute(slot) };
    unsafe { current() }
}

/// The engine's `StudioCheckBBox`, as the client calls it: whether the model
/// about to be drawn is in the view. Yes for one `spectator_grenade` needs
/// posed wherever it is.
unsafe extern "C" fn check_bbox() -> i32 {
    let real = REAL_CHECK_BBOX.load(Ordering::Acquire);
    if real == 0 {
        return 1;
    }
    // Safety: the engine's own function, which takes no arguments.
    let real: CheckBboxFn = unsafe { std::mem::transmute(real) };
    // Safety: on the engine's thread, inside the client's own call.
    let in_view = unsafe { real() };
    posed(in_view, || {
        crate::spectator_grenade::follows_a_hand()
            && engine::engine_studio().is_some_and(|studio| {
                // Safety: the entity being drawn, the engine's for this call.
                unsafe { crate::spectator_grenade::needs_posed(current_entity(studio)) }
            })
    })
}

/// What [`check_bbox`] answers: the engine's own answer, or yes for a model
/// out of the view that `needed` says has to be posed.
fn posed(in_view: i32, needed: impl FnOnce() -> bool) -> i32 {
    if in_view == 0 && needed() { 1 } else { in_view }
}

/// The engine's `StudioDrawPoints`, as the client calls it.
unsafe extern "C" fn draw_points() {
    let real = REAL_DRAW_POINTS.load(Ordering::Acquire);
    if real == 0 {
        return;
    }
    // Safety: the engine's own function, which takes no arguments.
    let real: DrawPointsFn = unsafe { std::mem::transmute(real) };
    let header = HEADER.load(Ordering::Relaxed);
    if crate::spectator_grenade::leaves_any_out()
        && let Some(studio) = engine::engine_studio()
        // Safety: the entity being drawn and its model's header, both the
        // engine's for this call.
        && unsafe { crate::spectator_grenade::leaves_out_part(current_entity(studio), header) }
    {
        return;
    }
    // Safety: on the engine's thread, inside the client's own call.
    unsafe { crate::spec_xray::draw_points(header, || real()) };
}

/// The engine's `StudioSetHeader`, as the client calls it: notes the header
/// for [`draw_points`].
unsafe extern "C" fn set_header(header: *mut c_void) {
    HEADER.store(header.cast(), Ordering::Relaxed);
    let real = REAL_SET_HEADER.load(Ordering::Acquire);
    if real != 0 {
        // Safety: the engine's own function, with the client's argument.
        let real: SetHeaderFn = unsafe { std::mem::transmute(real) };
        unsafe { real(header) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_out_of_the_view_is_posed_when_it_is_needed() {
        assert_eq!(posed(0, || true), 1);
        assert_eq!(posed(0, || false), 0);
        assert_eq!(posed(1, || unreachable!("in the view anyway")), 1);
    }
}
