//! X-ray (#1297): while a demo plays, every player behind a wall is drawn
//! through it as a soft silhouette in his team's colour, like CS:GO's GOTV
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
//! silhouette: his own model, nothing pushed out (#1742), in his team's
//! colour shaded by the engine's own lighting of the model and a little
//! see-through, with no outline of its own (`gl.rs`), the depth test turned
//! round (`GL_GREATER`) so it only lands where something already drawn is in
//! front of it. A player in the open gets none, a player behind a wall shows
//! through it, and one half behind a crate shows only where the crate hides
//! him. Drawn first, before the player himself, his own body never counts as
//! a wall. With `2` the model is also drawn as lines in the team's colour
//! where he is in view; the player then draws over their inner half, which
//! leaves an outline round him (#1743).
//!
//! "Already drawn" has to include every solid brush entity (crates, doors,
//! `func_wall`s), which the engine draws in one pass with the players, in
//! list order: so a player who shows through is drawn after the solid
//! entities instead (`defer`, #1603).
//!
//! During our pass the engine's `StudioDrawPoints` (wrapped by
//! `studio_draw`, which calls [`draw_points`]) draws each part of the model
//! once per step of the look (the silhouette; the outline first with `2`),
//! each step setting the pass's whole GL state before it draws; what the GL
//! state was before the
//! renderer's draw is saved once and put back after it. For each of those
//! draws the model's masked and additive texture flags are off
//! (`textures.rs`: they would turn depth writes back on), and `r_shadows` is
//! 0 for the pass (the engine's shadow would come out in the team colour).
//!
//! An HLTV demo drops every entity outside the camera's PVS before the
//! renderer sees it; [`after_add_entity`] lets the players through, so the
//! whole map's players show. A POV demo has only the players the recorder's
//! server sent (his own PVS), so those are all it can show.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};

use crate::engine::{self, ClEntityS, CvarSPartial, EngineStudioApiPartial};
use crate::names::console_name;
use crate::player_info;
use crate::plural::plural;
use crate::setting::Setting;
use crate::studio_draw;

pub mod colour;
mod defer;
mod gl;
mod textures;

pub use defer::{defer, flush as before_normal_triangles, mark_flush_hooked, mark_view_hooked};

/// The setting: 0 off, 1 players behind walls show through as silhouettes,
/// 2 and players in view get an outline too.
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

/// `int StudioDrawPlayer(int flags, entity_state_t *pplayer)`.
pub type DrawPlayerFn = unsafe extern "C" fn(i32, *mut c_void) -> i32;

/// `r_shadows`, looked up on the first pass.
static SHADOWS: AtomicPtr<CvarSPartial> = AtomicPtr::new(std::ptr::null_mut());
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

/// The silhouette colour for a `teamnumber`, or `None` for no team
/// (spectators, a slot not yet filled).
fn team_colour(team: i32) -> Option<[u8; 3]> {
    match team {
        player_info::ALLIES => Some(colour::allies()),
        player_info::AXIS => Some(colour::axis()),
        _ => None,
    }
}

/// Whether player `index` gets a silhouette: a player slot, on a team, alive,
/// and not the one the in-eye camera looks out of.
fn gets_silhouette(index: i32, team: Option<i32>, dead: Option<bool>, in_eye: Option<i32>) -> bool {
    (1..=32).contains(&index)
        && team.and_then(team_colour).is_some()
        && dead == Some(false)
        && in_eye != Some(index)
}

/// The player the renderer is about to draw, when he gets a silhouette.
struct Silhouette {
    ent: *mut ClEntityS,
    studio: &'static EngineStudioApiPartial,
    colour: [u8; 3],
}

/// The player a `StudioDrawPlayer` call with `flags` is about to draw, when
/// he gets a silhouette: x-ray on and installed, a demo playing, a living
/// player on a team, not the in-eye one, and not inside a pass already.
///
/// Safety: on the engine's thread, inside the renderer's `StudioDrawPlayer`.
unsafe fn silhouette_for(flags: i32) -> Option<Silhouette> {
    if flags & STUDIO_RENDER == 0 || !enabled() || !studio_draw::installed() || gl::in_pass() {
        return None;
    }
    let (studio, base) = (engine::engine_studio()?, engine::client_module_base()?);
    // Never in a live game, where x-ray would be a wallhack.
    if !engine::playing_demo() {
        return None;
    }
    let ent = studio_draw::current_entity(studio);
    if ent.is_null() {
        return None;
    }
    // Safety: the entity being drawn, valid for this call.
    let index = unsafe { (*ent).index };
    let team = player_info::team(base, index);
    if !gets_silhouette(index, team, player_info::is_dead(base, index), in_eye()) {
        return None;
    }
    let colour = team.and_then(team_colour)?;
    Some(Silhouette {
        ent,
        studio,
        colour,
    })
}

/// The player a `StudioDrawPlayer` call with `flags` is about to draw and the
/// studio API, when he gets a silhouette ([`defer`]).
///
/// Safety: as [`silhouette_for`].
unsafe fn player_with_silhouette(
    flags: i32,
) -> Option<(*mut ClEntityS, &'static EngineStudioApiPartial)> {
    unsafe { silhouette_for(flags) }.map(|s| (s.ent, s.studio))
}

/// Draws the player the renderer is about to draw as a silhouette, when he
/// gets one. `real` is the renderer's own `StudioDrawPlayer`, which the
/// caller runs next for the player himself.
///
/// Safety: on the engine's thread, inside the `StudioDrawPlayer` wrapper,
/// with its arguments.
pub unsafe fn before_player_drawn(real: DrawPlayerFn, flags: i32, pplayer: *mut c_void) {
    let Some(Silhouette { ent, colour, .. }) = (unsafe { silhouette_for(flags) }) else {
        return;
    };
    let look = gl::Look {
        colour,
        outline_in_view: outlines_in_view(XRAY.value()),
    };
    let shadows = engine::engfuncs().map_or(std::ptr::null_mut(), shadows_cvar);
    // Safety: the entity being drawn, valid for this call, and `r_shadows`'
    // cvar_t (or null), which the engine keeps for good: both put back as
    // soon as the pass ends, on the engine's thread. The draw is the
    // renderer's own function, drawing the same entity.
    let drawn = unsafe {
        let state = &raw mut (*ent).curstate;
        let shadows = if shadows.is_null() {
            std::ptr::null_mut()
        } else {
            &raw mut (*shadows).value
        };
        with_pass_holds(
            &raw mut (*state).rendermode,
            &raw mut (*state).renderfx,
            shadows,
            || {
                gl::silhouette_pass(look, || {
                    real(STUDIO_RENDER, pplayer);
                })
            },
        )
    };
    if drawn {
        PASSES.fetch_add(1, Ordering::Relaxed);
    }
}

/// Runs `draw` with the player's render mode and fx plain
/// ([`with_plain_render`]) and `r_shadows` at 0 ([`shadows_cvar`]), then
/// puts all three back. A null `shadows` (no such cvar) is left alone.
///
/// Safety: as [`held`], for all three.
unsafe fn with_pass_holds<R>(
    mode: *mut i32,
    fx: *mut i32,
    shadows: *mut f32,
    draw: impl FnOnce() -> R,
) -> R {
    unsafe { with_plain_render(mode, fx, || held(shadows, 0.0, draw)) }
}

/// Runs `draw` with the render mode and fx at `mode` and `fx` normal, then
/// puts back what they were: a transparent mode would blend the silhouette,
/// a glow shell would push it out.
///
/// Safety: as [`held`], for both.
unsafe fn with_plain_render<R>(mode: *mut i32, fx: *mut i32, draw: impl FnOnce() -> R) -> R {
    unsafe { held(mode, RENDER_NORMAL, || held(fx, RENDER_FX_NONE, draw)) }
}

/// Runs `draw` with `*slot` at `during`, then puts back what it held. A null
/// `slot` (a cvar not found) is left alone.
///
/// Safety: `slot` is null or valid for reads and writes for the whole call,
/// on the thread that owns it.
unsafe fn held<T: Copy, R>(slot: *mut T, during: T, draw: impl FnOnce() -> R) -> R {
    if slot.is_null() {
        return draw();
    }
    let saved = unsafe { slot.replace(during) };
    let out = draw();
    unsafe { slot.write(saved) };
    out
}

/// `r_shadows`' cvar, found once. Held at 0 for the pass: the engine's
/// `GL_StudioDrawShadow` (PRE `hw+0x88370`, POST `hw+0x1f3e60`) runs after
/// each part with the pass's fog still on, which would draw every x-rayed
/// player's shadow in his team's colour, in plain view on the floor.
fn shadows_cvar(e: &engine::ClEngineFuncsPartial) -> *mut CvarSPartial {
    let known = SHADOWS.load(Ordering::Relaxed);
    if !known.is_null() {
        return known;
    }
    // Safety: the engine's own lookup; null when there is no such cvar.
    let found = unsafe { (e.pfn_get_cvar_pointer)(c"r_shadows".as_ptr()) };
    SHADOWS.store(found, Ordering::Relaxed);
    found
}

/// Called from `HUD_AddEntity`'s detour once the client has answered for
/// `ent`, right before the engine's own PVS check in `ClientDLL_AddEntity`
/// (PRE `hw+0xbb1b`, POST `hw+0x1969f6`): in an HLTV demo the engine drops
/// every entity outside the camera's PVS there, unless `dev_overview` is set
/// (the check's skip, PRE `hw+0x20920`, POST `+0x1ad020`: `dev_overview`
/// and, in an HLTV demo, no `sv_cheats` needed). So for a player who gets a
/// silhouette, `dev_overview`'s value is 1 for that one check, and 0 again from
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
        || !gets_silhouette(
            index,
            player_info::team(base, index),
            player_info::is_dead(base, index),
            None,
        )
    {
        return;
    }
    if !engine::spectating_a_demo() {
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

/// The player the in-eye camera looks out of, whose own body isn't drawn:
/// nobody while a grenade has the view (`spectator_grenade`).
fn in_eye() -> Option<i32> {
    looked_out_of(
        crate::spectator_target::in_eye_target(),
        crate::spectator_grenade::away(),
    )
}

fn looked_out_of(in_eye: Option<i32>, view_away: bool) -> Option<i32> {
    in_eye.filter(|_| !view_away)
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

/// Draws one part of a model with `real`, the engine's `StudioDrawPoints`:
/// once as it is, or during our pass once per step of the silhouette's look,
/// with the model's masked and additive texture flags off (`textures.rs`).
///
/// Safety: on the engine's thread, inside the client's own call of it;
/// `header` is the one the client just handed the engine for this draw.
pub unsafe fn draw_points(header: *mut u8, real: impl Fn()) {
    if !gl::in_pass() {
        return real();
    }
    unsafe { draw_part(header, || gl::draw_steps(real)) }
}

/// Runs `draw` (one part's steps) with `header`'s masked and additive
/// texture flags off, then puts them back exactly.
///
/// Safety: on the engine's thread; `header` is null or the `studiohdr_t`
/// `draw` draws from.
unsafe fn draw_part(header: *mut u8, draw: impl FnOnce()) {
    unsafe {
        let cleared = textures::clear(header);
        draw();
        textures::restore(header, &cleared);
    }
}

/// For `ds_debug_status`.
pub fn status() -> String {
    if !studio_draw::installed() {
        return "not installed (the studio API was never handed over)".to_string();
    }
    format!(
        "{} player {} drawn so far, {}, {}",
        PASSES.load(Ordering::Relaxed),
        plural(PASSES.load(Ordering::Relaxed), "silhouette", "silhouettes"),
        gl::blend_colour_status(),
        defer::status()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teams_have_their_kill_feed_hue_and_nobody_else_gets_one() {
        let allies = team_colour(player_info::ALLIES).unwrap();
        let axis = team_colour(player_info::AXIS).unwrap();
        assert!(allies[1] > allies[0] && allies[1] > allies[2], "green");
        assert!(axis[0] > axis[1] && axis[0] > axis[2], "red");
        assert_eq!(team_colour(0), None);
        assert_eq!(team_colour(3), None, "spectators");
    }

    #[test]
    fn only_living_players_on_a_team_get_one_and_not_the_in_eye_one() {
        let allies = Some(player_info::ALLIES);
        assert!(gets_silhouette(5, allies, Some(false), None));
        assert!(gets_silhouette(5, allies, Some(false), Some(6)));
        assert!(
            !gets_silhouette(5, allies, Some(false), Some(5)),
            "the in-eye player"
        );
        assert!(!gets_silhouette(5, allies, Some(true), None), "dead");
        assert!(!gets_silhouette(5, allies, None, None), "unknown");
        assert!(!gets_silhouette(5, Some(3), Some(false), None), "spectator");
        assert!(!gets_silhouette(5, None, Some(false), None));
        assert!(
            !gets_silhouette(0, allies, Some(false), None),
            "not a player slot"
        );
        assert!(!gets_silhouette(33, allies, Some(false), None));
    }

    /// On a grenade, the player watched in first person is drawn like any
    /// other, so they get a silhouette like any other.
    #[test]
    fn nobody_is_looked_out_of_while_the_view_is_on_a_grenade() {
        assert_eq!(looked_out_of(Some(5), false), Some(5));
        assert_eq!(looked_out_of(Some(5), true), None);
        assert_eq!(looked_out_of(None, true), None);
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
    fn the_pass_draws_in_the_plain_render_mode_and_puts_the_players_back() {
        // kRenderTransAdd, kRenderFxGlowShell.
        let (mut mode, mut fx) = (5, 19);
        let (m, f) = (&raw mut mode, &raw mut fx);
        let during = unsafe { with_plain_render(m, f, || (*m, *f)) };
        assert_eq!(during, (RENDER_NORMAL, RENDER_FX_NONE));
        assert_eq!((mode, fx), (5, 19));
    }

    #[test]
    fn a_held_value_is_back_after_the_draw_and_a_missing_cvar_is_skipped() {
        let mut shadows = 1.0f32;
        let slot = &raw mut shadows;
        let during = unsafe { held(slot, 0.0, || *slot) };
        assert_eq!(during, 0.0, "r_shadows off for the pass");
        assert_eq!(shadows, 1.0);
        let ran = unsafe { held(std::ptr::null_mut::<f32>(), 0.0, || true) };
        assert!(ran, "no cvar: the pass still draws");
    }

    #[test]
    fn the_pass_holds_r_shadows_at_0_and_the_render_plain_and_puts_all_back() {
        let (mut mode, mut fx, mut shadows) = (5, 19, 1.0f32);
        let (m, f, s) = (&raw mut mode, &raw mut fx, &raw mut shadows);
        let during = unsafe { with_pass_holds(m, f, s, || (*m, *f, *s)) };
        assert_eq!(
            during,
            (RENDER_NORMAL, RENDER_FX_NONE, 0.0),
            "no shadow blob"
        );
        assert_eq!((mode, fx, shadows), (5, 19, 1.0));
        let ran = unsafe { with_pass_holds(m, f, std::ptr::null_mut(), || true) };
        assert!(ran, "no r_shadows: the pass still draws");
    }

    #[test]
    fn a_part_drawn_in_the_pass_has_its_masked_flags_off_during_the_draw_and_back_after() {
        // Masked (the Luger), plain, additive | chrome.
        let before = [0x40, 0, 0x20 | 0x02];
        let mut bytes = textures::made_up::header(&before);
        let ptr = bytes.as_mut_ptr();
        let mut during = Vec::new();
        unsafe {
            draw_part(ptr, || {
                let now = std::slice::from_raw_parts(ptr, bytes.len());
                during = textures::made_up::flags_of(now, 3);
            })
        };
        assert_eq!(during, [0, 0, 0x02], "no depth writes from the Luger");
        assert_eq!(textures::made_up::flags_of(&bytes, 3), before);
    }

    #[test]
    fn two_outlines_the_players_in_view_too() {
        assert!(!outlines_in_view(None));
        assert!(!outlines_in_view(Some(0.0)));
        assert!(!outlines_in_view(Some(1.0)));
        assert!(outlines_in_view(Some(2.0)));
    }
}
