//! Whether the camera has a clear line to a player, for
//! `ds_spec_hide_info_behind_walls` (#1130).
//!
//! The engine draws every player in the camera's potentially visible set,
//! which reaches round corners and through closed doors, so "drawn this frame"
//! doesn't say "in sight". This asks the engine's own trace
//! ([`crate::event_trace`]), from the eye to a few points of the player's box;
//! one clear line is enough, so a player leaning out of a corner counts.
//!
//! ## What hides a player
//!
//! The world, and any brush entity that looks solid (a crate, a door, a
//! `func_wall`). A brush entity the eye sees through doesn't: glass, fences,
//! grates and foliage carry a see-through render mode, and the line goes on
//! behind them ([`see_through`]). It goes past the whole entity, so a trunk
//! standing behind leaves of the same entity doesn't hide anyone. Players and
//! other models never do: the trace skips studio models, so a tank or a cart
//! doesn't hide who stands behind it.
//!
//! A camera inside a wall sees nobody.

#![cfg_attr(
    not(target_arch = "x86"),
    allow(
        dead_code,
        reason = "its one caller, the name plates' drawing, is 32-bit only"
    )
)]

use crate::event_trace::{self, NoEngine, Past, Stop};

/// How far under the top of the box the head point is, and over its bottom
/// the legs point.
const IN_FROM_THE_ENDS: f32 = 8.0;
/// How far each shoulder is from the middle. The box is 16 to a side; less,
/// so a point isn't clear while the model itself is still behind the corner.
const SHOULDER: f32 = 10.0;
/// How many see-through things one line looks behind for a solid-looking one.
/// Past that the player counts as in sight: nothing drawn in the normal mode
/// is in the way.
const MOST_SEE_THROUGH: usize = 8;
/// How far past a see-through thing's surface the line goes on, so the next
/// trace never starts where the last one stopped.
const STEP_ON: f32 = 1.0;

/// `kRenderNormal`, `kRenderTransAlpha` and `kRenderTransAdd` (`const.h`).
const RENDER_NORMAL: i32 = 0;
const RENDER_TRANS_ALPHA: i32 = 4;
const RENDER_TRANS_ADD: i32 = 5;
/// `renderamt` from which a blended brush hides what's behind it, as
/// `native`'s `maps::crossing` has it.
const OPAQUE: i32 = 250;

/// The standing hull's top and bottom over a player's origin.
const STANDING_TOP: f32 = 36.0;
const STANDING_BOTTOM: f32 = -36.0;

/// A player's box this frame: where the engine draws them, and the box's
/// bottom and top over that.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub origin: [f32; 3],
    pub bottom: f32,
    pub top: f32,
}

impl Body {
    /// From the entity state's `mins[2]` and `maxs[2]`; an end the state
    /// doesn't carry is taken as standing.
    pub fn new(origin: [f32; 3], mins_z: f32, maxs_z: f32) -> Self {
        let or_standing = |z: f32, there: bool, standing| {
            if z.is_finite() && there { z } else { standing }
        };
        Self {
            origin,
            bottom: or_standing(mins_z, mins_z < 0.0, STANDING_BOTTOM),
            top: or_standing(maxs_z, maxs_z > 0.0, STANDING_TOP),
        }
    }
}

/// Whether the eye has a clear line to `body`'s head, chest, a shoulder or
/// legs. A helmet's top, a gun or an arm that shows alone doesn't count, and
/// the points of a prone player are all near the middle of the body. `true`
/// when the engine can't be asked, so a missing trace never hides a player.
///
/// Engine thread only.
pub fn in_sight(eye: [f32; 3], body: Body) -> bool {
    points(eye, body).into_iter().any(|point| {
        let through = |stop| hit_is_see_through(stop, direction(eye, point));
        clear(eye, point, event_trace::line, through).unwrap_or(true)
    })
}

/// The points of the player the eye looks for, the likeliest to show first:
/// the head, the chest, each shoulder, the legs. The shoulders are to either
/// side as seen from the eye.
fn points(eye: [f32; 3], body: Body) -> [[f32; 3]; 5] {
    let [x, y, z] = body.origin;
    let head = (body.top - IN_FROM_THE_ENDS).max(0.0);
    let legs = (body.bottom + IN_FROM_THE_ENDS).min(0.0);
    let (dx, dy) = (x - eye[0], y - eye[1]);
    let away = dx.hypot(dy);
    // Straight above or below, either way across is as good.
    let (sx, sy) = if away > 1.0 {
        (-dy / away * SHOULDER, dx / away * SHOULDER)
    } else {
        (SHOULDER, 0.0)
    };
    [
        [x, y, z + head],
        [x, y, z],
        [x + sx, y + sy, z],
        [x - sx, y - sy, z],
        [x, y, z + legs],
    ]
}

/// Whether nothing solid-looking is between `eye` and `point`. `line` traces
/// one stretch; `through` says whether the eye sees through what it stopped on.
///
/// One trace when nothing or a wall comes first. Behind something see-through,
/// a second one asks for anything drawn in the normal mode, past all the rest
/// at once; then the see-through things are gone through one by one, for a
/// door or a crate that has their render modes and still looks solid. One by
/// one alone couldn't tell: only one of them can be left out at a time, so
/// where two overlap (a fence in a bush) each line would stop in the other.
fn clear(
    eye: [f32; 3],
    point: [f32; 3],
    line: impl Fn([f32; 3], [f32; 3], Past) -> Result<Option<Stop>, NoEngine>,
    through: impl Fn(Stop) -> bool,
) -> Result<bool, NoEngine> {
    let Some(mut stop) = line(eye, point, Past::Models)? else {
        return Ok(true);
    };
    if !through(stop) || line(eye, point, Past::RenderModes)?.is_some() {
        return Ok(false);
    }
    let mut from = eye;
    for _ in 0..MOST_SEE_THROUGH {
        // A line that starts inside glass or foliage stops at once; it goes
        // on from where it was.
        let at = if stop.fraction > 0.0 {
            stop.point
        } else {
            from
        };
        let Some(next) = step_on(at, point) else {
            return Ok(true);
        };
        from = next;
        let Some(behind) = line(from, point, Past::Physent(stop.physent))? else {
            return Ok(true);
        };
        if !through(behind) {
            return Ok(false);
        }
        stop = behind;
    }
    Ok(true)
}

/// [`STEP_ON`] units from `at` towards `point`, or `None` when that reaches it.
fn step_on(at: [f32; 3], point: [f32; 3]) -> Option<[f32; 3]> {
    let to: [f32; 3] = std::array::from_fn(|i| point[i] - at[i]);
    let left = to.iter().map(|c| c * c).sum::<f32>().sqrt();
    (left > STEP_ON).then(|| std::array::from_fn(|i| at[i] + to[i] / left * STEP_ON))
}

/// The unit vector from `from` to `to`, or none at all when they meet.
fn direction(from: [f32; 3], to: [f32; 3]) -> [f32; 3] {
    let way: [f32; 3] = std::array::from_fn(|i| to[i] - from[i]);
    let length = way.iter().map(|c| c * c).sum::<f32>().sqrt().max(1.0);
    way.map(|c| c / length)
}

/// Whether the eye sees through a brush entity drawn with this render mode
/// and amount. The alpha mode cuts holes only into a texture whose name starts
/// with `{` (`has_holes`), so a crate or a trunk in that mode is as solid as a
/// wall, but at amount 0 it isn't drawn at all; adding to what's behind never
/// hides it; the other modes blend, and near full amount nothing shows behind
/// them.
fn see_through(rendermode: i32, renderamt: i32, has_holes: impl FnOnce() -> bool) -> bool {
    match rendermode {
        RENDER_NORMAL => false,
        RENDER_TRANS_ALPHA => renderamt <= 0 || has_holes(),
        RENDER_TRANS_ADD => true,
        _ => renderamt < OPAQUE,
    }
}

/// Whether a texture in the alpha mode is one with holes. A line that starts
/// deep inside the brush has no surface near to name one, and from in there
/// the eye sees out, since the inside of a brush isn't drawn; within a few
/// units of a surface, that one's texture decides.
fn has_holes(texture: Option<&[u8]>, fraction: f32) -> bool {
    texture.map_or(fraction <= 0.0, |name| name.starts_with(b"{"))
}

/// [`see_through`] for what a trace in the direction `forward` stopped on.
/// The world never is.
fn hit_is_see_through(stop: Stop, forward: [f32; 3]) -> bool {
    if stop.physent == 0 {
        return false;
    }
    let (Some((_, index)), Some(engfuncs)) = (
        event_trace::physent(stop.physent),
        crate::engine::engfuncs(),
    ) else {
        return false;
    };
    if index <= 0 {
        return false;
    }
    // Safety: the engine's own accessor, which answers null for an index
    // outside its entities.
    let entity =
        unsafe { (engfuncs.get_entity_by_index)(index) } as *const crate::engine::ClEntityS;
    if entity.is_null() {
        return false;
    }
    // Safety: a non-null `cl_entity_t`, on the engine's thread.
    let state = unsafe { &(*entity).curstate };
    see_through(state.rendermode, state.renderamt, || {
        has_holes(
            event_trace::texture(stop, forward).map(|t| t.to_bytes()),
            stop.fraction,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EYE: [f32; 3] = [0.0, 0.0, 0.0];
    const FAR: [f32; 3] = [100.0, 0.0, 0.0];

    /// The physents the tests' eye sees through, each drawn in a see-through
    /// mode; the rest are drawn in the normal one.
    const GLASS: [i32; 2] = [4, 5];
    /// One that has a see-through render mode and looks solid.
    const DOOR: i32 = 6;

    /// Things across the line to [`FAR`], each from an x to an x with a
    /// physent number, as the engine's trace would stop on them.
    fn world(
        things: &'static [(f32, f32, i32)],
    ) -> impl Fn([f32; 3], [f32; 3], Past) -> Result<Option<Stop>, NoEngine> {
        move |from, to, past| {
            let left_out = |physent: i32| match past {
                Past::Models => false,
                Past::Physent(one) => physent == one,
                Past::RenderModes => GLASS.contains(&physent) || physent == DOOR,
            };
            Ok(things
                .iter()
                .filter(|&&(near, far, physent)| {
                    far > from[0] && near < to[0] && !left_out(physent)
                })
                .map(|&(near, _, physent)| (near.max(from[0]), physent))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(x, physent)| Stop {
                    fraction: (x - from[0]) / (to[0] - from[0]),
                    point: [x, 0.0, 0.0],
                    physent,
                }))
        }
    }

    fn sees(things: &'static [(f32, f32, i32)]) -> bool {
        clear(EYE, FAR, world(things), |stop| {
            GLASS.contains(&stop.physent)
        })
        .unwrap()
    }

    #[test]
    fn nothing_in_the_way_is_clear() {
        assert!(sees(&[]));
    }

    #[test]
    fn a_wall_or_a_crate_hides() {
        assert!(!sees(&[(50.0, 60.0, 0)]));
        assert!(!sees(&[(50.0, 60.0, 9)]));
    }

    #[test]
    fn a_window_is_looked_through_and_the_wall_behind_it_is_not() {
        assert!(sees(&[(50.0, 52.0, 4)]));
        assert!(!sees(&[(50.0, 52.0, 4), (60.0, 70.0, 0)]));
    }

    /// The trace past every render mode doesn't see the door; the one by one
    /// lines do.
    #[test]
    fn a_solid_looking_door_behind_a_window_hides() {
        assert!(!sees(&[(50.0, 52.0, 4), (60.0, 64.0, DOOR)]));
        assert!(!sees(&[(60.0, 64.0, DOOR)]));
    }

    /// Two see-through things in turn, the first again after the second.
    #[test]
    fn the_line_goes_on_through_one_window_after_another() {
        assert!(sees(&[
            (20.0, 22.0, 4),
            (40.0, 42.0, 5),
            (60.0, 62.0, 4),
            (80.0, 82.0, 5)
        ]));
    }

    /// A fence through a bush: inside the overlap every line past one stops
    /// in the other.
    #[test]
    fn two_see_through_things_grown_into_each_other_hide_nobody() {
        assert!(sees(&[(20.0, 60.0, 4), (40.0, 80.0, 5)]));
        assert!(!sees(&[(20.0, 60.0, 4), (40.0, 80.0, 5), (85.0, 90.0, 0)]));
    }

    #[test]
    fn an_eye_inside_foliage_still_looks_out_of_it() {
        assert!(sees(&[(-10.0, 30.0, 4)]));
        assert!(!sees(&[(-10.0, 30.0, 0)]), "inside a wall it sees nobody");
    }

    #[test]
    fn a_line_that_never_gets_through_ends() {
        let stuck = |from: [f32; 3], _: [f32; 3], past: Past| {
            Ok((past != Past::RenderModes).then_some(Stop {
                fraction: 0.0,
                point: from,
                physent: 4,
            }))
        };
        assert_eq!(clear(EYE, FAR, stuck, |_| true), Ok(true));
    }

    #[test]
    fn a_missing_engine_hides_nobody() {
        let none = |_: [f32; 3], _: [f32; 3], _: Past| Err(NoEngine);
        assert_eq!(clear(EYE, FAR, none, |_| false), Err(NoEngine));
        assert!(
            in_sight(EYE, Body::new(FAR, -36.0, 36.0)),
            "no engine in a test"
        );
    }

    #[test]
    fn glass_fences_and_foliage_are_see_through_and_a_solid_door_is_not() {
        let plain = |mode, amount| see_through(mode, amount, || false);
        assert!(!plain(0, 0), "normal");
        assert!(!plain(2, 255), "a door at full amount");
        assert!(plain(2, 120), "glass");
        assert!(!plain(1, 255), "a colour at full amount");
        assert!(plain(5, 255), "additive");
        assert!(see_through(4, 255, || true), "a fence or foliage texture");
        assert!(!plain(4, 255), "a crate in the same mode");
        assert!(plain(4, 0), "an invisible clip");
    }

    #[test]
    fn a_texture_has_holes_when_its_name_starts_with_a_brace() {
        assert!(has_holes(Some(b"{fence"), 0.5));
        assert!(!has_holes(Some(b"crate"), 0.5));
        assert!(!has_holes(None, 0.5), "unknown: as solid as it may be");
        assert!(has_holes(None, 0.0), "an eye inside the bush");
    }

    #[test]
    fn a_direction_has_length_one() {
        assert_eq!(direction(EYE, FAR), [1.0, 0.0, 0.0]);
        assert_eq!(direction(EYE, EYE), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn the_points_follow_the_box_and_the_side_the_eye_is_on() {
        let standing = Body {
            origin: [100.0, 0.0, 10.0],
            bottom: -36.0,
            top: 36.0,
        };
        assert_eq!(
            points(EYE, standing),
            [
                [100.0, 0.0, 38.0],
                [100.0, 0.0, 10.0],
                [100.0, 10.0, 10.0],
                [100.0, -10.0, 10.0],
                [100.0, 0.0, -18.0],
            ]
        );
        // From straight above, the shoulders are still beside the middle.
        let [_, chest, left, right, _] = points([100.0, 0.0, 900.0], standing);
        assert_eq!(chest, standing.origin);
        assert_eq!((left[0], right[0]), (110.0, 90.0));
    }

    #[test]
    fn a_box_with_no_height_is_taken_as_standing() {
        let standing = Body::new(FAR, -36.0, 36.0);
        assert_eq!(Body::new(FAR, 0.0, 0.0), standing);
        assert_eq!(Body::new(FAR, f32::NAN, f32::NAN), standing);
        let crouched = Body::new(FAR, -18.0, 18.0);
        assert_eq!((crouched.bottom, crouched.top), (-18.0, 18.0));
    }
}
