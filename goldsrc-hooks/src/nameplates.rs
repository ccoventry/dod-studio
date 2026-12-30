//! `ds_spec_show_player_info` (#1130): a name above each player the game draws
//! this frame, a health bar, or both, while an HLTV demo plays. One setting, off by
//! default: 1 the name alone, 2 the health bar alone, 3 both. A second one,
//! `ds_spec_hide_info_behind_walls`, off by default too, keeps them to the
//! players the camera has a clear line to.
//!
//! ## What is drawn
//!
//! - **Who:** the players `client.dll`'s `HUD_AddEntity` let through this
//!   frame ([`note_added`], from `engine/client_exports.rs`'s detour, after the real one
//!   answered): every player the engine is about to render, so nobody out of
//!   the recorder's view, nobody the hook's own `ds_map_hide_asset` hid, and
//!   not the player an HLTV camera watches in-eye (the client returns 0 for
//!   him). Anyone
//!   `g_PlayerExtraInfo` holds as dead or not on Allies or Axis.
//! - **Where:** 12 units over the top of the player's box
//!   (`curstate.maxs[2]`, which follows crouch and prone), at the place the
//!   engine draws him this frame (`cl_entity_t::origin`), through TriAPI's
//!   `WorldToScreen`, the engine's own projection, so a FOV change
//!   (`default_fov`, HLAE's `mirv_fov`) moves the plates with the view. A
//!   player so close that the point over his head is above the screen gets
//!   his plate at the top edge, over him.
//! - **The name:** the one the scoreboard shows, so `ds_player_change_name`
//!   applies, in the engine's console font, in a light tint of the kill
//!   feed's team colour over a translucent box.
//! - **The health:** `g_PlayerExtraInfo[i].health` (`player_info.rs` says
//!   who fills it: the entity state in every demo, the `HLTV` message too
//!   in HLTV demos), as a bar from green to red; nothing outside 1..=100.
//!
//! Names show through walls: "drawn this frame" means in the camera's
//! potentially visible set, not in its line of sight. With
//! [`BEHIND_WALLS_NAME`] on, a player no line reaches gets no plate;
//! `player_sight.rs` says what counts as in the way.
//!
//! ## When the places are worked out
//!
//! In the frame's main view ([`place`], just before its
//! `HUD_DrawTransparentTriangles`), not when the HUD draws. By then the
//! engine may have rendered a second view, the overview map's
//! (`_cl_minimap`, #897), with another camera and another shape, and
//! `WorldToScreen` and the drawn view's eye both answer for the last view
//! rendered. The places stay until the next frame's main view replaces them.
//!
//! Only in HLTV demos: in a live game the plates would show enemies through
//! walls, and in a POV demo they would read as a wallhack in a clip, where the
//! game's own teammate name and health line already exists.
//!
//! ## Cost
//!
//! Off: one atomic load per entity in `HUD_AddEntity` and per render view,
//! and one cvar read in `HUD_Redraw`. On: per frame, one `WorldToScreen`, one
//! text measure, one or two boxes and one string per player drawn, and no
//! allocation. Kept to the players in sight, each player costs one to five
//! lines, the first clear one ending it (one when the head shows, five behind
//! a wall). A line is one trace; when something see-through comes first, one
//! more and one per such thing, ten at most, so 50 a player at the very worst.
//! Everything runs on the engine's thread; the only shared state is atomics.

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the drawing is 32-bit only")
)]

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

use crate::names::console_name;
use crate::player_sight::Body;
use crate::setting::Cvar;

pub const NAME: &str = console_name!("spec_show_player_info");

pub static CVAR: Cvar = Cvar::new();

/// Keeps the plates to the players the camera has a clear line to.
pub const BEHIND_WALLS_NAME: &str = console_name!("spec_hide_info_behind_walls");

pub static BEHIND_WALLS: Cvar = Cvar::new();

/// Whether the setting was on at the last `HUD_Redraw`, so `note_added`
/// costs one load while it is off.
static ENABLED: AtomicBool = AtomicBool::new(false);
/// Bit `i - 1` set: player `i` was let through `HUD_AddEntity` since the
/// last main view.
static ADDED: AtomicU32 = AtomicU32::new(0);
/// The frame's main view has been worked out and not drawn yet, so the next
/// `HUD_DrawTransparentTriangles` is its own.
static MAIN_VIEW_COMING: AtomicBool = AtomicBool::new(false);
/// Bit `i - 1` set: player `i` has a plate this frame, at [`ANCHORS`]`[i - 1]`.
static PLACED: AtomicU32 = AtomicU32::new(0);
/// Where each placed player's plate goes, as [`plate_anchor`] answers it.
static ANCHORS: [[AtomicI32; 2]; 32] = [const { [const { AtomicI32::new(0) }; 2] }; 32];

/// Units above the top of a player's box the plate sits at.
const ABOVE_HEAD: f32 = 12.0;

type Rgb = (i32, i32, i32);

/// Lighter tints of DoD's kill-feed colours (`deathmsg::backdrop`'s
/// `ALLIES_NAME` (76, 102, 76) and `AXIS_NAME` (255, 63, 63)): the game's
/// Allies green is too dark to read over a map.
const ALLIES_TEXT: (f32, f32, f32) = (0.6, 0.85, 0.6);
const AXIS_TEXT: (f32, f32, f32) = (1.0, 0.5, 0.5);
const BOX: Rgb = (0, 0, 0);
const BOX_ALPHA: i32 = 140;
const BAR_ALPHA: i32 = 220;
/// Around the name, and between the name and the bar.
const PADDING: i32 = 2;

/// Called from `engine/client_exports.rs`'s `HUD_AddEntity` detour for each entity the
/// client let through. Notes the players among them.
///
/// # Safety
///
/// `entity` is the engine's `cl_entity_t` for this call, or null.
pub(crate) unsafe fn note_added(entity: *const crate::engine::ClEntityS) {
    if !ENABLED.load(Ordering::Relaxed) || entity.is_null() {
        return;
    }
    // Safety: the caller's.
    let (player, index) = unsafe { ((*entity).player, (*entity).index) };
    if player != 0
        && let Some(bit) = player_bit(index)
    {
        ADDED.fetch_or(bit, Ordering::Relaxed);
    }
}

/// The [`ADDED`] bit of entity `index`, for the 32 player slots.
fn player_bit(index: i32) -> Option<u32> {
    (1..=32).contains(&index).then(|| 1u32 << (index - 1))
}

/// The pixel a `WorldToScreen` result (-1..1 each way, y up) lands on, if it
/// is on the screen.
fn to_pixels(ndc: [f32; 2], width: i32, height: i32) -> Option<(i32, i32)> {
    let [x, y] = ndc;
    if !(-1.0..=1.0).contains(&x) || !(-1.0..=1.0).contains(&y) {
        return None;
    }
    let px = (1.0 + x) * 0.5 * width as f32;
    let py = (1.0 - y) * 0.5 * height as f32;
    Some((px as i32, py as i32))
}

/// Where a plate goes: its point over the head on the screen, or, when that
/// point is above the top while the player himself is on screen (a player
/// close to the camera), the top edge over him, so the nearest player keeps
/// his plate instead of losing it (#1130). `None` when he's off screen.
fn plate_anchor(
    plate: [f32; 2],
    player_on_screen: impl FnOnce() -> bool,
    width: i32,
    height: i32,
) -> Option<(i32, i32)> {
    to_pixels(plate, width, height).or_else(|| {
        let [x, y] = plate;
        let above_top = (-1.0..=1.0).contains(&x) && y > 1.0;
        if above_top && player_on_screen() {
            to_pixels([x, 1.0], width, height)
        } else {
            None
        }
    })
}

/// The height the plate sits at over the player's origin.
fn plate_height(body: Body) -> f32 {
    body.top + ABOVE_HEAD
}

/// The bar's fill, 0..=1, for a health value; `None` for anything outside
/// 1..=100 (dead, or never heard).
fn health_fraction(health: i32) -> Option<f32> {
    (1..=100).contains(&health).then(|| health as f32 / 100.0)
}

/// Green at full health through yellow to red.
fn bar_colour(fraction: f32) -> Rgb {
    let f = fraction.clamp(0.0, 1.0);
    let red = if f > 0.5 {
        (2.0 - 2.0 * f) * 255.0
    } else {
        255.0
    };
    let green = if f < 0.5 { 2.0 * f * 255.0 } else { 255.0 };
    (red as i32, green as i32, 0)
}

/// The bar's size for a screen `height` px tall: 49x5 at 1080.
fn bar_size(height: i32) -> (i32, i32) {
    ((height / 22).max(24), (height / 216).max(3))
}

/// Where a plate's parts go, as `[x0, y0, x1, y1]` boxes.
#[derive(Debug, PartialEq, Eq)]
struct Layout {
    /// The name's top-left, and its box.
    name: Option<((i32, i32), [i32; 4])>,
    bar: Option<[i32; 4]>,
}

/// The plate over a head at `anchor`: the bar's bottom edge on it, the name
/// over the bar, both centred. `name` is the text's size, `bar` the bar's.
/// A plate whose top would leave the screen moves down until it fits (the
/// bar's 1 px outline included).
fn layout(anchor: (i32, i32), name: Option<(i32, i32)>, bar: Option<(i32, i32)>) -> Layout {
    let tall = bar.map_or(0, |(_, h)| h + PADDING) + name.map_or(0, |(_, h)| h + PADDING);
    let (cx, mut bottom) = (anchor.0, anchor.1.max(tall + 1));
    let bar_box = bar.map(|(w, h)| {
        let r = [cx - w / 2, bottom - h, cx - w / 2 + w, bottom];
        bottom -= h + PADDING;
        r
    });
    let name_box = name.map(|(w, h)| {
        let left = cx - w / 2;
        let top = bottom - h;
        (
            (left, top),
            [
                left - PADDING,
                top - PADDING,
                left + w + PADDING,
                bottom + PADDING,
            ],
        )
    });
    Layout {
        name: name_box,
        bar: bar_box,
    }
}

/// Called right after the client worked out the frame's main view
/// (`V_CalcRefdef` with `nextView` 0): what it draws next is that view.
pub(crate) fn main_view_worked_out() {
    if ENABLED.load(Ordering::Relaxed) {
        MAIN_VIEW_COMING.store(true, Ordering::Relaxed);
    }
}

/// Works out where the plates go, once in the frame's main view. Called just
/// before every view's `HUD_DrawTransparentTriangles`; HLAE renders the main
/// view more than once while it records several streams, all from one
/// `V_CalcRefdef`.
///
/// # Safety
///
/// On the engine's thread, while it renders a view.
pub(crate) unsafe fn place() {
    if !MAIN_VIEW_COMING.swap(false, Ordering::Relaxed) {
        return;
    }
    let added = ADDED.swap(0, Ordering::Relaxed);
    #[cfg(target_arch = "x86")]
    // Safety: the caller's.
    let placed = unsafe { live::place(added, BEHIND_WALLS.on()) };
    #[cfg(not(target_arch = "x86"))]
    let placed = {
        let _ = added;
        0
    };
    PLACED.store(placed, Ordering::Relaxed);
}

/// Draws the plates. Runs after `client.dll`'s own `HUD_Redraw`, every frame.
///
/// # Safety
///
/// On the engine's thread, inside `HUD_Redraw`.
pub(crate) unsafe fn draw(intermission: i32) {
    let show = Show::from_value(CVAR.value().unwrap_or(0.0));
    let on = show.names || show.health;
    if !on && ENABLED.load(Ordering::Relaxed) {
        // So turning it on again starts from that frame's own places.
        ADDED.store(0, Ordering::Relaxed);
        PLACED.store(0, Ordering::Relaxed);
        MAIN_VIEW_COMING.store(false, Ordering::Relaxed);
    }
    ENABLED.store(on, Ordering::Relaxed);
    let placed = PLACED.load(Ordering::Relaxed);
    let wanted = on && placed != 0 && intermission == 0;
    #[cfg(target_arch = "x86")]
    if wanted {
        // Safety: the caller's.
        unsafe { live::draw(placed, show) };
    }
    #[cfg(not(target_arch = "x86"))]
    let _ = wanted;
}

/// Which parts of the plate are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Show {
    names: bool,
    health: bool,
}

impl Show {
    /// The parts a `ds_spec_show_player_info` value turns on: 1 the name,
    /// 2 the health bar, 3 both; 0 and anything else none.
    fn from_value(value: f32) -> Self {
        let (names, health) = match value as i32 {
            1 => (true, false),
            2 => (false, true),
            3 => (true, true),
            _ => (false, false),
        };
        Self { names, health }
    }
}

#[cfg(target_arch = "x86")]
mod live {
    use std::ffi::CStr;

    use super::*;
    use crate::engine::{self, ClEntityS, HudPlayerInfo, ScreenInfo};
    use crate::player_info;
    use crate::player_sight;

    /// The name the scoreboard shows for `index`: a `ds_player_change_name`
    /// rename, else the engine's.
    fn shown_name(e: &engine::ClEngineFuncsPartial, index: i32) -> Option<&'static CStr> {
        let mut info = HudPlayerInfo::empty();
        // Safety: the engine's own function, on its thread, into a struct of
        // the layout it writes.
        unsafe { (e.pfn_get_player_info)(index, &mut info) };
        if info.name.is_null() {
            return None;
        }
        // Safety: a pointer into the engine's static player array.
        let real = unsafe { CStr::from_ptr(info.name) };
        if real.is_empty() {
            return None;
        }
        Some(crate::player_names::new_name_for(index, real.to_bytes()).unwrap_or(real))
    }

    /// The screen the HUD draws on, or `None` before it has a size.
    fn screen_info(e: &engine::ClEngineFuncsPartial) -> Option<ScreenInfo> {
        let mut screen = ScreenInfo {
            size: size_of::<ScreenInfo>() as i32,
            width: 0,
            height: 0,
            flags: 0,
            char_height: 0,
            char_widths: [0; 256],
        };
        // Safety: the engine's own call, into a struct whose size it checks.
        unsafe { (e.pfn_get_screen_info)(&mut screen) };
        (screen.width > 0 && screen.height > 0).then_some(screen)
    }

    /// Fills [`ANCHORS`] for the players among `added` who get a plate this
    /// frame and returns their [`PLACED`] bits; with `in_sight_only`, only the
    /// ones the camera has a clear line to.
    ///
    /// # Safety
    ///
    /// On the engine's thread, while it renders the frame's main view.
    pub(super) unsafe fn place(added: u32, in_sight_only: bool) -> u32 {
        let (Some(e), Some(base)) = (engine::engfuncs(), engine::client_module_base()) else {
            return 0;
        };
        if added == 0 || !engine::spectating_a_demo() || e.p_tri_api.is_null() {
            return 0;
        }
        let Some(screen) = screen_info(e) else {
            return 0;
        };
        // Safety: the engine's TriAPI table, valid for the session.
        let tri = unsafe { &*e.p_tri_api };
        let eye = in_sight_only
            .then(crate::event_trace::drawn_view)
            .flatten()
            .map(|(eye, _)| eye);
        let own = crate::engine::local_player().map(|e| e.index);

        let mut placed = 0;
        for index in 1..=32 {
            let bit = 1 << (index - 1);
            if added & bit == 0 || Some(index) == own {
                continue;
            }
            let team = player_info::team(base, index).unwrap_or(0);
            if !matches!(team, player_info::ALLIES | player_info::AXIS)
                || player_info::is_dead(base, index).unwrap_or(true)
            {
                continue;
            }
            // Safety: the engine's accessor, null for an empty slot.
            let entity = unsafe { (e.get_entity_by_index)(index) } as *const ClEntityS;
            if entity.is_null() {
                continue;
            }
            // Safety: a non-null `cl_entity_t`, for this frame, on this thread.
            let (origin, bottom, top) = unsafe {
                let state = &(*entity).curstate;
                ((*entity).origin, state.mins.z, state.maxs.z)
            };
            let at = [origin.x, origin.y, origin.z];
            let body = Body::new(at, bottom, top);
            // Where the engine puts a point on the screen, behind the eye none.
            let to_screen = |world: [f32; 3]| {
                let mut ndc = [0f32; 3];
                // Safety: three floats in, three out; 1 means behind the eye.
                let behind =
                    unsafe { (tri.world_to_screen)(world.as_ptr(), ndc.as_mut_ptr()) } != 0;
                (!behind).then_some([ndc[0], ndc[1]])
            };
            let Some(plate) = to_screen([at[0], at[1], at[2] + plate_height(body)]) else {
                continue;
            };
            let player_on_screen = || {
                to_screen(at)
                    .and_then(|ndc| to_pixels(ndc, screen.width, screen.height))
                    .is_some()
            };
            let Some((x, y)) = plate_anchor(plate, player_on_screen, screen.width, screen.height)
            else {
                continue;
            };
            if eye.is_some_and(|eye| !player_sight::in_sight(eye, body)) {
                continue;
            }
            let [to_x, to_y] = &ANCHORS[index as usize - 1];
            to_x.store(x, Ordering::Relaxed);
            to_y.store(y, Ordering::Relaxed);
            placed |= bit;
        }
        placed
    }

    /// # Safety
    ///
    /// On the engine's thread, inside `HUD_Redraw`.
    pub(super) unsafe fn draw(placed: u32, show: Show) {
        let (Some(e), Some(base)) = (engine::engfuncs(), engine::client_module_base()) else {
            return;
        };
        // The places outlive the demo they were worked out in.
        if !engine::spectating_a_demo() {
            return;
        }
        let Some(screen) = screen_info(e) else {
            return;
        };
        for (index, anchor) in (1..=32).zip(&ANCHORS) {
            if placed & (1 << (index - 1)) == 0 {
                continue;
            }
            let anchor = (
                anchor[0].load(Ordering::Relaxed),
                anchor[1].load(Ordering::Relaxed),
            );
            let team = player_info::team(base, index).unwrap_or(0);
            let name = if show.names {
                shown_name(e, index)
            } else {
                None
            };
            let fraction = if show.health {
                health_fraction(player_info::health(base, index).unwrap_or(0))
            } else {
                None
            };
            // Safety: the caller's.
            unsafe { plate(e, &screen, anchor, team, name, fraction) };
        }
    }

    /// One player's plate.
    ///
    /// # Safety
    ///
    /// On the engine's thread, inside `HUD_Redraw`.
    unsafe fn plate(
        e: &engine::ClEngineFuncsPartial,
        screen: &ScreenInfo,
        anchor: (i32, i32),
        team: i32,
        name: Option<&CStr>,
        fraction: Option<f32>,
    ) {
        let text_size = name.map(|n| {
            let (mut w, mut h) = (0, 0);
            // Safety: the engine's own measure, of a NUL-terminated string.
            unsafe { (e.pfn_draw_console_string_len)(n.as_ptr(), &mut w, &mut h) };
            (w, h)
        });
        let bar = fraction.map(|_| bar_size(screen.height));
        let at = layout(anchor, text_size, bar);
        // Safety: inside HUD_Redraw, with the engine's GL context current.
        unsafe {
            if let (Some(((x, y), rect)), Some(n)) = (at.name, name) {
                crate::deathmsg::fill_box(rect, BOX, BOX_ALPHA);
                let (r, g, b) = if team == player_info::AXIS {
                    AXIS_TEXT
                } else {
                    ALLIES_TEXT
                };
                (e.pfn_draw_set_text_color)(r, g, b);
                (e.pfn_draw_console_string)(x, y, n.as_ptr());
            }
            if let (Some(rect), Some(f)) = (at.bar, fraction) {
                let [x0, y0, x1, y1] = rect;
                crate::deathmsg::fill_box([x0 - 1, y0 - 1, x1 + 1, y1 + 1], BOX, BAR_ALPHA);
                let filled = x0 + ((x1 - x0) as f32 * f).round() as i32;
                crate::deathmsg::fill_box([x0, y0, filled, y1], bar_colour(f), BAR_ALPHA);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_picks_the_name_the_bar_or_both() {
        let show = |names, health| Show { names, health };
        assert_eq!(Show::from_value(0.0), show(false, false));
        assert_eq!(Show::from_value(1.0), show(true, false));
        assert_eq!(Show::from_value(2.0), show(false, true));
        assert_eq!(Show::from_value(3.0), show(true, true));
        assert_eq!(Show::from_value(4.0), show(false, false));
        assert_eq!(Show::from_value(-1.0), show(false, false));
        assert_eq!(Show::from_value(f32::NAN), show(false, false));
    }

    /// The overview map's view comes after the main one and has a camera of
    /// its own, so the places are the main view's (#1130).
    #[test]
    fn the_places_are_worked_out_once_in_the_main_view() {
        ENABLED.store(true, Ordering::Relaxed);
        ADDED.store(1, Ordering::Relaxed);
        // Safety: outside the game `place` only moves the flags.
        unsafe { place() };
        assert_eq!(ADDED.load(Ordering::Relaxed), 1, "no main view yet");
        main_view_worked_out();
        unsafe { place() };
        assert_eq!(ADDED.load(Ordering::Relaxed), 0, "the main view took them");
        ADDED.store(1, Ordering::Relaxed);
        unsafe { place() };
        assert_eq!(ADDED.load(Ordering::Relaxed), 1, "the map's view did not");
        ADDED.store(0, Ordering::Relaxed);
        ENABLED.store(false, Ordering::Relaxed);
    }

    #[test]
    fn only_the_32_player_slots_have_a_bit() {
        assert_eq!(player_bit(0), None);
        assert_eq!(player_bit(1), Some(1));
        assert_eq!(player_bit(32), Some(1 << 31));
        assert_eq!(player_bit(33), None);
        assert_eq!(player_bit(-5), None);
    }

    #[test]
    fn a_point_off_the_screen_has_no_pixel() {
        assert_eq!(to_pixels([1.2, 0.0], 1920, 1080), None);
        assert_eq!(to_pixels([0.0, -1.01], 1920, 1080), None);
        assert_eq!(to_pixels([f32::NAN, 0.0], 1920, 1080), None);
    }

    #[test]
    fn the_screen_centre_and_top_left_land_where_expected() {
        assert_eq!(to_pixels([0.0, 0.0], 1920, 1080), Some((960, 540)));
        // y is up in WorldToScreen's result, down on the screen.
        assert_eq!(to_pixels([-1.0, 1.0], 1920, 1080), Some((0, 0)));
    }

    #[test]
    fn a_close_players_plate_sticks_to_the_top_edge() {
        // Over the top, the player on screen: the top edge over him.
        assert_eq!(
            plate_anchor([0.0, 1.3], || true, 1920, 1080),
            Some((960, 0))
        );
        // Over the top, the player off screen too: nothing.
        assert_eq!(plate_anchor([0.0, 1.3], || false, 1920, 1080), None);
        // Off a side or below: nothing, whoever is on screen.
        assert_eq!(plate_anchor([1.3, 0.0], || true, 1920, 1080), None);
        assert_eq!(plate_anchor([0.0, -1.3], || true, 1920, 1080), None);
        // On screen: where it is, without asking about the player.
        assert_eq!(
            plate_anchor([0.0, 0.0], || unreachable!(), 1920, 1080),
            Some((960, 540))
        );
    }

    #[test]
    fn a_plate_at_the_top_edge_moves_down_onto_the_screen() {
        let at = layout((100, 0), Some((40, 12)), Some((49, 5)));
        let (_, name_box) = at.name.unwrap();
        assert!(name_box[1] >= 0, "{at:?}");
        assert!(at.bar.unwrap()[1] >= 1, "{at:?}");
        let at = layout((100, 0), None, Some((49, 5)));
        assert!(at.bar.unwrap()[1] >= 1, "{at:?}");
    }

    #[test]
    fn the_plate_follows_the_box_top_and_falls_back_to_standing() {
        let height = |maxs_z: f32| plate_height(Body::new([0.0; 3], -maxs_z, maxs_z));
        assert_eq!(height(18.0), 30.0);
        assert_eq!(height(0.0), 48.0);
        assert_eq!(height(f32::NAN), 48.0);
    }

    #[test]
    fn health_outside_1_to_100_draws_no_bar() {
        assert_eq!(health_fraction(0), None);
        assert_eq!(health_fraction(-3), None);
        assert_eq!(health_fraction(101), None);
        assert_eq!(health_fraction(100), Some(1.0));
        assert_eq!(health_fraction(25), Some(0.25));
    }

    #[test]
    fn the_bar_goes_green_to_yellow_to_red() {
        assert_eq!(bar_colour(1.0), (0, 255, 0));
        assert_eq!(bar_colour(0.5), (255, 255, 0));
        assert_eq!(bar_colour(0.0), (255, 0, 0));
    }

    #[test]
    fn the_bar_is_49_by_5_at_1080_and_never_tiny() {
        assert_eq!(bar_size(1080), (49, 5));
        assert_eq!(bar_size(240), (24, 3));
    }

    #[test]
    fn the_name_sits_over_the_bar_both_centred_on_the_head() {
        let at = layout((100, 200), Some((40, 12)), Some((48, 5)));
        assert_eq!(at.bar, Some([76, 195, 124, 200]));
        // The bar is 5 high plus the padding: the name's bottom at 193.
        assert_eq!(at.name, Some(((80, 181), [78, 179, 122, 195])));
    }

    #[test]
    fn a_name_alone_sits_on_the_head() {
        let at = layout((100, 200), Some((40, 12)), None);
        assert_eq!(at.bar, None);
        assert_eq!(at.name, Some(((80, 188), [78, 186, 122, 202])));
    }
}
