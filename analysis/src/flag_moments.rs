//! The big moments at the flags, told per kill (#1132): the kills that led into
//! a **cap out** (a team took the last flag it needed and won the round) and
//! the ones that **saved the last flag** (the enemy held every other one).
//! A plain capture or defence is not one. How the limits were measured is in
//! `docs/highlight_finding.md`, "Flag tags".
//!
//! Nothing here knows a map: which flags count and which side needs one more
//! come from the demo's own messages, in POV and HLTV demos alike.

use crate::objective::{FlagCapture, Objectives, is_playing, same_side};
use crate::position::{KillPosition, distance};
use crate::{AnalyzerEvent, AnalyzerState, Round};
use dod::Team;
use std::time::Duration;

/// A round its team won this soon after a capture was won by that capture. On
/// 1,040 round wins (575 demos, 21 maps) the winner's own capture came at most
/// 0.56 s before every one of them.
const WIN_AFTER: Duration = Duration::from_millis(1500);

/// How long before the capture a kill still led into the cap out. The last
/// flag's cappers made 87 kills a second (over all those demos) in the 15 s
/// before it and 28 a second in the 15 s before that.
const LED_IN: Duration = Duration::from_secs(15);

/// A kill by someone other than the last flag's cappers counts only when the
/// victim fell this near it, in world units: there such kills nearly double in
/// the last 15 s (67 a second, 38 in the 15 s before that); further off they
/// rise by only about a fifth.
const LED_IN_UNITS: f32 = 1000.0;

/// How near the last flag an enemy has to fall for the kill to have saved it:
/// about two seconds' run.
const SAVED_UNITS: f32 = 500.0;

/// How long the flag must then stay out of the enemy's hands, or until the
/// demo stops: a save as time runs out is one too. Of 1,440 kills
/// that near it, it fell within 10 s of 280, in the next 10 s of 57 and in
/// the 10 s after of 37.
const SAVED_FOR: Duration = Duration::from_secs(20);

/// Runs after `use_capture_area_updates`, which starts the kill's tags anew.
pub fn use_flag_moment_updates(state: &mut AnalyzerState, event: &AnalyzerEvent) {
    match event {
        AnalyzerEvent::UserMessage(dod::UserMessage::DeathMsg(death)) => {
            // `use_position_updates` pushed a kill for this message.
            if death.victim_client_index == 0 {
                return;
            }
            let objectives = &state.objectives;
            if let Some(kill) = state.kill_positions.last_mut() {
                kill.capture_area.last_flag = kill
                    .victim_team
                    .as_ref()
                    .and_then(|enemy| only_flag_missing(objectives, enemy));
            }
        }
        AnalyzerEvent::Finalization => {
            mark_cap_outs(state);
            mark_saved_flags(state);
        }
        _ => {}
    }
}

/// The one flag `team` does not hold, when it holds every other. With two
/// flags on the map that would be any even moment, so it takes three.
fn only_flag_missing(objectives: &Objectives, team: &Team) -> Option<u8> {
    if objectives.flags.len() < 3 || !is_playing(team) {
        return None;
    }
    let mut missing = objectives
        .flags
        .iter()
        .filter(|f| !same_side(&f.owner, team));
    let last = missing.next()?.area_index;
    missing.next().is_none().then_some(last)
}

/// By one side on the other: not a teamkill, a suicide or the world's.
fn killer_side(kill: &KillPosition) -> Option<&Team> {
    kill.killer.as_ref()?;
    kill.killer_team
        .as_ref()
        .filter(|team| !kill.teamkill && is_playing(team))
}

fn within(a: Option<[f32; 3]>, b: Option<[f32; 3]>, units: f32) -> bool {
    a.zip(b).is_some_and(|(a, b)| distance(a, b) <= units)
}

/// The rounds a team won, and when.
fn wins(state: &AnalyzerState) -> impl Iterator<Item = (Duration, &Team)> {
    state.rounds.iter().filter_map(|round| match round {
        Round::Completed {
            end_time,
            winner_stats: Some((team, _)),
            ..
        } => Some((end_time.viewdemo_offset, team)),
        _ => None,
    })
}

/// The captures that won a round: the winner's last one, just before it.
pub(crate) fn cap_outs(state: &AnalyzerState) -> Vec<&FlagCapture> {
    wins(state)
        .filter_map(|(won, team)| {
            let last = state
                .objectives
                .captures
                .iter()
                .rfind(|c| c.time.viewdemo_offset <= won)?;
            (same_side(&last.team, team) && won - last.time.viewdemo_offset <= WIN_AFTER)
                .then_some(last)
        })
        .collect()
}

fn mark_cap_outs(state: &mut AnalyzerState) {
    let led: Vec<usize> = cap_outs(state)
        .into_iter()
        .flat_map(|capture| {
            let capped = capture.time.viewdemo_offset;
            let led_in = move |kill: &KillPosition| {
                let at = kill.time.viewdemo_offset;
                at <= capped
                    && capped - at <= LED_IN
                    && killer_side(kill).is_some_and(|team| same_side(team, &capture.team))
                    && (capture.cappers().any(|p| Some(p) == kill.killer.as_ref())
                        || within(kill.victim_origin, capture.origin, LED_IN_UNITS))
            };
            let kills = state.kill_positions.iter().enumerate();
            kills.filter(move |(_, kill)| led_in(kill)).map(|(i, _)| i)
        })
        .collect();
    for index in led {
        state.kill_positions[index].capture_area.cap_out = true;
    }
}

/// Where a flag is, as far as the demo says: the middle of where its cappers
/// stood. `None` for one the demo never shows anyone taking.
fn flag_origin(captures: &[FlagCapture], area: u8) -> Option<[f32; 3]> {
    let stood: Vec<[f32; 3]> = captures
        .iter()
        .filter(|c| c.area_index == Some(area))
        .filter_map(|c| c.origin)
        .collect();
    let middle = |axis: usize| {
        let mut along: Vec<f32> = stood.iter().map(|o| o[axis]).collect();
        along.sort_by(f32::total_cmp);
        along[along.len() / 2]
    };
    (!stood.is_empty()).then(|| [middle(0), middle(1), middle(2)])
}

fn mark_saved_flags(state: &mut AnalyzerState) {
    let captures = &state.objectives.captures;
    let saved = |kill: &KillPosition| {
        let Some((area, _)) = kill.capture_area.last_flag.zip(killer_side(kill)) else {
            return false;
        };
        let at = kill.time.viewdemo_offset;
        let soon = |then: Duration| then >= at && then - at <= SAVED_FOR;
        let by_enemy = |team: &Team| {
            let enemy = kill.victim_team.as_ref();
            enemy.is_some_and(|enemy| same_side(team, enemy))
        };
        // A win too: a capture can come without its flag's number.
        let lost = captures.iter().any(|c| {
            c.area_index == Some(area) && soon(c.time.viewdemo_offset) && by_enemy(&c.team)
        }) || wins(state).any(|(won, team)| soon(won) && by_enemy(team));
        !lost
            && (kill.capture_area.cleared_flag
                || within(kill.victim_origin, flag_origin(captures, area), SAVED_UNITS))
    };
    let marks: Vec<bool> = state.kill_positions.iter().map(saved).collect();
    for (kill, saved) in state.kill_positions.iter_mut().zip(marks) {
        kill.capture_area.saved_last_flag = saved;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Flag, FlagTag, Player, time::GameTime};
    use Team::{Allies, Axis, British};
    use dod::{DeathMsg, UserMessage, Weapon};

    fn at(secs: f32) -> GameTime {
        GameTime {
            real_offset: Duration::from_secs_f32(secs),
            viewdemo_offset: Duration::from_secs_f32(secs),
            frame_index: (secs * 100.0) as usize,
        }
    }

    /// Slot 0 is an Allied player, slot 1 an Axis one; the flags belong to
    /// `owners`, area 0 first.
    fn match_of(owners: &[Team]) -> AnalyzerState {
        let mut state = AnalyzerState::default();
        for (slot, name) in [(0, "ally"), (1, "axis")] {
            state.players.push(Player::new_mock(slot, name));
        }
        for (area, owner) in (0..).zip(owners) {
            state.objectives.flags.push(Flag {
                area_index: area,
                owner: owner.clone(),
                entity_index: None,
                origin: None,
                name: None,
            });
        }
        state
    }

    /// The player in `slot` kills the other one, who falls `x` units along.
    fn kill(state: &mut AnalyzerState, secs: f32, slot: usize, x: f32) {
        let team = |slot| if slot == 0 { Allies } else { Axis };
        state.kill_positions.push(KillPosition {
            time: at(secs),
            weapon: Weapon::Garand,
            killer: Some(state.players[slot].id.clone()),
            victim: Some(state.players[1 - slot].id.clone()),
            killer_team: Some(team(slot)),
            victim_team: Some(team(1 - slot)),
            teamkill: false,
            killer_origin: None,
            victim_origin: Some([x, 0.0, 0.0]),
            distance: None,
            headshot: Default::default(),
            capture_area: Default::default(),
            shot: None,
            wallshot: None,
        });
        let death = DeathMsg {
            killer_client_index: slot as u8 + 1,
            victim_client_index: 2 - slot as u8,
            weapon: Weapon::Garand,
        };
        use_flag_moment_updates(
            state,
            &AnalyzerEvent::UserMessage(UserMessage::DeathMsg(death)),
        );
    }

    /// `team` takes `area`, its capper standing `x` units along.
    fn capture(state: &mut AnalyzerState, secs: f32, area: u8, team: Team, x: f32) {
        state.objectives.captures.push(FlagCapture {
            time: at(secs),
            area_index: Some(area),
            flag_name: String::new(),
            team,
            capper: None,
            co_cappers: Vec::new(),
            previous_owner: None,
            owners_before: Vec::new(),
            origin: Some([x, 0.0, 0.0]),
        });
    }

    fn win(state: &mut AnalyzerState, secs: f32, team: Team) {
        state.rounds.push(Round::Completed {
            start_time: at(0.0),
            end_time: at(secs),
            winner_stats: Some((team, 0)),
        });
    }

    fn tags(state: &mut AnalyzerState) -> Vec<Vec<FlagTag>> {
        use_flag_moment_updates(state, &AnalyzerEvent::Finalization);
        let kills = state.kill_positions.iter();
        kills.map(|k| k.capture_area.flag_tags()).collect()
    }

    #[test]
    fn kills_near_the_last_flag_just_before_the_round_is_won_led_into_the_cap_out() {
        let mut state = match_of(&[Allies, Team::Unassigned, Axis]);
        kill(&mut state, 84.9, 0, 0.0); // Too long before.
        kill(&mut state, 85.0, 0, 1000.0);
        kill(&mut state, 90.0, 0, 1000.1); // Too far off.
        kill(&mut state, 95.0, 1, 0.0); // By the team that lost it.
        kill(&mut state, 99.0, 0, 0.0);
        state.kill_positions[4].teamkill = true;
        capture(&mut state, 100.0, 2, British, 0.0);
        kill(&mut state, 100.5, 0, 0.0); // After it.
        win(&mut state, 100.9, Allies);
        let cap_out = vec![FlagTag::CapOut];
        assert_eq!(
            tags(&mut state),
            [vec![], cap_out, vec![], vec![], vec![], vec![]]
        );
    }

    #[test]
    fn a_kill_by_the_capper_counts_wherever_it_was() {
        let mut state = match_of(&[Allies, Axis]);
        kill(&mut state, 90.0, 0, 5000.0);
        capture(&mut state, 100.0, 1, Allies, 0.0);
        win(&mut state, 100.3, Allies);
        assert_eq!(tags(&mut state), [vec![]]);
        state.objectives.captures[0].capper = Some(state.players[0].id.clone());
        assert_eq!(tags(&mut state), [vec![FlagTag::CapOut]]);
    }

    #[test]
    fn a_capture_that_wins_no_round_is_no_cap_out() {
        // Every flag theirs, but no win: the round had ended, or never began.
        let mut state = match_of(&[Allies, Axis]);
        kill(&mut state, 99.0, 0, 0.0);
        capture(&mut state, 100.0, 1, Allies, 0.0);
        assert_eq!(tags(&mut state), [vec![]]);
        win(&mut state, 100.4, Axis);
        assert_eq!(tags(&mut state), [vec![]]);
        win(&mut state, 101.6, Allies);
        assert_eq!(tags(&mut state), [vec![]]);
        win(&mut state, 101.4, Allies);
        assert_eq!(tags(&mut state), [vec![FlagTag::CapOut]]);
    }

    #[test]
    fn a_kill_near_the_only_flag_the_enemy_lacks_saved_it() {
        let mut state = match_of(&[British, Axis, Axis]);
        // The Allies took it once, so the demo shows where it is.
        capture(&mut state, 1.0, 0, British, 0.0);
        kill(&mut state, 50.0, 0, 500.0);
        kill(&mut state, 51.0, 0, 500.1); // Too far off.
        kill(&mut state, 52.0, 1, 0.0); // By the team that is ahead.
        state.objectives.flags[1].owner = Team::Unassigned;
        kill(&mut state, 53.0, 0, 0.0); // The enemy needs two flags now.
        let lacks: Vec<_> = state
            .kill_positions
            .iter()
            .map(|k| k.capture_area.last_flag)
            .collect();
        assert_eq!(lacks, [Some(0), Some(0), None, None]);
        let saved = vec![FlagTag::SavedLastFlag];
        assert_eq!(tags(&mut state), [saved.clone(), vec![], vec![], vec![]]);
        // It fell anyway, 20 s later at the most.
        capture(&mut state, 70.0, 0, Axis, 0.0);
        assert_eq!(tags(&mut state)[0], []);
        state.objectives.captures[1].time = at(70.1);
        assert_eq!(tags(&mut state)[0], saved);
    }

    #[test]
    fn a_broken_capture_of_the_last_flag_saved_it_wherever_the_flag_is() {
        let mut state = match_of(&[Allies, Axis, Axis]);
        kill(&mut state, 50.0, 0, 0.0);
        assert_eq!(tags(&mut state), [vec![]]);
        state.kill_positions[0].capture_area.cleared_flag = true;
        // Both, so that the sure one stays when the other is off in Settings.
        assert_eq!(
            tags(&mut state),
            [vec![FlagTag::SavedLastFlag, FlagTag::ClearedFlag]]
        );
        state.kill_positions[0].capture_area.last_flag = None;
        assert_eq!(tags(&mut state), [vec![FlagTag::ClearedFlag]]);
    }

    #[test]
    fn only_the_enemy_taking_that_flag_soon_after_loses_it() {
        let saved = vec![vec![FlagTag::SavedLastFlag]];
        let taken = |secs: f32, area: u8, team: Team| {
            let mut state = match_of(&[Allies, Axis, Axis]);
            capture(&mut state, 1.0, 0, Allies, 0.0);
            kill(&mut state, 50.0, 0, 0.0);
            assert_eq!(tags(&mut state), saved);
            capture(&mut state, secs, area, team, 0.0);
            state
        };
        // Another flag, by their own team, or before the kill.
        assert_eq!(tags(&mut taken(55.0, 1, Axis)), saved);
        assert_eq!(tags(&mut taken(55.0, 0, Allies)), saved);
        assert_eq!(tags(&mut taken(49.9, 0, Axis)), saved);
        assert_eq!(tags(&mut taken(50.0, 0, Axis)), [vec![]]);
        // The demo doesn't say which flag, but the enemy won with it.
        let mut state = taken(55.0, 0, Axis);
        state.objectives.captures[1].area_index = None;
        assert_eq!(tags(&mut state), saved);
        // Before the kill, long after it, or their own.
        win(&mut state, 49.0, Axis);
        win(&mut state, 71.0, Axis);
        win(&mut state, 60.0, Allies);
        assert_eq!(tags(&mut state), saved);
        win(&mut state, 55.3, Axis);
        assert_eq!(tags(&mut state), [vec![]]);
    }

    #[test]
    fn a_teamkill_or_a_suicide_by_the_last_flag_saves_nothing() {
        let mut state = match_of(&[Allies, Axis, Axis]);
        capture(&mut state, 1.0, 0, Allies, 0.0);
        kill(&mut state, 50.0, 0, 0.0);
        state.kill_positions[0].teamkill = true;
        kill(&mut state, 51.0, 0, 0.0);
        state.kill_positions[1].killer = None;
        assert_eq!(tags(&mut state), [vec![], vec![]]);
    }

    #[test]
    fn a_flag_is_in_the_middle_of_where_its_cappers_stood() {
        let mut state = match_of(&[Allies, Axis, Axis]);
        for (secs, x) in [(1.0, 9000.0), (2.0, 0.0), (3.0, 10.0)] {
            capture(&mut state, secs, 0, Allies, x);
        }
        let captures = &state.objectives.captures;
        assert_eq!(flag_origin(captures, 0), Some([10.0, 0.0, 0.0]));
        assert_eq!(flag_origin(captures, 1), None);
    }

    #[test]
    fn a_last_flag_takes_three_flags_and_a_playing_team() {
        let lacks = |owners: &[Team], team| only_flag_missing(&match_of(owners).objectives, team);
        assert_eq!(lacks(&[Allies, Axis], &Axis), None);
        assert_eq!(lacks(&[Allies, Axis, Axis], &Axis), Some(0));
        let neutral = Team::Unassigned;
        assert_eq!(
            lacks(&[Allies, neutral.clone(), neutral.clone()], &neutral),
            None
        );
    }

    #[test]
    fn a_cap_out_as_the_demo_stops_still_counts() {
        let mut state = match_of(&[Allies, Axis]);
        kill(&mut state, 99.0, 0, 0.0);
        capture(&mut state, 100.0, 1, Allies, 0.0);
        win(&mut state, 100.3, Allies);
        crate::round::use_rounds_updates(&mut state, &AnalyzerEvent::Finalization);
        assert_eq!(tags(&mut state), [vec![FlagTag::CapOut]]);
    }

    #[test]
    fn a_tag_of_another_version_reads_as_unknown() {
        let read: Vec<FlagTag> = serde_json::from_str(r#"["while_capping","cap_out"]"#).unwrap();
        assert_eq!(read, [FlagTag::Unknown, FlagTag::CapOut]);
    }
}
