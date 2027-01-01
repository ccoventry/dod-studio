//! Ends the map models' carriers the game has forgotten (#2481): each start
//! over of a demo slowed the game down a little more.
//!
//! DoD draws a map's own models through one temp entity, the carrier (see
//! [`super`]). `InitHUD` empties the client's pointer to it but leaves the
//! entity on the engine's list, where it stays until the next level (measured:
//! one more reference to its model each time), and `Think` makes a new one. A
//! demo that goes back to its start, by a jump back or the game's own
//! `dem_jump`, brings `InitHUD` again, so from then on every carrier draws
//! every map model. Measured on an HLTV half (PRE): five jumps back took 519
//! fps to 381 and the model polygons from 3864 to 16549, 2537 a jump.
//!
//! So once the client has a new carrier, every other one on the list goes, as
//! the client ends an effect itself: `die` -1, off the active list and onto the
//! free one. They draw the same models at the same places, so the picture
//! stays.
//!
//! No cvar: it changes neither picture nor sound (#1822).
//! `GOLDSRC_HOOKS_ENV_MODELS=0` turns it off with the rest of `env_models`.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use crate::engine::TempEntS;
use crate::plural::counted;

/// The flags `Think` gives a carrier and no other effect has together:
/// `FTENT_PERSIST | FTENT_CLIENTCUSTOM | 0x100000` (`THINK_STORE_PATTERN`).
const CARRIER_FLAGS: i32 = 0x18_2000;

/// The carrier the list was last gone through for, and the level it was on
/// (`hud_generation`): a new level empties the list, and its carrier can lie
/// where the last one did.
static SEEN: AtomicUsize = AtomicUsize::new(0);
static SEEN_LEVEL: AtomicU32 = AtomicU32::new(0);
static ENDED: AtomicU32 = AtomicU32::new(0);
/// Lines written to the log before it only counts.
const LOG_LINES: u32 = 4;

/// Runs once a frame right before `client.dll` moves its temp entities.
///
/// # Safety
/// `free` and `active` are the engine's own list heads, on its thread.
pub(crate) unsafe fn before_update(free: *mut *mut TempEntS, active: *mut *mut TempEntS) {
    let Some(carrier) = super::carrier() else {
        return;
    };
    let level = crate::hud_sprites::hud_generation();
    if (
        SEEN.load(Ordering::Relaxed),
        SEEN_LEVEL.load(Ordering::Relaxed),
    ) == (carrier, level)
    {
        return;
    }
    // Safety: the caller's promise.
    let Some(ended) = (unsafe { end_others(carrier as *mut TempEntS, free, active) }) else {
        return; // not on the list: a pointer from an earlier level
    };
    SEEN.store(carrier, Ordering::Relaxed);
    SEEN_LEVEL.store(level, Ordering::Relaxed);
    if ended == 0 {
        return;
    }
    let before = ENDED.fetch_add(ended, Ordering::Relaxed);
    if before < LOG_LINES {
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
/// many, or `None` when `carrier` itself isn't on the list as one.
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
        let model = current.entity.model;
        let mut ended = 0;
        let mut link = active;
        while !(*link).is_null() {
            let effect = *link;
            let other = effect != carrier
                && (*effect).entity.model == model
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

    /// Effects of these models and flags, linked in order.
    fn effects(of: &[(usize, i32)]) -> Vec<TempEntS> {
        let mut all: Vec<TempEntS> = of
            .iter()
            .map(|&(model, flags)| {
                // Safety: plain numbers and pointers, for which zero is a value.
                let mut effect = unsafe { std::mem::zeroed::<TempEntS>() };
                effect.entity.model = model as *mut _;
                effect.flags = flags;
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
            (STICK, CARRIER_FLAGS),
            (STICK, CARRIER_FLAGS | 1),
            (SMOKE, CARRIER_FLAGS),
            (STICK, 0x2000),
            (STICK, CARRIER_FLAGS),
        ]);
        let first = all.as_mut_ptr();
        // Safety: as many as `all` holds.
        let at: [*mut TempEntS; 5] = std::array::from_fn(|i| unsafe { first.add(i) });
        let (mut free, mut active) = (std::ptr::null_mut(), at[0]);
        // Safety: two whole lists of the test's own.
        let ended = unsafe { end_others(at[1], &mut free, &mut active) };
        assert_eq!(ended, Some(2));
        assert_eq!(listed(active), [at[1], at[2], at[3]]);
        assert_eq!(listed(free), [at[4], at[0]]);
        // Safety: the test's own effects.
        let die = at.map(|effect| unsafe { (*effect).die });
        assert_eq!(die, [-1.0, 0.0, 0.0, 0.0, -1.0]);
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
        let mut all = effects(&[(STICK, CARRIER_FLAGS), (STICK, CARRIER_FLAGS)]);
        let mut other = effects(&[(STICK, CARRIER_FLAGS)]);
        let (mut free, mut active) = (std::ptr::null_mut(), all.as_mut_ptr());
        // Safety: as above.
        let ended = unsafe { end_others(other.as_mut_ptr(), &mut free, &mut active) };
        assert_eq!(ended, None);
        assert_eq!(listed(active).len(), 2);
        assert!(free.is_null());
    }

    #[test]
    fn another_effect_where_a_carrier_was_ends_nothing() {
        let mut all = effects(&[(STICK, 0x2000), (STICK, CARRIER_FLAGS)]);
        let (mut free, mut active) = (std::ptr::null_mut(), all.as_mut_ptr());
        // Safety: as above.
        let ended = unsafe { end_others(all.as_mut_ptr(), &mut free, &mut active) };
        assert_eq!(ended, None);
        assert_eq!(listed(active).len(), 2);
    }
}
