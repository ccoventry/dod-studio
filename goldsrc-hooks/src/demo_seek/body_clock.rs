//! A dead body's clock: what `client.dll` keeps of when a body was made, when
//! it sinks and when it ends, and how to set it to another age (#1601).
//!
//! The maker (`+0x4aa0`, called from the `ClCorpse` message) asks the engine
//! for a temporary effect and gives it:
//!
//! - `curstate.fuser2`: the HUD's clock (`gHUD.m_flTime`) plus
//!   [`SETTLE_SECONDS`]. The body starts to sink `cl_corpsestay` seconds
//!   after that. (`fuser1` gets the same time; neither the callback nor
//!   `HUD_TempEntUpdate` reads it.)
//! - `die`: `fuser2` plus `cl_corpsestay` plus [`SINK_SECONDS`], when the
//!   effect is freed.
//! - the callback at `+0x4a30`, which nothing else has. Once the client's
//!   clock is past `fuser2 + cl_corpsestay` it takes [`SINK_SPEED`] units a
//!   second off `entity.origin.z`.
//!
//! It also keeps up to [`MAX_BODIES`] bodies in a table of its own. The loop at
//! `+0x4a05` clears the table by setting each one's `die` to 0
//! ([`ended_by_the_game`]); what calls it was not traced, a new round being the
//! likely one. A body that finds the table full gets a `die` of 6 s on whatever
//! `cl_corpsestay` says, so it vanishes before it sinks: a stepped seek, which
//! replays a whole demo's bodies in a second or two, ran into that too.
//!
//! `client.dll` is the same file on every supported install.
//! `tools/verify_body_offsets.py` checks all of this against it.

use crate::engine::{self, TempEntS};

/// The start of the body callback, `+0x4a30`: `cl_corpsestay + fuser2`
/// against the clock, then the sinking. The wildcards are the addresses of
/// `cl_corpsestay` and two constants.
const CALLBACK_PATTERN: &str = "A1 ?? ?? ?? ?? 85 C0 74 05 D9 40 0C EB 06 D9 05 ?? ?? ?? ?? \
     8B 4C 24 04 D8 81 0C 04 00 00 D8 5C 24 0C DF E0 F6 C4 41 7A 16 \
     D9 44 24 08 D8 0D ?? ?? ?? ?? D8 A9 94 0B 00 00 D9 99 94 0B 00 00 C3";

/// How long a body lies before `cl_corpsestay` starts to count.
const SETTLE_SECONDS: f32 = 1.0;
/// How long a body sinks before it is freed.
const SINK_SECONDS: f32 = 5.0;
/// How far a body sinks each second, in units.
const SINK_SPEED: f32 = 5.0;

/// How many bodies the game's own table holds.
pub(super) const MAX_BODIES: usize = 64;

/// The bit of `TempEntS::flags` that makes the client run an effect's callback
/// (`FTENT_CLIENTCUSTOM`, `common/r_efx.h`).
const RUNS_CALLBACK: i32 = 0x80000;

/// The callback every dead body has, which tells one from the other temporary
/// effects.
///
/// # Errors
/// `client.dll` is not loaded, or its code is not the one known.
pub(super) fn callback() -> Result<usize, String> {
    let base = engine::client_module_base().ok_or("client.dll is not loaded yet")?;
    // Safety: `base` is the loaded client's module handle.
    unsafe { crate::scan::find_unique(base, CALLBACK_PATTERN) }
}

/// Whether `effect` is a dead body: it runs `callback`. The flag counts too,
/// since an effect that has ended keeps its callback until its place is used
/// again.
pub(super) fn is_body(effect: &TempEntS, callback: usize) -> bool {
    effect.flags & RUNS_CALLBACK != 0 && effect.callback as usize == callback
}

/// `cl_corpsestay`, read as the game does: afresh, and 0 when there is none.
pub(super) fn corpse_stay() -> f32 {
    engine::engfuncs().map_or(0.0, |engfuncs| {
        // Safety: the engine's own cvar lookup, with a NUL-terminated name.
        unsafe { (engfuncs.pfn_get_cvar_float)(c"cl_corpsestay".as_ptr()) }
    })
}

/// How old a body is when the game frees it.
pub(super) fn lifetime(stay: f32) -> f32 {
    SETTLE_SECONDS + stay + SINK_SECONDS
}

/// How far a body `age` seconds old has sunk.
pub(super) fn sunk(age: f32, stay: f32) -> f32 {
    (age - SETTLE_SECONDS - stay).clamp(0.0, SINK_SECONDS) * SINK_SPEED
}

/// How old `body` is at the client's clock `now`.
pub(super) fn age(body: &TempEntS, now: f32) -> f32 {
    (now - (body.entity.curstate.fuser2 - SETTLE_SECONDS)).max(0.0)
}

/// Makes `body` `age` seconds old at `now`: when it sinks and when it ends.
/// Where it lies is left alone ([`sunk`]).
pub(super) fn set_age(body: &mut TempEntS, age: f32, now: f32, stay: f32) {
    let sinks_from = now - age + SETTLE_SECONDS;
    body.entity.curstate.fuser2 = sinks_from;
    body.die = sinks_from + stay + SINK_SECONDS;
}

/// Whether the game has ended `body` itself: it does so by a `die` of 0, and
/// frees the body on its next update.
pub(super) fn ended_by_the_game(body: &TempEntS) -> bool {
    body.die == 0.0
}

/// Whether `body` was made with an end already past at `now`. The console
/// holds the HUD's clock still, so a seek typed there makes such bodies, and
/// the game's table ends one as soon as the next is made.
pub(super) fn made_in_the_past(body: &TempEntS, now: f32, stay: f32) -> bool {
    body.entity.curstate.fuser2 + stay + SINK_SECONDS < now
}
