//! Keeps a draw on the first-person gun through the demo's own reset to idle
//! (#1746).
//!
//! A demo recorded by a spectator's client on an HLTV proxy holds that
//! client's weapon animations as demo frames (type 7, `WeaponAnimation`):
//! each time the player it watched switched weapons, its `V_CalcRefdef` put
//! the first-person gun on sequence 0 (`pfnWeaponAnim(0, body)`, client.dll
//! +0x511f6), and the demo recorded that call. Played back, the frame runs
//! one network update (0.05-0.10 s) *after* the frame `apply()` started the
//! new gun's draw, so the draw was wiped: 12 of 12 in the first 34 s of the
//! owner's demo, and the gun just appeared in place. The playback's calls go
//! straight to the engine's function, past both function tables, so
//! [`super::demo_weapon_anim`] points them at the guard. A proxy's own HLTV
//! recording holds no such frames (0 in 33 measured), so there the guard
//! never sees a call.
//!
//! While a draw is guarded, a reset to sequence 0 of the same gun is dropped
//! and only its body (the sleeves) is kept. The draw is never interrupted,
//! so it never restarts either: no frame of the gun popped up in place, and
//! its select sound (`rifleselect.wav` at frame 1 of most draws) plays once.
//!
//! An earlier version put the draw back after the fact, right after
//! `V_CalcRefdef`. It could not work: `pfnWeaponAnim` only stores the
//! sequence for the next render, so the gun's `curstate.sequence` read there
//! was last frame's, and every put-back restarted the draw and replayed its
//! sound (`docs/goldsrc_hltv_animation_fix.md` §9). `V_CalcRefdef`'s own
//! reset needs nothing: it lands on the frame before the fix's draw.
//!
//! The guard lasts as long as the draw plays, capped at the half second the
//! new gun can't fire in ([`window_seconds`]), on the demo's own clock, so a
//! seek or a restart ends it; so does a seek still on its way, whose replayed
//! frames land before the clock moves. Anything else the fix plays (a shot, another
//! draw, the idle of a camera change) ends it first, as does losing the view
//! or the gun ([`ends_guard`]).

use std::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize, Ordering};

use crate::engine::{self, ModelSPartial};

/// The longest a draw is guarded: the window in which the new gun cannot
/// fire yet (`JUST_DREW_SECONDS`). The resets measured on #1746's demo all
/// came within 0.1 s.
pub(super) const CAP_SECONDS: f64 = super::JUST_DREW_SECONDS;

/// The sequence the recorded weapon-change reset puts the gun on.
const RESET_SEQUENCE: i32 = 0;

/// How long a draw is guarded: as long as it plays, and never past
/// [`CAP_SECONDS`]. A knife's draw (0.44 s) is over before the cap, and a
/// reset after it is the idle it should be. A draw whose length can't be
/// read gets the cap.
pub(super) fn window_seconds(draw_seconds: Option<f32>) -> f64 {
    draw_seconds
        .map(f64::from)
        .filter(|s| s.is_finite() && *s > 0.0)
        .map_or(CAP_SECONDS, |s| s.min(CAP_SECONDS))
}

/// Whether a label is one of the animations a weapon change plays: `draw`,
/// `draw_empty`, the primed grenade's `exploding_draw`.
pub(super) fn is_draw(label: &str) -> bool {
    label.to_ascii_lowercase().contains("draw")
}

/// The draw being guarded: on which viewmodel, which sequence, and from
/// when to when on the demo's clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Guard {
    pub(super) model: usize,
    pub(super) sequence: i32,
    pub(super) started: f64,
    pub(super) ends: f64,
}

/// How a frame of `apply()` stopped short of driving the gun.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stop {
    /// No spectated first-person view: the switch is off, a POV demo, not
    /// spectating.
    NoView,
    /// In a player's eyes with no gun: dead, holding nothing, or a camera
    /// that hides it (chase cam).
    NoWeapon,
    /// The viewmodel flickered to another of the player's guns for a frame.
    Flicker,
}

/// Whether a frame that stopped this way ends the guard. A flicker is inside
/// the view and keeps it; losing the view or the gun ends it, so a gun that
/// comes back (chase cam and straight back to first person) takes a reset
/// as it should.
pub(super) fn ends_guard(stop: Stop) -> bool {
    matches!(stop, Stop::NoView | Stop::NoWeapon)
}

/// What the guard does with one of the game's calls that set the gun's
/// sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Call {
    /// Not a reset of a guarded draw: on to the engine.
    Pass,
    /// A reset of the guarded draw: dropped, the draw (`sequence`) plays on.
    Drop { sequence: i32 },
}

/// The engine side of the view model, as the guard needs it.
pub(super) trait ViewGun {
    /// The view model's model, as an address.
    fn model(&self) -> usize;
    /// What `pfnWeaponAnim` stores besides the sequence: the body.
    fn set_body(&mut self, body: i32);
}

/// The guard's state. Atomics, not a lock: all of it runs on the engine
/// thread, from the frame callback and the demo's playback.
pub(super) struct GuardState {
    model: AtomicUsize,
    sequence: AtomicI32,
    started: AtomicU64,
    ends: AtomicU64,
    dropped: AtomicU64,
}

impl GuardState {
    pub(super) const fn new() -> Self {
        Self {
            model: AtomicUsize::new(0),
            sequence: AtomicI32::new(-1),
            started: AtomicU64::new(0),
            ends: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
        }
    }

    /// The fix played `sequence` (labelled `label`) on `model` at `now`: a
    /// draw starts the guard, anything else ends it.
    pub(super) fn note_played(
        &self,
        label: &str,
        model: usize,
        sequence: i32,
        now: f64,
        draw_seconds: Option<f32>,
    ) {
        if !is_draw(label) || sequence == RESET_SEQUENCE {
            self.forget();
            return;
        }
        self.model.store(model, Ordering::Relaxed);
        self.started.store(now.to_bits(), Ordering::Relaxed);
        self.ends.store(
            (now + window_seconds(draw_seconds)).to_bits(),
            Ordering::Relaxed,
        );
        self.sequence.store(sequence, Ordering::Relaxed);
    }

    pub(super) fn forget(&self) {
        self.sequence.store(-1, Ordering::Relaxed);
    }

    /// `apply()` stopped short this frame; see [`ends_guard`].
    pub(super) fn note_stop(&self, stop: Stop) {
        if ends_guard(stop) {
            self.forget();
        }
    }

    /// A seek is on its way. The demo player replays the frames it passes
    /// before the demo's clock catches up, so their resets would still land
    /// inside the window; they belong to other switches, so the guard ends.
    pub(super) fn note_seeking(&self) {
        self.forget();
    }

    /// The guard, if a draw is guarded at `now`. One that has run out, or
    /// whose start is ahead of `now` (a seek back, a restarted demo), is
    /// ended here; a seek forward lands past its end.
    pub(super) fn live_guard(&self, now: f64) -> Option<Guard> {
        let sequence = self.sequence.load(Ordering::Relaxed);
        if sequence < 0 {
            return None;
        }
        let guard = Guard {
            model: self.model.load(Ordering::Relaxed),
            sequence,
            started: f64::from_bits(self.started.load(Ordering::Relaxed)),
            ends: f64::from_bits(self.ends.load(Ordering::Relaxed)),
        };
        if !(guard.started <= now && now < guard.ends) {
            self.forget();
            return None;
        }
        Some(guard)
    }

    /// The game asked for `sequence` with `body` at `now`, `gun` on screen:
    /// dropped when it is a reset to idle of the guarded draw's gun, its
    /// body kept; on to the engine otherwise.
    pub(super) fn take_game_weapon_anim(
        &self,
        sequence: i32,
        body: i32,
        now: f64,
        gun: &mut impl ViewGun,
    ) -> Call {
        if sequence != RESET_SEQUENCE {
            return Call::Pass;
        }
        let Some(guard) = self.live_guard(now) else {
            return Call::Pass;
        };
        if gun.model() != guard.model {
            return Call::Pass;
        }
        gun.set_body(body);
        self.dropped.fetch_add(1, Ordering::Relaxed);
        Call::Drop {
            sequence: guard.sequence,
        }
    }

    /// Resets dropped this session.
    pub(super) fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

static STATE: GuardState = GuardState::new();

/// The demo's clock (`cl.time`): the one the draw itself plays on, and the
/// one a seek moves.
fn demo_now() -> f64 {
    engine::engine_client_time().map_or(0.0, f64::from)
}

/// The fix has just played `sequence` on `model`; see
/// [`GuardState::note_played`].
pub(super) fn note_played(label: &str, model: *mut ModelSPartial, sequence: i32) {
    let draw_seconds = super::sequences::sequence_seconds(model, sequence.max(0) as usize);
    STATE.note_played(label, model as usize, sequence, demo_now(), draw_seconds);
}

/// `apply()` stopped short this frame; see [`ends_guard`].
pub(super) fn note_stop(stop: Stop) {
    STATE.note_stop(stop);
}

/// Resets dropped this session, for `ds_debug_status`.
pub(super) fn dropped() -> u64 {
    STATE.dropped()
}

/// The live view model, through the engine.
struct EngineGun;

impl ViewGun for EngineGun {
    fn model(&self) -> usize {
        let Some(engfuncs) = engine::engfuncs() else {
            return 0;
        };
        let gun = unsafe { (engfuncs.get_view_model)() };
        if gun.is_null() {
            return 0;
        }
        unsafe { (*gun).model as usize }
    }

    fn set_body(&mut self, body: i32) {
        let Some(engfuncs) = engine::engfuncs() else {
            return;
        };
        let gun = unsafe { (engfuncs.get_view_model)() };
        if !gun.is_null() {
            unsafe { (*gun).curstate.body = body };
        }
    }
}

/// One of the game's calls that set the first-person gun's sequence, made
/// by `via`. True when it goes on to the engine. Rare (a few a weapon
/// switch), so each one is worth a verbose line.
pub(super) fn pass_game_weapon_anim(sequence: i32, body: i32, via: &str) -> bool {
    if crate::demo_seek::seeking() {
        STATE.note_seeking();
    }
    let call = STATE.take_game_weapon_anim(sequence, body, demo_now(), &mut EngineGun);
    if super::LOG_HELD_MODELS.load(Ordering::Relaxed) {
        let what = match call {
            Call::Pass => "passed to the engine".to_string(),
            Call::Drop { sequence } => format!(
                "dropped, the draw (sequence {sequence}) plays on, {} so far",
                STATE.dropped()
            ),
        };
        unsafe {
            crate::debug::report(&format!(
                "anim_fix: {via} asked for sequence {sequence} (body {body}) on the first-person gun -- {what}"
            ))
        };
    }
    call == Call::Pass
}

#[cfg(test)]
#[path = "draw_guard_tests.rs"]
mod tests;
