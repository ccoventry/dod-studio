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
//! patched. A POV demo played as POV and live play are never touched: the
//! value is the player's own there. A POV demo under `dem_forcehltv 1` plays
//! as HLTV, so it is covered: its client data is empty, and the value there
//! is a leftover too.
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

/// `g_iUser3`'s address, resolved against [`SCANNED_BASE`]; 0 when not found.
static VALUE: AtomicUsize = AtomicUsize::new(0);
/// The address of the spectator HUD's copy of the director's second target.
static SECOND: AtomicUsize = AtomicUsize::new(0);
/// The `client.dll` base the two were looked for in (found or not).
static SCANNED_BASE: AtomicUsize = AtomicUsize::new(0);

/// Whether the director's second target is being kept out of the view.
static HOLDING: AtomicBool = AtomicBool::new(false);
/// What was cleared, for the log and `ds_debug_status`.
static TALLY: Tally = Tally::new();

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

/// What was cleared. A leftover is logged once per value and demo. The
/// director's target is logged once per demo: each of its events writes the
/// value again, so a directed demo would fill the log.
struct Tally {
    /// The last leftover logged in this demo; 0 for none.
    last_leftover: AtomicI32,
    /// Whether the director's target was logged in this demo.
    director_logged: AtomicBool,
    /// How many leftovers were logged this session.
    leftovers: AtomicU32,
    /// How many times the director's target was taken out this session.
    director: AtomicU32,
}

impl Tally {
    const fn new() -> Self {
        Self {
            last_leftover: AtomicI32::new(0),
            director_logged: AtomicBool::new(false),
            leftovers: AtomicU32::new(0),
            director: AtomicU32::new(0),
        }
    }

    /// Starts a demo: what it clears is logged again.
    fn new_demo(&self) {
        self.last_leftover.store(0, Ordering::Relaxed);
        self.director_logged.store(false, Ordering::Relaxed);
    }

    /// Counts a `value` taken out of the view; the line to log, if it is due.
    fn cleared(&self, value: i32, from_director: bool) -> Option<String> {
        let due = if from_director {
            self.director.fetch_add(1, Ordering::Relaxed);
            !self.director_logged.swap(true, Ordering::Relaxed)
        } else {
            let new = self.last_leftover.swap(value, Ordering::Relaxed) != value;
            self.leftovers.fetch_add(u32::from(new), Ordering::Relaxed);
            new
        };
        due.then(|| cleared_line(value, from_director))
    }

    /// The `ds_debug_status` line, once there is something to say.
    fn status_line(&self, on: bool) -> Option<String> {
        let leftovers = self.leftovers.load(Ordering::Relaxed);
        let director = self.director.load(Ordering::Relaxed);
        (leftovers > 0 || director > 0).then(|| {
            format!(
                "HLTV stuck pitch fix: {}, this session cleared {leftovers} leftover value(s) and kept the auto-director's target out of the view {director} time(s)",
                if on { "on" } else { "off" }
            )
        })
    }
}

/// What the client's code says about where things are.
struct Found {
    /// `g_iUser3`, from the mortar check.
    value: usize,
    /// `g_iUser3`, from the director's store.
    written: usize,
    /// `g_iUser2`, `spectator_target`'s.
    target: usize,
    /// The spectator HUD.
    hud: usize,
    /// The director's second target's offset in it.
    offset: usize,
}

/// The two addresses to use, or why `found` can't be trusted: the three
/// observer values sit side by side, and everything lies in the client's own
/// `image_size` bytes from `base`.
fn agree(base: usize, image_size: usize, found: &Found) -> Result<(usize, usize), String> {
    let Found {
        value,
        written,
        target,
        hud,
        offset,
    } = *found;
    if value != written || value != target + 4 {
        return Err(format!(
            "the mortar check reads +{:#x}, the director writes +{:#x} and the camera's target is at +{:#x}",
            value.wrapping_sub(base),
            written.wrapping_sub(base),
            target.wrapping_sub(base)
        ));
    }
    let second = hud.wrapping_add(offset);
    for (what, at) in [
        ("g_iUser3", value),
        ("the director's second target", second),
    ] {
        let rva = at.wrapping_sub(base);
        if rva > image_size.saturating_sub(size_of::<i32>()) {
            return Err(format!("{what} at +{rva:#x} is outside client.dll"));
        }
    }
    Ok((value, second))
}

/// The addresses of `g_iUser3` and of the director's second target, or why
/// they can't be trusted.
fn find(base: usize) -> Result<(usize, usize), String> {
    let hud = crate::spectator_target::spectator_hud(base)?;
    let (_, target) = crate::spectator_target::camera_addresses(base);
    // Safety: `base` is client.dll's, mapped for the session, and every read
    // lies inside a pattern that matched in its code.
    let (found, image_size) = unsafe {
        let mortar = scan::find_unique(base, MORTAR_PATTERN)
            .map_err(|why| format!("the mortar check -- {why}"))?;
        let director = scan::find_unique(base, DIRECTOR_PATTERN)
            .map_err(|why| format!("the director's second target -- {why}"))?;
        let found = Found {
            value: read_u32(mortar + MORTAR_VALUE_AT),
            written: read_u32(director + DIRECTOR_VALUE_AT),
            target,
            hud,
            offset: read_u32(director + SECOND_OFFSET_AT),
        };
        let size = crate::pe::image_size(base as *mut u8).ok_or("client.dll's size is unknown")?;
        (found, size)
    };
    agree(base, image_size, &found)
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
/// isn't its own. Does nothing in a POV demo played as POV or in live play.
pub fn before_calc_refdef() {
    if !engine::spectating_a_demo() {
        HOLDING.store(false, Ordering::Relaxed);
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
        chasing: crate::spectator_target::is_chase(crate::spectator_target::mode()),
        holding: HOLDING.load(Ordering::Relaxed),
    };
    let (wanted, holding) = settle(SETTING.on(), seen);
    HOLDING.store(holding, Ordering::Relaxed);
    if wanted == value {
        return;
    }
    // Safety: as the read above.
    unsafe { std::ptr::write_volatile(value_at as *mut i32, wanted) };
    if wanted == 0
        && let Some(line) = TALLY.cleared(value, value == second)
    {
        unsafe { crate::debug::report(&line) };
    }
}

/// Called by `demo_seek::demo_started`, once a `viewdemo` or `playdemo` ran.
pub fn demo_started() {
    TALLY.new_demo();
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
    TALLY.status_line(SETTING.on())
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

    const BASE: usize = 0x190_0000;
    const IMAGE: usize = 0x20_0000;
    const FOUND: Found = Found {
        value: BASE + 0xe_88dc,
        written: BASE + 0xe_88dc,
        target: BASE + 0xe_88d8,
        hud: BASE + 0x11_5da8,
        offset: 0x1b28,
    };

    #[test]
    fn addresses_that_agree_are_used() {
        assert_eq!(
            agree(BASE, IMAGE, &FOUND),
            Ok((BASE + 0xe_88dc, BASE + 0x11_78d0))
        );
    }

    #[test]
    fn addresses_that_disagree_are_refused() {
        let elsewhere = BASE + 0xe_88e0;
        for found in [
            // The mortar check and the director name different addresses.
            Found {
                written: elsewhere,
                ..FOUND
            },
            Found {
                value: elsewhere,
                ..FOUND
            },
            // They name the same one, but not the one after the target.
            Found {
                value: elsewhere,
                written: elsewhere,
                ..FOUND
            },
        ] {
            let why = agree(BASE, IMAGE, &found).expect_err("refused");
            assert!(why.contains("+0xe88e0"), "{why}");
        }
    }

    #[test]
    fn a_second_target_outside_the_client_is_refused() {
        let last = IMAGE - 4 - (FOUND.hud - BASE);
        let with = |offset| agree(BASE, IMAGE, &Found { offset, ..FOUND });
        assert!(with(last).is_ok());
        for offset in [last + 1, IMAGE, usize::MAX - FOUND.hud] {
            assert!(with(offset).is_err(), "{offset:#x}");
        }
    }

    #[test]
    fn a_leftover_is_logged_once_per_value_and_demo() {
        let tally = Tally::new();
        assert!(tally.cleared(3, false).is_some());
        assert_eq!(tally.cleared(3, false), None);
        assert!(tally.cleared(5, false).is_some());
        tally.new_demo();
        assert!(tally.cleared(5, false).is_some());
    }

    #[test]
    fn a_director_target_held_back_is_logged_once() {
        let tally = Tally::new();
        assert!(tally.cleared(3, true).is_some());
        for second in [5, 3, 7] {
            assert_eq!(tally.cleared(second, true), None);
        }
        // A leftover in the same demo still gets its own line.
        assert!(tally.cleared(5, false).is_some());
        tally.new_demo();
        assert!(tally.cleared(3, true).is_some());
    }

    #[test]
    fn the_status_line_counts_leftovers_and_director_targets_apart() {
        let tally = Tally::new();
        assert_eq!(tally.status_line(true), None);
        tally.cleared(3, false);
        for second in [3, 5, 7] {
            tally.cleared(second, true);
        }
        let line = tally.status_line(true).expect("something was cleared");
        assert!(line.contains("cleared 1 leftover value(s)"), "{line}");
        assert!(line.contains("out of the view 3 time(s)"), "{line}");
    }

    static SPECTATE_ONLY: AtomicI32 = AtomicI32::new(0);
    static PLAYING: AtomicI32 = AtomicI32::new(0);

    unsafe extern "C" fn spectate_only() -> i32 {
        SPECTATE_ONLY.load(Ordering::Relaxed)
    }

    unsafe extern "C" fn playing() -> i32 {
        PLAYING.load(Ordering::Relaxed)
    }

    /// Runs the real [`before_calc_refdef`] over a made-up client, whose
    /// addresses count as found, and a fake engine.
    fn only_a_demo_played_as_hltv_is_written() {
        let demo = Box::leak(Box::new(engine::DemoApiPartial {
            is_recording: playing,
            is_playingback: playing,
        }));
        // Every slot the fix does not use holds a function too: the table's
        // function pointers may not be null.
        const SLOTS: usize = size_of::<engine::ClEngineFuncsPartial>() / size_of::<usize>();
        let slots = Box::leak(Box::new([spectate_only as *const () as usize; SLOTS]));
        let table = slots.as_mut_ptr().cast::<engine::ClEngineFuncsPartial>();
        // Safety: a table of the right size, all its slots filled.
        unsafe { (*table).p_demo_api = demo };
        engine::set_engfuncs_for_test(table);

        let client = Box::leak(vec![0i32; IMAGE / size_of::<i32>()].into_boxed_slice());
        let base = client.as_mut_ptr() as usize;
        let (mode_at, target_at) = crate::spectator_target::camera_addresses(base);
        let value_at = target_at + 4;
        engine::set_client_module_for_test(base as *mut _);
        SCANNED_BASE.store(base, Ordering::Release);
        VALUE.store(value_at, Ordering::Release);
        SECOND.store(base + 0x11_78d0, Ordering::Release);

        for (spectating, in_demo, left) in [
            (0, 1, 3), // a POV demo
            (0, 0, 3), // live play
            (1, 0, 3), // a live HLTV
            (1, 1, 0), // an HLTV demo
        ] {
            SPECTATE_ONLY.store(spectating, Ordering::Relaxed);
            PLAYING.store(in_demo, Ordering::Relaxed);
            // Safety: ints inside `client`, used by this thread only.
            let value = unsafe {
                *(mode_at as *mut i32) = 4;
                *(value_at as *mut i32) = 3;
                before_calc_refdef();
                *(value_at as *const i32)
            };
            assert_eq!(value, left, "spectate-only {spectating}, demo {in_demo}");
        }
    }

    #[test]
    fn a_pov_demo_and_live_play_are_never_written() {
        crate::own_process::in_own_process(
            "spectator_stuck_pitch::tests::a_pov_demo_and_live_play_are_never_written",
            only_a_demo_played_as_hltv_is_written,
        );
    }
}
