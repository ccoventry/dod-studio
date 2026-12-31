//! Stops strafing players' models twitching in an HLTV demo (#927): on the
//! frame the demo clock steps back, each player model is drawn where it was
//! drawn the frame before. Its own switch, `ds_player_fix_model_flicker`
//! (on by default: a model flickering round for a frame is a fault nobody
//! would choose, not a look, #2042, docs/hook_setting_rules.md "Stock look by default"), not part
//! of `ds_spec_match_pov`: it is a bug in how the game draws a model, which
//! HLTV playback only shows more often, not a difference in what an HLTV
//! demo records, so it is wanted with or without the match-POV changes. It
//! acts only while a demo plays as HLTV: it stands down in a POV demo, where
//! the clock (almost) never steps back, and in a live game, where the hold is
//! untested.
//!
//! ## What the twitch is
//!
//! While an HLTV demo plays in `viewdemo`, the client clock (`cl.time`) steps
//! back by about a millisecond on roughly one frame in ten whenever the game
//! draws faster than the demo's packets arrive. Measured at the user's 165 fps
//! on two HLTV demos from different matches (100 Hz and 28 Hz player updates),
//! on PRE and on POST: about one frame in eleven. At `fps_max 100` it never
//! stepped back, under `playdemo` at a fixed `host_framerate` neither, and in
//! a POV demo (m00cat's, same teams) 0-3 times in 20 s. On that frame every
//! interpolated player is drawn a fraction of a unit behind where he was the
//! frame before. HLAE-only runs (no DoD Studio DLL) twitch the same way.
//!
//! DoD's player renderer (`CGameStudioModelRenderer::StudioEstimateGait` and
//! `CalculateYawBlend`) points the legs along the model's movement since the
//! last frame, and twists the torso (the aim sequences' 3x3 blend,
//! `blending[0]`) by the angle between the view and the legs. A step back
//! points the legs the opposite way. Running forward, that's more than 120
//! degrees off the view, and the renderer's own rule turns the legs back
//! round, so nothing shows. Strafing, it's only about 90 degrees off, so the
//! model is drawn for that one frame turned 180 degrees with the torso
//! twisted to the other extreme: the upper body flickers, several times a
//! second (about 7 a second on a player strafing left and right), while he
//! strafes. A paused frame never shows it, since it lasts one frame.
//!
//! ## The hold
//!
//! This wraps the renderer's `StudioDrawPlayer`. Each player has a mark: the
//! clock and origin of the last frame he was drawn at unheld. On a frame whose
//! clock is behind his mark, a player drawn on the frame before (held or not)
//! is drawn at the mark's origin again: the renderer sees no movement, keeps
//! the legs where they were, and the torso blend stays put. That is every
//! frame until the clock passes the mark again, not just the first: at 1/4
//! speed and 239.5 fps a frame moves the clock about 1 ms, the size of the
//! step back, so the few frames after one are behind the mark too. The
//! entity's own origin is put back after the call, so nothing else sees a
//! change. For those few frames the model is drawn usually under a unit from
//! where it would have been, up to about 5 u measured at normal speed (see
//! [`BASE_HOLD_DISTANCE`]).
//!
//! A player further from his mark than [`hold_distance`] allows is never held
//! (#1827). A seek does not move the client clock back (measured: `cl.time`
//! runs on through a seek, a rewind and a pause), but it does move every
//! player, so without the limit a step back on a frame right after one holds
//! him at the spot he had before the seek for a frame: 10-40 u away at a
//! landing, 380-1,080 u away during a rewind's steps (measured). Respawns are
//! not shown to need it: over 90 s of wave respawns on PRE and on POST, no
//! held frame is over 2.7 u.
//!
//! It has to be the renderer's call: `HUD_AddEntity` sees the same entity,
//! but the engine sets the origin it draws from after that (measured: an
//! origin written there never reached the gait estimate).

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::engine::{self, ClEntityS, Vec3};
use crate::names::console_name;
use crate::plural::{counted, plural};
use crate::setting::Setting;

/// The switch: 1 holds the models on a step-back frame (#927).
pub const NAME: &str = console_name!("player_fix_model_flicker");

/// The cvar, or its default (on) when it could not be registered.
pub static FIX_MODEL_FLICKER: Setting = Setting::new(NAME, true);

/// Whether the switch is on: the cvar, or its default without one.
pub fn enabled() -> bool {
    FIX_MODEL_FLICKER.on()
}

/// Whether the hold acts: the switch on and a demo playing as HLTV, where
/// the clock steps back (#927). A POV demo and a live game are left as the
/// game draws them: on by default, the fix touches only what it was
/// measured on (#2043 review).
fn holds(enabled: bool, playing_back: bool, spectate_only: bool) -> bool {
    enabled && playing_back && spectate_only
}

/// `IsSpectateOnly()`: the engine plays the demo as HLTV, or spectates live.
/// Engine thread.
fn spectate_only() -> bool {
    // Safety: the engine's own function, called on its thread.
    engine::engfuncs().is_some_and(|engfuncs| unsafe { (engfuncs.is_spectate_only)() } != 0)
}

/// GoldSrc's player slots, entity indices 1..=32.
const MAX_PLAYERS: usize = 32;

/// A clock further than this behind a player's mark is not jitter: a new demo
/// or a clock reset, so he is drawn where he is. Seeks never step the clock
/// back (#1827); the largest jitter steps measured are about 120 ms (one each
/// in the 28 Hz monday-wsod25 logs `monday_pre` and
/// `r2_monday_fps60_capon_post`), which this leaves unheld.
const MAX_STEP_BACK: f64 = 0.05;

/// How far (units) a held player may be from his mark on a step back of
/// about 1.44 ms, the usual size: further, and he has jumped (a seek), not
/// stepped back, so he is drawn where he is. The hold undoes the frames the
/// step back covers, so a held player's distance from his mark is how far the
/// interpolation moved him over those frames, not his speed times the step.
/// Measured at `fps_max 164.5` (#1827, logs in the issue): 5,959 held frames
/// on PRE over 4 HLTV and 2 POV demos (`clinic_pre`, `monday_pre`,
/// `chi1_pre`, `grp2_pre`, `povgaulon_pre`, `povm00caton_pre`), half under
/// 0.11 u, 99.85% under 2 u, the largest 4.86 u (`grp2_pre`); 4,419 on POST
/// over 4 HLTV and 1 POV, 99.89% under 2 u, the largest 4.49 u; 7.36 u in a
/// seek test (`seekfix_post`). The seek pops this must catch were 9.8 u and
/// up at a 1.44 ms step back.
const BASE_HOLD_DISTANCE: f32 = 8.0;

/// What each millisecond of the step back adds to [`BASE_HOLD_DISTANCE`]:
/// a larger step back undoes more frames. At 1/4 speed and `fps_max 239.5`
/// the steps reach 6-17 ms and a held player drifts up to 1.8 u per ms of
/// step (10.8 u on a 6 ms step, `r2_clinic_q239_capoff_pre`).
const HOLD_DISTANCE_PER_MS: f32 = 1.0;

/// The most [`hold_distance`] ever allows, so a long step back never holds a
/// player who jumped. The rewind pops measured were 380 u and more.
const MAX_HOLD_DISTANCE: f32 = 24.0;

use crate::spec_xray::DrawPlayerFn;
/// `cl_entity_t *GetCurrentEntity(void)`.
type CurrentEntityFn = unsafe extern "C" fn() -> *mut ClEntityS;
/// `void GetTimes(int *framecount, double *current, double *old)`.
type GetTimesFn = unsafe extern "C" fn(*mut i32, *mut f64, *mut f64);

static REAL_DRAW_PLAYER: AtomicUsize = AtomicUsize::new(0);

/// The clock of this frame and of the frame before it, as f64 bits. A frame
/// is told apart by its clock, not the renderer's frame count: a frame that
/// draws two views (the spectator inset) counts twice.
static FRAME_CLOCK: AtomicU64 = AtomicU64::new(0);
static PREVIOUS_CLOCK: AtomicU64 = AtomicU64::new(0);

/// No clock yet.
const NEVER: u64 = u64::MAX;

/// Per player, the mark: the origin he was last drawn at unheld and the clock
/// of that frame. Held frames leave it alone, so it is the furthest point he
/// has been shown at.
static MARK_ORIGIN: [[AtomicU32; 3]; MAX_PLAYERS + 1] =
    [const { [const { AtomicU32::new(0) }; 3] }; MAX_PLAYERS + 1];
static MARK_CLOCK: [AtomicU64; MAX_PLAYERS + 1] =
    [const { AtomicU64::new(NEVER) }; MAX_PLAYERS + 1];
/// Per player: the clock of the frame he was last drawn on, held or not, and
/// of the frame he was last held on.
static LAST_CLOCK: [AtomicU64; MAX_PLAYERS + 1] =
    [const { AtomicU64::new(NEVER) }; MAX_PLAYERS + 1];
static HELD_CLOCK: [AtomicU64; MAX_PLAYERS + 1] =
    [const { AtomicU64::new(NEVER) }; MAX_PLAYERS + 1];

/// Player frames held so far, for `ds_debug_status`.
static HELD: AtomicU32 = AtomicU32::new(0);
/// Draws on a step-back frame left where they are because the player was
/// further from his mark than [`hold_distance`] allows, for `ds_debug_status`.
static REFUSED: AtomicU32 = AtomicU32::new(0);

/// Whether a player is held this frame. `now` is this frame's clock,
/// `previous` the last frame's, `mark` the clock of the frame the player was
/// last drawn on unheld, `last_drawn` the clock of the frame he was last drawn
/// on held or not, `last_held` the clock of the frame he was last held on (f64
/// bits, [`NEVER`] for none). Only the clocks: [`Track::draw`] adds the
/// distance.
///
/// Every frame below the mark is held, not just the first: at 1/4 speed a
/// frame moves the clock about as far as the step back, so the frames after
/// one are still behind the mark, and drawing him there points his legs
/// backwards just the same (#927, seen at `fps_max 239.5`).
fn should_hold(now: f64, previous: f64, mark: u64, last_drawn: u64, last_held: u64) -> bool {
    if last_held == now.to_bits() {
        // Drawn twice this frame: the same answer both times.
        return true;
    }
    if mark == NEVER {
        return false;
    }
    let mark = f64::from_bits(mark);
    let behind = now < mark && mark - now < MAX_STEP_BACK;
    // A player missing from the frame right before has gone out of view; his
    // mark may be anywhere by now.
    behind && last_drawn == previous.to_bits()
}

/// How far a held player may be from his mark when the clock is `behind`
/// seconds behind it: [`BASE_HOLD_DISTANCE`] plus [`HOLD_DISTANCE_PER_MS`]
/// per millisecond, at most [`MAX_HOLD_DISTANCE`].
fn hold_distance(behind: f64) -> f32 {
    let extra = (behind * 1000.0) as f32 * HOLD_DISTANCE_PER_MS;
    (BASE_HOLD_DISTANCE + extra.max(0.0)).min(MAX_HOLD_DISTANCE)
}

/// Whether `a` and `b` are within `limit` units of each other.
fn within(a: [f32; 3], b: [f32; 3], limit: f32) -> bool {
    let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    dx * dx + dy * dy + dz * dz <= limit * limit
}

/// One player's state between frames: the mark (clock, f64 bits, and the
/// origin he was drawn at), the last frame he was drawn on and the last he
/// was held on. The statics hold it between frames.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Track {
    mark: u64,
    mark_origin: [f32; 3],
    last_drawn: u64,
    last_held: u64,
}

/// What one draw does with a player.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Draw {
    /// Drawn where he is; that becomes the mark.
    AsIs,
    /// Drawn at the mark's origin: a step back.
    Held([f32; 3]),
    /// A step-back frame, but he is further than [`hold_distance`] allows from
    /// the mark (a seek moved him): drawn where he is, which becomes the mark.
    TooFar,
}

impl Track {
    /// No mark yet (the tests start from it; the statics start as it).
    #[cfg(test)]
    const NONE: Track = Track {
        mark: NEVER,
        mark_origin: [0.0; 3],
        last_drawn: NEVER,
        last_held: NEVER,
    };

    /// Decides this draw of a player at `origin` and moves the state on.
    fn draw(&mut self, now: f64, previous: f64, origin: [f32; 3]) -> Draw {
        let behind = should_hold(now, previous, self.mark, self.last_drawn, self.last_held);
        let again = self.last_held == now.to_bits();
        self.last_drawn = now.to_bits();
        let limit = hold_distance(f64::from_bits(self.mark) - now);
        if behind && (again || within(origin, self.mark_origin, limit)) {
            self.last_held = now.to_bits();
            return Draw::Held(self.mark_origin);
        }
        self.mark = now.to_bits();
        self.mark_origin = origin;
        if behind { Draw::TooFar } else { Draw::AsIs }
    }
}

/// Swaps `StudioDrawPlayer` in the renderer's interface for [`draw_player`].
/// `interface` is the `r_studio_interface_t` `HUD_GetStudioModelInterface`
/// handed back: `{ version, StudioDrawModel, StudioDrawPlayer }`.
///
/// Safety: `interface` must be that struct, alive for the session.
pub unsafe fn install(interface: *mut *mut c_void) {
    if interface.is_null() || REAL_DRAW_PLAYER.load(Ordering::Acquire) != 0 {
        return;
    }
    // Safety: the struct is three pointer-sized fields; the third is the slot.
    let slot = unsafe { interface.add(2) };
    if unsafe { *slot }.is_null() {
        return;
    }
    match unsafe {
        crate::patch::swap_vftable_slot(
            slot as usize,
            draw_player as *const () as usize,
            &REAL_DRAW_PLAYER,
        )
    } {
        Ok(()) => unsafe {
            crate::debug::report(&format!(
                "strafe twitch: wrapped StudioDrawPlayer (real at {:#x})",
                REAL_DRAW_PLAYER.load(Ordering::Acquire)
            ))
        },
        Err(why) => {
            REAL_DRAW_PLAYER.store(0, Ordering::Release);
            unsafe { crate::debug::report(&format!("strafe twitch: not installed: {why}")) };
        }
    }
}

/// The renderer's own `StudioDrawPlayer`, after the x-ray silhouette
/// (`spec_xray`), which draws the same player first and so has to see the
/// origin this frame holds him at.
///
/// Safety: as the renderer's own function.
unsafe fn draw(real: DrawPlayerFn, flags: i32, pplayer: *mut c_void) -> i32 {
    unsafe { crate::spec_xray::before_player_drawn(real, flags, pplayer) };
    unsafe { real(flags, pplayer) }
}

unsafe extern "C" fn draw_player(flags: i32, pplayer: *mut c_void) -> i32 {
    let real = REAL_DRAW_PLAYER.load(Ordering::Acquire);
    if real == 0 {
        return 0;
    }
    // Safety: the renderer's own function, with its own arguments.
    let real: DrawPlayerFn = unsafe { std::mem::transmute(real) };
    // A player x-ray shows through walls is drawn after the solid entities, through
    // this same function (ours, which the renderer interface's slot holds),
    // so the hold below sees him then (#1603). The engine ignores the result.
    // Safety: on the engine's thread, with the renderer's own arguments.
    if unsafe { crate::spec_xray::defer(draw_player, flags, pplayer) } {
        return 1;
    }
    if !holds(enabled(), engine::playing_demo(), spectate_only()) {
        return unsafe { draw(real, flags, pplayer) };
    }
    let Some(studio) = engine::engine_studio() else {
        return unsafe { draw(real, flags, pplayer) };
    };
    let current_slot = studio.get_current_entity();
    let times_slot = studio.slots_before_view_info()[4];
    if current_slot.is_null() || times_slot.is_null() {
        return unsafe { draw(real, flags, pplayer) };
    }
    // Safety: the engine's own accessors, called on its render thread.
    let current: CurrentEntityFn = unsafe { std::mem::transmute(current_slot) };
    let get_times: GetTimesFn = unsafe { std::mem::transmute(times_slot) };
    let ent = unsafe { current() };
    if ent.is_null() {
        return unsafe { draw(real, flags, pplayer) };
    }
    let (mut frame, mut now, mut old) = (0i32, 0f64, 0f64);
    unsafe { get_times(&mut frame, &mut now, &mut old) };
    let now_bits = now.to_bits();
    let frame_clock = FRAME_CLOCK.swap(now_bits, Ordering::Relaxed);
    if frame_clock != now_bits {
        PREVIOUS_CLOCK.store(frame_clock, Ordering::Relaxed);
    }
    let previous = f64::from_bits(PREVIOUS_CLOCK.load(Ordering::Relaxed));
    // Safety: the entity being drawn, valid for this call.
    let e = unsafe { &mut *ent };
    let index = e.index;
    if !(1..=MAX_PLAYERS as i32).contains(&index) {
        return unsafe { draw(real, flags, pplayer) };
    }
    let slot = index as usize;
    let mark_origin = &MARK_ORIGIN[slot];
    let mut track = Track {
        mark: MARK_CLOCK[slot].load(Ordering::Relaxed),
        mark_origin: [0, 1, 2].map(|i| f32::from_bits(mark_origin[i].load(Ordering::Relaxed))),
        last_drawn: LAST_CLOCK[slot].load(Ordering::Relaxed),
        last_held: HELD_CLOCK[slot].load(Ordering::Relaxed),
    };
    let held_before = track.last_held;
    let origin = [e.origin.x, e.origin.y, e.origin.z];
    let draw_as = track.draw(now, previous, origin);
    MARK_CLOCK[slot].store(track.mark, Ordering::Relaxed);
    LAST_CLOCK[slot].store(track.last_drawn, Ordering::Relaxed);
    HELD_CLOCK[slot].store(track.last_held, Ordering::Relaxed);
    for (stored, value) in mark_origin.iter().zip(track.mark_origin) {
        stored.store(value.to_bits(), Ordering::Relaxed);
    }
    let held = match draw_as {
        Draw::AsIs => return unsafe { draw(real, flags, pplayer) },
        Draw::TooFar => {
            REFUSED.fetch_add(1, Ordering::Relaxed);
            return unsafe { draw(real, flags, pplayer) };
        }
        Draw::Held(at) => at,
    };
    if held_before != track.last_held {
        HELD.fetch_add(1, Ordering::Relaxed);
    }
    let saved = Vec3 {
        x: e.origin.x,
        y: e.origin.y,
        z: e.origin.z,
    };
    e.origin = Vec3 {
        x: held[0],
        y: held[1],
        z: held[2],
    };
    let result = unsafe { draw(real, flags, pplayer) };
    // Safety: the same entity; still this call's.
    let e = unsafe { &mut *ent };
    e.origin = saved;
    result
}

/// For `ds_debug_status`: whether it's installed, and how many player frames
/// it has held.
pub fn status() -> String {
    if REAL_DRAW_PLAYER.load(Ordering::Acquire) == 0 {
        return "not installed (the renderer interface was never handed over)".to_string();
    }
    format!(
        "{} player {} held on a clock step back, {} left where {} for distance",
        HELD.load(Ordering::Relaxed),
        plural(HELD.load(Ordering::Relaxed), "frame", "frames"),
        counted(REFUSED.load(Ordering::Relaxed), "draw", "draws"),
        plural(REFUSED.load(Ordering::Relaxed), "it is", "they are")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays one player through `draws` with the real [`Track::draw`], the
    /// way [`draw_player`] does: each is a frame's clock and his x (y and z
    /// stay 0), and the same clock twice in a row is one frame's two views.
    /// Returns what each draw did.
    fn play_at(draws: &[(f64, f32)]) -> Vec<Draw> {
        let mut track = Track::NONE;
        let (mut frame, mut previous) = (NEVER, 0u64);
        let mut out = Vec::new();
        for &(now, x) in draws {
            if frame != now.to_bits() {
                previous = frame;
                frame = now.to_bits();
            }
            out.push(track.draw(now, f64::from_bits(previous), [x, 0.0, 0.0]));
        }
        out
    }

    /// [`play_at`] standing still, with frames he is not drawn on: each is a
    /// frame's clock and whether he is drawn. Returns, per draw, whether he
    /// was held.
    fn play(draws: &[(f64, bool)]) -> Vec<bool> {
        let mut track = Track::NONE;
        let (mut frame, mut previous) = (NEVER, 0u64);
        let mut held = Vec::new();
        for &(now, drawn) in draws {
            if frame != now.to_bits() {
                previous = frame;
                frame = now.to_bits();
            }
            if drawn {
                let draw = track.draw(now, f64::from_bits(previous), [0.0; 3]);
                held.push(matches!(draw, Draw::Held(_)));
            }
        }
        held
    }

    fn held(draws: &[Draw]) -> Vec<bool> {
        draws.iter().map(|d| matches!(d, Draw::Held(_))).collect()
    }

    /// #1827: a seek moves every player but not the client clock, so a step
    /// back right after one would draw him at the spot he had before it.
    #[test]
    fn a_step_back_right_after_a_jump_draws_where_he_is() {
        let draws = play_at(&[(17.9270, 0.0), (17.9295, 0.4), (17.9281, 10.2)]);
        assert_eq!(draws, [Draw::AsIs, Draw::AsIs, Draw::TooFar]);
        let draws = play_at(&[(17.9270, 0.0), (17.9295, 0.4), (17.9281, 578.0)]);
        assert_eq!(draws, [Draw::AsIs, Draw::AsIs, Draw::TooFar]);
    }

    /// A step back at or under the limit holds, at the mark's origin.
    #[test]
    fn a_step_back_within_the_hold_distance_holds() {
        let draws = play_at(&[(17.9270, 0.0), (17.9295, 0.4), (17.9281, 0.3)]);
        assert_eq!(draws[2], Draw::Held([0.4, 0.0, 0.0]));
        let limit = hold_distance(17.9295 - 17.9281);
        let draws = play_at(&[(17.9295, 0.0), (17.9281, limit - 0.01)]);
        assert_eq!(draws[1], Draw::Held([0.0; 3]));
        let draws = play_at(&[(17.9295, 0.0), (17.9281, limit + 0.01)]);
        assert_eq!(draws[1], Draw::TooFar);
    }

    /// The mark stays where he was last drawn unheld, so the distance is from
    /// there, through every held frame; the frame he is too far becomes the
    /// new mark.
    #[test]
    fn the_distance_counts_from_the_mark_through_held_frames() {
        let step = BASE_HOLD_DISTANCE * 0.4;
        let draws = play_at(&[
            (17.9295, 0.0),
            (17.9281, step),
            (17.9284, 2.0 * step),
            (17.9288, 3.0 * step),
            (17.9286, 3.0 * step + 0.1),
        ]);
        assert_eq!(held(&draws), [false, true, true, false, true]);
        assert_eq!(draws[3], Draw::TooFar);
        assert_eq!(draws[4], Draw::Held([3.0 * step, 0.0, 0.0]));
    }

    /// The limit grows with the step back (#1827): 1/4 speed at a high
    /// `fps_max` steps back about 6 ms and moves a held player up to 10.8 u,
    /// while a usual 1.44 ms step back still refuses the 9.8 u seek pop.
    #[test]
    fn a_larger_step_back_allows_more_drift() {
        let draws = play_at(&[(182.4780, 0.0), (182.4720, 10.8)]);
        assert_eq!(draws[1], Draw::Held([0.0; 3]));
        let draws = play_at(&[(17.9295, 0.0), (17.92806, 9.8)]);
        assert_eq!(draws[1], Draw::TooFar);
    }

    /// However long the step back, a jump past [`MAX_HOLD_DISTANCE`] is
    /// never held.
    #[test]
    fn the_limit_stops_at_the_maximum() {
        assert_eq!(hold_distance(0.049), MAX_HOLD_DISTANCE);
        assert_eq!(hold_distance(0.0), BASE_HOLD_DISTANCE);
        let draws = play_at(&[(17.9800, 0.0), (17.9400, MAX_HOLD_DISTANCE + 1.0)]);
        assert_eq!(draws[1], Draw::TooFar);
    }

    /// No per-player reset on a new demo or map (#1827): a mark left by the
    /// last demo, with the new one's clock just under it and the player drawn
    /// on the frame before, is caught by the distance.
    #[test]
    fn a_mark_from_the_last_demo_does_not_hold_a_player_elsewhere() {
        let draws = play_at(&[(500.000, 0.0), (499.990, 1500.0), (500.004, 1500.0)]);
        assert_eq!(draws, [Draw::AsIs, Draw::TooFar, Draw::AsIs]);
    }

    /// The spectator inset draws a frame twice: a player left where he is for
    /// distance gets the same answer on the second view.
    #[test]
    fn both_views_of_a_frame_agree_when_he_is_too_far() {
        let draws = play_at(&[(17.9295, 0.0), (17.9281, 20.0), (17.9281, 20.0)]);
        assert_eq!(held(&draws), [false, false, false]);
    }

    fn drawn(clocks: &[f64]) -> Vec<(f64, bool)> {
        clocks.iter().map(|&t| (t, true)).collect()
    }

    #[test]
    fn a_frame_after_a_step_back_holds_and_the_next_one_on_draws() {
        let held = play(&drawn(&[17.9270, 17.9295, 17.9281, 17.9342]));
        assert_eq!(held, [false, false, true, false]);
    }

    /// The 1/4-speed case (#927, `fps_max 239.5`): after the step back the
    /// clock moves on about 1 ms a frame, so the next frames are still behind
    /// the last one he was drawn on unheld. Each holds at that frame's origin,
    /// until the clock passes it.
    #[test]
    fn every_frame_behind_the_mark_holds_at_quarter_speed() {
        let held = play(&drawn(&[
            17.9285, 17.9295, 17.9281, 17.9284, 17.9288, 17.9292, 17.9296, 17.9300,
        ]));
        assert_eq!(held, [false, false, true, true, true, true, false, false]);
    }

    #[test]
    fn two_steps_back_in_a_row_both_hold() {
        let held = play(&drawn(&[17.9295, 17.9281, 17.9270, 17.9300]));
        assert_eq!(held, [false, true, true, false]);
    }

    #[test]
    fn a_seek_back_draws_at_once() {
        let held = play(&drawn(&[17.9295, 10.0, 10.0042, 10.0084]));
        assert_eq!(held, [false, false, false, false]);
    }

    #[test]
    fn a_player_not_drawn_last_frame_draws() {
        let held = play(&[(17.9295, true), (17.9300, false), (17.9281, true)]);
        assert_eq!(held, [false, false]);
    }

    /// The spectator inset draws a frame twice: both views get one answer.
    #[test]
    fn a_frame_drawn_twice_gives_the_same_answer_both_times() {
        let held = play(&drawn(&[
            17.9295, 17.9295, 17.9281, 17.9281, 17.9288, 17.9288, 17.9300, 17.9300,
        ]));
        assert_eq!(held, [false, false, true, true, true, true, false, false]);
    }

    #[test]
    fn nothing_holds_before_a_first_draw() {
        assert!(!should_hold(
            17.9281,
            17.9295,
            NEVER,
            17.9295f64.to_bits(),
            NEVER
        ));
    }

    /// The hold acts only in a demo played as HLTV: not in live play (live
    /// spectating included), nor in a POV demo, nor with the switch off
    /// (#2043 review).
    #[test]
    fn the_hold_stands_down_in_live_play_and_in_a_pov_demo() {
        assert!(holds(true, true, true), "an HLTV demo");
        assert!(!holds(true, false, false), "live play");
        assert!(!holds(true, false, true), "live spectating");
        assert!(!holds(true, true, false), "a POV demo");
        assert!(!holds(false, true, true), "switched off");
    }

    /// #927: the fix has its own switch, on by default as a fault fix
    /// (#2042), and `ds_spec_match_pov` turns it neither on nor off.
    #[test]
    fn the_switch_is_its_own_and_on_by_default() {
        // anim_fix's tests mutate LEVEL too; cargo runs tests in parallel.
        let _statics = crate::anim_fix::tests::lock_statics();
        let level = crate::anim_fix::LEVEL.load(Ordering::Relaxed);
        assert!(FIX_MODEL_FLICKER.value().is_none());
        assert!(enabled(), "on by default");
        for match_pov in [0, 1] {
            crate::anim_fix::LEVEL.store(match_pov, Ordering::Relaxed);
            FIX_MODEL_FLICKER.fallback.store(true, Ordering::Relaxed);
            assert!(enabled(), "match_pov {match_pov}");
            FIX_MODEL_FLICKER.fallback.store(false, Ordering::Relaxed);
            assert!(!enabled(), "match_pov {match_pov}");
        }
        FIX_MODEL_FLICKER.fallback.store(true, Ordering::Relaxed);
        crate::anim_fix::LEVEL.store(level, Ordering::Relaxed);
    }
}
