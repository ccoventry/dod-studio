//! What each kill of a recording block was, for its take's plan
//! (`TakePlan::kills`, part of #2067), and when a plan can't place them.

use std::collections::BTreeMap;

use crate::hlcr::take_plan::PlannedKill;
use crate::patch::types::{CaptureBlock, CaptureStreak};

/// Every kill the block over `highlights` records, once each, in play order:
/// the kills in each highlight's Kill Range, with a headshot and a weapon
/// where the highlight has them. `offset` places a frame in seconds from the
/// recording's first.
///
/// Highlights merged into one block can overlap, so a kill two of them hold
/// counts once. It is told apart by its frame and by its place among the
/// player's kills on that frame, so one bullet that kills two still gives two.
pub(super) fn planned_kills<'a>(
    highlights: impl Iterator<Item = &'a CaptureStreak>,
    offset: impl Fn(i32) -> f64,
) -> Vec<PlannedKill> {
    let mut kills: BTreeMap<(i32, usize), PlannedKill> = BTreeMap::new();
    for highlight in highlights {
        let in_range = highlight
            .kills
            .iter()
            .enumerate()
            .take(highlight.end_index.saturating_add(1))
            .skip(highlight.start_index);
        for (i, (frame, _, weapon)) in in_range {
            let at_secs = offset(*frame);
            if !at_secs.is_finite() {
                continue;
            }
            let on_frame = highlight.kills[..i]
                .iter()
                .filter(|k| k.0 == *frame)
                .count();
            kills.entry((*frame, on_frame)).or_insert(PlannedKill {
                at_secs,
                headshot: highlight.headshots.get(i) == Some(&analysis::Headshot::Yes),
                weapon: weapon.clone(),
            });
        }
    }
    kills.into_values().collect()
}

/// Takes the kills out of the plan of a `block` a patched batch records in
/// OBS mode. Only the hook's batch holds the game until OBS records (#1109):
/// without that, OBS starts somewhere in the lead-in or after it, and the
/// planned second is seldom what the video has. A block of another
/// mode has no lead-in and keeps its kills. Returns whether it took any.
pub fn drop_unplaceable(block: &mut CaptureBlock) -> bool {
    match &mut block.plan {
        Some(plan) if plan.lead_secs.is_some() && !plan.kills.is_empty() => {
            plan.kills.clear();
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::golden_tests::{build_golden_batch, config, frame_times, highlight, payload};
    use super::*;
    use crate::patch::CaptureMode;
    use crate::test_support::Scratch;
    use analysis::Headshot;

    fn seconds(frame: i32) -> f64 {
        f64::from(frame) / 100.0
    }

    fn kills_at(frames: &[i32]) -> CaptureStreak {
        highlight(
            "D:/demos/a.dem",
            ("k4b00m", 1),
            frames,
            false,
            &frame_times(),
        )
    }

    fn times(kills: &[PlannedKill]) -> Vec<f64> {
        kills.iter().map(|k| k.at_secs).collect()
    }

    #[test]
    fn a_kill_has_its_headshot_and_weapon_and_an_unknown_one_is_not_a_headshot() {
        let mut streak = kills_at(&[100, 200, 300, 400]);
        streak.headshots = vec![Headshot::Yes, Headshot::No, Headshot::Unknown];
        streak.kills[1].2 = "MP40".to_string();
        let kills = planned_kills([&streak].into_iter(), seconds);
        let headshots: Vec<bool> = kills.iter().map(|k| k.headshot).collect();
        assert_eq!(headshots, [true, false, false, false]);
        assert_eq!(kills[1].weapon, "MP40");
    }

    #[test]
    fn only_the_kill_range_counts() {
        let mut streak = kills_at(&[100, 200, 300, 400]);
        streak.start_index = 1;
        streak.end_index = 2;
        let kills = planned_kills([&streak].into_iter(), seconds);
        assert_eq!(times(&kills), [2.0, 3.0]);
        streak.end_index = 9;
        let kills = planned_kills([&streak].into_iter(), seconds);
        assert_eq!(times(&kills), [2.0, 3.0, 4.0]);
    }

    #[test]
    fn a_kill_two_merged_highlights_share_counts_once_and_one_bullets_two_kills_twice() {
        let (first, second) = (kills_at(&[100, 200, 200]), kills_at(&[200, 200, 300]));
        let kills = planned_kills([&second, &first].into_iter(), seconds);
        assert_eq!(times(&kills), [1.0, 2.0, 2.0, 3.0]);
    }

    #[test]
    fn a_frame_the_clock_cannot_place_leaves_its_kill_out() {
        let streak = kills_at(&[100, 200]);
        let clock = |frame| {
            if frame == 100 {
                f64::NAN
            } else {
                seconds(frame)
            }
        };
        let kills = planned_kills([&streak].into_iter(), clock);
        assert_eq!(times(&kills), [2.0]);
    }

    /// The golden batch in `mode`, one of alpha's merged highlights with a
    /// headshot on its last kill, built in a scratch folder named for `test`
    /// as well as the mode: two tests build the same mode, and a shared
    /// folder is emptied under the one still building in it.
    fn golden_blocks(test: &str, mode: CaptureMode) -> Vec<CaptureBlock> {
        let root = Scratch::new(format!("planned_kills_{test}_{}", mode.to_str_id()));
        let mut highlights = payload();
        highlights[5].headshots = vec![Headshot::No, Headshot::Yes];
        let (jobs, _) = build_golden_batch(&highlights, &config(&root, mode));
        jobs.into_iter().flat_map(|job| job.blocks).collect()
    }

    fn kills_of(block: &CaptureBlock) -> &[PlannedKill] {
        &block.plan.as_ref().expect("a plan").kills
    }

    #[test]
    fn a_merged_blocks_plan_holds_every_highlights_kills() {
        let blocks = golden_blocks("merged", CaptureMode::DirectToVideo);
        let merged = blocks
            .iter()
            .find(|b| b.source_streak_indices == [3, 5])
            .expect("two of alpha's highlights merge");
        assert_eq!(times(kills_of(merged)), [1.0, 2.0, 3.5, 5.0, 6.0]);
        let headshots: Vec<bool> = kills_of(merged).iter().map(|k| k.headshot).collect();
        assert_eq!(headshots, [false, false, false, false, true]);
    }

    #[test]
    fn a_patched_batch_places_no_kills_in_obs_mode_only() {
        for (mode, placed) in [
            (CaptureMode::Obs, false),
            (CaptureMode::DirectToVideo, true),
        ] {
            let mut blocks = golden_blocks("obs_only", mode);
            assert!(blocks.iter().all(|b| !kills_of(b).is_empty()));
            let dropped = blocks.iter_mut().map(drop_unplaceable);
            assert!(dropped.into_iter().all(|dropped| dropped != placed));
            assert!(blocks.iter().all(|b| kills_of(b).is_empty() != placed));
        }
    }
}
