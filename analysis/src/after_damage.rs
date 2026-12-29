//! The highlights a damaged demo still holds after the damage (#2299).
//!
//! The analysis of a demo damaged partway ends at the damage (#811), so its
//! list of highlights does too. The recording often resumes after the gap,
//! and [`crate::repair`] can join it back on. This tries that repair in
//! memory and reads the result, so a list can say what Repair would bring
//! back. Bytes in, highlights out: no file is written.

use crate::repair::{RepairError, RepairHooks, RepairOutcome, RepairProgress, repair_demo};
use crate::{Analysis, highlights};

/// How much of the whole the repair is; reading its result is the rest. The
/// repair parses the demo twice and rewrites it, the reading parses it once.
const REPAIR_SHARE: f32 = 0.7;

/// What a caller gives a try, and hears from it.
pub struct TryHooks<'a> {
    /// Called with how far the whole try is, 0.0 to 1.0.
    pub progress: &'a mut dyn FnMut(f32),
    /// Checked through the repair, and before and after its result is read.
    pub is_cancelled: &'a dyn Fn() -> bool,
}

/// What a try found.
pub enum AfterDamage {
    /// The recording resumes after a gap, and a repair brings it back.
    Read {
        /// The repaired demo's analysis, which holds the whole recording.
        analysis: Box<Analysis>,
        /// The highlights with a kill after the damage, those
        /// [`highlights::Highlights::shown`] lists; none when nothing
        /// happened there. One that starts before the damage has all its
        /// kills, those before it too.
        highlights: highlights::Highlights,
    },
    /// Repair has no gap to cut out, a break no recording resumes after, or a
    /// result that fails its checks: nothing after the damage can be read.
    Unreadable,
}

/// Tries a repair of the damaged demo in `bytes` and lists the highlights with
/// a kill later than `damage_secs`, where its analysis stopped reading on the
/// `viewdemo` clock ([`crate::DemoDamage::read_up_to_secs`]; a repaired demo
/// keeps that clock up to the gap). Takes the bytes to free them before the
/// result is read: an analysis holds many times a demo's size.
///
/// # Errors
/// [`RepairError`] when the repair can't be made or was cancelled, or its
/// result doesn't read.
pub fn after_damage(
    bytes: Vec<u8>,
    damage_secs: f32,
    hooks: TryHooks,
) -> Result<AfterDamage, RepairError> {
    let TryHooks {
        progress,
        is_cancelled,
    } = hooks;
    let outcome = repair_demo(
        &bytes,
        RepairHooks {
            progress: &mut |p: RepairProgress| progress(p.fraction * REPAIR_SHARE),
            is_cancelled,
        },
    )?;
    drop(bytes);
    let repaired = match outcome {
        RepairOutcome::Repaired { bytes, report } if !report.holes.is_empty() => bytes,
        _ => return Ok(AfterDamage::Unreadable),
    };
    if is_cancelled() {
        return Err(RepairError::Cancelled);
    }
    let analysis = Analysis::try_from_bytes_with_progress(&repaired, |done, total| {
        let within = done as f32 / total.max(1) as f32;
        progress(REPAIR_SHARE + (1.0 - REPAIR_SHARE) * within);
    })
    .map_err(RepairError::DoesNotParse)?;
    drop(repaired);
    // The reading itself can't be stopped.
    if is_cancelled() {
        return Err(RepairError::Cancelled);
    }
    let mut highlights = highlights::highlights(&analysis);
    highlights
        .all
        .retain(|h| h.kills.iter().any(|k| k.viewdemo_secs > damage_secs));
    Ok(AfterDamage::Read {
        analysis: Box::new(analysis),
        highlights,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlights::Highlight;
    use crate::tests_fixture::{analysis, fixture};

    /// The fixture with 300 KB of it overwritten `at` this share of the file.
    fn damaged_at(share: f32) -> Vec<u8> {
        let mut bytes = fixture();
        let at = (bytes.len() as f32 * share) as usize;
        bytes[at..at + 300_000].fill(0xEE);
        bytes
    }

    fn damage_secs(bytes: &[u8]) -> f32 {
        let damage = Analysis::try_from_bytes(bytes).unwrap().demo_info.damage;
        damage.expect("the demo is damaged").read_up_to_secs
    }

    fn try_it(bytes: Vec<u8>, damage_secs: f32) -> Result<AfterDamage, RepairError> {
        let hooks = TryHooks {
            progress: &mut |_| {},
            is_cancelled: &|| false,
        };
        after_damage(bytes, damage_secs, hooks)
    }

    /// Each kill's time on the `viewdemo` clock, in tenths of a second.
    fn kill_times(highlight: &Highlight) -> Vec<i32> {
        let tenths = |k: &crate::highlights::HighlightKill| (k.viewdemo_secs * 10.0).round() as i32;
        highlight.kills.iter().map(tenths).collect()
    }

    fn found_after(bytes: Vec<u8>) -> Vec<Vec<i32>> {
        let damage = damage_secs(&bytes);
        let AfterDamage::Read { highlights, .. } = try_it(bytes, damage).unwrap() else {
            panic!("the recording resumes after the gap at {damage}");
        };
        highlights.shown().map(kill_times).collect()
    }

    fn whole_demos() -> Vec<Vec<i32>> {
        let whole = highlights::highlights(analysis());
        whole.shown().map(kill_times).collect()
    }

    #[test]
    fn the_highlights_after_a_gap_are_the_whole_demos_at_the_same_times() {
        let whole = whole_demos();
        assert_eq!(whole.len(), 3, "{whole:?}");
        // Between the first highlight and the second.
        assert_eq!(found_after(damaged_at(0.5)), whole[1..]);
        assert_eq!(found_after(damaged_at(0.7)), whole[2..]);
    }

    /// The first highlight has two kills before the gap, one in it and one
    /// after it: the one in it is lost.
    #[test]
    fn a_highlight_across_the_gap_has_its_kills_on_both_sides() {
        let mut whole = whole_demos();
        assert_eq!(whole[0].len(), 4);
        whole[0].remove(2);
        assert_eq!(found_after(damaged_at(0.2)), whole);
    }

    #[test]
    fn a_demo_with_nothing_after_the_damage_is_unreadable() {
        let mut cut = fixture();
        cut.truncate(cut.len() / 2);
        let damage = damage_secs(&cut);
        assert!(matches!(try_it(cut, damage), Ok(AfterDamage::Unreadable)));
    }

    #[test]
    fn a_demo_that_is_not_damaged_is_unreadable() {
        assert!(matches!(
            try_it(fixture(), 0.0),
            Ok(AfterDamage::Unreadable)
        ));
    }

    #[test]
    fn a_try_tells_how_far_it_is_up_to_the_end() {
        let mut seen = Vec::new();
        let hooks = TryHooks {
            progress: &mut |p| seen.push(p),
            is_cancelled: &|| false,
        };
        after_damage(damaged_at(0.2), 0.0, hooks).unwrap();
        assert!(seen.windows(2).all(|w| w[0] <= w[1]), "{seen:?}");
        assert!((seen.last().unwrap() - 1.0).abs() < 1e-3);
    }

    /// How far a try cancelled at `share` of it went; it must end as cancelled.
    fn cancelled_at(share: f32) -> f32 {
        let furthest = std::cell::Cell::new(0.0_f32);
        let hooks = TryHooks {
            progress: &mut |p| furthest.set(p),
            is_cancelled: &|| furthest.get() >= share,
        };
        let stopped = after_damage(damaged_at(0.2), 0.0, hooks);
        assert_eq!(stopped.err(), Some(RepairError::Cancelled));
        furthest.get()
    }

    #[test]
    fn a_try_cancelled_once_the_repair_is_made_does_not_read_its_result() {
        assert!(cancelled_at(REPAIR_SHARE) <= REPAIR_SHARE);
    }

    #[test]
    fn a_try_cancelled_while_its_result_is_read_ends_as_cancelled() {
        assert!(cancelled_at(0.8) > REPAIR_SHARE);
    }
}
