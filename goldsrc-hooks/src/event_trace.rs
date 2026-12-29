//! A line through the world, asked of the engine through the client's event
//! API, the way DoD's own `client.dll` does it at `+0x4e45c`..`+0x4e4a6` (the
//! same file on both engine builds): a point-hull `EV_PlayerTrace`, which says
//! where the line stops and on which physent, and `EV_TraceTexture`, which
//! names the texture there. The functions are the engine's own, reached
//! through its table, so there is no `hw.dll` offset to keep per build.
//!
//! The physents are the ones the engine set up for the frame, which demo
//! playback does too: DoD's weather code makes the same calls every frame with
//! no prediction set-up first, and probes on both builds hit the world in a
//! POV demo and a brush entity (a box on lennon2) in an HLTV one (#1309).
//!
//! Engine thread only, like every call into the engine.

use std::ffi::{CStr, c_char, c_void};

use crate::engine;

/// `event_api_s` slots, by byte offset, each pinned by DoD's `client.dll`
/// (byte-identical on every install): `version` sits at 0, then one pointer
/// per function in `event_api.h`'s order. `+0x4e472` pushes 2 and calls
/// `+0x38`; `+0x4e48e` calls `+0x3c` with start, end, `PM_WORLD_ONLY`, -1
/// and the trace; `+0x4e4a6` calls `+0x4c` with the trace's `ent` and the
/// line, and compares the result with "sky". `+0x47cf` calls `+0x24` with a
/// trace's `ent` and reads a physent back.
const EV_GET_PHYSENT: usize = 0x24;
const EV_SET_TRACE_HULL: usize = 0x38;
const EV_PLAYER_TRACE: usize = 0x3c;
const EV_TRACE_TEXTURE: usize = 0x4c;

type GetPhysentFn = unsafe extern "C" fn(idx: i32) -> *const u8;
type SetTraceHullFn = unsafe extern "C" fn(hull: i32);
type PlayerTraceFn =
    unsafe extern "C" fn(start: *mut f32, end: *mut f32, flags: i32, ignore: i32, tr: *mut u8);
type TraceTextureFn =
    unsafe extern "C" fn(ground: i32, start: *mut f32, end: *mut f32) -> *const c_char;

/// The point hull, as the client numbers hulls for `EV_SetTraceHull`.
const POINT_HULL: i32 = 2;
/// `PM_STUDIO_IGNORE` (`pm_defs.h`): players and other studio models don't
/// stop the line.
const PM_STUDIO_IGNORE: i32 = 1;
/// `PM_GLASS_IGNORE`: nor does anything in a render mode but the normal one.
const PM_GLASS_IGNORE: i32 = 4;
/// `EV_PlayerTrace`'s `ignore` for "every physent counts".
const IGNORE_NONE: i32 = -1;
/// See [`around`]: less than the 16-unit grid that texture extents snap to.
const AROUND: f32 = 4.0;

/// `pmtrace_t`'s `fraction`, `endpos` and `ent` (`pm_defs.h`; `ent` at
/// `+0x30` is what `client.dll` reads at `+0x4e491`). The struct is 68 bytes;
/// the buffer is bigger, to spare a byte count that matters.
const TR_FRACTION: usize = 0x10;
const TR_ENDPOS: usize = 0x14;
const TR_ENT: usize = 0x30;
const TR_SIZE: usize = 128;
/// `physent_t`'s `name[32]` (the model's name, `*12` for a brush entity) and
/// `info` (its entity index).
const PE_NAME_LEN: usize = 32;
const PE_INFO: usize = 0x50;

/// Where a line stopped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    /// How much of the line was clear, 0..1 (0 when it starts in something
    /// solid).
    pub fraction: f32,
    pub point: [f32; 3],
    /// The physent it stopped on; 0 is the world.
    pub physent: i32,
}

/// What a [`line`] goes past.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Past {
    /// Players and other studio models, which it always goes past.
    Models,
    /// And this physent.
    Physent(i32),
    /// And every brush entity drawn in a render mode but the normal one.
    RenderModes,
}

impl Past {
    /// `EV_PlayerTrace`'s flags and `ignore`.
    fn arguments(self) -> (i32, i32) {
        match self {
            Past::Models => (PM_STUDIO_IGNORE, IGNORE_NONE),
            Past::Physent(physent) => (PM_STUDIO_IGNORE, physent),
            Past::RenderModes => (PM_STUDIO_IGNORE | PM_GLASS_IGNORE, IGNORE_NONE),
        }
    }
}

/// One `event_api_s` slot as a function, or `None` while it is null.
///
/// # Safety
///
/// `api` is the engine's live `event_api_s`, and `F` the slot's signature.
unsafe fn slot<F: Copy>(api: *const u8, offset: usize) -> Option<F> {
    let raw = unsafe { (api.add(offset) as *const *const c_void).read() };
    // Safety: a non-null pointer in this slot is the function `F` describes.
    (!raw.is_null()).then(|| unsafe { std::mem::transmute_copy::<*const c_void, F>(&raw) })
}

/// The engine's live `event_api_s`, or `None` before the client has started.
fn api() -> Option<*const u8> {
    let api = engine::engfuncs()?.p_event_api as *const u8;
    (!api.is_null()).then_some(api)
}

/// The view being drawn, or the last one drawn between frames: its eye and
/// forward vector (the studio API's `r_origin` and `vpn`). In a POV demo that
/// is the recorded view, in an HLTV demo the spectated one. `None` before the
/// first frame.
pub fn drawn_view() -> Option<([f32; 3], [f32; 3])> {
    let studio = engine::engine_studio()?;
    let (mut origin, mut up, mut right, mut forward) = ([0f32; 3], [0f32; 3], [0f32; 3], [0f32; 3]);
    // Safety: the engine fills four vec3s from its render globals.
    unsafe {
        (studio.get_view_info)(
            origin.as_mut_ptr(),
            up.as_mut_ptr(),
            right.as_mut_ptr(),
            forward.as_mut_ptr(),
        )
    };
    let length = forward.iter().map(|c| c * c).sum::<f32>().sqrt();
    (length > 0.5).then_some((origin, forward))
}

/// Traces from `start` to `end`, going past what `past` says.
///
/// `Ok(None)` when nothing is in the way; `Err(NoEngine)` when the engine's
/// functions aren't there to ask.
pub fn line(start: [f32; 3], end: [f32; 3], past: Past) -> Result<Option<Stop>, NoEngine> {
    let api = api().ok_or(NoEngine)?;
    // Safety: the engine's live event API, slots pinned above.
    let (set_hull, player_trace) = unsafe {
        (
            slot::<SetTraceHullFn>(api, EV_SET_TRACE_HULL).ok_or(NoEngine)?,
            slot::<PlayerTraceFn>(api, EV_PLAYER_TRACE).ok_or(NoEngine)?,
        )
    };
    let (mut start, mut end) = (start, end);
    let (flags, ignore) = past.arguments();
    let mut tr = [0u8; TR_SIZE];
    // Safety: the client's own call sequence (see the module doc); `tr` is
    // bigger than a `pmtrace_t`.
    unsafe {
        set_hull(POINT_HULL);
        player_trace(
            start.as_mut_ptr(),
            end.as_mut_ptr(),
            flags,
            ignore,
            tr.as_mut_ptr(),
        );
    }
    Ok(read_stop(&tr))
}

/// The engine's trace functions aren't there: the client hasn't started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoEngine;

/// What a filled-in `pmtrace_t` says, or `None` for a line with nothing in
/// its way.
fn read_stop(tr: &[u8; TR_SIZE]) -> Option<Stop> {
    let float = |at: usize| f32::from_le_bytes(tr[at..at + 4].try_into().unwrap_or_default());
    let fraction = float(TR_FRACTION);
    if !(0.0..1.0).contains(&fraction) {
        return None;
    }
    let ent = i32::from_le_bytes(tr[TR_ENT..TR_ENT + 4].try_into().unwrap_or_default());
    Some(Stop {
        fraction,
        point: [float(TR_ENDPOS), float(TR_ENDPOS + 4), float(TR_ENDPOS + 8)],
        physent: ent.max(0),
    })
}

/// The name of the texture a line in the direction `forward` stopped on, or
/// `None` when the engine names none there.
pub fn texture(stop: Stop, forward: [f32; 3]) -> Option<&'static CStr> {
    // Safety: the engine's live event API, the slot pinned above.
    let trace_texture = unsafe { slot::<TraceTextureFn>(api()?, EV_TRACE_TEXTURE) }?;
    let (mut near, mut far) = around(stop.point, forward);
    // Safety: the engine returns a loaded map's `texture_t` name, or null.
    unsafe {
        let raw = trace_texture(stop.physent, near.as_mut_ptr(), far.as_mut_ptr());
        (!raw.is_null()).then(|| CStr::from_ptr(raw))
    }
}

/// The short line through the hit point that `EV_TraceTexture` is given,
/// [`AROUND`] units each side along the view.
///
/// `EV_TraceTexture` doesn't take the surface the line stops on: it walks the
/// BSP and takes the first surface on a crossed node plane whose texture
/// extents (a rectangle in texture space, rounded out to 16 units) hold the
/// crossing. Given the whole line from the eye, a plane crossed in mid-air
/// can win: on lennon2, aiming down at the yellow step's riser
/// (`xconcrete_c54_y`) named the floor (`concretefloor03`) whose plane the
/// line crossed first, though the trace stopped on the riser (PRE, seen in
/// a probe). A line only a few units long crosses no other plane.
fn around(point: [f32; 3], forward: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let mut near = point;
    let mut far = point;
    for i in 0..3 {
        near[i] -= forward[i] * AROUND;
        far[i] += forward[i] * AROUND;
    }
    (near, far)
}

/// A physent's model name and entity index, or `None` when the engine has no
/// such physent.
pub fn physent(physent: i32) -> Option<(&'static [u8], i32)> {
    // Safety: the engine's live event API, the slot pinned above.
    let get_physent = unsafe { slot::<GetPhysentFn>(api()?, EV_GET_PHYSENT) }?;
    // Safety: an entry of the engine's physent array, or null; the array is
    // the engine's own for the session.
    unsafe {
        let pe = get_physent(physent);
        if pe.is_null() {
            return None;
        }
        let name = std::slice::from_raw_parts(pe, PE_NAME_LEN);
        let end = name.iter().position(|&b| b == 0).unwrap_or(PE_NAME_LEN);
        let info = (pe.add(PE_INFO) as *const i32).read_unaligned();
        Some((&name[..end], info))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trace(fraction: f32, ent: i32) -> [u8; TR_SIZE] {
        let mut tr = [0u8; TR_SIZE];
        tr[TR_FRACTION..TR_FRACTION + 4].copy_from_slice(&fraction.to_le_bytes());
        for (i, v) in [1.0f32, 2.0, 3.0].iter().enumerate() {
            tr[TR_ENDPOS + 4 * i..TR_ENDPOS + 4 * i + 4].copy_from_slice(&v.to_le_bytes());
        }
        tr[TR_ENT..TR_ENT + 4].copy_from_slice(&ent.to_le_bytes());
        tr
    }

    #[test]
    fn a_full_length_line_has_nothing_in_its_way() {
        assert_eq!(read_stop(&trace(1.0, -1)), None);
        assert_eq!(read_stop(&trace(f32::NAN, 0)), None);
    }

    #[test]
    fn a_stopped_line_says_where_and_on_what() {
        assert_eq!(
            read_stop(&trace(0.25, 7)),
            Some(Stop {
                fraction: 0.25,
                point: [1.0, 2.0, 3.0],
                physent: 7
            })
        );
    }

    /// `ent` is -1 only when nothing was hit; should a stop ever carry it,
    /// it counts as the world.
    #[test]
    fn a_line_that_starts_in_something_solid_stops_at_once() {
        for ent in [0, -1] {
            let stop = read_stop(&trace(0.0, ent)).unwrap();
            assert_eq!((stop.fraction, stop.physent), (0.0, 0));
        }
    }

    #[test]
    fn each_line_goes_past_what_it_is_told_to() {
        assert_eq!(Past::Models.arguments(), (1, -1));
        assert_eq!(Past::Physent(7).arguments(), (1, 7));
        assert_eq!(Past::RenderModes.arguments(), (5, -1));
    }

    #[test]
    fn the_texture_is_asked_for_a_few_units_either_side_of_the_hit() {
        let (near, far) = around([10.0, -1424.0, -166.0], [0.0, -1.0, 0.0]);
        assert_eq!(near, [10.0, -1420.0, -166.0]);
        assert_eq!(far, [10.0, -1428.0, -166.0]);
    }
}
