//! X-ray (#1297): while a demo plays, every player behind a wall is drawn
//! through it as a flat silhouette in his team's colour, like CS:GO's GOTV
//! `spec_show_xray`. Its own setting, `ds_spec_xray_show`, off by default (a
//! big change to the picture): `1` shows players where walls hide them, as
//! CS:GO does; `2` also outlines the players in plain view. What CS:GO does
//! and what this looks like: `docs/goldsrc_xray.md`. The team colours are
//! settings too (`colour.rs`).
//!
//! ## How
//!
//! Before the renderer draws a player (`StudioDrawPlayer`, wrapped in
//! `strafe_twitch`), [`before_player_drawn`] draws him once more as a
//! silhouette: his own model, nothing pushed out (#1742), in one flat,
//! opaque colour (`gl.rs`), with the depth test turned round (`GL_GREATER`)
//! so it only lands where something already drawn is in front of it. A
//! player in the open gets none, a player behind a wall shows through it,
//! and one half behind a crate shows only where the crate hides him. Drawn
//! first, before the player himself, his own body never counts as a wall. A
//! thin, darker rim, drawn as lines round the model's edges, parts the
//! silhouette from the wall. With `2` those lines are also drawn in the
//! team's colour whatever the depth; the player then draws over their inner
//! half, which leaves an outline round him (#1743).
//!
//! "Already drawn" has to include every solid brush entity (crates, doors,
//! `func_wall`s), which the engine draws in one pass with the players, in
//! list order: so a player who shows through is drawn after the solid
//! entities instead (`defer`, #1603).
//!
//! During our pass the engine's `StudioDrawPoints` (wrapped through the
//! `engine_studio_api_t` the client copies, [`install`]) draws each part of
//! the model once per step of the look (rim, fill), with the pass's GL state
//! set around the renderer's whole draw.
//!
//! An HLTV demo drops every entity outside the camera's PVS before the
//! renderer sees it; [`after_add_entity`] lets the players through, so the
//! whole map's players show. A POV demo has only the players the recorder's
//! server sent (his own PVS), so those are all it can show.

#![cfg_attr(not(target_arch = "x86"), allow(dead_code, unused_imports))]

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering};

use crate::engine::{self, ClEntityS, CvarSPartial, EngineStudioApiPartial};
use crate::names::console_name;
use crate::player_info;
use crate::setting::Setting;

pub mod colour;
mod defer;
mod gl;

pub use defer::{defer, flush as before_normal_triangles, mark_flush_hooked, mark_view_hooked};

/// The setting: 0 off, 1 players behind walls glow, 2 and players in view
/// get an outline too.
pub const NAME: &str = console_name!("spec_xray_show");

/// The cvar, or its default (off) when it could not be registered.
pub static XRAY: Setting = Setting::new(NAME, false);

/// The value [`toggle`] last turned off: it turns X-ray back on at that
/// value, so a user's `2` stays `2`.
static TOGGLED_OFF: AtomicU32 = AtomicU32::new(1);

/// X-ray off when on, else back on as it last was (the review's X key).
/// `false` when the engine's command buffer isn't there.
pub(crate) fn toggle() -> bool {
    let now = XRAY.value().unwrap_or(0.0);
    let (value, was) = toggled(now, TOGGLED_OFF.load(Ordering::Relaxed));
    TOGGLED_OFF.store(was, Ordering::Relaxed);
    std::ffi::CString::new(format!("{NAME} {value}\n")).is_ok_and(|line| engine::client_cmd(&line))
}

/// The value [`toggle`] sets X-ray to when it is at `now`, and the value to
/// remember for the next press.
fn toggled(now: f32, was: u32) -> (u32, u32) {
    if now != 0.0 {
        (0, (now as u32).max(1))
    } else {
        (was.max(1), was.max(1))
    }
}

/// `STUDIO_RENDER`: draw, without `STUDIO_EVENTS` (sounds, muzzle flashes),
/// which the player's own draw runs.
const STUDIO_RENDER: i32 = 1;
/// `kRenderNormal` and `kRenderFxNone`: the plain model path for the pass,
/// whatever the player has (a transparent mode would blend the silhouette,
/// a glow shell would push it out).
const RENDER_NORMAL: i32 = 0;
const RENDER_FX_NONE: i32 = 0;
/// `StudioDrawPoints`' slot in `engine_studio_api_t` (`r_studioint.h`).
const SLOT_STUDIO_DRAW_POINTS: usize = 25;

/// `int StudioDrawPlayer(int flags, entity_state_t *pplayer)`.
pub type DrawPlayerFn = unsafe extern "C" fn(i32, *mut c_void) -> i32;
/// `void StudioDrawPoints(void)`.
type DrawPointsFn = unsafe extern "C" fn();
/// `cl_entity_t *GetCurrentEntity(void)`.
type CurrentEntityFn = unsafe extern "C" fn() -> *mut ClEntityS;

static REAL_DRAW_POINTS: AtomicUsize = AtomicUsize::new(0);
/// Set for the length of our pass: [`draw_points`] draws the silhouette.
static IN_PASS: AtomicBool = AtomicBool::new(false);
/// `dev_overview`, looked up on the first player let through.
static DEV_OVERVIEW: AtomicPtr<CvarSPartial> = AtomicPtr::new(std::ptr::null_mut());
/// Whether [`after_add_entity`] set `dev_overview` and must put it back.
static OVERVIEW_SET: AtomicBool = AtomicBool::new(false);
/// Silhouette passes drawn so far, for `ds_debug_status`.
static PASSES: AtomicU32 = AtomicU32::new(0);

/// Whether the setting is on (1 or 2).
pub fn enabled() -> bool {
    XRAY.on()
}

/// Whether players in plain view get an outline too (`2`).
fn outlines_in_view(value: Option<f32>) -> bool {
    value.is_some_and(|v| v >= 2.0)
}

/// The glow colour for a `teamnumber`, or `None` for no team (spectators,
/// a slot not yet filled).
fn glow_colour(team: i32) -> Option<[u8; 3]> {
    match team {
        player_info::ALLIES => Some(colour::allies()),
        player_info::AXIS => Some(colour::axis()),
        _ => None,
    }
}

/// Whether player `index` gets a glow: a player slot, on a team, alive, and
/// not the one the in-eye camera looks out of.
fn glows(index: i32, team: Option<i32>, dead: Option<bool>, in_eye: Option<i32>) -> bool {
    (1..=32).contains(&index)
        && team.and_then(glow_colour).is_some()
        && dead == Some(false)
        && in_eye != Some(index)
}

/// Puts [`draw_points`] in `StudioDrawPoints`' slot of the engine's studio
/// API, before `HUD_GetStudioModelInterface` hands it to the client (which
/// copies it).
///
/// Safety: `pstudio` must be the engine's `engine_studio_api_t`.
pub unsafe fn install(pstudio: *mut EngineStudioApiPartial) {
    if pstudio.is_null() || REAL_DRAW_POINTS.load(Ordering::Acquire) != 0 {
        return;
    }
    // Safety: the struct is a table of function pointers; slot 25 is inside it.
    let slot = unsafe { (pstudio as *mut *mut c_void).add(SLOT_STUDIO_DRAW_POINTS) };
    if unsafe { *slot }.is_null() {
        return;
    }
    let result = unsafe {
        crate::patch::swap_vftable_slot(
            slot as usize,
            draw_points as *const () as usize,
            &REAL_DRAW_POINTS,
        )
    };
    if let Err(why) = result {
        REAL_DRAW_POINTS.store(0, Ordering::Release);
        unsafe { crate::debug::report(&format!("x-ray: not installed: {why}")) };
    }
}

/// Whether a demo is playing: x-ray never draws in a live game, where it
/// would be a wallhack.
fn playing_demo(e: &engine::ClEngineFuncsPartial) -> bool {
    let api = e.p_demo_api;
    // Safety: the engine's own demo API, called on its thread.
    !api.is_null() && unsafe { ((*api).is_playingback)() } != 0
}

/// The entity the renderer is drawing, or null.
fn current_entity(studio: &EngineStudioApiPartial) -> *mut ClEntityS {
    let slot = studio.get_current_entity();
    if slot.is_null() {
        return std::ptr::null_mut();
    }
    // Safety: the engine's own accessor, called on its render thread.
    let current: CurrentEntityFn = unsafe { std::mem::transmute(slot) };
    unsafe { current() }
}

/// The player the renderer is about to draw, when he gets a glow.
struct Glow {
    ent: *mut ClEntityS,
    studio: &'static EngineStudioApiPartial,
    colour: [u8; 3],
}

/// The player a `StudioDrawPlayer` call with `flags` is about to draw, when
/// he gets a glow: x-ray on and installed, a demo playing, a living player
/// on a team, not the in-eye one.
///
/// Safety: on the engine's thread, inside the renderer's `StudioDrawPlayer`.
unsafe fn glow_for(flags: i32) -> Option<Glow> {
    if flags & STUDIO_RENDER == 0
        || !enabled()
        || REAL_DRAW_POINTS.load(Ordering::Acquire) == 0
        || IN_PASS.load(Ordering::Relaxed)
    {
        return None;
    }
    let (e, studio, base) = (
        engine::engfuncs()?,
        engine::engine_studio()?,
        engine::client_module_base()?,
    );
    if !playing_demo(e) {
        return None;
    }
    let ent = current_entity(studio);
    if ent.is_null() {
        return None;
    }
    // Safety: the entity being drawn, valid for this call.
    let index = unsafe { (*ent).index };
    let team = player_info::team(base, index);
    if !glows(
        index,
        team,
        player_info::is_dead(base, index),
        crate::spectator_target::in_eye_target(),
    ) {
        return None;
    }
    let colour = team.and_then(glow_colour)?;
    Some(Glow {
        ent,
        studio,
        colour,
    })
}

/// The player a `StudioDrawPlayer` call with `flags` is about to draw and the
/// studio API, when he gets a glow ([`defer`]).
///
/// Safety: as [`glow_for`].
unsafe fn glowing_player(flags: i32) -> Option<(*mut ClEntityS, &'static EngineStudioApiPartial)> {
    unsafe { glow_for(flags) }.map(|glow| (glow.ent, glow.studio))
}

/// Draws the player the renderer is about to draw as a silhouette, when he
/// gets one. `real` is the renderer's own `StudioDrawPlayer`, which the
/// caller runs next for the player himself.
///
/// Safety: on the engine's thread, inside the `StudioDrawPlayer` wrapper,
/// with its arguments.
pub unsafe fn before_player_drawn(real: DrawPlayerFn, flags: i32, pplayer: *mut c_void) {
    let Some(Glow { ent, colour, .. }) = (unsafe { glow_for(flags) }) else {
        return;
    };
    let look = gl::Look {
        colour,
        outline_in_view: outlines_in_view(XRAY.value()),
    };
    // Safety: the entity being drawn, valid for this call; put back below,
    // before anything else reads it.
    let state = unsafe { &mut (*ent).curstate };
    let saved = (state.rendermode, state.renderfx);
    (state.rendermode, state.renderfx) = (RENDER_NORMAL, RENDER_FX_NONE);
    IN_PASS.store(true, Ordering::Relaxed);
    // Safety: on the engine's thread, inside the renderer's draw; the
    // renderer's own function, drawing the same entity.
    let drawn = unsafe {
        gl::silhouette_pass(look, || {
            real(STUDIO_RENDER, pplayer);
        })
    };
    IN_PASS.store(false, Ordering::Relaxed);
    // Safety: the same entity; still this call's.
    let state = unsafe { &mut (*ent).curstate };
    (state.rendermode, state.renderfx) = saved;
    if drawn {
        PASSES.fetch_add(1, Ordering::Relaxed);
    }
}

/// Called from `HUD_AddEntity`'s detour once the client has answered for
/// `ent`, right before the engine's own PVS check in `ClientDLL_AddEntity`
/// (PRE `hw+0xbb1b`, POST `hw+0x1969f6`): in an HLTV demo the engine drops
/// every entity outside the camera's PVS there, unless `dev_overview` is set
/// (the check's skip, PRE `hw+0x20920`, POST `+0x1ad020`: `dev_overview`
/// and, in an HLTV demo, no `sv_cheats` needed). So for a player who gets a
/// glow, `dev_overview`'s value is 1 for that one check, and 0 again from
/// the next entity on ([`before_calc_refdef`] at the latest, before anything
/// is drawn). Only its value is touched, never its string, and only when it
/// is 0: someone using the overview themselves keeps it.
///
/// Safety: on the engine's thread; `ent` is the engine's `cl_entity_t` for
/// this call, or null.
pub unsafe fn after_add_entity(drawn: bool, ent: *const ClEntityS) {
    let cvar = DEV_OVERVIEW.load(Ordering::Relaxed);
    if OVERVIEW_SET.swap(false, Ordering::Relaxed) && !cvar.is_null() {
        // Safety: `dev_overview`'s cvar_t, which the engine keeps for good.
        unsafe { (*cvar).value = 0.0 };
    }
    if !drawn || ent.is_null() || !enabled() {
        return;
    }
    let (Some(e), Some(base)) = (engine::engfuncs(), engine::client_module_base()) else {
        return;
    };
    // Safety: the entity being added, valid for this call.
    let (index, player) = unsafe { ((*ent).index, (*ent).player) };
    if player == 0
        || !glows(
            index,
            player_info::team(base, index),
            player_info::is_dead(base, index),
            None,
        )
    {
        return;
    }
    // Safety: the engine's own accessor, called on its thread.
    if !playing_demo(e) || unsafe { (e.is_spectate_only)() } == 0 {
        return;
    }
    let cvar = if cvar.is_null() {
        // Safety: the engine's own lookup; null when there is no such cvar.
        let found = unsafe { (e.pfn_get_cvar_pointer)(c"dev_overview".as_ptr()) };
        DEV_OVERVIEW.store(found, Ordering::Relaxed);
        found
    } else {
        cvar
    };
    // Safety: as above.
    if !cvar.is_null() && unsafe { (*cvar).value } == 0.0 {
        unsafe { (*cvar).value = 1.0 };
        OVERVIEW_SET.store(true, Ordering::Relaxed);
    }
}

/// Puts `dev_overview` back before the view is set up and drawn, in case the
/// last entity added was a player [`after_add_entity`] let through.
pub fn before_calc_refdef() {
    defer::forget();
    let cvar = DEV_OVERVIEW.load(Ordering::Relaxed);
    if OVERVIEW_SET.swap(false, Ordering::Relaxed) && !cvar.is_null() {
        // Safety: `dev_overview`'s cvar_t, which the engine keeps for good.
        unsafe { (*cvar).value = 0.0 };
    }
}

/// The engine's `StudioDrawPoints`, as the client calls it. During our pass
/// each part of the model is drawn once per step of the silhouette's look.
unsafe extern "C" fn draw_points() {
    let real = REAL_DRAW_POINTS.load(Ordering::Acquire);
    if real == 0 {
        return;
    }
    // Safety: the engine's own function, which takes no arguments.
    let real: DrawPointsFn = unsafe { std::mem::transmute(real) };
    if !IN_PASS.load(Ordering::Relaxed) {
        return unsafe { real() };
    }
    // Safety: on the engine's thread, inside the pass's draw.
    unsafe { gl::draw_steps(|| real()) };
}

/// For `ds_debug_status`.
pub fn status() -> String {
    if REAL_DRAW_POINTS.load(Ordering::Acquire) == 0 {
        return "not installed (the studio API was never handed over)".to_string();
    }
    format!(
        "{} player silhouette(s) drawn so far, {}",
        PASSES.load(Ordering::Relaxed),
        defer::status()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teams_have_their_kill_feed_hue_and_nobody_else_glows() {
        let allies = glow_colour(player_info::ALLIES).unwrap();
        let axis = glow_colour(player_info::AXIS).unwrap();
        assert!(allies[1] > allies[0] && allies[1] > allies[2], "green");
        assert!(axis[0] > axis[1] && axis[0] > axis[2], "red");
        assert_eq!(glow_colour(0), None);
        assert_eq!(glow_colour(3), None, "spectators");
    }

    #[test]
    fn only_living_players_on_a_team_glow_and_not_the_in_eye_one() {
        let allies = Some(player_info::ALLIES);
        assert!(glows(5, allies, Some(false), None));
        assert!(glows(5, allies, Some(false), Some(6)));
        assert!(!glows(5, allies, Some(false), Some(5)), "the in-eye player");
        assert!(!glows(5, allies, Some(true), None), "dead");
        assert!(!glows(5, allies, None, None), "unknown");
        assert!(!glows(5, Some(3), Some(false), None), "spectator");
        assert!(!glows(5, None, Some(false), None));
        assert!(!glows(0, allies, Some(false), None), "not a player slot");
        assert!(!glows(33, allies, Some(false), None));
    }

    #[test]
    fn toggling_turns_xray_off_and_back_on_as_it_was() {
        // On at 2: off, remembering 2; then back on at 2.
        assert_eq!(toggled(2.0, 1), (0, 2));
        assert_eq!(toggled(0.0, 2), (2, 2));
        // Never on before: on at 1.
        assert_eq!(toggled(0.0, 1), (1, 1));
        assert_eq!(toggled(0.0, 0), (1, 1));
    }

    #[test]
    fn two_outlines_the_players_in_view_too() {
        assert!(!outlines_in_view(None));
        assert!(!outlines_in_view(Some(0.0)));
        assert!(!outlines_in_view(Some(1.0)));
        assert!(outlines_in_view(Some(2.0)));
    }
}
