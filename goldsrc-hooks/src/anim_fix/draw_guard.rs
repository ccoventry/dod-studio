//! Keeps a draw on the first-person gun through the game's own reset to idle
//! (#1746).
//!
//! While spectating, the game puts the first-person gun back on sequence 0
//! when the spectated player's weapon changes: `V_CalcRefdef` calls
//! `pfnWeaponAnim(0, EV_GetWeaponBody())` (client.dll +0x511f6, the same file
//! on both builds). In an HLTV demo that call can come a few frames *after*
//! `apply()` started the new gun's draw: on the owner's demo of a player who
//! switches every few seconds, 34 of 34 draws were wiped 0.03-0.07 s in, so
//! the gun just appeared in place.
//!
//! So the guard catches that call itself. `client.dll`'s own copy of the
//! engine's table (`gEngfuncs`) has its `pfnWeaponAnim` slot pointed at
//! [`hook_weapon_anim`], and while the real `V_CalcRefdef` runs and a draw is
//! guarded, a call for sequence 0 is held back. After the call, if the gun is
//! still the one being drawn, the reset is dropped and only its body (the
//! sleeves) is kept; if the gun changed under it, the reset is passed on as
//! the game made it. The draw is never interrupted, so it is never restarted
//! either: no frame of the gun popped up in place, and its select sound
//! (`rifleselect.wav` at frame 1 of most draws) plays once.
//!
//! An earlier version of this fix put the draw back after the fact. It could
//! not work: `pfnWeaponAnim` only stores the sequence for the next render
//! (`cl.weaponsequence`), so the gun's `curstate.sequence` read right after
//! `V_CalcRefdef` is still last frame's, and every put-back restarted the
//! draw and replayed its sound (`docs/goldsrc_hltv_animation_fix.md` §9).
//!
//! The guard lasts as long as the draw plays, capped at the half second the
//! new gun can't fire in ([`window_seconds`]), on the demo's own clock, so a
//! seek or a restart ends it. Anything else the fix plays (a shot, another
//! draw, the idle of a camera change) ends it first, as does losing the view
//! or the gun ([`ends_guard`]).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU64, AtomicUsize, Ordering};

use crate::engine::{self, ModelSPartial};

/// The longest a draw is guarded: the window in which the new gun cannot
/// fire yet (`JUST_DREW_SECONDS`). The resets measured on #1746's demo all
/// came within 0.075 s.
pub(super) const CAP_SECONDS: f64 = super::JUST_DREW_SECONDS;

/// The sequence the game's weapon-change reset puts the gun on.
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
/// comes back (chase cam and straight back to first person) takes the
/// game's reset as it should.
pub(super) fn ends_guard(stop: Stop) -> bool {
    matches!(stop, Stop::NoView | Stop::NoWeapon)
}

/// What became of a reset held back during `V_CalcRefdef`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Held {
    /// The gun is still the guarded draw's: the reset was dropped.
    Dropped { sequence: i32 },
    /// The gun changed under it: the reset went to the engine after all.
    PassedOn,
}

/// The engine side of the view model, as the guard needs it: what gun is on
/// screen, and the two things `pfnWeaponAnim` does to it.
pub(super) trait ViewGun {
    /// The view model's model, as an address.
    fn model(&self) -> usize;
    /// What `pfnWeaponAnim` stores besides the sequence: the body.
    fn set_body(&mut self, body: i32);
    /// The engine's own `pfnWeaponAnim`.
    fn weapon_anim(&mut self, sequence: i32, body: i32);
}

/// The guard's state. Atomics, not a lock: `V_CalcRefdef` reads it every
/// frame, and all of it runs on the engine thread.
pub(super) struct GuardState {
    model: AtomicUsize,
    sequence: AtomicI32,
    started: AtomicU64,
    ends: AtomicU64,
    in_calc_refdef: AtomicBool,
    held: AtomicBool,
    held_body: AtomicI32,
    dropped: AtomicU64,
}

impl GuardState {
    pub(super) const fn new() -> Self {
        Self {
            model: AtomicUsize::new(0),
            sequence: AtomicI32::new(-1),
            started: AtomicU64::new(0),
            ends: AtomicU64::new(0),
            in_calc_refdef: AtomicBool::new(false),
            held: AtomicBool::new(false),
            held_body: AtomicI32::new(0),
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

    /// The real `V_CalcRefdef` is about to run.
    pub(super) fn begin_calc_refdef(&self) {
        self.in_calc_refdef.store(true, Ordering::Relaxed);
    }

    /// The game called `pfnWeaponAnim(sequence, body)` at `now`. True when it
    /// goes to the engine; false when it is the reset of a guarded draw,
    /// made inside `V_CalcRefdef`, held back until [`Self::end_calc_refdef`].
    pub(super) fn pass_game_weapon_anim(&self, sequence: i32, body: i32, now: f64) -> bool {
        if !self.in_calc_refdef.load(Ordering::Relaxed) || sequence != RESET_SEQUENCE {
            return true;
        }
        if self.live_guard(now).is_none() {
            return true;
        }
        self.held_body.store(body, Ordering::Relaxed);
        self.held.store(true, Ordering::Relaxed);
        false
    }

    /// The real `V_CalcRefdef` returned: settles a reset held back during
    /// it. Dropped while `gun` is still the guarded draw's model, keeping
    /// the body it carried; passed on to the engine when the gun changed.
    pub(super) fn end_calc_refdef(&self, gun: &mut impl ViewGun) -> Option<Held> {
        self.in_calc_refdef.store(false, Ordering::Relaxed);
        if !self.held.swap(false, Ordering::Relaxed) {
            return None;
        }
        let body = self.held_body.load(Ordering::Relaxed);
        let sequence = self.sequence.load(Ordering::Relaxed);
        if sequence >= 0 && gun.model() == self.model.load(Ordering::Relaxed) {
            gun.set_body(body);
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return Some(Held::Dropped { sequence });
        }
        gun.weapon_anim(RESET_SEQUENCE, body);
        Some(Held::PassedOn)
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

/// The game's `pfnWeaponAnim` as it was before the guard took its slot.
static REAL_WEAPON_ANIM: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

/// Calls the engine's `pfnWeaponAnim`: the function the slot held, else the
/// engine's own table.
fn engine_weapon_anim(sequence: i32, body: i32) {
    let real = REAL_WEAPON_ANIM.load(Ordering::Acquire);
    if !real.is_null() {
        // Safety: the slot's own function, captured at install.
        let real: engine::WeaponAnimFn = unsafe { std::mem::transmute(real) };
        unsafe { real(sequence, body) };
    } else if let Some(engfuncs) = engine::engfuncs() {
        unsafe { (engfuncs.pfn_weapon_anim)(sequence, body) };
    }
}

/// `client.dll`'s every `pfnWeaponAnim` call comes through here once the
/// slot is ours.
#[cfg_attr(not(target_arch = "x86"), allow(dead_code))]
unsafe extern "C" fn hook_weapon_anim(sequence: i32, body: i32) {
    if STATE.pass_game_weapon_anim(sequence, body, demo_now()) {
        engine_weapon_anim(sequence, body);
    }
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

    fn weapon_anim(&mut self, sequence: i32, body: i32) {
        engine_weapon_anim(sequence, body);
    }
}

/// Before the real `V_CalcRefdef`. One store.
pub(crate) fn before_calc_refdef() {
    STATE.begin_calc_refdef();
}

/// After the real `V_CalcRefdef`: settles a reset held back during it.
/// One swap unless one was.
pub(crate) fn after_calc_refdef() {
    let Some(held) = STATE.end_calc_refdef(&mut EngineGun) else {
        return;
    };
    if !super::LOG_HELD_MODELS.load(Ordering::Relaxed) {
        return;
    }
    let line = match held {
        Held::Dropped { sequence } => format!(
            "anim_fix: the game reset the gun to idle during its draw (sequence {sequence}) -- dropped, {} so far",
            STATE.dropped()
        ),
        Held::PassedOn => {
            "anim_fix: the game reset the gun to idle during a draw, but the gun changed -- passed on".to_string()
        }
    };
    unsafe { crate::debug::report(&line) };
}

/// `pfnWeaponAnim`'s slot in `cl_enginefunc_t`, from the mirrored layout
/// (66, `call [gEngfuncs+0x108]` at client.dll +0x511f6).
const ENGFUNCS_SLOT_WEAPON_ANIM: usize =
    std::mem::offset_of!(engine::ClEngineFuncsPartial, pfn_weapon_anim) / size_of::<*mut c_void>();

/// Points `client.dll`'s own `pfnWeaponAnim` slot at [`hook_weapon_anim`],
/// once its `gEngfuncs` copy is filled in (after the real `Initialize`).
/// The engine's own table is left alone, so the fix's own calls go straight
/// to the engine.
#[cfg(target_arch = "x86")]
pub(crate) fn install() {
    let Some(gengfuncs) = engine::client_gengfuncs() else {
        unsafe {
            crate::debug::report(
                "anim_fix: client.dll's gEngfuncs copy not found; the game's reset can wipe a draw (#1746)",
            )
        };
        return;
    };
    let hook = hook_weapon_anim as *mut c_void;
    // Safety: the live copy, and the hook has the slot's signature.
    match unsafe { engine::patch_gengfuncs_slot(gengfuncs, ENGFUNCS_SLOT_WEAPON_ANIM, hook) } {
        // The client loading again finds its slot already ours.
        Ok(was) if was == hook => {}
        Ok(was) => {
            REAL_WEAPON_ANIM.store(was, Ordering::Release);
            unsafe {
                crate::debug::report(&format!(
                    "anim_fix: client.dll's pfnWeaponAnim (slot {ENGFUNCS_SLOT_WEAPON_ANIM}, was {was:p}) now goes through the draw guard (#1746)"
                ))
            };
        }
        Err(why) => unsafe {
            crate::debug::report(&format!(
                "anim_fix: pfnWeaponAnim not hooked -- {why}; the game's reset can wipe a draw (#1746)"
            ))
        },
    }
}

#[cfg(not(target_arch = "x86"))]
pub(crate) fn install() {}

#[cfg(test)]
#[path = "draw_guard_tests.rs"]
mod tests;
