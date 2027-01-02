//! Where a live grenade is while someone holds it: the middle of the grenade
//! model in their hand, as the game draws it.
//!
//! The demo says only who holds one. The place comes from the draw: the
//! renderer poses the player, hangs the held weapon's model (`p_grenade`,
//! `p_stick`, `p_mills`) on the same bones and hands the engine the part to
//! draw, and at that moment every bone is where it belongs. So the middle of
//! the model's own points, each moved by its bone, is where the grenade is.
//!
//! The draw comes after the frame's view is worked out. What is kept is how
//! far the grenade is from its holder, and which way, as they face; the next
//! frame adds that to where they are then. The renderer skips a player who is
//! out of the view, which this one's own view can put its holder, so for them
//! `studio_draw` answers its check with yes.
//!
//! The holder is posed but not drawn: the view is inside their hand, and a
//! throw swings it behind their head.

use std::ffi::c_void;
use std::sync::atomic::{AtomicI32, Ordering};

use super::ride::V;
use crate::engine::{ClEntityS, EngineStudioApiPartial};

/// The player whose hand is followed, 0 for nobody.
static HOLDER: AtomicI32 = AtomicI32::new(0);

/// `studiohdr_t`'s fields this reads, past `StudioHdrPartial`'s end
/// (`engine/studio.h`).
const LENGTH_AT: usize = 72;
const BODY_PARTS_AT: usize = 204;
const BODY_PART_INDEX_AT: usize = 208;
/// In `mstudiobodyparts_t`, past its 64-byte name and two counts.
const MODEL_INDEX_AT: usize = 72;
/// In `mstudiomodel_t`: how many points, each one's bone, each one's place.
const POINTS_AT: usize = 80;
const POINT_BONES_AT: usize = 84;
const POINT_PLACES_AT: usize = 88;
/// `MAXSTUDIOBONES`.
const MAX_BONES: usize = 128;

/// A bone's turn and place: three rows of four.
pub type Bone = [[f32; 4]; 3];

/// The hand of the player being followed, as last drawn since they picked
/// the grenade up ([`Hand::NONE`] until then).
pub struct Hand {
    player: i32,
    /// How far the grenade is from their origin: ahead of them, to their left
    /// and up.
    away: V,
}

impl Hand {
    pub const NONE: Self = Self {
        player: 0,
        away: [0.0; 3],
    };

    /// A grenade seen at `at` in the hand of `player`, who stands at `origin`
    /// facing `yaw`.
    fn seen(player: i32, at: V, origin: V, yaw: f32) -> Self {
        let from: V = std::array::from_fn(|i| at[i] - origin[i]);
        Self {
            player,
            away: turned(from, -yaw),
        }
    }

    /// Where the grenade is while `player` stands at `origin` facing `yaw`,
    /// once it has been drawn in their hand.
    pub fn place(&self, player: i32, origin: V, yaw: f32) -> Option<V> {
        if self.player != player {
            return None;
        }
        let away = turned(self.away, yaw);
        Some(std::array::from_fn(|i| origin[i] + away[i]))
    }
}

/// `v` turned by `yaw` degrees about the vertical.
fn turned([x, y, z]: V, yaw: f32) -> V {
    let (sin, cos) = yaw.to_radians().sin_cos();
    [x * cos - y * sin, x * sin + y * cos, z]
}

/// Follows this player's hand, or nobody's.
pub fn follow(player: Option<i32>) {
    HOLDER.store(player.unwrap_or(0), Ordering::Relaxed);
}

/// Whether an entity the renderer draws is the holder, or something they
/// carry. What a player carries is drawn with their number but isn't a player
/// (`cl_entity_t::player` 0): the weapon in the hand, and one on the back.
pub fn is_of_the_holder(entity: &ClEntityS) -> bool {
    let holder = HOLDER.load(Ordering::Relaxed);
    holder != 0 && entity.index == holder
}

/// Whether anyone's hand is followed.
#[inline]
pub fn followed() -> bool {
    HOLDER.load(Ordering::Relaxed) != 0
}

/// Whose hand is followed.
pub fn holder() -> Option<i32> {
    Some(HOLDER.load(Ordering::Relaxed)).filter(|holder| *holder != 0)
}

/// Called for each part of a model the renderer is about to draw, with the
/// header it belongs to: whether the part is the holder's or in their hand.
/// Notes the grenade's place in `hand` on the way.
///
/// # Safety
///
/// On the engine's thread, inside the renderer's `StudioDrawPoints` call;
/// `entity` is the entity being drawn or null, `player` gives the engine's
/// entity of a player's number or null, `header` is the `studiohdr_t` last
/// handed to the engine or null.
pub unsafe fn part_drawn(
    studio: &EngineStudioApiPartial,
    entity: *const ClEntityS,
    player: impl FnOnce(i32) -> *const ClEntityS,
    header: *const u8,
    hand: &mut Hand,
) -> bool {
    // Safety: the caller's.
    let Some(entity) = (unsafe { entity.as_ref() }).filter(|entity| is_of_the_holder(entity))
    else {
        return false;
    };
    let holder = entity.index;
    // What they hold and where they stand is only on the player's own entity.
    // Safety: the caller's.
    let Some(player) = (unsafe { player(holder).as_ref() }) else {
        return true;
    };
    // Safety: the engine's own accessors, with the index the demo sent.
    let held = unsafe {
        let model = (studio.get_model_by_index)(player.curstate.weaponmodel);
        if model.is_null() || !is_held_grenade(&(*model).name_str()) {
            return true;
        }
        (studio.mod_extradata)(model)
    };
    if held.is_null() || held.cast_const() != header.cast::<c_void>() {
        return true;
    }
    // Safety: a loaded model's header, followed by the rest of its file for
    // `length` bytes, and the engine's own array of `MAX_BONES` bones.
    let middle = unsafe {
        let length = std::ptr::read_unaligned(header.add(LENGTH_AT).cast::<i32>());
        let Ok(length) = usize::try_from(length) else {
            return true;
        };
        let bones = (studio.studio_get_bone_transform)();
        if bones.is_null() {
            return true;
        }
        middle(
            std::slice::from_raw_parts(header, length),
            std::slice::from_raw_parts(bones, MAX_BONES),
        )
    };
    if let Some(at) = middle {
        let origin = [player.origin.x, player.origin.y, player.origin.z];
        *hand = Hand::seen(holder, at, origin, player.angles.y);
    }
    true
}

/// Whether a held weapon's model is a grenade.
pub fn is_held_grenade(model: &str) -> bool {
    let file = model.rsplit(['/', '\\']).next().unwrap_or_default();
    ["p_grenade", "p_stick", "p_mills"]
        .iter()
        .any(|stem| file.starts_with(stem))
}

fn number(file: &[u8], at: usize) -> Option<usize> {
    let bytes = file.get(at..at.checked_add(4)?)?;
    usize::try_from(i32::from_le_bytes(bytes.try_into().ok()?)).ok()
}

/// The middle of a model's first part: its points' own places, each moved by
/// its bone. `None` for a file that does not add up.
fn middle(file: &[u8], bones: &[Bone]) -> Option<V> {
    if number(file, BODY_PARTS_AT)? == 0 {
        return None;
    }
    let part = number(file, BODY_PART_INDEX_AT)?;
    let model = number(file, part.checked_add(MODEL_INDEX_AT)?)?;
    let points = number(file, model.checked_add(POINTS_AT)?)?;
    let bones_at = number(file, model.checked_add(POINT_BONES_AT)?)?;
    let places_at = number(file, model.checked_add(POINT_PLACES_AT)?)?;
    let which = file.get(bones_at..bones_at.checked_add(points)?)?;
    let places = file.get(places_at..places_at.checked_add(points.checked_mul(12)?)?)?;
    if points == 0 {
        return None;
    }
    let mut sum = [0.0f32; 3];
    for (bone, place) in which.iter().zip(places.as_chunks::<12>().0) {
        let bone = bones.get(usize::from(*bone))?;
        let mut point = [0.0f32; 3];
        for (axis, bytes) in point.iter_mut().zip(place.as_chunks::<4>().0) {
            *axis = f32::from_le_bytes(*bytes);
        }
        for (total, row) in sum.iter_mut().zip(bone) {
            *total += row[0] * point[0] + row[1] * point[1] + row[2] * point[2] + row[3];
        }
    }
    let middle = sum.map(|total| total / points as f32);
    middle.iter().all(|v| v.is_finite()).then_some(middle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::ModelSPartial;
    use std::sync::atomic::AtomicUsize;

    /// A model of two points on bones 1 and 2.
    fn model() -> Vec<u8> {
        let mut file = vec![0u8; 500];
        let mut put = |at: usize, v: i32| file[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(BODY_PARTS_AT, 1);
        put(BODY_PART_INDEX_AT, 220);
        put(220 + MODEL_INDEX_AT, 300);
        put(300 + POINTS_AT, 2);
        put(300 + POINT_BONES_AT, 420);
        put(300 + POINT_PLACES_AT, 424);
        file[420] = 1;
        file[421] = 2;
        for (i, v) in [1.0f32, 0.0, 0.0, 0.0, 2.0, 0.0].iter().enumerate() {
            file[424 + i * 4..428 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        file
    }

    const fn at(x: f32, y: f32, z: f32) -> Bone {
        [[1.0, 0.0, 0.0, x], [0.0, 1.0, 0.0, y], [0.0, 0.0, 1.0, z]]
    }

    #[test]
    fn the_middle_is_where_its_bones_put_its_points() {
        let bones = [at(0.0, 0.0, 0.0), at(10.0, 0.0, 50.0), at(20.0, 0.0, 50.0)];
        assert_eq!(middle(&model(), &bones), Some([15.5, 1.0, 50.0]));
        // A quarter turn about z takes x to y.
        let turned = [
            [0.0, -1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ];
        assert_eq!(middle(&model(), &[turned; 3]), Some([-1.0, 0.5, 0.0]));
    }

    static BONES: [Bone; MAX_BONES] = [at(5.0, 6.0, 7.0); MAX_BONES];
    static HELD_FILE: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn held_model(_: i32) -> *mut ModelSPartial {
        static NAME: [u8; 256] = {
            let mut name = [0; 256];
            let text = b"models/p_grenade.mdl";
            let mut i = 0;
            while i < text.len() {
                name[i] = text[i];
                i += 1;
            }
            name
        };
        NAME.as_ptr().cast_mut().cast()
    }
    unsafe extern "C" fn held_file(_: *mut ModelSPartial) -> *mut c_void {
        HELD_FILE.load(Ordering::Relaxed) as *mut c_void
    }
    unsafe extern "C" fn bones() -> *const Bone {
        BONES.as_ptr()
    }

    /// The renderer draws a held weapon with its player's number but not as a
    /// player.
    #[test]
    fn the_grenade_is_found_though_it_is_not_drawn_as_a_player() {
        let mut file = model();
        let length = file.len() as i32;
        file[LENGTH_AT..LENGTH_AT + 4].copy_from_slice(&length.to_le_bytes());
        HELD_FILE.store(file.as_ptr() as usize, Ordering::Relaxed);
        let mut slots = [0usize; 17];
        slots[4] = held_file as *const () as usize;
        slots[5] = held_model as *const () as usize;
        slots[16] = bones as *const () as usize;
        // The fields `part_drawn` reads are slots 4, 5 and 16; the others must
        // only not be null.
        slots.iter_mut().filter(|s| **s == 0).for_each(|s| *s = 1);
        // Safety: a table of function pointers, as the engine's is.
        let studio = unsafe { &*slots.as_ptr().cast::<EngineStudioApiPartial>() };
        // Safety: plain numbers and null pointers.
        let mut entities: Vec<ClEntityS> = (0..3).map(|_| unsafe { std::mem::zeroed() }).collect();
        let [player, weapon, other] = &mut entities[..] else {
            unreachable!()
        };
        (player.index, player.player) = (13, 1);
        player.origin.z = 1.0;
        weapon.index = 13;
        (other.index, other.player) = (4, 1);
        let mut hand = Hand::NONE;
        let mut draw = |entity: &ClEntityS, file: *const u8| {
            let theirs =
                unsafe { part_drawn(studio, entity, |_| &raw const *player, file, &mut hand) };
            (theirs, hand.place(13, [0.0; 3], 0.0))
        };
        follow(Some(13));
        let another = [0u8; 4];
        assert_eq!(draw(player, another.as_ptr()), (true, None), "the body");
        assert_eq!(draw(weapon, another.as_ptr()), (true, None), "on the back");
        assert_eq!(draw(other, file.as_ptr()), (false, None), "someone else");
        let (theirs, place) = draw(weapon, file.as_ptr());
        assert!(theirs);
        // The middle of the two points, above the player's own origin.
        assert_eq!(place, Some([5.5, 7.0, 6.0]));
        follow(None);
        assert!(!draw(weapon, file.as_ptr()).0);
    }

    #[test]
    fn a_file_that_does_not_add_up_gives_no_place() {
        let bones = [at(0.0, 0.0, 0.0); 3];
        assert_eq!(middle(&[], &bones), None);
        assert_eq!(middle(&model()[..430], &bones), None, "cut short");
        assert_eq!(middle(&model(), &bones[..2]), None, "a bone too many");
        let mut none = model();
        none[300 + POINTS_AT] = 0;
        assert_eq!(middle(&none, &bones), None, "no points");
        let mut wild = model();
        wild[300 + POINTS_AT..304 + POINTS_AT].copy_from_slice(&i32::MAX.to_le_bytes());
        assert_eq!(middle(&wild, &bones), None);
        let mut negative = model();
        negative[BODY_PART_INDEX_AT..BODY_PART_INDEX_AT + 4]
            .copy_from_slice(&(-4i32).to_le_bytes());
        assert_eq!(middle(&negative, &bones), None);
    }

    #[test]
    fn the_hand_goes_where_its_holder_goes_and_turns_with_them() {
        // Ten ahead of someone facing +y.
        let hand = Hand::seen(7, [100.0, 60.0, 30.0], [100.0, 50.0, 10.0], 90.0);
        let near = |got: Option<V>, want: V| {
            let got = got.expect("drawn in this hand");
            assert!(
                got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3),
                "{got:?} is not {want:?}"
            );
        };
        near(
            hand.place(7, [100.0, 50.0, 10.0], 90.0),
            [100.0, 60.0, 30.0],
        );
        // They moved and turned to face +x, and were not drawn since.
        near(hand.place(7, [200.0, 0.0, 10.0], 0.0), [210.0, 0.0, 30.0]);
        assert_eq!(hand.place(8, [0.0; 3], 0.0), None, "another player's");
        assert_eq!(Hand::NONE.place(7, [0.0; 3], 0.0), None, "never drawn");
    }

    #[test]
    fn a_held_grenade_is_told_by_its_model() {
        assert!(is_held_grenade("models/p_grenade.mdl"));
        assert!(is_held_grenade("models/p_stick.mdl"));
        assert!(is_held_grenade("models/p_mills.mdl"));
        assert!(!is_held_grenade("models/p_garand.mdl"));
        assert!(!is_held_grenade("models/w_grenade.mdl"));
    }
}
