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
//! A leftover 3 can do worse. When the player's value goes to or from 3,
//! `HUD_ProcessPlayerState` notes the client clock (`gHUD+0x6e278`), and for a
//! second after it the pitch is eased: multiplied by `3t^2 - 2t^3`, `t` the
//! seconds since. In a POV demo under `dem_forcehltv 1` the player in the
//! viewer's slot can overwrite the leftover while the demo loads; the clock
//! then starts again, `t` is far below 0, and the pitch came out in the
//! millions until the clock had caught up.
//!
//! ## What this does
//!
//! While a demo plays as HLTV, [`before_calc_refdef`] sets the value to 0, as
//! it is in a game that has played no POV demo, unless the auto-director put
//! it there and a chase camera, its one rightful reader, is up. The
//! director's target is told from a leftover by `CHudSpectator`'s own copy
//! of it, and is put back when the view goes to a chase camera. A noted clock
//! that would ease the pitch is moved back past the easing ([`past_easing`]):
//! nobody deploys a mortar in an HLTV view. No code is patched. A POV demo
//! under `dem_forcehltv 1` plays as HLTV, so it is covered: its client data
//! is empty, and the value there is a leftover too.
//!
//! In a POV demo played as POV the value is the recorder's own and is never
//! written, but a noted clock ahead of the client's is moved back too (#1970):
//! a jump past the demo's end takes the clock below 0, under the 0 each load
//! notes, and the pitch came out near 10^12. Only a clock more than
//! [`POV_AHEAD_SECONDS`] ahead is moved: a real mortar is never noted more
//! than a frame's step back ahead of the clock, and closer than that the game
//! amplifies nothing, so a recorded easing is drawn as stock. Live play is
//! never touched.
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

/// `V_CalcNormalRefdef` asking the mortar check, then when the mortar was last
/// deployed or put away (`+0x4ffbc`): `mov ecx, gHUD; call <mortar check>;
/// test al, al; je; call [GetClientTime]; fstp [esp+0x7c]; mov ecx, gHUD;
/// call <the noted clock>`.
const EASING_PATTERN: &str = "B9 ?? ?? ?? ?? E8 ?? ?? ?? ?? 84 C0 74 45 FF 15 ?? ?? ?? ?? \
                              D9 5C 24 7C B9 ?? ?? ?? ?? E8 ?? ?? ?? ??";
/// Where the HUD's address sits in [`EASING_PATTERN`].
const EASING_HUD_AT: usize = 1;
/// Where the two calls' `rel32`s sit in [`EASING_PATTERN`].
const EASING_MORTAR_REL_AT: usize = 6;
const EASING_NOTED_REL_AT: usize = 30;
/// The function that reads the noted clock: `fld dword [ecx+disp32]; ret`.
const NOTED_START: [u8; 2] = [0xd9, 0x81];
/// Where its offset in the HUD sits.
const NOTED_OFFSET_AT: usize = 2;
/// How long the game eases the pitch for, and how far back a noted clock is
/// moved: twice that, clear of any rounding.
const EASING_SECONDS: f32 = 1.0;
const PAST_EASING: f32 = 2.0 * EASING_SECONDS;
/// How far a noted clock may be ahead of a POV demo's before it is moved
/// back. A POV demo's clock (almost) never steps back (#927); the steps back
/// measured, in HLTV demos, are 1 to 17 ms (`docs/goldsrc_dod_quirks.md`), so
/// a real mortar's clock is never this far ahead; for `t` down to minus this,
/// `3t^2 - 2t^3` is at most 1, so nothing is thrown off.
const POV_AHEAD_SECONDS: f32 = 0.5;

/// `g_iUser3`'s address, resolved against [`SCANNED_BASE`]; 0 when not found.
static VALUE: AtomicUsize = AtomicUsize::new(0);
/// The address of the spectator HUD's copy of the director's second target.
static SECOND: AtomicUsize = AtomicUsize::new(0);
/// The address of the clock noted when the mortar was last deployed or put
/// away.
static NOTED: AtomicUsize = AtomicUsize::new(0);
/// The `client.dll` base the three were looked for in (found or not).
static SCANNED_BASE: AtomicUsize = AtomicUsize::new(0);

/// Whether the director's second target is being kept out of the view.
static HOLDING: AtomicBool = AtomicBool::new(false);
/// What was cleared, for the log and `ds_debug_status`.
static TALLY: Tally = Tally::new();

/// How the demo plays, for the mortar's clock.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Playback {
    /// An HLTV demo, or a POV demo under `dem_forcehltv 1`.
    Hltv,
    /// A POV demo played as POV: the recorder's own mortar is eased.
    Pov,
}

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

/// What to set the noted clock to so the pitch isn't wrongly eased at client
/// time `now`, or `None` when it is left alone. In an HLTV view no easing is
/// right: each load notes 0, so a clock under [`EASING_SECONDS`] is eased by
/// too, with no leftover. In a POV demo only a noted clock more than
/// [`POV_AHEAD_SECONDS`] ahead of `now` is wrong: the recorder's own mortar
/// is never noted further ahead than a frame's step back of the clock (#1970).
fn past_easing(playback: Playback, noted: f32, now: f32) -> Option<f32> {
    let wrong = match playback {
        Playback::Hltv => now - noted < EASING_SECONDS,
        Playback::Pov => noted - now > POV_AHEAD_SECONDS,
    };
    wrong.then_some(now - PAST_EASING)
}

/// What was cleared. A leftover is logged once per value and demo. The
/// director's target is logged once per demo: each of its events writes the
/// value again, so a directed demo would fill the log.
struct Tally {
    /// The last leftover logged in this demo; 0 for none.
    last_leftover: AtomicI32,
    /// Whether the director's target was logged in this demo.
    director_logged: AtomicBool,
    /// Whether a noted clock moved back was logged in this demo.
    easing_logged: AtomicBool,
    /// How many leftovers were logged this session.
    leftovers: AtomicU32,
    /// How many times the director's target was taken out this session.
    director: AtomicU32,
    /// How many times the noted clock was moved back this session.
    easings: AtomicU32,
}

impl Tally {
    const fn new() -> Self {
        Self {
            last_leftover: AtomicI32::new(0),
            director_logged: AtomicBool::new(false),
            easing_logged: AtomicBool::new(false),
            leftovers: AtomicU32::new(0),
            director: AtomicU32::new(0),
            easings: AtomicU32::new(0),
        }
    }

    /// Starts a demo: what it clears is logged again.
    fn new_demo(&self) {
        self.last_leftover.store(0, Ordering::Relaxed);
        self.director_logged.store(false, Ordering::Relaxed);
        self.easing_logged.store(false, Ordering::Relaxed);
    }

    /// Counts a noted clock moved back; the line to log, if it is due: once
    /// per demo.
    fn easing_stopped(&self, playback: Playback, noted: f32, now: f32) -> Option<String> {
        self.easings.fetch_add(1, Ordering::Relaxed);
        (!self.easing_logged.swap(true, Ordering::Relaxed))
            .then(|| easing_line(playback, noted, now))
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
        let easings = self.easings.load(Ordering::Relaxed);
        (leftovers > 0 || director > 0 || easings > 0).then(|| {
            format!(
                "Stuck pitch fix: {}, this session cleared {leftovers} leftover value(s), kept the auto-director's target out of the view {director} time(s) and stopped {easings} mortar easing(s)",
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
    /// The mortar check, from its pattern and from the view code's call.
    mortar: usize,
    mortar_called: usize,
    /// The clock noted when the mortar was last deployed or put away.
    noted: usize,
}

/// The addresses to use.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Addresses {
    /// `g_iUser3`.
    value: usize,
    /// The spectator HUD's copy of the director's second target.
    second: usize,
    /// The clock noted when the mortar was last deployed or put away.
    noted: usize,
}

/// Whether `len` bytes at `rva` lie in a module of `image_size` bytes.
fn fits(rva: usize, len: usize, image_size: usize) -> bool {
    rva.checked_add(len).is_some_and(|end| end <= image_size)
}

/// The addresses to use, or why `found` can't be trusted: the three
/// observer values sit side by side, and everything lies in the client's own
/// `image_size` bytes from `base`.
fn agree(base: usize, image_size: usize, found: &Found) -> Result<Addresses, String> {
    let Found {
        value,
        written,
        target,
        hud,
        offset,
        mortar,
        mortar_called,
        noted,
    } = *found;
    if value != written || value != target + 4 {
        return Err(format!(
            "the mortar check reads +{:#x}, the director writes +{:#x} and the camera's target is at +{:#x}",
            value.wrapping_sub(base),
            written.wrapping_sub(base),
            target.wrapping_sub(base)
        ));
    }
    if mortar != mortar_called {
        return Err(format!(
            "the view code calls +{:#x}, not the mortar check at +{:#x}",
            mortar_called.wrapping_sub(base),
            mortar.wrapping_sub(base)
        ));
    }
    let second = hud.wrapping_add(offset);
    for (what, at) in [
        ("g_iUser3", value),
        ("the director's second target", second),
        ("the mortar's clock", noted),
    ] {
        let rva = at.wrapping_sub(base);
        if !fits(rva, size_of::<i32>(), image_size) {
            return Err(format!("{what} at +{rva:#x} is outside client.dll"));
        }
    }
    Ok(Addresses {
        value,
        second,
        noted,
    })
}

/// The addresses to use in the client loaded at `base`, or why they can't be
/// trusted.
fn find(base: usize) -> Result<Addresses, String> {
    let hud = crate::spectator_target::spectator_hud(base)?;
    let (_, target) = crate::spectator_target::camera_addresses(base);
    // Safety: `base` is client.dll's, mapped for the session, and every read
    // lies inside a pattern that matched in its code, or in a function that
    // code calls, checked to lie in the module.
    let (found, image_size) = unsafe {
        let mortar = scan::find_unique(base, MORTAR_PATTERN)
            .map_err(|why| format!("the mortar check -- {why}"))?;
        let director = scan::find_unique(base, DIRECTOR_PATTERN)
            .map_err(|why| format!("the director's second target -- {why}"))?;
        let size = crate::pe::image_size(base as *mut u8).ok_or("client.dll's size is unknown")?;
        let easing = scan::find_unique(base, EASING_PATTERN)
            .map_err(|why| format!("the view's mortar easing -- {why}"))?;
        let found = Found {
            value: read_u32(mortar + MORTAR_VALUE_AT),
            written: read_u32(director + DIRECTOR_VALUE_AT),
            target,
            hud,
            offset: read_u32(director + SECOND_OFFSET_AT),
            mortar,
            mortar_called: call_target(easing + EASING_MORTAR_REL_AT),
            noted: read_u32(easing + EASING_HUD_AT).wrapping_add(noted_offset(
                base,
                size,
                call_target(easing + EASING_NOTED_REL_AT),
            )?),
        };
        (found, size)
    };
    agree(base, image_size, &found)
}

/// The noted clock's offset in the HUD, out of the `function` that reads it.
///
/// # Safety
///
/// `base` must be a mapped module's, `image_size` bytes long.
unsafe fn noted_offset(base: usize, image_size: usize, function: usize) -> Result<usize, String> {
    let rva = function.wrapping_sub(base);
    if !fits(rva, NOTED_OFFSET_AT + size_of::<u32>(), image_size) {
        return Err(format!(
            "the mortar's clock is read outside client.dll, at +{rva:#x}"
        ));
    }
    // Safety: inside the module (above).
    let start = unsafe { std::ptr::read_unaligned(function as *const [u8; 2]) };
    if start != NOTED_START {
        return Err(format!("+{rva:#x} does not read the mortar's clock"));
    }
    // Safety: as above.
    Ok(unsafe { read_u32(function + NOTED_OFFSET_AT) })
}

/// Where the call whose `rel32` is at `at` goes.
///
/// # Safety
///
/// `at` must be readable for four bytes.
unsafe fn call_target(at: usize) -> usize {
    let rel = unsafe { std::ptr::read_unaligned(at as *const i32) };
    (at + size_of::<i32>()).wrapping_add_signed(rel as isize)
}

/// # Safety
///
/// `at` must be readable for four bytes.
unsafe fn read_u32(at: usize) -> usize {
    (unsafe { std::ptr::read_unaligned(at as *const u32) }) as usize
}

/// The addresses, looked for once per loaded `client.dll`; `None` when this
/// client isn't the one checked (said once in the log).
fn addresses() -> Option<Addresses> {
    let base = engine::client_module_base()?;
    if SCANNED_BASE.swap(base, Ordering::AcqRel) != base {
        let found = find(base);
        if let Err(why) = &found {
            unsafe {
                crate::debug::report(&format!(
                    "spectator_stuck_pitch: not installed -- an HLTV demo's view may stay level after a POV demo, and a jump past a demo's end may throw its pitch off: {why}"
                ))
            };
        }
        match found {
            Ok(found) => {
                VALUE.store(found.value, Ordering::Release);
                SECOND.store(found.second, Ordering::Release);
                NOTED.store(found.noted, Ordering::Release);
            }
            Err(_) => VALUE.store(0, Ordering::Release),
        }
    }
    let value = VALUE.load(Ordering::Acquire);
    (value != 0).then(|| Addresses {
        value,
        second: SECOND.load(Ordering::Acquire),
        noted: NOTED.load(Ordering::Acquire),
    })
}

/// Runs before `client.dll`'s own `V_CalcRefdef` for the main view, on the
/// engine's thread: writes `g_iUser3` when an HLTV view holds a value that
/// isn't its own, and moves back a mortar's clock that would throw the pitch
/// off. In a POV demo played as POV only the clock is written; in live play
/// nothing.
pub fn before_calc_refdef() {
    let playback = if engine::spectating_a_demo() {
        Playback::Hltv
    } else if engine::playing_demo() {
        Playback::Pov
    } else {
        HOLDING.store(false, Ordering::Relaxed);
        return;
    };
    if playback == Playback::Pov {
        HOLDING.store(false, Ordering::Relaxed);
    }
    let Some(at) = addresses() else {
        return;
    };
    let on = SETTING.on();
    if on && let Some(now) = engine::engine_client_time() {
        stop_easing(playback, at.noted as *mut f32, now);
    }
    if playback == Playback::Pov {
        return;
    }
    // Safety: two ints of client.dll's static data (`find`), which live as
    // long as the module and which only the engine's thread, this one, uses.
    let (value, second) = unsafe {
        (
            std::ptr::read_volatile(at.value as *const i32),
            std::ptr::read_volatile(at.second as *const i32),
        )
    };
    let seen = Seen {
        value,
        second,
        chasing: crate::spectator_target::is_chase(crate::spectator_target::mode()),
        holding: HOLDING.load(Ordering::Relaxed),
    };
    let (wanted, holding) = settle(on, seen);
    HOLDING.store(holding, Ordering::Relaxed);
    if wanted == value {
        return;
    }
    // Safety: as the read above.
    unsafe { std::ptr::write_volatile(at.value as *mut i32, wanted) };
    if wanted == 0
        && let Some(line) = TALLY.cleared(value, value == second)
    {
        unsafe { crate::debug::report(&line) };
    }
}

/// Moves the clock at `noted_at` back when the game would wrongly ease the
/// pitch by it at client time `now`.
fn stop_easing(playback: Playback, noted_at: *mut f32, now: f32) {
    // Safety: a float of client.dll's static data, as the ints in
    // `before_calc_refdef`.
    let noted = unsafe { std::ptr::read_volatile(noted_at) };
    let Some(moved) = past_easing(playback, noted, now) else {
        return;
    };
    // Safety: as the read above.
    unsafe { std::ptr::write_volatile(noted_at, moved) };
    if let Some(line) = TALLY.easing_stopped(playback, noted, now) {
        unsafe { crate::debug::report(&line) };
    }
}

/// Called by `demo_seek::demo_started`, once a `viewdemo` or `playdemo` ran.
pub fn demo_started() {
    TALLY.new_demo();
}

/// The log line for a mortar's clock moved back.
fn easing_line(playback: Playback, noted: f32, now: f32) -> String {
    match playback {
        Playback::Hltv => format!(
            "spectator_stuck_pitch: the game took an HLTV view for one leaving a mortar at {noted:.2} s, with the clock at {now:.2} s; its pitch is left as recorded (#1958)"
        ),
        Playback::Pov => format!(
            "spectator_stuck_pitch: a POV demo's clock is at {now:.2} s, behind the mortar's at {noted:.2} s (after a jump past the demo's end, or a load); its pitch is not eased (#1970)"
        ),
    }
}

/// The log line for a `value` taken out of the view.
fn cleared_line(value: i32, from_director: bool) -> String {
    let whose = if from_director {
        "the auto-director's second target, kept for the chase cameras"
    } else {
        "not this view's own: left by an earlier demo or director event"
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
        assert!(leftover.contains("left by an earlier demo or director event"));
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
            (EASING_PATTERN, EASING_HUD_AT),
            (EASING_PATTERN, EASING_MORTAR_REL_AT),
            (EASING_PATTERN, EASING_NOTED_REL_AT),
        ] {
            let tokens: Vec<&str> = pattern.split_whitespace().collect();
            assert!(tokens[at..at + 4].iter().all(|t| *t == "??"), "{pattern}");
            assert_ne!(tokens[at - 1], "??", "{pattern}");
            assert_ne!(tokens.get(at + 4), Some(&"??"), "{pattern}");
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
        mortar: BASE + 0x2_2bf0,
        mortar_called: BASE + 0x2_2bf0,
        noted: BASE + 0x17_6328,
    };

    #[test]
    fn addresses_that_agree_are_used() {
        assert_eq!(
            agree(BASE, IMAGE, &FOUND),
            Ok(Addresses {
                value: BASE + 0xe_88dc,
                second: BASE + 0x11_78d0,
                noted: BASE + 0x17_6328,
            })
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
    fn view_code_that_calls_another_check_is_refused() {
        let found = Found {
            mortar_called: BASE + 0x2_2bc0,
            ..FOUND
        };
        let why = agree(BASE, IMAGE, &found).expect_err("refused");
        assert!(why.contains("+0x22bc0"), "{why}");
    }

    #[test]
    fn a_mortar_clock_outside_the_client_is_refused() {
        for noted in [BASE - 4, BASE + IMAGE - 3, BASE + IMAGE] {
            let found = Found { noted, ..FOUND };
            assert!(agree(BASE, IMAGE, &found).is_err(), "{noted:#x}");
        }
    }

    #[test]
    fn the_mortar_clocks_offset_is_read_only_from_the_code_checked() {
        let offset_in = |code: &[u8]| {
            let base = code.as_ptr() as usize;
            // Safety: `code` stands in for the module, whole.
            unsafe { noted_offset(base, code.len(), base) }
        };
        assert_eq!(
            offset_in(&[0xd9, 0x81, 0x78, 0xe2, 0x06, 0x00, 0xc3]),
            Ok(0x6_e278)
        );
        assert!(offset_in(&[0xd9, 0x86, 0x78, 0xe2, 0x06, 0x00, 0xc3]).is_err());
        assert!(offset_in(&[0xd9, 0x81, 0x78]).is_err());
    }

    /// 52.93 s noted during a load, then the clock at 12.09 s: what the game
    /// showed. Below 0: a jump past a demo's end.
    #[test]
    fn a_noted_clock_never_eases_an_hltv_view() {
        for (noted, now) in [(52.93, 12.09), (52.93, 53.5), (0.0, -7930.4), (0.0, 0.5)] {
            let moved = past_easing(Playback::Hltv, noted, now).expect("it would be eased");
            assert!(now - moved >= EASING_SECONDS, "{noted} at {now}");
            assert_eq!(past_easing(Playback::Hltv, moved, now), None);
        }
    }

    #[test]
    fn a_clock_the_game_would_not_ease_by_is_left_alone() {
        for playback in [Playback::Hltv, Playback::Pov] {
            for (noted, now) in [(0.0, 1.0), (0.0, 33.0), (52.93, 54.0)] {
                assert_eq!(past_easing(playback, noted, now), None, "{noted} at {now}");
            }
        }
    }

    /// -7,859 s and -7,860 s: the client clock measured on the two engine
    /// builds after a `dem_jump` past a POV demo's end, the noted clock the 0
    /// each load writes (#1970).
    #[test]
    fn a_noted_clock_ahead_of_a_pov_demos_clock_is_moved_back() {
        for (noted, now) in [(0.0, -7859.0), (0.0, -7860.0), (52.93, 12.09), (0.0, -0.51)] {
            let moved = past_easing(Playback::Pov, noted, now).expect("it is ahead");
            assert!(now - moved >= EASING_SECONDS, "{noted} at {now}");
            assert_eq!(past_easing(Playback::Pov, moved, now), None);
        }
        // At the margin and inside it: left as stock draws it.
        for (noted, now) in [(0.0, -POV_AHEAD_SECONDS), (0.0, -0.25)] {
            assert_eq!(
                past_easing(Playback::Pov, noted, now),
                None,
                "{noted} at {now}"
            );
        }
    }

    /// The recorder's own mortar, deployed or put away at 30 s: the second
    /// of easing after it is what the recording showed. 29.983 s: the clock
    /// stepped back 17 ms on the next frame, the most measured, in an HLTV
    /// demo (#927).
    #[test]
    fn a_pov_demos_own_mortar_easing_is_kept() {
        for now in [30.0, 30.25, 30.5, 30.99, 29.999, 29.983] {
            assert_eq!(past_easing(Playback::Pov, 30.0, now), None, "at {now}");
        }
    }

    #[test]
    fn the_log_says_why_the_clock_moved() {
        let hltv = easing_line(Playback::Hltv, 52.93, 12.09);
        assert!(
            hltv.contains("HLTV view") && hltv.contains("#1958"),
            "{hltv}"
        );
        let pov = easing_line(Playback::Pov, 0.0, -7859.0);
        assert!(
            pov.contains("POV demo") && pov.contains("-7859.00 s"),
            "{pov}"
        );
        assert!(pov.contains("#1970"), "{pov}");
        assert!(
            pov.contains("a jump past the demo's end, or a load"),
            "{pov}"
        );
    }

    #[test]
    fn a_stopped_easing_is_logged_once_per_demo_and_counted() {
        let tally = Tally::new();
        assert!(tally.easing_stopped(Playback::Hltv, 52.93, 12.09).is_some());
        assert_eq!(tally.easing_stopped(Playback::Pov, 0.0, -7859.0), None);
        tally.new_demo();
        assert!(tally.easing_stopped(Playback::Pov, 0.0, -7859.0).is_some());
        let line = tally.status_line(true).expect("something was stopped");
        assert!(line.starts_with("Stuck pitch fix: on,"), "{line}");
        assert!(line.contains("stopped 3 mortar easing(s)"), "{line}");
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

    /// The client clock the fake engine gives.
    const NOW: f32 = 12.0;

    unsafe extern "C" fn client_time() -> f32 {
        NOW
    }

    /// Runs the real [`before_calc_refdef`] over a made-up client, whose
    /// addresses count as found, and a fake engine.
    fn only_demos_are_written() {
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
        unsafe {
            (*table).p_demo_api = demo;
            (*table).pfn_get_client_time = client_time;
        }
        engine::set_engfuncs_for_test(table);

        let client = Box::leak(vec![0i32; IMAGE / size_of::<i32>()].into_boxed_slice());
        let base = client.as_mut_ptr() as usize;
        let (mode_at, target_at) = crate::spectator_target::camera_addresses(base);
        let value_at = target_at + 4;
        engine::set_client_module_for_test(base as *mut _);
        SCANNED_BASE.store(base, Ordering::Release);
        VALUE.store(value_at, Ordering::Release);
        SECOND.store(base + 0x11_78d0, Ordering::Release);
        let noted_at = base + 0x17_6328;
        NOTED.store(noted_at, Ordering::Release);

        const AHEAD: f32 = 52.93;
        // The recorder's own mortar, half a second into its easing.
        const OWN: f32 = NOW - 0.5;
        for (spectating, in_demo, noted, left, moved) in [
            (0, 1, AHEAD, 3, NOW - PAST_EASING), // a POV demo, clock behind
            (0, 1, OWN, 3, OWN),                 // a POV demo's own mortar
            (0, 0, AHEAD, 3, AHEAD),             // live play
            (1, 0, AHEAD, 3, AHEAD),             // a live HLTV
            (1, 1, AHEAD, 0, NOW - PAST_EASING), // an HLTV demo
            (1, 1, OWN, 0, NOW - PAST_EASING),   // no mortar in HLTV
        ] {
            SPECTATE_ONLY.store(spectating, Ordering::Relaxed);
            PLAYING.store(in_demo, Ordering::Relaxed);
            // Safety: inside `client`, used by this thread only.
            let after = unsafe {
                *(mode_at as *mut i32) = 4;
                *(value_at as *mut i32) = 3;
                *(noted_at as *mut f32) = noted;
                before_calc_refdef();
                (*(value_at as *const i32), *(noted_at as *const f32))
            };
            assert_eq!(
                after,
                (left, moved),
                "spectate-only {spectating}, demo {in_demo}, noted {noted}"
            );
        }

        // Switched off: `0` is the stock game, so a POV demo's clock ahead is
        // left where it is. Leaked, so nothing can see a dangling pointer.
        let cvar: *mut engine::CvarSPartial = Box::leak(Box::new(engine::CvarSPartial {
            name: std::ptr::null(),
            string: std::ptr::null(),
            flags: 0,
            value: 0.0,
            next: std::ptr::null_mut(),
        }));
        SETTING.set_cvar(cvar);
        SPECTATE_ONLY.store(0, Ordering::Relaxed);
        PLAYING.store(1, Ordering::Relaxed);
        // Safety: inside `client`, used by this thread only.
        let after = unsafe {
            *(value_at as *mut i32) = 3;
            *(noted_at as *mut f32) = AHEAD;
            before_calc_refdef();
            (*(value_at as *const i32), *(noted_at as *const f32))
        };
        assert_eq!(after, (3, AHEAD), "a POV demo with the switch at 0");
        SETTING.set_cvar(std::ptr::null_mut());
    }

    #[test]
    fn live_play_is_never_written_and_a_pov_demo_only_by_its_clock() {
        crate::own_process::in_own_process(
            "spectator_stuck_pitch::tests::live_play_is_never_written_and_a_pov_demo_only_by_its_clock",
            only_demos_are_written,
        );
    }
}
