//! Tests of the wallshot rule (#621).

use super::*;
use crate::Analysis;
use crate::entity_replay::tests::full;
use crate::position::tests::{at, death, snapshot, state_with};
use dem::types::SvcTempEntity;
use dod::{DeathMsg, Team, Weapon};

const MAX_PLAYERS: u16 = 12;
const VICTIM: u16 = 7;
const KILLER_AT: [f32; 3] = [0.0, 0.0, 0.0];
const VICTIM_AT: [f32; 3] = [1000.0, 0.0, 0.0];

fn hole(x: f32, y: f32, z: f32, entity: u16) -> Hole {
    Hole {
        at: [x, y, z],
        entity,
    }
}

/// The bullet's way into the victim, on the side facing the killer.
fn into_the_victim() -> Hole {
    hole(985.0, 2.0, 15.0, VICTIM)
}

fn judged(holes: &[Hole]) -> bool {
    went_through_a_wall(holes, MAX_PLAYERS, KILLER_AT, VICTIM_AT, VICTIM)
}

#[test]
fn a_wall_hole_before_the_victims_hole_is_a_wallshot() {
    assert!(judged(&[into_the_victim(), hole(400.0, 3.0, 20.0, 0)]));
    // A door or another brush entity stops sight as a wall does.
    assert!(judged(&[into_the_victim(), hole(400.0, 3.0, 20.0, 57)]));
}

#[test]
fn a_wall_behind_the_victim_is_not_one() {
    // The bullet went through the victim and marked them where it left.
    let left_the_victim = hole(1012.0, 0.0, 15.0, VICTIM);
    assert!(!judged(&[left_the_victim, hole(1200.0, 0.0, 15.0, 0)]));
    // It marked only the wall.
    assert!(!judged(&[hole(1200.0, 0.0, 15.0, 0)]));
}

#[test]
fn a_hole_in_cover_with_none_on_the_victim_is_not_one() {
    // Someone's bullet stopped in the cover beside the victim.
    assert!(!judged(&[hole(960.0, 5.0, 15.0, 0)]));
}

#[test]
fn a_victims_mark_on_the_wall_behind_them_is_not_their_body() {
    assert!(!judged(&[
        hole(1194.0, 0.0, 15.0, VICTIM),
        hole(1100.0, 0.0, 15.0, 0)
    ]));
}

#[test]
fn a_hole_off_the_line_is_another_bullet() {
    assert!(!judged(&[into_the_victim(), hole(400.0, 130.0, 15.0, 0)]));
    assert!(!judged(&[into_the_victim(), hole(400.0, 0.0, 150.0, 0)]));
    assert!(!judged(&[into_the_victim(), hole(-60.0, 0.0, 15.0, 0)]));
}

#[test]
fn a_bullet_through_another_player_only_is_not_one() {
    assert!(!judged(&[into_the_victim(), hole(400.0, 0.0, 15.0, 4)]));
}

#[test]
fn a_payload_reads_as_eighths_of_a_unit() {
    let mut payload = Vec::new();
    for coord in [-2291i16, 12259, -1985] {
        payload.extend(coord.to_le_bytes());
    }
    payload.extend(7i16.to_le_bytes());
    payload.push(58);
    assert_eq!(
        hole_from(&payload),
        Some(hole(-286.375, 1532.375, -248.125, 7))
    );
    assert_eq!(hole_from(&payload[..6]), None);
}

fn send_hole(state: &mut AnalyzerState, hole: Hole) {
    let mut payload = Vec::new();
    for coord in hole.at {
        payload.extend(((coord * 8.0) as i16).to_le_bytes());
    }
    payload.extend((hole.entity as i16).to_le_bytes());
    payload.push(58);
    let message = EngineMessage::SvcTempEntity(SvcTempEntity {
        entity_type: 109,
        entity: TempEntity::TeGunshotDecal(payload),
    });
    use_wallshot_updates(state, &AnalyzerEvent::EngineMessage(&message));
}

fn kill_with(state: &mut AnalyzerState, weapon: Weapon) {
    death(state, 1, VICTIM as u8, weapon.clone());
    let message = UserMessage::DeathMsg(DeathMsg {
        killer_client_index: 1,
        victim_client_index: VICTIM as u8,
        weapon,
    });
    use_wallshot_updates(state, &AnalyzerEvent::UserMessage(message));
}

/// Both players standing where the constants say, on a 12-player server.
fn standing() -> AnalyzerState {
    let mut state = state_with(&[(0, "killer", Team::Allies), (6, "victim", Team::Axis)]);
    state.wallshots.max_players = MAX_PLAYERS;
    let origin = |p: [f32; 3]| at(p[0], p[1], p[2]);
    snapshot(
        &mut state,
        1,
        full(&[(1, origin(KILLER_AT)), (VICTIM, origin(VICTIM_AT))]),
    );
    state
}

#[test]
fn holes_after_the_death_message_count_on_the_same_frame() {
    let mut state = standing();
    kill_with(&mut state, Weapon::K98);
    send_hole(&mut state, into_the_victim());
    send_hole(&mut state, hole(400.0, 0.0, 20.0, 0));
    settle_frame(&mut state);
    assert!(state.kill_positions[0].wallshot);
}

#[test]
fn an_earlier_shot_of_the_burst_does_not_count() {
    let mut state = standing();
    send_hole(&mut state, into_the_victim());
    send_hole(&mut state, hole(400.0, 0.0, 20.0, 0));
    settle_frame(&mut state);
    kill_with(&mut state, Weapon::Bar);
    settle_frame(&mut state);
    assert!(!state.kill_positions[0].wallshot);
}

#[test]
fn a_grenade_is_never_one() {
    let mut state = standing();
    kill_with(&mut state, Weapon::Mk2Grenade);
    send_hole(&mut state, into_the_victim());
    send_hole(&mut state, hole(400.0, 0.0, 20.0, 0));
    settle_frame(&mut state);
    assert!(!state.kill_positions[0].wallshot);
}

/// The killer, victim and weapon of every wallshot in a demo of `test-fixtures/`.
fn wallshots_in(name: &str) -> Vec<(String, String, Weapon)> {
    let path = format!("{}/../test-fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let state = Analysis::try_from_bytes(&bytes).unwrap().state;
    let name_of = |id: &Option<crate::PlayerGlobalId>| {
        let player = state.players.iter().find(|p| Some(&p.id) == id.as_ref());
        player.map(|p| p.name.clone()).unwrap_or_default()
    };
    state
        .kill_positions
        .iter()
        .filter(|k| k.wallshot)
        .map(|k| (name_of(&k.killer), name_of(&k.victim), k.weapon.clone()))
        .collect()
}

#[test]
fn a_real_match_has_its_wallshot() {
    // A K98 shot across 1,575 units, through a wall 300 units from the killer.
    let expected = ("ChillRx (GAUL)", "THUNDER  jg4le``", Weapon::K98);
    let found = wallshots_in("dodstudio_benchmark_anzio.dem");
    let found: Vec<_> = found
        .iter()
        .map(|(killer, victim, weapon)| (killer.as_str(), victim.as_str(), weapon.clone()))
        .collect();
    assert_eq!(found, [expected]);
}

#[test]
fn kills_in_the_open_are_not_wallshots() {
    assert_eq!(wallshots_in("ci_fixture.dem"), []);
}
