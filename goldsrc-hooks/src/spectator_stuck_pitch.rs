//! An HLTV demo's camera looks up and down whatever demo played before it
//! (#1958).
//!
//! ## What kept it level
//!
//! `g_iUser3` (`client+0xe88dc`) has three meanings in DoD: a living player's
//! stance (1 prone, 2 prone with the bipod down, 3 a deployed mortar), a dead
//! player's killer (for the death cam, about 2 s), and in an HLTV view the
//! auto-director's second target, which the chase cameras frame beside the
//! first. Only `HUD_ProcessPlayerState` writes the first two, from the local
//! player's own state, and an HLTV demo never sends one. Nothing clears it
//! between demos either: `client.dll` stays loaded, and
//! `CHudSpectator::InitHUDData` (`+0x3a120`), which zeroes `g_iUser1`,
//! `g_iUser2` and the director's two targets at each load, leaves it out.
//!
//! So an HLTV demo starts with whatever the last POV demo ended on. A 3 (its
//! recorder dead, killed by the player in slot 3) reads as a deployed mortar,
//! and `V_CalcNormalRefdef` (`+0x4ffbc`) levels the in-eye view every frame.
//! The other values do less: 2 gives the watched player's machine gun its
//! deployed firing animations, and any value above 0 turns DoD's particles
//! away from the camera. `docs/goldsrc_spectator_camera.md` lists every
//! reader.
//!
//! ## What this does
//!
//! While a demo plays as HLTV, [`before_calc_refdef`] sets the value to 0, as
//! it is in a game that has played no POV demo, unless the auto-director put
//! it there and a chase camera, its one rightful reader, is up. The
//! director's target is told from a leftover by `CHudSpectator`'s own copy
//! of it, and is put back when the view goes to a chase camera. No code is
//! patched. A POV demo and live play are never touched: the value is the
//! player's own there.
//!
//! Its own switch, [`NAME`], on by default although it changes the picture:
//! what it fixes is a fault nobody would choose, not a look (CLAUDE.md,
//! "Stock look by default"). Not part of `ds_spec_match_pov`: the demo has
//! the pitch and the game draws it in a fresh session, so this is no
//! difference between what HLTV and POV demos record.
//!
//! The addresses are read out of the client's code, each pattern matching
//! once, and have to agree with each other; a client that differs is left
//! alone. `client.dll` is the same file on both engine builds;
//! `tools/verify_stuck_pitch_offsets.py` checks the patterns.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering};

use crate::names::console_name;
use crate::setting::Setting;
use crate::{engine, scan};

/// The switch: 1 keeps a value left by an earlier demo out of an HLTV view.
pub const NAME: &str = console_name!("spec_fix_stuck_pitch");

/// The cvar, or its default (on) when it could not be registered.
pub static SETTING: Setting = Setting::new(NAME, true);

/// `CHud::IsInMortarDeploy` (`+0x22bf0`), whole: `g_iUser3` is 3 and the
/// local player isn't dead.
const MORTAR_PATTERN: &str = "A1 ?? ?? ?? ?? 85 C0 75 0F 83 3D ?? ?? ?? ?? 03 75 06 \
                              B8 01 00 00 00 C3 33 C0 C3";
/// Where `g_iUser3`'s address sits in [`MORTAR_PATTERN`].
const MORTAR_VALUE_AT: usize = 11;
/// `CHudSpectator::DirectorMessage` taking an event's second target
/// (`+0x38105`): `mov eax, [edi+second]; pop edi; mov [g_iUser3], eax;
/// pop esi; ret 8`, with the spectator HUD in `edi`.
const DIRECTOR_PATTERN: &str = "8B 87 ?? ?? ?? ?? 5F A3 ?? ?? ?? ?? 5E C2 08 00";
/// Where the second target's offset in the spectator HUD sits in
/// [`DIRECTOR_PATTERN`].
const SECOND_OFFSET_AT: usize = 2;
/// Where `g_iUser3`'s address sits in [`DIRECTOR_PATTERN`].
const DIRECTOR_VALUE_AT: usize = 8;

/// `g_iUser1` for the two chase cameras.
const OBS_CHASE_LOCKED: i32 = 1;
const OBS_CHASE_FREE: i32 = 2;

/// `g_iUser3`'s address, resolved against [`SCANNED_BASE`]; 0 when not found.
static VALUE: AtomicUsize = AtomicUsize::new(0);
/// The address of the spectator HUD's copy of the director's second target.
static SECOND: AtomicUsize = AtomicUsize::new(0);
/// The `client.dll` base the two were looked for in (found or not).
static SCANNED_BASE: AtomicUsize = AtomicUsize::new(0);

/// Whether the director's second target is being kept out of the view.
static HOLDING: AtomicBool = AtomicBool::new(false);
/// The last value cleared in this demo, so one that keeps coming back is
/// logged once.
static LAST_CLEARED: AtomicI32 = AtomicI32::new(0);
/// How many values were logged as cleared this session (`ds_debug_status`).
static CLEARED: AtomicU32 = AtomicU32::new(0);

/// What an HLTV view finds in `g_iUser3` and beside it on one frame.
#[derive(Clone, Copy)]
struct Seen {
    /// `g_iUser3`.
    value: i32,
    /// The director's second target; 0 without one.
    second: i32,
    /// Whether the main view is one of the two chase cameras.
    chasing: bool,
    /// Whether the director's target was taken out on an earlier frame.
    holding: bool,
}

/// What `g_iUser3` should hold for this frame of an HLTV view, and whether
/// the director's second target is being kept out of it.
fn settle(on: bool, seen: Seen) -> (i32, bool) {
    if seen.value == 0 && seen.holding && (!on || seen.chasing) {
        return (seen.second, false);
    }
    if !on {
        return (seen.value, false);
    }
    let from_director = seen.value != 0 && seen.value == seen.second;
    if from_director && seen.chasing {
        return (seen.value, false);
    }
    (0, seen.holding || from_director)
}

/// The addresses of `g_iUser3` and of the director's second target, or why
/// they can't be trusted.
fn find(base: usize) -> Result<(usize, usize), String> {
    let hud = crate::spectator_input_gate::spectator_hud(base)?;
    // Safety: `base` is client.dll's, mapped for the session, and every read
    // lies inside a pattern that matched in its code.
    let (value, written, offset) = unsafe {
        let mortar = scan::find_unique(base, MORTAR_PATTERN)
            .map_err(|why| format!("the mortar check -- {why}"))?;
        let director = scan::find_unique(base, DIRECTOR_PATTERN)
            .map_err(|why| format!("the director's second target -- {why}"))?;
        (
            read_u32(mortar + MORTAR_VALUE_AT),
            read_u32(director + DIRECTOR_VALUE_AT),
            read_u32(director + SECOND_OFFSET_AT),
        )
    };
    // The three observer values sit side by side.
    let (_, target) = crate::spectator_target::camera_addresses(base);
    if value != written || value != target + 4 {
        return Err(format!(
            "the mortar check reads +{:#x}, the director writes +{:#x} and the camera's target is at +{:#x}",
            value.wrapping_sub(base),
            written.wrapping_sub(base),
            target - base
        ));
    }
    Ok((value, hud + offset))
}

/// # Safety
///
/// `at` must be readable for four bytes.
unsafe fn read_u32(at: usize) -> usize {
    (unsafe { std::ptr::read_unaligned(at as *const u32) }) as usize
}

/// The two addresses, looked for once per loaded `client.dll`; `None` when
/// this client isn't the one checked (said once in the log).
fn addresses() -> Option<(usize, usize)> {
    let base = engine::client_module_base()?;
    if SCANNED_BASE.swap(base, Ordering::AcqRel) != base {
        let found = find(base);
        if let Err(why) = &found {
            unsafe {
                crate::debug::report(&format!(
                    "spectator_stuck_pitch: not installed -- an HLTV demo's view may stay level after a POV demo: {why}"
                ))
            };
        }
        let (value, second) = found.unwrap_or((0, 0));
        VALUE.store(value, Ordering::Release);
        SECOND.store(second, Ordering::Release);
    }
    let value = VALUE.load(Ordering::Acquire);
    (value != 0).then(|| (value, SECOND.load(Ordering::Acquire)))
}

/// Runs before `client.dll`'s own `V_CalcRefdef` for the main view, on the
/// engine's thread: writes `g_iUser3` when an HLTV view holds a value that
/// isn't its own. Does nothing in a POV demo or live play.
pub fn before_calc_refdef() {
    if !engine::spectating_a_demo() {
        HOLDING.store(false, Ordering::Relaxed);
        LAST_CLEARED.store(0, Ordering::Relaxed);
        return;
    }
    let Some((value_at, second_at)) = addresses() else {
        return;
    };
    // Safety: two ints of client.dll's static data (`find`), which live as
    // long as the module and which only the engine's thread, this one, uses.
    let (value, second) = unsafe {
        (
            std::ptr::read_volatile(value_at as *const i32),
            std::ptr::read_volatile(second_at as *const i32),
        )
    };
    let seen = Seen {
        value,
        second,
        chasing: matches!(
            crate::spectator_target::mode(),
            Some(OBS_CHASE_LOCKED | OBS_CHASE_FREE)
        ),
        holding: HOLDING.load(Ordering::Relaxed),
    };
    let (wanted, holding) = settle(SETTING.on(), seen);
    HOLDING.store(holding, Ordering::Relaxed);
    if wanted == value {
        return;
    }
    // Safety: as the read above.
    unsafe { std::ptr::write_volatile(value_at as *mut i32, wanted) };
    if wanted == 0 && LAST_CLEARED.swap(value, Ordering::Relaxed) != value {
        CLEARED.fetch_add(1, Ordering::Relaxed);
        unsafe { crate::debug::report(&cleared_line(value, value == second)) };
    }
}

/// The log line for a `value` taken out of the view.
fn cleared_line(value: i32, from_director: bool) -> String {
    let whose = if from_director {
        "the auto-director's second target, kept for the chase cameras"
    } else {
        "not this view's own, left by an earlier demo"
    };
    let effect = if value == 3 {
        "; it would have kept the first-person view level"
    } else {
        ""
    };
    format!(
        "spectator_stuck_pitch: cleared g_iUser3 {value} from an HLTV view ({whose}){effect} (#1958)"
    )
}

/// The `ds_debug_status` line, once there is something to say.
pub fn status_line() -> Option<String> {
    let cleared = CLEARED.load(Ordering::Relaxed);
    (cleared > 0).then(|| {
        format!(
            "HLTV stuck pitch fix: {}, cleared {cleared} leftover value(s) this session",
            if SETTING.on() { "on" } else { "off" }
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const IN_EYE: Seen = Seen {
        value: 0,
        second: 0,
        chasing: false,
        holding: false,
    };
    const CHASE: Seen = Seen {
        chasing: true,
        ..IN_EYE
    };

    #[test]
    fn on_by_default() {
        assert!(SETTING.fallback.load(Ordering::Relaxed));
    }

    #[test]
    fn a_leftover_is_cleared_in_every_camera() {
        for view in [IN_EYE, CHASE] {
            // Prone, deployed, the mortar's 3, and a killer in a later slot.
            for value in [1, 2, 3, 13] {
                assert_eq!(settle(true, Seen { value, ..view }), (0, false));
            }
        }
    }

    #[test]
    fn a_view_with_nothing_left_over_is_not_touched() {
        for view in [IN_EYE, CHASE] {
            assert_eq!(settle(true, view), (0, false));
        }
    }

    #[test]
    fn the_chase_cameras_keep_the_directors_second_target() {
        let seen = Seen {
            value: 3,
            second: 3,
            ..CHASE
        };
        assert_eq!(settle(true, seen), (3, false));
    }

    #[test]
    fn the_directors_second_target_comes_back_with_a_chase_camera() {
        let seen = Seen {
            value: 3,
            second: 3,
            ..IN_EYE
        };
        let (value, holding) = settle(true, seen);
        assert_eq!((value, holding), (0, true));
        // Still in-eye on the next frame, then back in chase.
        let next = Seen {
            value,
            holding,
            ..seen
        };
        assert_eq!(settle(true, next), (0, true));
        let chase = Seen {
            chasing: true,
            ..next
        };
        assert_eq!(settle(true, chase), (3, false));
    }

    #[test]
    fn a_director_event_without_a_second_target_ends_the_hold_at_0() {
        let seen = Seen {
            holding: true,
            ..CHASE
        };
        assert_eq!(settle(true, seen), (0, false));
    }

    #[test]
    fn off_leaves_the_games_own_value() {
        let leftover = Seen { value: 3, ..IN_EYE };
        assert_eq!(settle(false, leftover), (3, false));
        // Turned off while the director's target was held: it goes back.
        let held = Seen {
            second: 5,
            holding: true,
            ..IN_EYE
        };
        assert_eq!(settle(false, held), (5, false));
    }

    #[test]
    fn the_log_says_whose_value_it_was() {
        let leftover = cleared_line(3, false);
        assert!(leftover.contains("left by an earlier demo"));
        assert!(leftover.contains("view level"));
        let director = cleared_line(5, true);
        assert!(director.contains("auto-director"));
        assert!(!director.contains("view level"));
    }

    #[test]
    fn the_offsets_sit_on_the_wildcards() {
        for (pattern, at) in [
            (MORTAR_PATTERN, MORTAR_VALUE_AT),
            (DIRECTOR_PATTERN, SECOND_OFFSET_AT),
            (DIRECTOR_PATTERN, DIRECTOR_VALUE_AT),
        ] {
            let tokens: Vec<&str> = pattern.split_whitespace().collect();
            assert!(tokens[at..at + 4].iter().all(|t| *t == "??"), "{pattern}");
            assert_ne!(tokens[at - 1], "??", "{pattern}");
            assert_ne!(tokens[at + 4], "??", "{pattern}");
        }
    }
}
