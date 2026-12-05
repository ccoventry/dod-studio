//! Keeps a draw on the first-person gun through the game's own reset to idle
//! (#1746).
//!
//! While spectating, the game puts the first-person gun back on sequence 0
//! when the spectated player's weapon changes (`V_CalcRefdef` calls
//! `pfnWeaponAnim(0, EV_GetWeaponBody())`, client.dll +0x511f6). In an HLTV
//! demo that reset can land a few updates *after* the frame `apply()` started
//! the new gun's draw: on the owner's demo of a player who switches every few
//! seconds, 34 of 34 draws were put back to idle 0.03-0.07 s after they
//! started, so the gun just appeared in place. A draw that was reset is put
//! back where it was, as if the reset never happened.
//!
//! Only sequence 0 is undone, and only while the draw is young: that reset is
//! the one writer of sequence 0 this module answers, and inside
//! [`GUARD_SECONDS`] of a switch the new gun can't fire or reload, so nothing
//! else the player does should move the gun off its draw. Anything the fix
//! itself plays next (a shot, another draw, the idle of a camera change) ends
//! the guard first.

use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::engine::ModelSPartial;

/// How long after a draw starts a reset to idle is undone: the window in
/// which the new gun cannot fire yet (`JUST_DREW_SECONDS`). The resets
/// measured on #1746's demo all came within 0.075 s.
pub(super) const GUARD_SECONDS: f64 = super::JUST_DREW_SECONDS;

/// The sequence the game's weapon-change reset puts the gun on.
const RESET_SEQUENCE: i32 = 0;

/// The draw being guarded: on which viewmodel, which sequence, when it
/// started on the fix's clock, and the `animtime` the engine gave it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Guard {
    pub(super) model: usize,
    pub(super) sequence: i32,
    pub(super) started: f64,
    pub(super) animtime: f32,
}

static MODEL: AtomicUsize = AtomicUsize::new(0);
static SEQUENCE: AtomicI32 = AtomicI32::new(-1);
static STARTED: AtomicU64 = AtomicU64::new(0);
static ANIMTIME: AtomicU32 = AtomicU32::new(0);
/// Draws put back this session, for `ds_debug_status`.
static RESTORED: AtomicU64 = AtomicU64::new(0);

/// Whether a label is one of the animations a weapon change plays: `draw`,
/// `draw_empty`, the primed grenade's `exploding_draw`.
pub(super) fn is_draw(label: &str) -> bool {
    label.to_ascii_lowercase().contains("draw")
}

/// Starts guarding a draw the fix has just played.
pub(super) fn note_draw(model: *mut ModelSPartial, sequence: i32, now: f64, animtime: f32) {
    MODEL.store(model as usize, Ordering::Relaxed);
    STARTED.store(now.to_bits(), Ordering::Relaxed);
    ANIMTIME.store(animtime.to_bits(), Ordering::Relaxed);
    SEQUENCE.store(sequence, Ordering::Relaxed);
}

/// Stops guarding: the fix played something else, or the view went away.
pub(super) fn forget() {
    SEQUENCE.store(-1, Ordering::Relaxed);
}

/// Whether a draw is being guarded now (it may still have run out).
pub(super) fn guarding() -> bool {
    SEQUENCE.load(Ordering::Relaxed) >= 0
}

fn current() -> Option<Guard> {
    let sequence = SEQUENCE.load(Ordering::Relaxed);
    (sequence >= 0).then(|| Guard {
        model: MODEL.load(Ordering::Relaxed),
        sequence,
        started: f64::from_bits(STARTED.load(Ordering::Relaxed)),
        animtime: f32::from_bits(ANIMTIME.load(Ordering::Relaxed)),
    })
}

/// Whether the gun now on screen is the guarded draw put back to idle by the
/// game: same viewmodel, now on the reset sequence, inside the window.
pub(super) fn was_reset(guard: &Guard, model: usize, sequence_now: i32, now: f64) -> bool {
    guard.model == model
        && guard.sequence != RESET_SEQUENCE
        && sequence_now == RESET_SEQUENCE
        // `now < started` is a demo restarting: the draw is long gone.
        && now >= guard.started
        && now - guard.started < GUARD_SECONDS
}

/// The draw to put back, with the `animtime` it started at, when the game
/// has reset it this frame; counts it. Ends the guard once it runs out.
pub(super) fn reset_to_undo(
    model: *mut ModelSPartial,
    sequence_now: i32,
    now: f64,
) -> Option<(i32, f32)> {
    let guard = current()?;
    if now < guard.started || now - guard.started >= GUARD_SECONDS {
        forget();
        return None;
    }
    if !was_reset(&guard, model as usize, sequence_now, now) {
        return None;
    }
    RESTORED.fetch_add(1, Ordering::Relaxed);
    Some((guard.sequence, guard.animtime))
}

pub(super) fn restored() -> u64 {
    RESTORED.load(Ordering::Relaxed)
}

#[cfg(test)]
#[path = "draw_guard_tests.rs"]
mod tests;
