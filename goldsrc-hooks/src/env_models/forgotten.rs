//! Ends the map models' carriers the game has forgotten (#2481): each start
//! over of a demo slowed the game down a little more.
//!
//! DoD draws a map's own models through one temp entity, the carrier (see
//! [`super`]). `InitHUD` empties the client's pointer to it and sets its `die`,
//! but the entity stays on the engine's list until the next level: the loop of
//! `HUD_TempEntUpdate` (`client+0x32282`) skips its `die` check for an effect
//! with flag `0x100000`, which every carrier has. `Think` then makes a new one,
//! and from then on every carrier draws every map model (measured: one more
//! reference to the carrier's model each time).
//!
//! That happens whenever `InitHUD` comes again on the same level. A demo that
//! goes back to its start, by a jump back or the game's own `dem_jump`, brings
//! it again. A POV demo can also hold it twice, in its loading part and in its
//! first second, as both in `test-fixtures/` do, so one may end there without
//! any jump. Measured on an HLTV half (PRE): five jumps back took 519 fps to
//! 381 and the model polygons from 3864 to 16549, 2537 a jump.
//!
//! So once the client has a new carrier, every other one on the list goes, as
//! the client ends an effect itself: `die` -1, off the active list and onto the
//! free one. They draw the same models at the same places, so a solid one looks
//! the same with them or without. A glowing one (additive texture, a lamp's
//! bulb) got brighter with each copy; without them it looks as it did before
//! the jump.
//!
//! No cvar: a demo played straight through looks and sounds as in the game
//! alone (#1822). That holds for a POV demo that brings `InitHUD` more than
//! once as it loads too: the game alone draws the models once there, and so
//! does this (measured on `solifotw-pb2`). `GOLDSRC_HOOKS_ENV_MODELS=0` turns
//! it off with the rest of `env_models`.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use crate::engine::TempEntS;
use crate::plural::counted;

/// The flags `Think` gives a carrier: `FTENT_PERSIST | FTENT_CLIENTCUSTOM |
/// 0x100000` (`THINK_STORE_PATTERN`).
const CARRIER_FLAGS: i32 = 0x18_2000;

/// The carrier the list was last gone through for, and the level it was on
/// (`hud_generation`): a new level empties the list, and its carrier can lie
/// where the last one did. Only the engine's thread uses it.
struct Seen {
    carrier: AtomicUsize,
    level: AtomicU32,
}

static SEEN: Seen = Seen::new();
static ENDED: AtomicU32 = AtomicU32::new(0);
static LOGGED: AtomicU32 = AtomicU32::new(0);
/// Lines written to the log before it only counts.
const LOG_LINES: u32 = 4;

impl Seen {
    const fn new() -> Self {
        Self {
            carrier: AtomicUsize::new(0),
            level: AtomicU32::new(0),
        }
    }

    /// Ends every carrier but `carrier`, the client's own on level `level`,
    /// unless that was done for it before. How many.
    ///
    /// # Safety
    /// As [`end_others`].
    unsafe fn end_forgotten(
        &self,
        carrier: usize,
        level: u32,
        free: *mut *mut TempEntS,
        active: *mut *mut TempEntS,
    ) -> u32 {
        let seen = (
            self.carrier.load(Ordering::Relaxed),
            self.level.load(Ordering::Relaxed),
        );
        if seen == (carrier, level) {
            return 0;
        }
        // Safety: the caller's promise.
        let Some(ended) = (unsafe { end_others(carrier as *mut TempEntS, free, active) }) else {
            return 0; // not on the list: a pointer from an earlier level
        };
        self.carrier.store(carrier, Ordering::Relaxed);
        self.level.store(level, Ordering::Relaxed);
        ended
    }
}

/// Runs once a frame right before `client.dll` moves its temp entities.
///
/// # Safety
/// `free` and `active` are the engine's own list heads, on its thread.
pub(crate) unsafe fn before_update(free: *mut *mut TempEntS, active: *mut *mut TempEntS) {
    // Safety: the caller's promise.
    let Some(carrier) = (unsafe { super::carrier() }) else {
        return;
    };
    let level = crate::hud_sprites::hud_generation();
    // Safety: the caller's promise.
    let ended = unsafe { SEEN.end_forgotten(carrier, level, free, active) };
    if ended == 0 {
        return;
    }
    ENDED.fetch_add(ended, Ordering::Relaxed);
    if LOGGED.fetch_add(1, Ordering::Relaxed) < LOG_LINES {
        // Safety: a plain log line.
        unsafe {
            crate::debug::report(&format!(
                "env_models: ended {} the game had forgotten, each drew the map's models once more (#2481)",
                counted(ended, "carrier", "carriers")
            ))
        };
    }
}

/// Takes every carrier but `carrier` off `active` and gives it to `free`. How
/// many, or `None` when `carrier` itself isn't on the list as one. One has its
/// model, a carrier's flags and its `callback`, which tells what kind of
/// effect it is.
///
/// # Safety
/// Both lists are whole, and nothing else changes them meanwhile.
unsafe fn end_others(
    carrier: *mut TempEntS,
    free: *mut *mut TempEntS,
    active: *mut *mut TempEntS,
) -> Option<u32> {
    // Safety: the caller's promise; each turn moves on by one effect or takes
    // one off.
    unsafe {
        let mut at = *active;
        while !at.is_null() && at != carrier {
            at = (*at).next;
        }
        let current = at.as_ref()?;
        if current.flags & CARRIER_FLAGS != CARRIER_FLAGS {
            return None; // another effect lies where an earlier level's carrier did
        }
        let (model, callback) = (current.entity.model, current.callback);
        let mut ended = 0;
        let mut link = active;
        while !(*link).is_null() {
            let effect = *link;
            let other = effect != carrier
                && (*effect).entity.model == model
                && (*effect).callback == callback
                && (*effect).flags & CARRIER_FLAGS == CARRIER_FLAGS;
            if !other {
                link = &raw mut (*effect).next;
                continue;
            }
            (*effect).die = -1.0;
            *link = (*effect).next;
            (*effect).next = *free;
            *free = effect;
            ended += 1;
        }
        Some(ended)
    }
}

/// How many were ended this session.
pub(super) fn ended() -> u32 {
    ENDED.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STICK: usize = 0x1000;
    const SMOKE: usize = 0x2000;
    const DRAWS: usize = 0x3000;
    const CARRIER: (usize, i32, usize) = (STICK, CARRIER_FLAGS, DRAWS);

    /// Effects of these models, flags and callbacks, linked in order.
    fn effects(of: &[(usize, i32, usize)]) -> Vec<TempEntS> {
        let mut all: Vec<TempEntS> = of
            .iter()
            .map(|&(model, flags, callback)| {
                // Safety: plain numbers and pointers, for which zero is a value.
                let mut effect = unsafe { std::mem::zeroed::<TempEntS>() };
                effect.entity.model = model as *mut _;
                effect.flags = flags;
                effect.callback = callback as *mut _;
                effect
            })
            .collect();
        // Linked by where they lie, which a move of the `Vec` doesn't change.
        let first = all.as_mut_ptr();
        for i in 1..of.len() {
            // Safety: both are effects of `all`.
            unsafe { (*first.add(i - 1)).next = first.add(i) };
        }
        all
    }

    fn listed(mut at: *mut TempEntS) -> Vec<*mut TempEntS> {
        let mut out = Vec::new();
        while !at.is_null() {
            out.push(at);
            // Safety: the test's own effects.
            at = unsafe { (*at).next };
        }
        out
    }

    #[test]
    fn only_the_forgotten_carriers_end() {
        let mut all = effects(&[
            CARRIER,
            (STICK, CARRIER_FLAGS | 1, DRAWS),
            (SMOKE, CARRIER_FLAGS, DRAWS),
            (STICK, 0x2000, DRAWS),
            (STICK, CARRIER_FLAGS, DRAWS + 1),
            CARRIER,
        ]);
        let first = all.as_mut_ptr();
        // Safety: as many as `all` holds.
        let at: [*mut TempEntS; 6] = std::array::from_fn(|i| unsafe { first.add(i) });
        let (mut free, mut active) = (std::ptr::null_mut(), at[0]);
        // Safety: two whole lists of the test's own.
        let ended = unsafe { end_others(at[1], &mut free, &mut active) };
        assert_eq!(ended, Some(2));
        assert_eq!(listed(active), [at[1], at[2], at[3], at[4]]);
        assert_eq!(listed(free), [at[5], at[0]]);
        // Safety: the test's own effects.
        let die = at.map(|effect| unsafe { (*effect).die });
        assert_eq!(die, [-1.0, 0.0, 0.0, 0.0, 0.0, -1.0]);
    }

    /// What `Think` does with an empty pointer: the free list's first place
    /// becomes the active list's first, as a carrier.
    ///
    /// # Safety
    /// Two whole lists, `free` not empty.
    unsafe fn think(free: &mut *mut TempEntS, active: &mut *mut TempEntS) -> usize {
        let made = *free;
        // Safety: the caller's promise.
        unsafe {
            *free = (*made).next;
            (*made).entity.model = STICK as *mut _;
            (*made).flags = CARRIER_FLAGS;
            (*made).callback = DRAWS as *mut _;
            (*made).next = *active;
        }
        *active = made;
        made as usize
    }

    #[test]
    fn each_start_over_leaves_one_carrier() {
        let seen = Seen::new();
        let mut all = effects(&[(0, 0, 0); 4]);
        let (mut free, mut active) = (all.as_mut_ptr(), std::ptr::null_mut());
        for round in 0..5 {
            // Safety: two whole lists of the test's own, here and below.
            let carrier = unsafe { think(&mut free, &mut active) };
            let ended = unsafe { seen.end_forgotten(carrier, 1, &mut free, &mut active) };
            assert_eq!(ended, u32::from(round > 0), "round {round}");
            assert_eq!(listed(active), [carrier as *mut TempEntS]);
            assert_eq!(listed(free).len(), 3);
            let again = unsafe { seen.end_forgotten(carrier, 1, &mut free, &mut active) };
            assert_eq!(again, 0);
        }
    }

    #[test]
    fn a_new_level_with_its_carrier_at_the_same_address_is_gone_through() {
        let seen = Seen::new();
        let mut carriers = Vec::new();
        let mut place = effects(&[(0, 0, 0); 3]);
        for level in 1..3 {
            // A level load empties the list: every place is free again.
            for effect in &mut place {
                effect.next = std::ptr::null_mut();
            }
            let first = place.as_mut_ptr();
            // Safety: three places of the test's own, linked in order.
            unsafe {
                (*first).next = first.add(1);
                (*first.add(1)).next = first.add(2);
            }
            let (mut free, mut active) = (first, std::ptr::null_mut());
            // Safety: two whole lists of the test's own. `InitHUD` comes
            // twice before the client next moves its effects.
            let (carrier, ended) = unsafe {
                think(&mut free, &mut active);
                let carrier = think(&mut free, &mut active);
                let ended = seen.end_forgotten(carrier, level, &mut free, &mut active);
                (carrier, ended)
            };
            assert_eq!(ended, 1, "level {level}");
            assert_eq!(listed(active).len(), 1);
            carriers.push(carrier);
        }
        assert_eq!(carriers[0], carriers[1], "the case this is about");
    }

    /// `or ecx, <flags>` in what `Think` is checked against.
    #[test]
    fn the_flags_are_the_ones_think_gives() {
        let [a, b, c, d] = CARRIER_FLAGS.to_le_bytes();
        let gives = format!("81 C9 {a:02X} {b:02X} {c:02X} {d:02X}");
        assert!(super::super::THINK_STORE_PATTERN.ends_with(&gives));
    }

    #[test]
    fn a_carrier_that_is_not_listed_ends_nothing() {
        let mut all = effects(&[CARRIER, CARRIER]);
        let mut other = effects(&[CARRIER]);
        let (mut free, mut active) = (std::ptr::null_mut(), all.as_mut_ptr());
        // Safety: as above.
        let ended = unsafe { end_others(other.as_mut_ptr(), &mut free, &mut active) };
        assert_eq!(ended, None);
        assert_eq!(listed(active).len(), 2);
        assert!(free.is_null());
    }

    #[test]
    fn another_effect_where_a_carrier_was_ends_nothing() {
        let mut all = effects(&[(STICK, 0x2000, DRAWS), CARRIER]);
        let (mut free, mut active) = (std::ptr::null_mut(), all.as_mut_ptr());
        // Safety: as above.
        let ended = unsafe { end_others(all.as_mut_ptr(), &mut free, &mut active) };
        assert_eq!(ended, None);
        assert_eq!(listed(active).len(), 2);
    }
}
