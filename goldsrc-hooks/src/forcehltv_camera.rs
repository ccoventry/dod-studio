//! A POV demo played as HLTV (`dem_forcehltv 1`) keeps its spectator camera:
//! the player who happens to hold the viewer's slot no longer resets it.
//!
//! ## The bug
//!
//! `client.dll`'s `HUD_ProcessPlayerState` (`+0x30dc0`, `cldll_func_t` slot
//! 28) runs for every player in each packet, and for the local player's
//! entity (`GetLocalPlayer` at `+0x31136`, the compare at `+0x31145`) copies
//! his `iuser1`/`iuser2` into `g_iUser1`/`g_iUser2` (`+0x31174`, `+0x31180`):
//! the spectator mode and target.
//! In a real HLTV demo the local player is the proxy, which is never sent, so
//! nothing is copied. Under `dem_forcehltv 1` the viewer takes slot
//! `maxclients - 1`, and in most POV demos a real player holds that slot
//! (`docs/goldsrc_forcehltv_pov.md`). Every packet that carries him puts his
//! `iuser1` (0, alive and playing) over the camera: `spec_mode 4` held one
//! or two frames and went back to 0 eight times in a row (PRE,
//! `solifotw-pb2`, player 13).
//!
//! ## The fix
//!
//! The hook takes slot 28 (`engine/client_exports.rs`) and, while a demo
//! plays as HLTV, puts `g_iUser1`/`g_iUser2` back after the client's own
//! call. `g_iUser3` and everything else the function copies are left alone.
//! In a real HLTV demo nothing ever changes them there, so this is a no-op;
//! in a POV demo played as POV it does not run.
//!
//! On by default, like `env_models`: it only stops a stranger's state
//! steering the viewer's camera. `GOLDSRC_HOOKS_FORCEHLTV_CAMERA=0` turns it
//! off. `tools/verify_forcehltv_camera.py` checks the slot and the copy.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::engine;

/// Set at start-up from `GOLDSRC_HOOKS_FORCEHLTV_CAMERA`.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// How many times the camera was put back this session (`ds_debug_status`).
static KEPT: AtomicU32 = AtomicU32::new(0);

/// Before the client's `HUD_ProcessPlayerState`: the camera to keep, when a
/// demo plays as HLTV.
pub fn before() -> Option<(i32, i32)> {
    if !ENABLED.load(Ordering::Relaxed) || !spectating_a_demo() {
        return None;
    }
    crate::spectator_target::camera()
}

/// After it: puts the camera back if the call moved it. `number` is the
/// entity the call was for, for the log.
pub fn after(kept: Option<(i32, i32)>, number: i32) {
    let Some(kept) = kept else {
        return;
    };
    let Some(now) = crate::spectator_target::camera() else {
        return;
    };
    if now == kept {
        return;
    }
    crate::spectator_target::set_camera(kept);
    if KEPT.fetch_add(1, Ordering::Relaxed) == 0 {
        unsafe {
            crate::debug::report(&format!(
                "forcehltv_camera: player {number} holds the viewer's slot and would have set the camera to mode {}, target {}; kept mode {}, target {}",
                now.0, now.1, kept.0, kept.1
            ))
        };
    }
}

/// The `ds_debug_status` line.
pub fn status_line() -> String {
    format!(
        "forcehltv camera: {}, put back {} time(s) this session",
        if ENABLED.load(Ordering::Relaxed) {
            "on (the viewer's slot can't move a POV demo's HLTV camera)"
        } else {
            "off (GOLDSRC_HOOKS_FORCEHLTV_CAMERA=0)"
        },
        KEPT.load(Ordering::Relaxed)
    )
}

/// Whether a demo is playing as HLTV (a real HLTV demo or a POV demo with
/// `dem_forcehltv 1`).
fn spectating_a_demo() -> bool {
    let Some(engfuncs) = engine::engfuncs() else {
        return false;
    };
    let api = engfuncs.p_demo_api;
    // Safety: the engine's own functions, called on its thread.
    unsafe {
        (engfuncs.is_spectate_only)() != 0 && !api.is_null() && ((*api).is_playingback)() != 0
    }
}
