use crate::{
    AnalyzerEvent, AnalyzerState, Player,
    mortality::{Mortality, MortalityChange, MortalityState},
    player::PlayerGlobalId,
    time::GameTime,
    wire_index::wire_slot,
};
use dod::{RoundState, Team, UserMessage, Weapon};
use std::time::Duration;

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct KillStreak {
    pub kills: Vec<(GameTime, Weapon, PlayerGlobalId)>,
    /// The slot (0-based, DeathMsg's killer index − 1) the player held when
    /// these kills happened: what capture spectates (#573, #706). A player
    /// who left before the demo ended has no slot then, and one who came back
    /// may hold another, so the end-of-demo connection can't stand in for it.
    /// `None` for a streak with no kills, or one cached before it was kept.
    #[serde(default)]
    pub slot: Option<u8>,
}

/// Ends `player`'s current kill streak as their life ends: at a death, or
/// when they leave the server alive (`mortality.rs`, #2364), so the kills
/// after a rejoin are a streak of their own. A life with no kills yet has no
/// record. It gets one first, so a grenade or rocket that kills after the
/// life ended finds the life it was fired in below, not the next one.
pub(crate) fn end_kill_streak(player: &mut Player) {
    if player.kill_streaks.is_empty() {
        player.kill_streaks.push(KillStreak::default());
    }
    player.kill_streaks.push(KillStreak::default());
}

pub fn use_kill_streak_updates(state: &mut AnalyzerState, event: &AnalyzerEvent) {
    if let AnalyzerEvent::UserMessage(UserMessage::DeathMsg(death_msg)) = event {
        let current_time = state.current_time.clone();

        let killer = if death_msg.killer_client_index > 0 {
            state.find_player_by_wire_index(death_msg.killer_client_index)
        } else {
            None
        };
        let victim = state.find_player_by_wire_index(death_msg.victim_client_index);

        let is_teamkill = match (killer, victim) {
            (Some(fst), Some(snd)) => fst.team == snd.team,
            _ => false,
        };

        let victim_id = victim.map(|v| v.id.clone());

        let victim = state.find_player_by_wire_index_mut(death_msg.victim_client_index);

        if let Some(victim) = victim {
            end_kill_streak(victim);
        }

        if is_teamkill {
            return;
        }

        let killer = if death_msg.killer_client_index > 0 {
            state.find_player_by_wire_index_mut(death_msg.killer_client_index)
        } else {
            None
        };

        if let (Some(killer), Some(v_id)) = (killer, victim_id) {
            // The killer was found by this index, so it is their slot now.
            let Some(killer_slot) = wire_slot(death_msg.killer_client_index) else {
                return;
            };
            if killer.kill_streaks.is_empty() {
                killer.kill_streaks.push(KillStreak::default());
            }

            let index = if fired_in_the_life_before(killer, &death_msg.weapon, &current_time)
                && killer.kill_streaks.len() >= 2
            {
                killer.kill_streaks.len() - 2
            } else {
                killer.kill_streaks.len() - 1
            };
            // A streak is one slot's: kills from a slot the player reconnected
            // into start a streak of their own, so each one's slot is right.
            let index = match killer.kill_streaks[index].slot {
                Some(slot) if slot != killer_slot => {
                    killer.kill_streaks.push(KillStreak::default());
                    killer.kill_streaks.len() - 1
                }
                _ => index,
            };

            let streak = &mut killer.kill_streaks[index];
            streak.slot = Some(killer_slot);
            streak
                .kills
                .push((current_time, death_msg.weapon.clone(), v_id));
        }
    } else if let AnalyzerEvent::UserMessage(UserMessage::RoundState(RoundState::Reset)) = event {
        // Active kill streaks must be terminated when round is reset (i.e., after all objectives are captured)
        for player in state.players.iter_mut() {
            player.kill_streaks.push(KillStreak::default());
        }
    }
}

/// How soon after its killer's respawn a grenade or rocket kill can still be
/// one he fired before dying (#1591). DoD respawns in waves, so a player can
/// be back 1-2 s after dying, and the `PStatus` of his respawn can come in the
/// same update as, and just ahead of, the kill of a grenade he threw before.
/// Over 480 demos (`examples/pstatus_status_probe.rs`), 200 projectile kills
/// landed 0-1.5 s after their killer's respawn, and one more moment at 2.06
/// and 2.12 s (the same team kill seen in two recordings of one match, by a
/// player who didn't record). No rocket kill landed near a respawn, so
/// rockets share the grenades' bound untested. Across 494 demos no grenade
/// kill by a living thrower fell between 1.5 and 6 s after a respawn.
/// A grenade thrown after the respawn can't kill this soon: the switch to it,
/// the pin pull (about 0.6 s) and a fuse of 1.5 s or more come first
/// (`docs/goldsrc_hltv_animation_fix.md`).
const RESPAWN_PROJECTILE_WINDOW: Duration = Duration::from_millis(2500);

/// How long after its thrower's death a grenade or rocket can still kill: the
/// longest of 2,900 measured over the same demos was 5.20 s, a full fuse.
const PROJECTILE_LIFETIME_AFTER_DEATH: Duration = Duration::from_millis(5500);

/// Whether a kill with `weapon` at `now` was fired in the killer's life before
/// his current one: a grenade or rocket that lands after he died, or right
/// after he respawned (#1091, #1591).
fn fired_in_the_life_before(killer: &Player, weapon: &Weapon, now: &GameTime) -> bool {
    if !weapon.is_projectile() {
        return false;
    }
    if killer.is_dead() {
        return true;
    }
    match killer.mortality.as_slice() {
        [.., death, spawn] => lands_from_the_life_before(death, spawn, now),
        _ => false,
    }
}

/// Whether a grenade or rocket kill at `kill`, after a player's `death` and
/// `spawn` (his last two mortality changes up to it), was fired before the
/// death: close enough to both that it can't be the new life's.
pub(crate) fn lands_from_the_life_before(
    death: &MortalityChange,
    spawn: &MortalityChange,
    kill: &GameTime,
) -> bool {
    *death.mortality() == Mortality::Dead
        && *spawn.mortality() == Mortality::Alive
        && spawn.time().viewdemo_offset <= kill.viewdemo_offset
        && kill - spawn.time() <= RESPAWN_PROJECTILE_WINDOW
        && kill - death.time() <= PROJECTILE_LIFETIME_AFTER_DEATH
}

pub fn use_weapon_breakdown_updates(state: &mut AnalyzerState, event: &AnalyzerEvent) {
    if let AnalyzerEvent::UserMessage(UserMessage::DeathMsg(death_msg)) = event
        // A suicide is neither a kill nor a team kill.
        && death_msg.killer_client_index != death_msg.victim_client_index
    {
        let killer = if death_msg.killer_client_index > 0 {
            state.find_player_by_wire_index(death_msg.killer_client_index)
        } else {
            None
        };
        let victim = state.find_player_by_wire_index(death_msg.victim_client_index);

        let is_teamkill = match (killer, victim) {
            (Some(fst), Some(snd)) => fst.team == snd.team,
            _ => false,
        };

        let killer = if death_msg.killer_client_index > 0 {
            state.find_player_by_wire_index_mut(death_msg.killer_client_index)
        } else {
            None
        };

        if let Some(killer) = killer {
            let (kills, teamkills) = killer
                .weapon_breakdown
                .entry(death_msg.weapon.clone())
                .or_insert((0, 0));

            if is_teamkill {
                *teamkills += 1;
            } else {
                *kills += 1;
            }
        }
    }
}

/// Per-player teamkill and suicide counts (#192).
///
/// A death with killer index 0 (the world) or the victim's own index is the
/// victim's suicide. Otherwise it is the killer's teamkill when both players'
/// teams, as they stand at the moment of the kill, are the same playing team.
/// Resolving at the moment matters: a demo that spans a side swap would
/// otherwise turn ordinary kills into teamkills.
pub fn use_teamkill_and_suicide_updates(state: &mut AnalyzerState, event: &AnalyzerEvent) {
    let AnalyzerEvent::UserMessage(UserMessage::DeathMsg(death_msg)) = event else {
        return;
    };
    let Some(victim_slot) = wire_slot(death_msg.victim_client_index) else {
        return;
    };

    if death_msg.killer_client_index == 0
        || death_msg.killer_client_index == death_msg.victim_client_index
    {
        if let Some(victim) = state.find_player_by_client_index_mut(victim_slot) {
            victim.suicides += 1;
        }
        return;
    }

    let Some(killer_slot) = wire_slot(death_msg.killer_client_index) else {
        return;
    };
    let team_of = |slot| {
        state
            .find_player_by_client_index(slot)
            .and_then(|p| p.team.clone())
    };
    let is_teamkill = match (team_of(killer_slot), team_of(victim_slot)) {
        (Some(killer), Some(victim)) => {
            killer == victim && matches!(killer, Team::Allies | Team::British | Team::Axis)
        }
        _ => false,
    };
    if is_teamkill && let Some(killer) = state.find_player_by_client_index_mut(killer_slot) {
        killer.teamkills += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Player;

    fn death(state: &mut AnalyzerState, killer: u8, victim: u8) {
        // DeathMsg is u8 killer, u8 victim, u8 weapon (10 = K98).
        let Ok(msg) = UserMessage::new(b"DeathMsg", &[killer, victim, 10]) else {
            panic!("DeathMsg did not parse");
        };
        use_teamkill_and_suicide_updates(state, &AnalyzerEvent::UserMessage(msg));
    }

    #[test]
    fn teamkills_and_suicides_are_counted_per_player() {
        let mut state = AnalyzerState::default();
        for (slot, name, team) in [
            (0, "axis1", Team::Axis),
            (1, "axis2", Team::Axis),
            (2, "allies1", Team::Allies),
        ] {
            let mut player = Player::new_mock(slot, name);
            player.team = Some(team);
            state.players.push(player);
        }

        death(&mut state, 1, 2); // axis1 kills axis2: a teamkill
        death(&mut state, 1, 3); // axis1 kills allies1: a kill
        death(&mut state, 0, 3); // the world kills allies1: a suicide
        death(&mut state, 2, 2); // axis2 kills themselves: a suicide

        let stats: Vec<_> = state
            .players
            .iter()
            .map(|p| (p.name.as_str(), p.teamkills, p.suicides))
            .collect();
        assert_eq!(stats, [("axis1", 1, 0), ("axis2", 0, 1), ("allies1", 0, 1)]);
    }

    #[test]
    fn a_suicide_is_no_team_kill_with_the_weapon() {
        let mut state = axis_and_allies();
        for (killer, victim) in [(1, 1), (1, 2)] {
            let Ok(msg) = UserMessage::new(b"DeathMsg", &[killer, victim, 10]) else {
                panic!("DeathMsg did not parse");
            };
            use_weapon_breakdown_updates(&mut state, &AnalyzerEvent::UserMessage(msg));
        }
        let counts: Vec<_> = state.players[0].weapon_breakdown.values().collect();
        assert_eq!(counts, [&(1, 0)]);
        assert!(state.players[1].weapon_breakdown.is_empty());
    }

    /// One DeathMsg through mortality and kill streaks, as `run_analyzers`
    /// feeds them.
    fn streak_death(state: &mut AnalyzerState, killer: u8, victim: u8, weapon: u8) {
        let Ok(msg) = UserMessage::new(b"DeathMsg", &[killer, victim, weapon]) else {
            panic!("DeathMsg did not parse");
        };
        let event = AnalyzerEvent::UserMessage(msg);
        crate::mortality::with_mortality_detection(state, &event);
        use_kill_streak_updates(state, &event);
    }

    fn streak_sizes(player: &crate::Player) -> Vec<usize> {
        player.kill_streaks.iter().map(|s| s.kills.len()).collect()
    }

    #[test]
    fn a_grenade_kill_after_dying_in_a_first_life_without_kills_stays_in_that_life() {
        let mut state = AnalyzerState::default();
        for (slot, name, team) in [(0, "axis", Team::Axis), (1, "allies", Team::Allies)] {
            let mut player = Player::new_mock(slot, name);
            player.team = Some(team);
            state.players.push(player);
        }
        streak_death(&mut state, 2, 1, 10); // allies kills axis: axis's first life ends, no kills
        streak_death(&mut state, 1, 2, 14); // axis's stick grenade kills allies after that
        assert_eq!(streak_sizes(&state.players[0]), [1, 0]);
    }

    #[test]
    fn a_grenade_kill_after_dying_joins_the_life_it_was_thrown_in() {
        let mut state = AnalyzerState::default();
        for (slot, name, team) in [(0, "axis", Team::Axis), (1, "allies", Team::Allies)] {
            let mut player = Player::new_mock(slot, name);
            player.team = Some(team);
            state.players.push(player);
        }
        streak_death(&mut state, 1, 2, 10); // axis kills allies
        streak_death(&mut state, 2, 1, 10); // allies kills axis
        streak_death(&mut state, 1, 2, 14); // axis's grenade lands after
        assert_eq!(streak_sizes(&state.players[0]), [2, 0]);
    }

    /// #1091: the laurateam-3v3-tensions-allies case, a bazooka round
    /// landing 0.66 s after its shooter died.
    #[test]
    fn a_rocket_kill_after_dying_joins_the_life_it_was_fired_in() {
        for rocket in [29, 30, 31] {
            let mut state = AnalyzerState::default();
            for (slot, name, team) in [(0, "axis", Team::Axis), (1, "allies", Team::Allies)] {
                let mut player = Player::new_mock(slot, name);
                player.team = Some(team);
                state.players.push(player);
            }
            streak_death(&mut state, 1, 2, rocket); // axis kills allies
            streak_death(&mut state, 2, 1, 24); // allies kills axis
            streak_death(&mut state, 1, 2, rocket); // axis's rocket lands after
            assert_eq!(streak_sizes(&state.players[0]), [2, 0], "weapon {rocket}");
        }
    }

    #[test]
    fn a_rocket_kill_after_dying_in_a_first_life_without_kills_stays_in_that_life() {
        let mut state = AnalyzerState::default();
        for (slot, name, team) in [(0, "axis", Team::Axis), (1, "allies", Team::Allies)] {
            let mut player = Player::new_mock(slot, name);
            player.team = Some(team);
            state.players.push(player);
        }
        streak_death(&mut state, 2, 1, 10); // allies kills axis: no kills yet
        streak_death(&mut state, 1, 2, 30); // axis's panzerschreck round lands after
        assert_eq!(streak_sizes(&state.players[0]), [1, 0]);
    }

    /// One PStatus through mortality, as `run_analyzers` feeds it, at
    /// `secs` into the demo.
    fn p_status_at(state: &mut AnalyzerState, secs: f32, player: u8, status: u8) {
        state.current_time.viewdemo_offset = Duration::from_secs_f32(secs);
        let Ok(msg) = UserMessage::new(b"PStatus", &[player, status]) else {
            panic!("PStatus did not parse");
        };
        crate::mortality::with_mortality_detection(state, &AnalyzerEvent::UserMessage(msg));
    }

    fn streak_death_at(state: &mut AnalyzerState, secs: f32, killer: u8, victim: u8, weapon: u8) {
        state.current_time.viewdemo_offset = Duration::from_secs_f32(secs);
        streak_death(state, killer, victim, weapon);
    }

    fn axis_and_allies() -> AnalyzerState {
        let mut state = AnalyzerState::default();
        for (slot, name, team) in [(0, "axis", Team::Axis), (1, "allies", Team::Allies)] {
            let mut player = Player::new_mock(slot, name);
            player.team = Some(team);
            state.players.push(player);
        }
        state
    }

    /// #1591: k4-draft91325-nutty-saints-axis, m00cat killed at 137.68 s,
    /// his respawn's `PStatus 0` at 139.03 s and his Stick kill in the same
    /// update, after it.
    #[test]
    fn a_grenade_kill_landing_with_its_throwers_respawn_joins_the_life_it_was_thrown_in() {
        let mut state = axis_and_allies();
        p_status_at(&mut state, 100.0, 1, 0);
        streak_death_at(&mut state, 130.0, 1, 2, 10); // axis kills allies
        streak_death_at(&mut state, 137.68, 2, 1, 11); // allies kills axis
        p_status_at(&mut state, 139.03, 1, 0); // axis respawns
        streak_death_at(&mut state, 139.03, 1, 2, 14); // axis's grenade lands
        streak_death_at(&mut state, 147.64, 1, 2, 8); // a STG44 kill in the new life
        assert_eq!(streak_sizes(&state.players[0]), [2, 1]);
    }

    #[test]
    fn a_grenade_kill_well_after_a_respawn_is_the_new_lifes() {
        let mut state = axis_and_allies();
        p_status_at(&mut state, 100.0, 1, 0);
        streak_death_at(&mut state, 130.0, 1, 2, 10);
        streak_death_at(&mut state, 137.68, 2, 1, 11);
        p_status_at(&mut state, 139.03, 1, 0);
        streak_death_at(&mut state, 143.0, 1, 2, 14); // thrown after the respawn
        assert_eq!(streak_sizes(&state.players[0]), [1, 1]);
    }

    /// No grenade lives 7 s: one landing just after a respawn that late is
    /// the new life's, however soon after the respawn.
    #[test]
    fn a_grenade_kill_right_after_a_late_respawn_is_the_new_lifes() {
        let mut state = axis_and_allies();
        p_status_at(&mut state, 100.0, 1, 0);
        streak_death_at(&mut state, 130.0, 1, 2, 10);
        streak_death_at(&mut state, 131.0, 2, 1, 11);
        p_status_at(&mut state, 137.0, 1, 0);
        streak_death_at(&mut state, 138.0, 1, 2, 14);
        assert_eq!(streak_sizes(&state.players[0]), [1, 1]);
    }

    #[test]
    fn a_hitscan_kill_right_after_a_respawn_is_the_new_lifes() {
        let mut state = axis_and_allies();
        p_status_at(&mut state, 100.0, 1, 0);
        streak_death_at(&mut state, 130.0, 1, 2, 10);
        streak_death_at(&mut state, 137.68, 2, 1, 11);
        p_status_at(&mut state, 139.03, 1, 0);
        streak_death_at(&mut state, 139.03, 1, 2, 10);
        assert_eq!(streak_sizes(&state.players[0]), [1, 1]);
    }

    /// #1591 on the demo it was seen in: m00cat's Stick kill at 3:33.10 (his
    /// first kill since dying, landing as he respawned) is a highlight of its
    /// own, not one with his STG44 kill at 3:41.71. The demo is the owner's,
    /// from `DOD_1591_DEMO` or the POST install's `dod` folder, where it is.
    /// `cargo test -p analysis --release -- --ignored the_1591`.
    #[test]
    #[ignore = "needs the #1591 demo: DOD_1591_DEMO or the POST install's dod folder"]
    fn the_1591_grenade_kill_is_not_joined_to_the_next_life() {
        let path = std::env::var_os("DOD_1591_DEMO")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(
                    r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life - POST-Anniversary for Movies\dod\k4-draft91325-nutty-saints-axis.dem",
                )
            });
        let bytes = std::fs::read(&path)
            .unwrap_or_else(|e| panic!("{}: {e} (set DOD_1591_DEMO)", path.display()));
        let analysis = crate::Analysis::try_from_bytes(&bytes).expect("the demo analyses");
        let found = crate::highlights::highlights(&analysis);
        let with_kill_at = |secs: f32| {
            found
                .shown()
                .find(|h| {
                    h.kills
                        .iter()
                        .any(|k| (k.viewdemo_secs - secs).abs() < 0.05)
                })
                .map(|h| h.kills.iter().map(|k| k.weapon.clone()).collect::<Vec<_>>())
        };
        assert_eq!(with_kill_at(213.10), Some(vec![Weapon::StickGrenade]));
        assert_eq!(with_kill_at(221.71), Some(vec![Weapon::Stg44]));
    }

    #[test]
    fn a_hitscan_kill_after_dying_still_opens_the_next_life() {
        let mut state = AnalyzerState::default();
        for (slot, name, team) in [(0, "axis", Team::Axis), (1, "allies", Team::Allies)] {
            let mut player = Player::new_mock(slot, name);
            player.team = Some(team);
            state.players.push(player);
        }
        streak_death(&mut state, 1, 2, 10); // axis kills allies
        streak_death(&mut state, 2, 1, 24); // allies kills axis
        streak_death(&mut state, 1, 2, 10); // a K98 kill: axis has respawned
        assert_eq!(streak_sizes(&state.players[0]), [1, 1]);
    }

    #[test]
    fn a_streak_keeps_the_slot_its_kills_were_scored_from() {
        let mut state = AnalyzerState::default();
        for (slot, name, team) in [
            (3, "axis", Team::Axis),
            (1, "allies", Team::Allies),
            (2, "allies2", Team::Allies),
        ] {
            let mut player = Player::new_mock(slot, name);
            player.team = Some(team);
            state.players.push(player);
        }
        streak_death(&mut state, 4, 2, 10); // axis (slot 3) kills allies
        // axis reconnects into slot 5 without dying, and kills again.
        state.players[0].connection = crate::Connection::Connected { client_id: 5 };
        streak_death(&mut state, 6, 3, 10);
        streak_death(&mut state, 6, 2, 10);
        state.players[0].connection = crate::Connection::Disconnected;
        let streaks: Vec<_> = state.players[0]
            .kill_streaks
            .iter()
            .map(|s| (s.slot, s.kills.len()))
            .collect();
        assert_eq!(streaks, [(Some(3), 1), (Some(5), 2)]);
    }

    #[test]
    fn a_kill_with_an_unknown_team_is_not_a_teamkill() {
        let mut state = AnalyzerState::default();
        state.players.push(Player::new_mock(0, "a"));
        state.players.push(Player::new_mock(1, "b"));
        death(&mut state, 1, 2);
        assert_eq!(state.players[0].teamkills, 0);
    }
}
