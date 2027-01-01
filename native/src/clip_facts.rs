//! What a clip name can say about a highlight that the streak itself doesn't
//! carry (#441): the killer's side, and each victim's name and side.
//!
//! `CaptureStreak.kills` is `(tick, time, weapon)`, which the patcher uses and
//! which stays as it is. These facts ride beside it on the Studio side only.

use crate::maps::crossing::WallMap;
use crate::maps::wall_check::Through;
use analysis::{
    Analysis, Connection, FlagTag, Headshot, Player, RecorderShot, Team, flag_tags_of, headshot_of,
    kill_at, side_played,
};

/// The shot behind a kill by a POV demo's recorder, and how far it carried.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct KillShot {
    #[serde(flatten)]
    pub shot: RecorderShot,
    /// World units between the two players, `None` when the demo didn't have
    /// both.
    pub distance: Option<f32>,
}

/// A highlight's facts beside its streak (the clip name, the headshot
/// filter, the tags), one entry per kill.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreakFacts {
    /// "Allies", "British", "Axis", "Spectator" or "Unknown".
    pub faction: String,
    pub victims: Vec<String>,
    pub victim_factions: Vec<String>,
    /// Whether each kill was a headshot (#1128).
    pub headshots: Vec<Headshot>,
    /// What was going on at the flags at each kill (#1132).
    pub flag_tags: Vec<Vec<FlagTag>>,
    /// The shot behind each kill, `None` for a kill the demo's recorder
    /// didn't make (#621).
    pub shots: Vec<Option<KillShot>>,
    /// What each kill's bullet went through first (#621), `None` for nothing
    /// or when the demo or a missing map can't tell.
    pub through: Vec<Option<Through>>,
}

/// A side as a clip name spells it. `allies_are_british` covers a demo
/// whose Allies are the British without the team itself saying so.
pub fn faction_name(team: Option<&Team>, allies_are_british: bool) -> &'static str {
    match team {
        Some(Team::Allies) if allies_are_british => "British",
        Some(Team::Allies) => "Allies",
        Some(Team::British) => "British",
        Some(Team::Axis) => "Axis",
        Some(Team::Spectators) => "Spectator",
        Some(Team::Unassigned) | None => "Unknown",
    }
}

/// The facts for the streak `player_index` (the slot its kills were scored
/// from, as `CaptureStreak.player_index` holds it) started at
/// `first_kill_tick`, or `None` when no such streak is in the analysis.
///
/// Sides are the ones `team_tags` counts each player on (`side_played`), so a
/// clip name's team tag is the killer's own. `map` is the demo's own map
/// (`WallMaps::of`), which `through` needs.
pub fn streak_facts(
    analysis: &Analysis,
    map: Option<&WallMap>,
    player_index: usize,
    first_kill_tick: i32,
) -> Option<StreakFacts> {
    let british = analysis.state.allies_are_british;
    let players = &analysis.state.players;
    // The streak's own slot, as `analysis::highlights` reads it: a player
    // who left before the demo ended holds none at its end (#573).
    let (player, streak) = players.iter().find_map(|p| {
        let end_slot = match p.connection {
            Connection::Connected { client_id } => Some(client_id),
            Connection::Disconnected => None,
        };
        let streak = p.kill_streaks.iter().find(|s| {
            s.slot.or(end_slot).map(usize::from) == Some(player_index)
                && s.kills
                    .first()
                    .is_some_and(|(time, _, _)| time.frame_index as i32 == first_kill_tick)
        })?;
        Some((p, streak))
    })?;
    let side = |player: &Player| {
        let team = side_played(&analysis.state, player).or(player.team.as_ref());
        faction_name(team, british).to_string()
    };
    let mut facts = StreakFacts {
        faction: side(player),
        ..StreakFacts::default()
    };
    for (time, _, victim_id) in &streak.kills {
        facts
            .headshots
            .push(headshot_of(&analysis.state.kill_positions, time, victim_id));
        facts.flag_tags.push(flag_tags_of(
            &analysis.state.kill_positions,
            time,
            victim_id,
        ));
        let kill = kill_at(&analysis.state.kill_positions, time, victim_id);
        facts.shots.push(kill.and_then(|k| {
            Some(KillShot {
                shot: k.shot?,
                distance: k.distance.map(f32::round),
            })
        }));
        facts
            .through
            .push(kill.zip(map).and_then(|(k, map)| map.through(analysis, k)));
        let victim = players.iter().find(|p| &p.id == victim_id);
        facts
            .victims
            .push(victim.map(|v| v.name.clone()).unwrap_or_default());
        facts
            .victim_factions
            .push(victim.map_or_else(|| faction_name(None, british).to_string(), side));
    }
    Some(facts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use analysis::ViewTurn;

    #[test]
    fn faction_names() {
        assert_eq!(faction_name(Some(&Team::Allies), false), "Allies");
        assert_eq!(faction_name(Some(&Team::Allies), true), "British");
        assert_eq!(faction_name(Some(&Team::British), false), "British");
        assert_eq!(faction_name(Some(&Team::Axis), true), "Axis");
        assert_eq!(faction_name(Some(&Team::Spectators), false), "Spectator");
        assert_eq!(faction_name(Some(&Team::Unassigned), false), "Unknown");
        assert_eq!(faction_name(None, false), "Unknown");
    }

    /// The names `studio/src/highlight_tags.js` reads, and a saved project
    /// reads back.
    #[test]
    fn a_kills_shot_is_one_flat_object_and_null_without_one() {
        let shots = vec![
            None,
            Some(KillShot {
                shot: RecorderShot {
                    zoomed: Some(false),
                    quiet_before: Some(10.0),
                    quiet_after: None,
                    turn: Some(ViewTurn {
                        degrees: 21.5,
                        degrees_longer: 23.0,
                        peak: 312.5,
                    }),
                },
                distance: Some(612.0),
            }),
        ];
        let json = serde_json::to_value(&shots).unwrap();
        assert_eq!(
            json,
            serde_json::json!([
                null,
                {
                    "zoomed": false, "quiet_before": 10.0, "quiet_after": null,
                    "turn": {"degrees": 21.5, "degrees_longer": 23.0, "peak": 312.5},
                    "distance": 612.0,
                },
            ])
        );
        let read: Vec<Option<KillShot>> = serde_json::from_value(json).unwrap();
        assert_eq!(read, shots);
    }

    #[test]
    fn a_streaks_facts_carry_each_kills_headshot_and_flag_tags() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        );
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let analysis = Analysis::try_from_bytes(&bytes).unwrap();
        let highlights = analysis::highlights::highlights(&analysis);
        let mut headshots = 0;
        let mut while_capping = 0;
        for highlight in highlights.shown() {
            let first = highlight.kills[0].frame_index as i32;
            let slot = usize::from(highlight.slot.unwrap());
            let facts = streak_facts(&analysis, None, slot, first).unwrap();
            assert_eq!(facts.headshots.len(), highlight.kills.len());
            assert_eq!(facts.headshots.len(), facts.victims.len());
            assert_eq!(facts.flag_tags.len(), facts.victims.len());
            assert_eq!(facts.shots.len(), facts.victims.len());
            assert_eq!(facts.through.len(), facts.victims.len());
            // A POV demo lists its recorder's kills alone, so each has its shot.
            assert!(facts.shots.iter().all(Option::is_some));
            let shown: Vec<_> = highlight
                .kills
                .iter()
                .map(|k| k.flag_tags.clone())
                .collect();
            assert_eq!(facts.flag_tags, shown);
            while_capping += facts
                .flag_tags
                .iter()
                .filter(|tags| tags.contains(&FlagTag::WhileCapping))
                .count();
            headshots += facts
                .headshots
                .iter()
                .filter(|h| **h == Headshot::Yes)
                .count();
        }
        assert_eq!(
            headshots,
            highlights
                .shown()
                .map(|h| h.headshot_counts().0)
                .sum::<usize>()
        );
        assert!(headshots > 0);
        // The recorder scored three kills on a flag (#1132).
        assert_eq!(while_capping, 3);
    }

    /// Going to the spectators before the recording stops is how many demos
    /// end: the clip name keeps the side they last played (`side_played`).
    #[test]
    fn a_killer_and_a_victim_who_end_as_spectators_keep_their_side() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        );
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let mut analysis = Analysis::try_from_bytes(&bytes).unwrap();
        let highlights = analysis::highlights::highlights(&analysis);
        let highlight = highlights.shown().next().unwrap();
        let first = highlight.kills[0].frame_index as i32;
        let slot = usize::from(highlight.slot.unwrap());
        let before = streak_facts(&analysis, None, slot, first).unwrap();
        for player in &mut analysis.state.players {
            player.team = Some(Team::Spectators);
        }
        let after = streak_facts(&analysis, None, slot, first).unwrap();
        assert!(matches!(after.faction.as_str(), "Allies" | "Axis"));
        assert_eq!(after.faction, before.faction);
        assert_eq!(after.victim_factions, before.victim_factions);
    }
}
