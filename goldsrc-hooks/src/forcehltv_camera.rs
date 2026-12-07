//! A POV demo played as HLTV (`dem_forcehltv 1`) keeps its spectator camera:
//! the player who happens to hold the viewer's slot no longer resets it, and
//! after a `dem_forcehltv` switch the camera is not moved off a living
//! recorder the demo left marked dead.
//!
//! ## The viewer's slot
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
//! `solifotw-pb2`, player 13). So while a demo plays as HLTV the hook puts
//! `g_iUser1`/`g_iUser2` back after the client's own call; `g_iUser3` and
//! everything else the function copies are left alone. In a real HLTV demo
//! nothing ever changes them there, so this is a no-op; in a POV demo played
//! as POV it does not run.
//!
//! [`check_slot`] reads the two stores in the function slot 28 holds before
//! trusting the globals' addresses; anything else turns the fix off.
//!
//! ## Players left marked dead
//!
//! A POV demo's LOADING segment holds the sign-on from when the recorder
//! joined, its `ScoreInfo` included: `solifotw-pb2`'s gives the recorder (3)
//! status 1, dead, as a player not yet spawned is (`[3, 0, 0, 0, 0, 3, 1]`).
//! The `PStatus 0` of his spawn went out in the gap before `record` (#893)
//! and is not in the file, so the client holds him dead from the
//! recording's first frame until his next death and respawn, 90 s later.
//! The same goes for anyone who was dead when the recorder joined. Played as
//! POV nothing reads it; played as HLTV and in-eye on him, DoD's own
//! dead-target switch (`spectator_follow`) moved the camera to the next
//! player four seconds after every landing, while he was alive and firing.
//!
//! The entity state `HUD_ProcessPlayerState` copies does say: its `health`
//! (`entity_state_t +0xac`, copied into the table) is 2-100 while a player
//! lives ([`ALIVE_HEALTH`]). So once a `dem_forcehltv` switch has landed
//! in-eye on the recorder, [`clear_stale_death`] marks him alive if the
//! table holds him as dead while his health says alive. Only then, once:
//! after it every death and respawn comes with the demo's
//! own messages (the recorder's own `PStatus` is in every POV demo surveyed,
//! 20-61 per demo over 36 `solifotw-*` and 4 KTP halves, `pstatus_probe`),
//! and health alone cannot tell: a dead recorder read 183 and then 1 before
//! his respawn (`solifotw-pb2`, 10:47-10:55), so a rule kept on every packet
//! revived him at 1 and DoD never switched off his body. A real death after
//! the landing marks him dead as before, and the switch on it, or
//! `ds_spec_lock` against it, works as for anyone else.
//!
//! On by default with no cvar: a function fix, it only stops wrong state
//! steering the viewer's camera and changes nothing a demo draws or plays
//! (#1822). `GOLDSRC_HOOKS_FORCEHLTV_CAMERA=0` turns it off.
//! `tools/verify_forcehltv_camera.py` checks the slot, the copies and their
//! offsets.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::engine;

/// Set at start-up from `GOLDSRC_HOOKS_FORCEHLTV_CAMERA`; cleared by
/// [`check_slot`] when the client is not the one checked.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// How many times the camera was put back this session (`ds_debug_status`).
static KEPT: AtomicU32 = AtomicU32::new(0);
/// How many stale "dead" marks were cleared.
static REVIVED: AtomicU32 = AtomicU32::new(0);

/// Where `HUD_ProcessPlayerState`'s stores of `g_iUser1` and `g_iUser2` are,
/// from the function's start: `mov [g_iUser1], edx` (`89 15` and the
/// address) and `mov [g_iUser2], eax` (`a3` and the address).
const MODE_STORE_AT: usize = 0x3b4;
const TARGET_STORE_AT: usize = 0x3c0;

/// The health that says a player lives. Not 1: a dead recorder's body read
/// 1 from two seconds after his death to his respawn (`solifotw-pb2`,
/// 10:49-10:55), and a living player at exactly 1 health is rare enough to
/// leave marked as the demo has him.
const ALIVE_HEALTH: std::ops::RangeInclusive<i32> = 2..=100;

/// Called once slot 28 is taken, with the client's own function (null when
/// the slot was empty and left alone): the fix stays on only if its two
/// stores name the globals `spectator_target` reads, at the client's base.
pub fn check_slot(real: *const u8) {
    let ok = !real.is_null()
        && engine::client_module_base().is_some_and(|base| {
            let (mode, target) = crate::spectator_target::camera_addresses(base);
            // Safety: inside the client's own function, which is at least this
            // long in the one build checked; read before any of it runs.
            unsafe {
                stores(real.add(MODE_STORE_AT), &[0x89, 0x15], mode)
                    && stores(real.add(TARGET_STORE_AT), &[0xa3], target)
            }
        });
    if !ok {
        ENABLED.store(false, Ordering::Relaxed);
        unsafe {
            crate::debug::report(
                "forcehltv_camera: HUD_ProcessPlayerState is missing or not the one checked (its g_iUser1/g_iUser2 stores differ) -- the fix is off this session",
            )
        };
    }
}

/// Whether the bytes at `at` are `opcode` followed by the address `to`.
///
/// # Safety
///
/// `at` must be readable for `opcode.len() + 4` bytes.
unsafe fn stores(at: *const u8, opcode: &[u8], to: usize) -> bool {
    let code = unsafe { std::slice::from_raw_parts(at, opcode.len() + 4) };
    code.starts_with(opcode)
        && u32::from_le_bytes([
            code[opcode.len()],
            code[opcode.len() + 1],
            code[opcode.len() + 2],
            code[opcode.len() + 3],
        ]) as usize
            == to
}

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

/// Whether a player with this entity health is dead.
fn dead_by_health(health: i32) -> bool {
    !ALIVE_HEALTH.contains(&health)
}

/// Once a switch to HLTV has landed in-eye on `player`: marks him alive if
/// the table holds him as dead while his health says alive (see the module
/// doc), and says whether it did. Only the one the camera is on, whose
/// entity the landing frame carries: another player's health may be from
/// long before, out of the recorder's view. Nothing while the fix is off.
pub fn clear_stale_death(player: i32) -> bool {
    let Some(base) = engine::client_module_base() else {
        return false;
    };
    let stale = ENABLED.load(Ordering::Relaxed)
        && crate::player_info::is_dead(base, player) == Some(true)
        && crate::player_info::health(base, player).is_some_and(|h| !dead_by_health(h));
    if stale {
        crate::player_info::set_dead(base, player, false);
        REVIVED.fetch_add(1, Ordering::Relaxed);
    }
    stale
}

/// The `ds_debug_status` line.
pub fn status_line() -> String {
    format!(
        "forcehltv camera: {}, put back {} time(s), the recorder's stale \"dead\" cleared after {} switch(es) this session",
        if ENABLED.load(Ordering::Relaxed) {
            "on (the viewer's slot can't move a POV demo's HLTV camera)"
        } else {
            "off (GOLDSRC_HOOKS_FORCEHLTV_CAMERA=0, or a client.dll not checked)"
        },
        KEPT.load(Ordering::Relaxed),
        REVIVED.load(Ordering::Relaxed)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_says_alive_only_from_2_to_100() {
        assert!(!dead_by_health(100));
        assert!(!dead_by_health(2));
        // Dead: 0, a negative health sent as a byte (183, 251), or the 1 a
        // dead recorder's body read until his respawn.
        assert!(dead_by_health(0));
        assert!(dead_by_health(183));
        assert!(dead_by_health(251));
        assert!(dead_by_health(1));
    }

    #[test]
    fn a_store_is_its_opcode_and_address() {
        let code = [0x89, 0x15, 0xd4, 0x88, 0x9e, 0x01];
        assert!(unsafe { stores(code.as_ptr(), &[0x89, 0x15], 0x019e_88d4) });
        assert!(!unsafe { stores(code.as_ptr(), &[0x89, 0x15], 0x019e_88d8) });
        assert!(!unsafe { stores(code.as_ptr(), &[0xa3], 0x019e_88d4) });
    }
}
