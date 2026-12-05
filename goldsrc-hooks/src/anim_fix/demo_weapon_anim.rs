//! The demo player's call that replays a recorded weapon animation, pointed
//! at the draw guard while `ds_spec_match_pov` is on (#1746).
//!
//! A demo's frame of type 7 (`WeaponAnimation`: a sequence and a body) is
//! replayed by `hw.dll` with a direct `call` to the engine's
//! `pfnWeaponAnim`, past the function table the client and this crate use,
//! so no table hook sees it. A spectator client's recording of an HLTV
//! proxy holds one at every weapon switch of the player it watched (its
//! `V_CalcRefdef`'s reset to idle), and replayed it wipes the draw
//! `anim_fix` has just started (`draw_guard`). Two calls replay it, one per
//! way a demo is played: `playdemo`'s demo reader, and the demo player's
//! engine wrapper that `viewdemo` (and Studio's captures) go through. Both
//! are redirected to [`demo_weapon_anim`], which asks the guard first and
//! otherwise calls the engine's function exactly as the stock call did.
//!
//! One `call rel32` per path and build, found and written through
//! [`CallSite`] (`tools/verify_demo_weapon_anim_offsets.py` checks all
//! four). The 2017 build 7561 is not mapped: no signature matches it, so
//! the calls are left alone there and the draw is wiped as before.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::hw_call_site::{Build, CALL_LEN, CallSite, call_bytes};

/// `playdemo`'s reader, from the second little-endian read (the body) to the
/// `add esp, 0x30` after the call: `push edx; call [LittleLong]; push eax;
/// push esi; mov [ebp-4], eax; call pfnWeaponAnim`. The call's `rel32` is
/// pinned, so a match proves it goes to `pfnWeaponAnim` (pre-Anniversary
/// +0xc990, 25th Anniversary +0x1963e0).
const READER_BUILDS: [Build; 2] = [
    Build {
        name: "pre-Anniversary",
        pattern: "6A 04 51 E8 ?? ?? ?? ?? 8B 55 FC 52 FF 15 ?? ?? ?? ?? 50 56 89 45 FC \
                  E8 45 CD FF FF 83 C4 30",
        at: 23,
    },
    Build {
        name: "25th Anniversary",
        pattern: "FF B5 B8 FD FE FF FF 15 ?? ?? ?? ?? 50 56 89 85 B8 FD FE FF \
                  E8 0E C3 FF FF 83 C4 30",
        at: 20,
    },
];

/// The demo player's engine wrapper, whole: a `thiscall` vtable method
/// `(sequence, body)` that pushes both and calls `pfnWeaponAnim`, popping
/// them after (`add esp, 8`), then `ret 8`. The `rel32` is pinned as above
/// (pre-Anniversary +0xb1580, 25th Anniversary +0x225830).
const PLAYER_BUILDS: [Build; 2] = [
    Build {
        name: "pre-Anniversary",
        pattern: "55 8B EC 8B 45 0C 8B 4D 08 50 51 E8 00 B4 F5 FF 83 C4 08 5D C2 08 00",
        at: 11,
    },
    Build {
        name: "25th Anniversary",
        pattern: "55 8B EC FF 75 0C FF 75 08 E8 A2 0B F7 FF 83 C4 08 5D C2 08 00",
        at: 9,
    },
];

/// Each call, with a flag set once its scan has failed: that call is not
/// tried again, and costs one load a frame from then on.
static SITES: [(CallSite, AtomicBool); 2] = [
    (
        CallSite::new(
            "playdemo's call to pfnWeaponAnim (frame type 7)",
            &READER_BUILDS,
        ),
        AtomicBool::new(false),
    ),
    (
        CallSite::new(
            "the demo player's call to pfnWeaponAnim (viewdemo)",
            &PLAYER_BUILDS,
        ),
        AtomicBool::new(false),
    ),
];

type WeaponAnimFn = unsafe extern "C" fn(i32, i32);

/// The engine's `pfnWeaponAnim`, which both stock calls go to.
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// Set once the switch has been on, so a session that never turns it on
/// never scans `hw.dll`.
static TOUCHED: AtomicBool = AtomicBool::new(false);

/// What the redirected calls run: a recorded weapon animation, replayed.
/// cdecl with the stock call's two arguments, which its caller pops.
#[cfg_attr(not(target_arch = "x86"), allow(dead_code))]
unsafe extern "C" fn demo_weapon_anim(sequence: i32, body: i32) {
    if !super::draw_guard::pass_game_weapon_anim(sequence, body, "the demo's weapon animation") {
        return;
    }
    let original = ORIGINAL.load(Ordering::Acquire);
    if original == 0 {
        return;
    }
    // Safety: the engine's own function, read out of the stock call.
    let original: WeaponAnimFn = unsafe { std::mem::transmute(original) };
    unsafe { original(sequence, body) };
}

/// Each frame, from the engine thread: the calls go through the guard while
/// `on`, straight to the engine otherwise. A 5-byte compare each once found.
pub(super) fn follow(on: bool) {
    if on {
        TOUCHED.store(true, Ordering::Relaxed);
    } else if !TOUCHED.load(Ordering::Relaxed) {
        return;
    }
    for (site, gave_up) in &SITES {
        follow_site(site, gave_up, on);
    }
}

fn follow_site(site: &CallSite, gave_up: &AtomicBool, on: bool) {
    if gave_up.load(Ordering::Relaxed) {
        return;
    }
    let result = site.resolve().and_then(|address| {
        if let Some(original) = site.original_target() {
            ORIGINAL.store(original, Ordering::Release);
        }
        let ours: [u8; CALL_LEN] = call_bytes(address, demo_weapon_anim as WeaponAnimFn as usize);
        site.put(on, ours)
    });
    match result {
        Ok(true) => unsafe {
            crate::debug::report(&format!(
                "anim_fix: {} {} ({} hw.dll, #1746)",
                site.what(),
                if on {
                    "now goes through the draw guard"
                } else {
                    "goes straight to the engine again"
                },
                site.build_name().unwrap_or("unknown")
            ))
        },
        Ok(false) => {}
        Err(why) => {
            gave_up.store(true, Ordering::Relaxed);
            unsafe {
                crate::debug::report(&format!(
                    "anim_fix: a demo's weapon animations can't go through the draw guard -- {why}; a recorded reset can wipe a draw (#1746)"
                ))
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_builds_signature_pins_the_call() {
        crate::hw_call_site::check_builds(&READER_BUILDS);
        crate::hw_call_site::check_builds(&PLAYER_BUILDS);
    }

    #[test]
    fn a_replayed_reset_during_a_draw_goes_through_the_guard() {
        use super::super::draw_guard;
        // No engine in a unit test: the demo's clock and the view model both
        // read 0, for the draw and the reset alike.
        draw_guard::note_played("draw", std::ptr::null_mut(), 2);
        let before = draw_guard::dropped();
        unsafe { demo_weapon_anim(0, 2) };
        assert_eq!(draw_guard::dropped(), before + 1);
    }
}
