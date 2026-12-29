//! Captures the engine's `cl_enginefuncs_s` table (`pEngfuncs`), the
//! `engine_studio_api_s` table (`pstudio`), a genuine per-frame callback, and
//! a per-entity suppress-or-forward hook for `hide_asset.rs`, by
//! intercepting how `hw.dll` resolves `client.dll`'s entry points in the
//! first place.
//!
//! ## Why this isn't the "obvious" export hook
//!
//! Two earlier designs failed, and understanding why is what makes this one
//! correct (see `docs/goldsrc_client_dll_internals.md` for the full
//! reverse-engineering write-up, and issue #204 for the investigation trail):
//!
//! 1. **Patching `client.dll`'s export table** for `Initialize` / `HUD_Frame`
//!    / `HUD_GetStudioModelInterface`. The patch was provably applied (the
//!    real Win32 `GetProcAddress` read our value back), yet nothing ever
//!    called through it. Root cause, confirmed by disassembling `hw.dll`:
//!    **the engine never asks for those names at all** on a "secured"
//!    `client.dll`. It calls `GetProcAddress(hClient, "F")` and, if that
//!    single export exists, calls it and stops -- if `F` is absent it
//!    `FreeLibrary`s and fails outright, with no per-name fallback on that
//!    path. DoD 1.3's `client.dll` does export `F`, so the classic names are
//!    dead weight in it. Xash3D's own GoldSrc-compatible loader calls this
//!    exact case "single callback export (secured client dlls)".
//!
//! 2. **Byte-signature scanning for `pEngfuncs`**, ported faithfully from
//!    HLAE's `hl_addresses.cpp`. Its anchor string `"ScreenFade"` simply does
//!    not exist anywhere in DoD's `client.dll` (verified both in-process and
//!    by offline string extraction from the file), so the scan can't start.
//!
//! ## What this module does instead
//!
//! It hooks **`hw.dll`'s Import Address Table entry for
//! `KERNEL32!GetProcAddress`** -- the exact call site the disassembly shows
//! the engine using -- alongside the `LoadLibraryA` entry it already hooked
//! to spot `client.dll` loading. This is the same IAT technique HLAE's own
//! `CAfxImportDllHook` uses, and the `LoadLibraryA` half was already proven
//! reliable in testing; the `GetProcAddress` half is a direct extension of it.
//!
//! Every lookup against the `client.dll` module is then handled in one place,
//! covering **both** engine conventions with one mechanism and no byte
//! patterns or hardcoded offsets:
//!
//! - `"F"` (secured builds, what DoD 1.3 actually uses) -- we return our own
//!   wrapper, which calls the real `F` to let it fill the caller's
//!   `cldll_func_t` table, then swaps twelve of its 43 slots for our
//!   trampolines before handing it back to the engine.
//! - `"Initialize"` / `"HUD_Frame"` / `"HUD_AddEntity"` / `"HUD_Redraw"` /
//!   `"HUD_Key_Event"` / `"V_CalcRefdef"` / `"HUD_DrawNormalTriangles"` /
//!   `"HUD_DrawTransparentTriangles"` / `"HUD_Shutdown"` /
//!   `"HUD_DirectorMessage"` / `"HUD_GetStudioModelInterface"` (classic
//!   non-secured builds) -- we return the trampoline directly.
//!
//! Either way the trampolines receive what we need as ordinary arguments:
//! `Initialize` hands us `pEnginefuncs`, `HUD_GetStudioModelInterface` hands
//! us `pstudio`, `HUD_Frame` gives a real per-frame tick, and `HUD_AddEntity`
//! hands us the model path of every entity about to be added to the render
//! list -- the first of two that aren't a one-time capture, since it runs the
//! suppress/forward decision itself, once per entity. `HUD_DirectorMessage`
//! is the second: it hands us every HLTV director message, so
//! `hltv_messages.rs` can drop the proxy's on-screen text. `HUD_Redraw` and
//! `HUD_Key_Event` carry the review's on-screen panel and answer keys
//! (`review_keys.rs`, #660).

mod client_cmd;
mod client_exports;
mod frame;
mod loader;
mod sdk;

use std::sync::atomic::{AtomicPtr, Ordering};

pub(crate) use client_cmd::{client_cmd, client_gengfuncs, patch_gengfuncs_slot};
pub use client_exports::{client_life, set_on_engine_ready};
pub(crate) use frame::on_engine_thread;
pub use frame::{client_time, engine_client_time, set_per_frame_callback, set_per_frame_prologue};
#[cfg_attr(
    not(target_arch = "x86"),
    allow(unused_imports, reason = "only the 32-bit kill feed calls it")
)]
pub use loader::create_interface;
#[cfg(test)]
pub(crate) use loader::set_client_module_for_test;
pub use loader::{client_module_base, engine_loaded_again, engine_module_base, install};
pub use sdk::*;

static ENGFUNCS: AtomicPtr<ClEngineFuncsPartial> = AtomicPtr::new(std::ptr::null_mut());
static ENGINE_STUDIO: AtomicPtr<EngineStudioApiPartial> = AtomicPtr::new(std::ptr::null_mut());

/// Returns the captured engine function table, once the engine has called
/// `client.dll`'s `Initialize` through our trampoline. `None` before that.
pub fn engfuncs() -> Option<&'static ClEngineFuncsPartial> {
    let ptr = ENGFUNCS.load(Ordering::Acquire);
    if ptr.is_null() {
        None
    } else {
        // Safety: set only by `tramp_initialize` (client_exports.rs), to the
        // pointer the engine passes `Initialize`, which the engine owns for the
        // life of the client.dll instance.
        Some(unsafe { &*ptr })
    }
}

/// Whether a demo is playing (`playdemo` or `viewdemo`): the demo API's
/// `IsPlayingback`. `false` before the engine table is captured. The one
/// place the hook asks this (#1932; a source check keeps copies out).
///
/// Call it on the engine's thread, as every caller does: the engine's flag
/// is read without a lock. It takes no lock itself (one atomic load and one
/// engine call), so it is fine per frame and per entity drawn. It says
/// nothing about a `viewdemo` demo still being read: for "loaded and
/// running", ask the demo player's clock (`demo_seek::clock()`).
pub fn playing_demo() -> bool {
    engfuncs().is_some_and(|engfuncs| {
        let api = engfuncs.p_demo_api;
        // Safety: the engine's own demo API table, for the session.
        !api.is_null() && unsafe { ((*api).is_playingback)() } != 0
    })
}

/// Whether a demo is playing as HLTV: a real HLTV demo, or a POV demo with
/// `dem_forcehltv 1` (the client is spectator-only). `IsSpectateOnly` is
/// asked first. Engine thread, like [`playing_demo`].
pub fn spectating_a_demo() -> bool {
    let Some(engfuncs) = engfuncs() else {
        return false;
    };
    // Safety: the engine's own function, called on its thread.
    let spectate_only = unsafe { (engfuncs.is_spectate_only)() } != 0;
    spectate_only && playing_demo()
}

/// The local player's `cl_entity_t` (`gEngfuncs.GetLocalPlayer`), or `None`
/// before the first level of a session. Every caller goes through this: it
/// is the one place that knows the engine's quirk (#1783).
///
/// `GetLocalPlayer` returns `cl_entities + (cl.playernum + 1) * 3000` with no
/// check (pre-Anniversary `hw.dll+0xc640`, 25th Anniversary `+0x196080`).
/// `cl_entities` is null from engine start until the first serverinfo
/// allocates it, and `cl.playernum` is only written after that allocation, so
/// before the first level the result is exactly `0xbb8`, not null: a null
/// check lets it through and the read takes the game down (`dem_forcehltv 1`
/// typed before the first demo). `GetEntityByIndex(0)` (pre `+0xc680`,
/// Anniversary `+0x1960b0`) returns `cl_entities` only while
/// `0 < cl.max_edicts`, else null, so it is non-null exactly when the array
/// exists, and then the local player is an entry of it. Two engine calls,
/// no system call, so it is cheap enough for per-icon callers.
///
/// The reference is valid for this call on the engine's thread only: the
/// engine frees and re-allocates the array at every serverinfo. Read what
/// you need and drop it; never store it.
pub fn local_player() -> Option<&'static ClEntityS> {
    let engfuncs = engfuncs()?;
    // Safety: the engine's own accessors, called on the engine thread; both
    // compute a pointer and read nothing.
    let (array, local) = unsafe {
        (
            (engfuncs.get_entity_by_index)(0) as usize,
            (engfuncs.get_local_player)() as usize,
        )
    };
    entity_at(array, local)
}

/// Windows maps nothing in a process's first 64 KB.
const NEVER_MAPPED: usize = 0x1_0000;

/// The local player at `local`, given `GetEntityByIndex(0)`'s `array`: only
/// when the array exists and `local` is an entry past its start.
fn entity_at(array: usize, local: usize) -> Option<&'static ClEntityS> {
    if array < NEVER_MAPPED || local <= array {
        return None;
    }
    // Safety: an entry of the engine's live entity array (above), read on
    // the engine thread within this call.
    Some(unsafe { &*(local as *const ClEntityS) })
}

/// Points [`engfuncs`] at a table a test built, or back at nothing, so the
/// registration code can run against a fake engine (#1771).
#[cfg(test)]
pub(crate) fn set_engfuncs_for_test(table: *mut ClEngineFuncsPartial) {
    ENGFUNCS.store(table, Ordering::Release);
}

/// Returns the captured studio-model engine interface, once the engine has
/// called `client.dll`'s `HUD_GetStudioModelInterface` through our trampoline.
/// `None` before that.
pub fn engine_studio() -> Option<&'static EngineStudioApiPartial> {
    let ptr = ENGINE_STUDIO.load(Ordering::Acquire);
    if ptr.is_null() {
        None
    } else {
        // Safety: same guarantee as `engfuncs()` above.
        Some(unsafe { &*ptr })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Before the first level: no array, and `GetLocalPlayer` gives slot 0
    /// off a null base. Reading it was the #1783 crash.
    #[test]
    fn with_no_entity_array_the_local_player_is_not_read() {
        assert!(entity_at(0, 0xbb8).is_none());
    }

    #[test]
    fn a_null_local_player_is_not_read() {
        assert!(entity_at(0, 0).is_none());
    }

    #[test]
    fn a_local_player_outside_the_array_is_not_read() {
        assert!(entity_at(0x0200_0000, 0xbb8).is_none());
    }

    #[test]
    fn the_local_player_in_a_live_array_is_read() {
        // Safety: a plain `repr(C)` mirror of integers, floats and pointers,
        // for which all zeroes is a valid value.
        let mut entities: Vec<ClEntityS> = (0..2).map(|_| unsafe { std::mem::zeroed() }).collect();
        entities[1].index = 1;
        let array = entities.as_ptr() as usize;
        let local = std::ptr::from_ref::<ClEntityS>(&entities[1]) as usize;
        assert_eq!(entity_at(array, local).map(|e| e.index), Some(1));
    }
}
