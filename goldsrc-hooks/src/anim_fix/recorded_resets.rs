//! Drops the demo's recorded resets of the first-person gun to idle while
//! `ds_spec_match_pov` drives a spectated view (#1746, #1768).
//!
//! A demo recorded by a spectator's client on an HLTV proxy holds that
//! client's own weapon animations as demo frames (type 7,
//! `WeaponAnimation`): each time the player *it* watched switched weapons,
//! its `V_CalcRefdef` put the first-person gun on sequence 0
//! (`pfnWeaponAnim(0, body)`, client.dll +0x511f6), and the demo recorded
//! the call. Played back, the frame lands one network update (0.05-0.10 s)
//! after the frame `apply()` started the new gun's draw, and wipes it: 12 of
//! 12 in the first 34 s of #1746's demo, where the gun just appeared in
//! place. Watching anyone else, the recorded resets belong to another
//! player's switches altogether and land in the middle of whatever this
//! player's gun is doing. In that demo all 49 such frames are sequence 0,
//! and 40 land on the exact frame the recorder's target changed weapon
//! model; a proxy's own recording holds none (0 in 33 measured).
//!
//! So while the fix drives the view ([`super::active`]: the switch is on and
//! no POV demo plays), every replayed reset is dropped, body and all: the
//! live client's own `V_CalcRefdef` already puts the gun on idle with the
//! right sleeves for the player on screen when he switches, and `apply()`
//! plays everything else. Nothing is timed, so a seek, a restart or a camera
//! change needs no handling. Other sequences, and every frame of a POV demo
//! (the recorder's real animations), go on to the engine unchanged.
//!
//! The playback's calls go straight to the engine's function, past both
//! function tables; [`super::demo_weapon_anim`] points them here.
//!
//! Its own switch, `ds_spec_skip_recorded_gun_resets` (on by default: a
//! reset from another player's switch is a bug, not a look), read only
//! while `ds_spec_match_pov` drives the view.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::names::console_name;
use crate::setting::Setting;

/// The switch: 1 drops the demo's recorded resets in a view the fix drives.
pub const NAME: &str = console_name!("spec_skip_recorded_gun_resets");

/// The cvar, or its default (on) when it could not be registered.
pub static SKIP_RECORDED_RESETS: Setting = Setting::new(NAME, true);

/// Whether the switch is on: the cvar, or its default without one.
pub fn enabled() -> bool {
    SKIP_RECORDED_RESETS.on()
}

/// The sequence a recorded weapon-change reset puts the gun on.
const RESET_SEQUENCE: i32 = 0;

/// What happens to one replayed weapon animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Call {
    /// On to the engine, with its own arguments.
    Pass,
    /// Dropped: the engine never sees it.
    Drop,
}

/// The rule: a replayed `sequence` is dropped when it is a reset to idle,
/// the fix drives a spectated view (`drives_view`), and the switch is on
/// (`skip_on`).
pub(super) fn take_game_weapon_anim(sequence: i32, drives_view: bool, skip_on: bool) -> Call {
    if sequence == RESET_SEQUENCE && drives_view && skip_on {
        Call::Drop
    } else {
        Call::Pass
    }
}

/// [`take_game_weapon_anim`] with the switch read from its cvar.
fn decide(sequence: i32, drives_view: bool) -> Call {
    take_game_weapon_anim(sequence, drives_view, enabled())
}

static DROPPED: AtomicU64 = AtomicU64::new(0);

/// Resets dropped this session, for `ds_debug_status`.
pub fn dropped() -> u64 {
    DROPPED.load(Ordering::Relaxed)
}

/// One of the demo's replayed weapon animations, `sequence` with `body`:
/// what to do with it. Counts each drop, and with `ds_debug_log_weapon_model`
/// logs each one seen in a view the fix drives (a few a weapon switch of the
/// recorder's target; a POV demo's shots and reloads are not logged).
pub(super) fn take_demo_weapon_anim(sequence: i32, body: i32) -> Call {
    let drives_view = super::active();
    let call = decide(sequence, drives_view);
    if call == Call::Drop {
        DROPPED.fetch_add(1, Ordering::Relaxed);
    }
    if drives_view && super::LOG_HELD_MODELS.load(Ordering::Relaxed) {
        let what = match call {
            Call::Pass => "passed to the engine".to_string(),
            Call::Drop => format!("dropped, {} so far", dropped()),
        };
        unsafe {
            crate::debug::report(&format!(
                "anim_fix: the demo's weapon animation asked for sequence {sequence} (body {body}) on the first-person gun -- {what}"
            ))
        };
    }
    call
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_recorded_reset_is_dropped_in_a_view_the_fix_drives() {
        assert_eq!(take_game_weapon_anim(0, true, true), Call::Drop);
    }

    #[test]
    fn a_pov_demos_recorded_animations_all_reach_the_engine() {
        for sequence in [0, 1, 3, 7] {
            assert_eq!(
                take_game_weapon_anim(sequence, false, true),
                Call::Pass,
                "{sequence}"
            );
        }
    }

    #[test]
    fn only_the_reset_sequence_is_dropped() {
        for sequence in [1, 3, 7, -1] {
            assert_eq!(
                take_game_weapon_anim(sequence, true, true),
                Call::Pass,
                "{sequence}"
            );
        }
    }

    #[test]
    fn with_the_switch_off_every_recorded_reset_reaches_the_engine() {
        assert_eq!(take_game_weapon_anim(0, true, false), Call::Pass);
    }

    /// The cvar reaches the rule: `decide` reads it, on by default.
    #[test]
    fn the_switch_reaches_the_rule_and_is_on_by_default() {
        let _statics = super::super::tests::lock_statics();
        assert!(SKIP_RECORDED_RESETS.value().is_none());
        assert!(enabled(), "on by default");
        assert_eq!(decide(0, true), Call::Drop);
        SKIP_RECORDED_RESETS
            .fallback
            .store(false, Ordering::Relaxed);
        let off = decide(0, true);
        SKIP_RECORDED_RESETS.fallback.store(true, Ordering::Relaxed);
        assert_eq!(off, Call::Pass);
    }
}
