use super::*;
use crate::AnalyzerEvent;
use crate::clan_match::use_clan_match_detection_updates;
use crate::entity_replay::tests::{changes, delta, full};
use crate::player::use_player_updates;
use crate::position::tests::{at, client_data, death, snapshot, state_with};
use crate::position::{PositionTracker, use_position_updates};
use dem::types::EngineMessage;
use dod::{RoundState, Team, UserMessage};

fn tracked_state(players: &[(u8, &str, Team)]) -> AnalyzerState {
    let mut state = state_with(players);
    state.positions = PositionTracker::new(32);
    state
}

/// Entities at `origins`, `ms` into the demo. The first sequence is a full
/// snapshot, the rest changes against the one before.
fn at_ms(state: &mut AnalyzerState, ms: u64, sequence: i32, entities: &[(u16, [f32; 3])]) {
    state.current_time.viewdemo_offset = Duration::from_millis(ms);
    let message = if sequence == 1 {
        full(
            &entities
                .iter()
                .map(|(i, o)| (*i, at(o[0], o[1], o[2])))
                .collect::<Vec<_>>(),
        )
    } else {
        let moved: Vec<_> = entities
            .iter()
            .map(|(i, o)| (*i, Some(at(o[0], o[1], o[2]))))
            .collect();
        changes(sequence - 1, &moved)
    };
    snapshot(state, sequence, message);
}

fn finish(state: &mut AnalyzerState) {
    use_position_updates(state, &AnalyzerEvent::Finalization);
}

fn p_status(state: &mut AnalyzerState, entity: u8, status: u8) {
    let Ok(msg) = UserMessage::new(b"PStatus", &[entity, status]) else {
        panic!("PStatus did not parse");
    };
    use_position_updates(state, &AnalyzerEvent::UserMessage(msg));
}

pub(crate) fn server_info(max_players: u8) -> EngineMessage {
    EngineMessage::SvcServerInfo(dem::types::SvcServerInfo {
        protocol: 48,
        spawn_count: 1,
        map_checksum: 0,
        client_dll_hash: dem::types::ByteString(vec![0; 16]),
        max_players,
        player_index: 3,
        is_deathmatch: 0,
        game_dir: b"dod\0".to_vec(),
        hostname: b"server\0".to_vec(),
        map_file_name: b"maps/dod_anzio.bsp\0".to_vec(),
        map_cycle: Vec::new(),
        unknown: 0,
        legacy_trailer: None,
    })
}

fn user_info(slot: u8, steam_id: &str, name: &str) -> EngineMessage {
    EngineMessage::SvcUpdateUserInfo(dem::types::SvcUpdateUserInfo {
        index: slot,
        id: 1,
        user_info: dem::types::ByteString(
            format!("\\name\\{name}\\*sid\\{steam_id}\\team\\allies\0").into_bytes(),
        ),
        cd_key_hash: dem::types::ByteString(vec![0; 16]),
    })
}

#[test]
fn walking_adds_up_the_steps_and_the_time_they_cover() {
    let mut state = tracked_state(&[(0, "a", Team::Allies)]);
    at_ms(&mut state, 1000, 1, &[(1, [0.0, 0.0, 0.0])]);
    at_ms(&mut state, 1010, 2, &[(1, [3.0, 4.0, 0.0])]);
    // Standing still still counts as time followed.
    at_ms(&mut state, 1020, 3, &[(1, [3.0, 4.0, 0.0])]);
    finish(&mut state);
    let travel = state.players[0].travel;
    assert_eq!(travel.distance, 5.0);
    assert!((travel.seconds - 0.02).abs() < 1e-6);
}

#[test]
fn a_teleport_and_a_long_gap_are_no_walk() {
    let mut state = tracked_state(&[(0, "a", Team::Allies)]);
    at_ms(&mut state, 1000, 1, &[(1, [0.0, 0.0, 0.0])]);
    // A respawn far away.
    at_ms(&mut state, 1010, 2, &[(1, [5000.0, 0.0, 0.0])]);
    // Out of the snapshot for a second, back a short way off.
    at_ms(&mut state, 2010, 3, &[(1, [5010.0, 0.0, 0.0])]);
    at_ms(&mut state, 2020, 4, &[(1, [5020.0, 0.0, 0.0])]);
    finish(&mut state);
    let travel = state.players[0].travel;
    assert_eq!(travel.distance, 10.0);
    assert!((travel.seconds - 0.01).abs() < 1e-6);
}

#[test]
fn a_dead_player_does_not_walk_until_the_spawn() {
    let mut state = tracked_state(&[(0, "a", Team::Allies), (1, "b", Team::Axis)]);
    at_ms(&mut state, 1000, 1, &[(1, [0.0; 3]), (2, [0.0; 3])]);
    at_ms(&mut state, 1010, 2, &[(1, [10.0, 0.0, 0.0]), (2, [0.0; 3])]);
    death(&mut state, 2, 1, dod::Weapon::K98);
    // The body slides (or the entity is re-used) while dead.
    at_ms(&mut state, 1020, 3, &[(1, [30.0, 0.0, 0.0]), (2, [0.0; 3])]);
    at_ms(&mut state, 1030, 4, &[(1, [50.0, 0.0, 0.0]), (2, [0.0; 3])]);
    p_status(&mut state, 1, 0);
    // The first sighting after the spawn starts a new walk, no step to it.
    at_ms(&mut state, 1040, 5, &[(1, [60.0, 0.0, 0.0]), (2, [0.0; 3])]);
    at_ms(&mut state, 1050, 6, &[(1, [62.0, 0.0, 0.0]), (2, [0.0; 3])]);
    finish(&mut state);
    assert_eq!(state.players[0].travel.distance, 12.0);
}

#[test]
fn a_userinfo_for_a_slot_hands_its_walk_to_the_player_who_walked_it() {
    let mut state = tracked_state(&[(0, "first", Team::Allies)]);
    at_ms(&mut state, 1000, 1, &[(1, [0.0; 3])]);
    at_ms(&mut state, 1010, 2, &[(1, [6.0, 0.0, 0.0])]);
    // Someone else takes slot 0: a real userinfo, not a hand-made settle.
    use_player_updates(
        &mut state,
        &AnalyzerEvent::EngineMessage(&user_info(0, "76561198000000002", "second")),
    );
    at_ms(&mut state, 1020, 3, &[(1, [8.0, 0.0, 0.0])]);
    finish(&mut state);
    assert_eq!(state.players.len(), 2);
    assert_eq!(state.players[0].travel.distance, 6.0);
    assert_eq!(state.players[1].travel.distance, 2.0);
}

#[test]
fn steps_before_the_slots_first_userinfo_belong_to_nobody() {
    let mut state = tracked_state(&[]);
    at_ms(&mut state, 1000, 1, &[(1, [0.0; 3])]);
    at_ms(&mut state, 1010, 2, &[(1, [6.0, 0.0, 0.0])]);
    use_player_updates(
        &mut state,
        &AnalyzerEvent::EngineMessage(&user_info(0, "76561198000000002", "first")),
    );
    at_ms(&mut state, 1020, 3, &[(1, [8.0, 0.0, 0.0])]);
    finish(&mut state);
    assert_eq!(state.players[0].travel.distance, 2.0);
}

#[test]
fn a_new_server_info_keeps_what_was_walked() {
    let mut state = tracked_state(&[(0, "a", Team::Allies)]);
    at_ms(&mut state, 1000, 1, &[(1, [0.0; 3])]);
    at_ms(&mut state, 1010, 2, &[(1, [7.0, 0.0, 0.0])]);
    use_position_updates(&mut state, &AnalyzerEvent::EngineMessage(&server_info(32)));
    finish(&mut state);
    assert_eq!(state.players[0].travel.distance, 7.0);
}

#[test]
fn the_player_in_the_last_slot_is_followed() {
    let mut state = state_with(&[(3, "last", Team::Allies)]);
    use_position_updates(&mut state, &AnalyzerEvent::EngineMessage(&server_info(4)));
    at_ms(&mut state, 1000, 1, &[(4, [0.0; 3])]);
    at_ms(&mut state, 1010, 2, &[(4, [3.0, 0.0, 0.0])]);
    finish(&mut state);
    assert_eq!(state.players[0].travel.distance, 3.0);
}

#[test]
fn the_recorder_walks_by_its_client_data_origin() {
    let mut state = tracked_state(&[(0, "me", Team::Allies)]);
    state.pov_player_index = Some(0);
    state.current_time.viewdemo_offset = Duration::from_millis(1000);
    snapshot(&mut state, 1, client_data(None, at(0.0, 0.0, 0.0)));
    state.current_time.viewdemo_offset = Duration::from_millis(1010);
    snapshot(
        &mut state,
        2,
        client_data(Some(1), delta(&[("origin[0]", 7.0)])),
    );
    finish(&mut state);
    assert_eq!(state.players[0].travel.distance, 7.0);
}

#[test]
fn a_spectating_recorder_does_not_walk() {
    for team in [Some(Team::Spectators), None] {
        let mut state = tracked_state(&[(0, "me", Team::Allies)]);
        state.players[0].team = team;
        state.pov_player_index = Some(0);
        // Free-roam flight: 8 units every 10 ms.
        for i in 0..100u64 {
            state.current_time.viewdemo_offset = Duration::from_millis(1000 + 10 * i);
            let sequence = i as i32 + 1;
            let fields = at(8.0 * i as f32, 0.0, 0.0);
            let message = if i == 0 {
                client_data(None, fields)
            } else {
                client_data(Some(sequence - 1), fields)
            };
            snapshot(&mut state, sequence, message);
        }
        finish(&mut state);
        assert_eq!(state.players[0].travel, Travel::default());
    }
}

#[test]
fn a_recorder_who_spectates_then_joins_a_team_walks_only_after() {
    let mut state = tracked_state(&[(0, "me", Team::Allies)]);
    state.players[0].team = Some(Team::Spectators);
    state.pov_player_index = Some(0);
    // 100 messages 10 ms apart, 8 units each; the player joins at message 50.
    for i in 0..100u64 {
        if i == 50 {
            state.players[0].team = Some(Team::Allies);
        }
        state.current_time.viewdemo_offset = Duration::from_millis(1000 + 10 * i);
        let sequence = i as i32 + 1;
        let fields = at(8.0 * i as f32, 0.0, 0.0);
        let message = if i == 0 {
            client_data(None, fields)
        } else {
            client_data(Some(sequence - 1), fields)
        };
        snapshot(&mut state, sequence, message);
    }
    finish(&mut state);
    // The first sighting as a player starts the walk; 49 steps of 8 follow.
    assert_eq!(state.players[0].travel.distance, 8.0 * 49.0);
    assert!((state.players[0].travel.seconds - 0.49).abs() < 1e-4);
}

fn p_team(state: &mut AnalyzerState, entity: u8, team: u8) {
    let Ok(msg) = UserMessage::new(b"PTeam", &[entity, team]) else {
        panic!("PTeam did not parse");
    };
    use_position_updates(state, &AnalyzerEvent::UserMessage(msg));
}

/// `count` free-roam messages 10 ms apart, 8 units each, from message `from`.
fn fly(state: &mut AnalyzerState, from: u64, count: u64) {
    for i in from..from + count {
        state.current_time.viewdemo_offset = Duration::from_millis(1000 + 10 * i);
        let sequence = i as i32 + 1;
        let fields = at(8.0 * i as f32, 0.0, 0.0);
        let message = if i == 0 {
            client_data(None, fields)
        } else {
            client_data(Some(sequence - 1), fields)
        };
        snapshot(state, sequence, message);
    }
}

#[test]
fn a_recorder_who_joins_from_spectators_walks_from_the_spawn() {
    let mut state = tracked_state(&[(0, "me", Team::Allies)]);
    state.pov_player_index = Some(0);
    state.players[0].team = Some(Team::Spectators);
    p_team(&mut state, 1, 3);
    fly(&mut state, 0, 20);
    // Picks a team, then the camera flies on until the reinforcement wave.
    state.players[0].team = Some(Team::Allies);
    p_team(&mut state, 1, 1);
    fly(&mut state, 20, 30);
    p_status(&mut state, 1, 0);
    fly(&mut state, 50, 50);
    finish(&mut state);
    // The spawn sighting starts the walk: 49 steps of 8 follow it.
    assert_eq!(state.players[0].travel.distance, 8.0 * 49.0);
}

#[test]
fn a_recorder_whose_team_arrives_with_no_spectating_walks_at_once() {
    let mut state = tracked_state(&[(0, "me", Team::Allies)]);
    state.pov_player_index = Some(0);
    // A recording that starts mid-life: the first PTeam is a team, not a join.
    p_team(&mut state, 1, 1);
    fly(&mut state, 0, 50);
    finish(&mut state);
    assert_eq!(state.players[0].travel.distance, 8.0 * 49.0);
}

#[test]
fn a_spawn_without_a_death_starts_a_new_walk() {
    let mut state = tracked_state(&[(0, "a", Team::Allies)]);
    at_ms(&mut state, 1000, 1, &[(1, [0.0; 3])]);
    at_ms(&mut state, 1010, 2, &[(1, [50.0, 0.0, 0.0])]);
    // A round restart: spawned 50 units from where the last life stood.
    p_status(&mut state, 1, 0);
    at_ms(&mut state, 1020, 3, &[(1, [100.0, 0.0, 0.0])]);
    finish(&mut state);
    assert_eq!(state.players[0].travel.distance, 50.0);
}

#[test]
fn a_delta_against_a_snapshot_never_stored_is_no_sighting() {
    let mut state = tracked_state(&[(0, "a", Team::Allies), (1, "me", Team::Axis)]);
    state.pov_player_index = Some(1);
    at_ms(&mut state, 1000, 1, &[(1, [0.0; 3])]);
    snapshot(&mut state, 1, client_data(None, at(0.0, 0.0, 0.0)));
    // Sequence 10 against 8: near enough not to be a flush, but 8 was never
    // sent, so the engine throws the packet away.
    for i in 0..3u64 {
        state.current_time.viewdemo_offset = Duration::from_millis(1010 + 10 * i);
        snapshot(
            &mut state,
            10 + i as i32,
            changes(8 + i as i32, &[(1, Some(at(5.0 + i as f32, 0.0, 0.0)))]),
        );
        snapshot(
            &mut state,
            10 + i as i32,
            client_data(Some(8 + i as i32), delta(&[("origin[0]", 5.0 + i as f32)])),
        );
    }
    finish(&mut state);
    for player in &state.players {
        assert_eq!(player.travel, Travel::default(), "{}", player.name);
    }
}

#[test]
fn the_recorders_entity_and_client_data_at_one_moment_count_once() {
    let mut state = tracked_state(&[(0, "a", Team::Allies), (1, "me", Team::Axis)]);
    state.pov_player_index = Some(1);
    // Two demos carry an origin on the recorder's own entity as well.
    at_ms(&mut state, 1000, 1, &[(2, [0.0; 3])]);
    snapshot(&mut state, 1, client_data(None, at(0.0, 0.0, 0.0)));
    at_ms(&mut state, 1010, 2, &[(2, [5.0, 0.0, 0.0])]);
    snapshot(
        &mut state,
        2,
        client_data(Some(1), delta(&[("origin[0]", 5.5)])),
    );
    finish(&mut state);
    // The entity said 5, clientdata 5.5 at the same moment: the second is not
    // another step.
    assert_eq!(state.players[1].travel.distance, 5.0);
}

#[test]
fn a_replayed_stretch_is_not_walked_twice() {
    let mut state = tracked_state(&[(0, "a", Team::Allies), (1, "me", Team::Axis)]);
    state.pov_player_index = Some(1);
    at_ms(&mut state, 1000, 1, &[(1, [0.0; 3])]);
    snapshot(&mut state, 1, client_data(None, at(0.0, 0.0, 0.0)));
    state.replaying = true;
    at_ms(&mut state, 1010, 2, &[(1, [9.0, 0.0, 0.0])]);
    state.current_time.viewdemo_offset = Duration::from_millis(1010);
    snapshot(
        &mut state,
        2,
        client_data(Some(1), delta(&[("origin[0]", 9.0)])),
    );
    finish(&mut state);
    assert_eq!(state.players[0].travel.distance, 0.0);
    assert_eq!(state.players[1].travel.distance, 0.0);
}

#[test]
fn a_discarded_packet_is_no_sighting() {
    let mut state = tracked_state(&[(0, "a", Team::Allies), (1, "me", Team::Axis)]);
    state.pov_player_index = Some(1);
    at_ms(&mut state, 1000, 1, &[(1, [0.0; 3])]);
    snapshot(&mut state, 1, client_data(None, at(0.0, 0.0, 0.0)));
    at_ms(&mut state, 1010, 2, &[(1, [1.0, 0.0, 0.0])]);
    snapshot(
        &mut state,
        2,
        client_data(Some(1), delta(&[("origin[0]", 1.0)])),
    );
    // Packets against snapshots the demo never had: thrown away, as the
    // engine would, so they show nobody anywhere.
    for i in 0..3u64 {
        state.current_time.viewdemo_offset = Duration::from_millis(1110 + 100 * i);
        snapshot(
            &mut state,
            10 + i as i32,
            changes(40, &[(1, Some(at(1.0, 0.0, 0.0)))]),
        );
        snapshot(
            &mut state,
            10 + i as i32,
            client_data(Some(41), delta(&[("origin[0]", 1.0)])),
        );
    }
    finish(&mut state);
    for player in &state.players {
        assert!(
            player.travel.seconds < 0.02,
            "{}: {} s",
            player.name,
            player.travel.seconds
        );
    }
}

#[test]
fn the_match_going_live_starts_the_distance_over() {
    let mut state = tracked_state(&[(0, "a", Team::Allies)]);
    let live = |state: &mut AnalyzerState, round: RoundState| {
        use_clan_match_detection_updates(
            Duration::from_secs(30),
            state,
            &AnalyzerEvent::UserMessage(UserMessage::RoundState(round)),
        );
    };
    // Warm-up: a settled walk and a pending one.
    at_ms(&mut state, 1000, 1, &[(1, [0.0; 3])]);
    at_ms(&mut state, 1010, 2, &[(1, [10.0, 0.0, 0.0])]);
    settle(&mut state, 0);
    at_ms(&mut state, 1020, 3, &[(1, [20.0, 0.0, 0.0])]);
    live(&mut state, RoundState::Reset);
    live(&mut state, RoundState::Start);
    assert!(state.match_start_witnessed);
    assert_eq!(state.players[0].travel, Travel::default());
    // The match: only this counts.
    at_ms(&mut state, 1030, 4, &[(1, [23.0, 0.0, 0.0])]);
    at_ms(&mut state, 1040, 5, &[(1, [27.0, 0.0, 0.0])]);
    finish(&mut state);
    assert_eq!(state.players[0].travel.distance, 4.0);
}
