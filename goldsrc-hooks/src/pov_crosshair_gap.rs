//! A POV demo's red crosshair (`cl_xhair_style 0`) opens while its recorder
//! runs, as it did when he played (follows #1187, #308).
//!
//! The game's gap function (`crosshair_gap` has it) widens the gap above
//! 105 u/s from the velocity at `client+0x1080f8`, which only
//! `HUD_WeaponsPostThink` writes, from the client's own prediction. A demo
//! plays without prediction, so in a POV demo that velocity is whatever was
//! there before it (zero in a fresh game) and the crosshair keeps its resting
//! gap however fast the recorder runs. Its other inputs, the weapon and
//! whether a machine gun is deployed, come from recorded messages and entity
//! state and already follow the demo.
//!
//! While a POV demo plays, the style-0 draw's gap call comes here
//! (`crosshair_gap`); [`gap`] puts the view's velocity in that slot for the
//! one call to the game's own function and puts the old value back after
//! it. Everything else -- `cl_dynamic_xhair`, the fixed grenade and rocket
//! gap, the weapon table, the 3 px a frame easing, the x87's precision -- is
//! the game's own code. Nothing else that reads the slot sees the change.
//!
//! The velocity is `ref_params_s`'s `simvel` when the engine calls
//! `V_CalcRefdef` for the main view, which in a POV demo is the recorder's:
//! the same predicted velocity his crosshair read live, the one his view bob
//! moves with (`pov_live_bob`). Measured in `wsod25_grp2_h1_warchyld` (PRE):
//! on 1,290 of the 1,371 frames whose `simorg` was exactly a recorded
//! frame's, `simvel` was that frame's recorded one to 0.02 u/s; the other
//! frames fall between recorded ones, where the engine interpolates the
//! view. It is the full 3D velocity, as live: a fall widens it too.
//!
//! Live play and HLTV demos are untouched: the call is pointed here only
//! while a POV demo plays with `ds_hud_crosshair_follow_dynamic 1`, and [`gap`]
//! only runs in the demo's own view (`g_iUser1` 0). Off by default: stock
//! playback keeps the resting gap, and a moving crosshair changes the
//! demo's look (CLAUDE.md, "Stock look by default"; #1823). At `1` the stock
//! `cl_dynamic_xhair` still decides, read by the game's function as before:
//! `0` holds the gap fixed.

// The hook's half is 32-bit only; the host build (clippy, tests) compiles
// the rest.
#![cfg_attr(not(target_arch = "x86"), allow(dead_code))]

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

use crate::engine::RefParamsPartial;
use crate::names::console_name;
use crate::setting::Setting;

/// `ds_hud_crosshair_follow_dynamic`: 1 opens a POV demo's red crosshair with the
/// recorder's speed, 0 (the default) leaves the game's own gap call. Read
/// once a frame by [`poll`]; registered in `commands/install.rs` with
/// [`DEFAULT`], which matches the fallback here.
pub const NAME: &str = console_name!("hud_crosshair_follow_dynamic");
pub static DYNAMIC: Setting = Setting::new(NAME, false);
pub const DEFAULT: &str = "0";

/// Whether a POV demo is playing with [`DYNAMIC`] on, as of this frame's
/// [`poll`].
static PLAYING: AtomicBool = AtomicBool::new(false);
/// The main view's `simvel`, as f32 bits.
static VELOCITY: [AtomicU32; 3] = [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)];
/// For `ds_debug_status`: the last gap drawn, -1 before one.
static SHOWN: AtomicI32 = AtomicI32::new(-1);
/// Whether setting the call up has failed and said so, so it is said once.
static FAILED: AtomicBool = AtomicBool::new(false);

/// Points the red crosshair's gap call here while a POV demo plays with
/// [`DYNAMIC`] on, and back at the game's own otherwise, so a switch
/// mid-demo takes the next frame. Called once a frame from `commands::poll`.
pub fn poll() {
    let playing = wanted(crate::anim_fix::pov_demo_playing(), DYNAMIC.on());
    if PLAYING.swap(playing, Ordering::AcqRel) && !playing {
        forget_velocity();
    }
    match crate::crosshair_gap::set_pov_demo_hook(playing) {
        Ok(wrote) => {
            FAILED.store(false, Ordering::Relaxed);
            if wrote {
                // Safety: plain file append; once per change, not per frame.
                unsafe {
                    crate::debug::report(if playing {
                        "pov_crosshair_gap: a POV demo is playing with ds_hud_crosshair_follow_dynamic 1: the red crosshair's gap gets its recorded velocity"
                    } else {
                        "pov_crosshair_gap: no POV demo or ds_hud_crosshair_follow_dynamic 0: the red crosshair's gap call is the game's again"
                    })
                };
            }
        }
        Err(why) => {
            if !FAILED.swap(true, Ordering::Relaxed) {
                // Safety: plain file append.
                unsafe {
                    crate::debug::report(&format!(
                        "pov_crosshair_gap: a POV demo's red crosshair keeps the game's own gap -- {why}"
                    ))
                };
            }
        }
    }
}

/// Whether the gap call comes here: only in a POV demo, only with the
/// setting on.
fn wanted(pov_demo: bool, dynamic: bool) -> bool {
    pov_demo && dynamic
}

/// Whether a POV demo is playing with [`DYNAMIC`] on: the gap hook's test
/// for sending the call to [`gap`].
pub fn playing() -> bool {
    PLAYING.load(Ordering::Relaxed)
}

/// Keeps the main view's velocity for this frame's crosshair. Called from
/// the `V_CalcRefdef` hook for the main view, which runs before the HUD
/// draws.
pub fn note_view(view: &RefParamsPartial) {
    if !playing() {
        return;
    }
    for (slot, value) in VELOCITY.iter().zip(view.simvel) {
        slot.store(value.to_bits(), Ordering::Relaxed);
    }
}

fn forget_velocity() {
    for slot in &VELOCITY {
        slot.store(0, Ordering::Relaxed);
    }
    SHOWN.store(-1, Ordering::Relaxed);
}

fn velocity() -> [f32; 3] {
    VELOCITY
        .each_ref()
        .map(|slot| f32::from_bits(slot.load(Ordering::Relaxed)))
}

/// The game's own gap for the demo's view, with the view's velocity in the
/// slot the game reads for the length of the call. Without the slot's
/// address (not scanned yet), the game's own gap as it is.
///
/// # Safety
///
/// `this` is the `CHudDoDCrossHair` the style-0 draw passed, and this runs
/// on the HUD's thread, inside that draw.
#[cfg(target_arch = "x86")]
pub unsafe fn gap(this: *mut u8) -> i32 {
    let gap = match crate::crosshair_gap::velocity_slot() {
        // Safety: the slot the spread function reads, 12 bytes checked
        // readable at the scan, in client.dll's writable data.
        Some(slot) => unsafe {
            with_velocity(slot as *mut [f32; 3], velocity(), || {
                crate::crosshair_gap::original_gap(this)
            })
        },
        None => unsafe { crate::crosshair_gap::original_gap(this) },
    };
    SHOWN.store(gap, Ordering::Relaxed);
    gap
}

/// Runs `call` with `velocity` in `slot`, then puts the slot's old value
/// back, so only `call` sees it.
///
/// # Safety
///
/// `slot` is valid for reads and writes for the whole call.
unsafe fn with_velocity<R>(slot: *mut [f32; 3], velocity: [f32; 3], call: impl FnOnce() -> R) -> R {
    // Volatile: the game reads the slot through its own code, which the
    // compiler cannot see.
    let kept = unsafe { slot.read_volatile() };
    unsafe { slot.write_volatile(velocity) };
    let result = call();
    unsafe { slot.write_volatile(kept) };
    result
}

/// The 3D speed the game compares with 105 u/s.
fn speed(velocity: [f32; 3]) -> f32 {
    velocity.iter().map(|v| v * v).sum::<f32>().sqrt()
}

/// One line for `ds_debug_status` while a POV demo plays.
pub fn status_line() -> Option<String> {
    if !playing() {
        return None;
    }
    let shown = match SHOWN.load(Ordering::Relaxed) {
        gap if gap < 0 => "not drawn yet".to_string(),
        gap => format!("{gap} px"),
    };
    Some(format!(
        "POV demo red crosshair: gap {shown}, the recorder at {:.0} u/s (the game widens it above 105)",
        speed(velocity())
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The call is ours only in a POV demo with the setting on: live play,
    /// HLTV and `0` keep the game's own (#1823).
    #[test]
    fn the_call_is_wanted_only_in_a_pov_demo_with_the_setting_on() {
        assert!(wanted(true, true));
        assert!(!wanted(true, false));
        assert!(!wanted(false, true));
        assert!(!wanted(false, false));
    }

    /// Stock playback keeps the resting gap unless asked (#1823).
    #[test]
    fn the_moving_crosshair_is_off_by_default() {
        assert_eq!(DEFAULT, "0");
        assert!(!DYNAMIC.on(), "the fallback before the cvar registers");
    }

    #[test]
    fn the_call_sees_the_view_velocity_and_the_slot_gets_its_own_back() {
        let mut slot = [1.0f32, 2.0, 3.0];
        let at = &raw mut slot;
        let seen = unsafe { with_velocity(at, [250.0, 0.0, -10.0], || at.read()) };
        assert_eq!(seen, [250.0, 0.0, -10.0]);
        assert_eq!(slot, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn the_speed_is_three_dimensional_as_the_games() {
        assert_eq!(speed([3.0, 4.0, 0.0]), 5.0);
        assert_eq!(speed([0.0, 0.0, -200.0]), 200.0);
    }
}
