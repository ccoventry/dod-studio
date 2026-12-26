//! Tests of the wallshot rule (#621).

use super::*;
use crate::Analysis;
use crate::entity_replay::tests::full;
use crate::position::tests::{at, death, snapshot, state_with};
use crate::travel::tests::server_info;
use dem::types::{Frame, FrameData, MessageData, NetMessage, SvcHltv, SvcTempEntity};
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

/// The bullet's hole on the victim.
fn into_the_victim() -> Hole {
    hole(985.0, 2.0, 15.0, VICTIM)
}

fn judged(holes: &[Hole]) -> bool {
    holes_on_the_way(holes, MAX_PLAYERS, KILLER_AT, VICTIM_AT, VICTIM)
        .is_some_and(|on_the_way| !on_the_way.is_empty())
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
fn a_hole_on_another_player_is_not_the_victims() {
    let beside_the_victim = hole(985.0, 2.0, 15.0, 4);
    assert!(!judged(&[beside_the_victim, hole(400.0, 3.0, 20.0, 0)]));
}

#[test]
fn the_last_player_slot_is_a_player_and_the_next_entity_is_not() {
    let at = |entity| hole(400.0, 3.0, 20.0, entity);
    assert!(!judged(&[into_the_victim(), at(MAX_PLAYERS)]));
    assert!(judged(&[into_the_victim(), at(MAX_PLAYERS + 1)]));
}

#[test]
fn a_wall_hole_a_little_off_the_line_counts_and_a_far_one_does_not() {
    // The two players' origins, not the bullet's own line: its holes measured
    // up to 10 to the side, and a standing killer's eyes are 22 above.
    let on_the_ground = hole(985.0, 0.0, 0.0, VICTIM);
    let wall = |y, z| judged(&[on_the_ground, hole(400.0, y, z, 0)]);
    for near in [-20.0, -10.0, 10.0, 20.0] {
        assert!(wall(near, 0.0), "{near} to the side");
    }
    assert!(wall(0.0, 40.0) && wall(0.0, -40.0));
    for far in [-130.0, -30.0, 30.0, 130.0] {
        assert!(!wall(far, 0.0), "{far} to the side");
    }
    assert!(!wall(0.0, 60.0) && !wall(0.0, -60.0));
}

#[test]
fn a_hole_on_the_victims_body_counts_and_their_mark_far_away_does_not() {
    let body = |off: f32| {
        judged(&[
            hole(1000.0 - off, 0.0, 0.0, VICTIM),
            hole(400.0, 0.0, 0.0, 0),
        ])
    };
    // Measured on wallshots: 28 before the victim's origin to 5 past it.
    assert!(body(28.0) && body(40.0) && body(-5.0) && body(-40.0));
    assert!(!body(60.0) && !body(120.0) && !body(-60.0) && !body(-180.0));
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

fn hole_message(hole: Hole) -> EngineMessage {
    let mut payload = Vec::new();
    for coord in hole.at {
        payload.extend(((coord * 8.0) as i16).to_le_bytes());
    }
    payload.extend((hole.entity as i16).to_le_bytes());
    payload.push(58);
    EngineMessage::SvcTempEntity(SvcTempEntity {
        entity_type: 109,
        entity: TempEntity::TeGunshotDecal(payload),
    })
}

fn send_hole(state: &mut AnalyzerState, hole: Hole) {
    use_wallshot_updates(state, &AnalyzerEvent::EngineMessage(&hole_message(hole)));
}

fn send_both_holes(state: &mut AnalyzerState) {
    send_hole(state, into_the_victim());
    send_hole(state, hole(400.0, 0.0, 20.0, 0));
}

fn kill_with(state: &mut AnalyzerState, victim: u8, weapon: Weapon) {
    death(state, 1, victim, weapon.clone());
    let message = UserMessage::DeathMsg(DeathMsg {
        killer_client_index: 1,
        victim_client_index: victim,
        weapon,
    });
    use_wallshot_updates(state, &AnalyzerEvent::UserMessage(message));
}

/// Ends this packet and starts the next one, `ms` later.
fn next_packet(state: &mut AnalyzerState, ms: u64) {
    settle_frame(state);
    state.current_time.real_offset += Duration::from_millis(ms);
    start_packet(state);
}

fn wallshots(state: &AnalyzerState) -> Vec<bool> {
    state
        .kill_positions
        .iter()
        .map(|k| k.wallshot.is_some())
        .collect()
}

const OTHER_VICTIM: u16 = 5;

/// The killer (entity 1), the victim and another player, on a server with
/// [`MAX_PLAYERS`] slots.
fn standing() -> AnalyzerState {
    let mut state = state_with(&[
        (0, "killer", Team::Allies),
        (OTHER_VICTIM as u8 - 1, "other", Team::Axis),
        (VICTIM as u8 - 1, "victim", Team::Axis),
    ]);
    let info = server_info(MAX_PLAYERS as u8);
    use_wallshot_updates(&mut state, &AnalyzerEvent::EngineMessage(&info));
    let origin = |p: [f32; 3]| at(p[0], p[1], p[2]);
    let players = [
        (1, origin(KILLER_AT)),
        (OTHER_VICTIM, origin([0.0, 500.0, 0.0])),
        (VICTIM, origin(VICTIM_AT)),
    ];
    snapshot(&mut state, 1, full(&players));
    state
}

#[test]
fn holes_count_on_either_side_of_the_death_message() {
    let mut state = standing();
    send_both_holes(&mut state);
    kill_with(&mut state, VICTIM as u8, Weapon::K98);
    next_packet(&mut state, 100);
    kill_with(&mut state, VICTIM as u8, Weapon::K98);
    send_both_holes(&mut state);
    next_packet(&mut state, 100);
    assert_eq!(wallshots(&state), [true, true]);
}

#[test]
fn a_wallshot_keeps_its_way_for_the_map() {
    let mut state = standing();
    state.current_time.real_offset = Duration::from_secs(60);
    kill_with(&mut state, VICTIM as u8, Weapon::K98);
    let beside = hole(700.0, 200.0, 15.0, 0);
    for hole in [into_the_victim(), hole(400.0, 0.0, 20.0, 0), beside] {
        send_hole(&mut state, hole);
    }
    next_packet(&mut state, 100);
    let path = state.kill_positions[0].wallshot.as_deref();
    let expected = BulletPath {
        eyes: [KILLER_AT[0], KILLER_AT[1], KILLER_AT[2] + 22.0],
        victim_eyes: 22.0,
        holes: vec![[400.0, 0.0, 20.0]],
        ..BulletPath::default()
    };
    assert_eq!(path, Some(&expected));
}

#[test]
fn a_death_message_one_packet_late_still_finds_its_holes() {
    // 12 ms apart in one real demo, 31 in another.
    for ms in [12, 18, 31] {
        let mut state = standing();
        send_both_holes(&mut state);
        next_packet(&mut state, ms);
        // A hole of its own in the late packet hides nothing.
        send_hole(&mut state, hole(-300.0, 700.0, 0.0, 0));
        kill_with(&mut state, VICTIM as u8, Weapon::Garand);
        next_packet(&mut state, ms);
        assert_eq!(wallshots(&state), [true], "{ms} ms");
    }
}

#[test]
fn a_frame_that_is_no_packet_does_not_end_one() {
    let mut state = standing();
    send_both_holes(&mut state);
    let frame = Frame {
        time: 0.0,
        frame: 0,
        frame_data: FrameData::DemoStart,
    };
    for _ in 0..3 {
        use_wallshot_updates(&mut state, &AnalyzerEvent::Frame(&frame));
    }
    kill_with(&mut state, VICTIM as u8, Weapon::Garand);
    use_wallshot_updates(&mut state, &AnalyzerEvent::Frame(&frame));
    assert_eq!(wallshots(&state), [true]);
}

#[test]
fn a_real_packets_frame_settles_the_kill_before_it_starts_the_next() {
    let demo = dem::open_demo_from_bytes(&crate::tests_fixture::fixture()).unwrap();
    let mut frames = demo.directory.entries.iter().flat_map(|e| &e.frames);
    let packet = frames.find(|f| matches!(f.frame_data, FrameData::NetworkMessage(_)));
    let packet = packet.unwrap();
    let mut state = standing();
    send_both_holes(&mut state);
    state.current_time.real_offset += Duration::from_millis(12);
    use_wallshot_updates(&mut state, &AnalyzerEvent::Frame(packet));
    kill_with(&mut state, VICTIM as u8, Weapon::Garand);
    // The next packet comes late: the kill must be judged before it starts.
    state.current_time.real_offset += Duration::from_millis(100);
    use_wallshot_updates(&mut state, &AnalyzerEvent::Frame(packet));
    assert_eq!(wallshots(&state), [true]);
}

#[test]
fn an_earlier_shot_of_the_burst_does_not_count() {
    let mut state = standing();
    send_both_holes(&mut state);
    next_packet(&mut state, 50);
    kill_with(&mut state, VICTIM as u8, Weapon::Mg42);
    next_packet(&mut state, 50);
    assert_eq!(wallshots(&state), [false]);
}

#[test]
fn a_death_message_several_packets_late_finds_its_holes_up_to_a_limit() {
    // Up to 73 ms in the POV demos measured, with packets 7 to 15 ms apart.
    for (packets, found) in [(1, true), (4, true), (5, true), (6, false)] {
        let mut state = standing();
        send_both_holes(&mut state);
        for _ in 0..packets {
            next_packet(&mut state, 15);
            // Someone else's bullet, and nothing on the victim.
            send_hole(&mut state, hole(-300.0, 700.0, 0.0, 0));
        }
        kill_with(&mut state, VICTIM as u8, Weapon::Bar);
        next_packet(&mut state, 15);
        assert_eq!(wallshots(&state), [found], "{packets} packets");
    }
}

#[test]
fn an_hltv_demo_and_the_fastest_guns_look_back_45_ms() {
    let judged = |weapon: Weapon, hltv: bool, ms: u64| {
        let mut state = standing();
        state.wallshots.is_hltv = hltv;
        send_both_holes(&mut state);
        next_packet(&mut state, ms);
        kill_with(&mut state, VICTIM as u8, weapon);
        next_packet(&mut state, ms);
        wallshots(&state)[0]
    };
    assert!(judged(Weapon::Bar, true, 45));
    assert!(!judged(Weapon::Bar, true, 46));
    assert!(!judged(Weapon::Bar, true, 66));
    assert!(judged(Weapon::Bar, false, 75));
    assert!(!judged(Weapon::Bar, false, 76));
    for gun in [Weapon::Mg42, Weapon::Mg34] {
        assert!(judged(gun.clone(), false, 45));
        assert!(!judged(gun, false, 46));
    }
}

#[test]
fn a_demos_kind_is_known_before_its_first_kill() {
    let mut demo = dem::open_demo_from_bytes(&crate::tests_fixture::fixture()).unwrap();
    assert!(!crate::initial_state(&demo).wallshots.is_hltv);
    let mut frames = demo
        .directory
        .entries
        .iter_mut()
        .flat_map(|e| &mut e.frames);
    let messages = frames.find_map(|f| match &mut f.frame_data {
        FrameData::NetworkMessage(data) => match &mut data.1.messages {
            MessageData::Parsed(messages) => Some(messages),
            _ => None,
        },
        _ => None,
    });
    let hltv = EngineMessage::SvcHltv(SvcHltv { mode: 0 });
    let message = NetMessage::EngineMessage(Box::new(hltv));
    messages.unwrap().push(message);
    assert!(crate::initial_state(&demo).wallshots.is_hltv);
}

#[test]
fn the_newest_packet_with_a_hole_on_the_victim_decides() {
    // Through a wall first, then the killing shot in the open.
    let mut state = standing();
    send_both_holes(&mut state);
    next_packet(&mut state, 50);
    send_hole(&mut state, into_the_victim());
    next_packet(&mut state, 12);
    kill_with(&mut state, VICTIM as u8, Weapon::M1911);
    next_packet(&mut state, 12);
    assert_eq!(wallshots(&state), [false]);
}

#[test]
fn a_clock_that_goes_back_does_not_keep_old_holes() {
    for back_ms in [20, 9000] {
        let mut state = standing();
        state.current_time.real_offset = Duration::from_secs(10);
        start_packet(&mut state);
        send_both_holes(&mut state);
        state.current_time.real_offset -= Duration::from_millis(back_ms);
        start_packet(&mut state);
        kill_with(&mut state, VICTIM as u8, Weapon::K98);
        settle_frame(&mut state);
        assert_eq!(wallshots(&state), [false], "{back_ms} ms");
    }
}

#[test]
fn old_packets_are_not_kept() {
    for (ms, most) in [(15, 6), (0, MOST_PACKETS)] {
        let mut state = standing();
        for _ in 0..200 {
            send_both_holes(&mut state);
            next_packet(&mut state, ms);
        }
        assert_eq!(state.wallshots.packets.len(), most, "{ms} ms apart");
        send_both_holes(&mut state);
        next_packet(&mut state, ms);
        kill_with(&mut state, VICTIM as u8, Weapon::K98);
        settle_frame(&mut state);
        assert_eq!(wallshots(&state), [true], "{ms} ms apart");
    }
}

#[test]
fn any_of_the_holes_on_the_victim_can_show_the_wall() {
    // The first one's line passes 30 units beside the wall's hole.
    let beside = hole(985.0, 40.0, 15.0, VICTIM);
    let wall = hole(900.0, 0.0, 15.0, 0);
    assert!(!judged(&[beside, wall]));
    assert!(judged(&[beside, wall, into_the_victim()]));
    assert!(judged(&[into_the_victim(), wall, beside]));
}

#[test]
fn the_server_says_which_entities_are_players() {
    let mut state = standing();
    send_hole(&mut state, into_the_victim());
    send_hole(&mut state, hole(400.0, 0.0, 20.0, MAX_PLAYERS));
    kill_with(&mut state, VICTIM as u8, Weapon::K98);
    next_packet(&mut state, 12);
    assert_eq!(wallshots(&state), [false]);
}

#[test]
fn two_packets_holes_are_never_put_together() {
    let mut state = standing();
    send_hole(&mut state, hole(400.0, 0.0, 20.0, 0));
    next_packet(&mut state, 12);
    send_hole(&mut state, into_the_victim());
    kill_with(&mut state, VICTIM as u8, Weapon::Bar);
    next_packet(&mut state, 12);
    assert_eq!(wallshots(&state), [false]);
}

#[test]
fn each_kill_on_a_frame_is_judged_for_itself() {
    for wallshot_first in [true, false] {
        let mut state = standing();
        let mut victims = [VICTIM as u8, OTHER_VICTIM as u8];
        if !wallshot_first {
            victims.reverse();
        }
        for victim in victims {
            kill_with(&mut state, victim, Weapon::K98);
        }
        send_both_holes(&mut state);
        next_packet(&mut state, 12);
        assert_eq!(wallshots(&state), [wallshot_first, !wallshot_first]);
    }
}

#[test]
fn a_death_with_no_victim_does_not_touch_the_kill_before_it() {
    let mut state = standing();
    kill_with(&mut state, VICTIM as u8, Weapon::K98);
    kill_with(&mut state, 0, Weapon::K98);
    send_both_holes(&mut state);
    next_packet(&mut state, 12);
    assert_eq!(wallshots(&state), [true]);
}

#[test]
fn a_kill_on_the_demos_last_frame_is_judged_after_a_map_change_too() {
    for map_changed in [false, true] {
        let mut state = standing();
        kill_with(&mut state, VICTIM as u8, Weapon::K98);
        send_both_holes(&mut state);
        state.map_changed = map_changed;
        crate::run_analyzers(&mut state, &AnalyzerEvent::Finalization);
        assert_eq!(wallshots(&state), [true]);
    }
}

#[test]
fn a_replayed_stretchs_holes_do_not_count() {
    let mut state = standing();
    kill_with(&mut state, VICTIM as u8, Weapon::K98);
    state.replaying = true;
    for hole in [into_the_victim(), hole(400.0, 0.0, 20.0, 0)] {
        let message = hole_message(hole);
        crate::run_analyzers(&mut state, &AnalyzerEvent::EngineMessage(&message));
    }
    settle_frame(&mut state);
    assert_eq!(wallshots(&state), [false]);
}

#[test]
fn a_weapon_that_fires_no_bullet_never_makes_one() {
    for weapon in [
        Weapon::Mk2Grenade,
        Weapon::Bazooka,
        Weapon::Mortar,
        Weapon::Kabar,
        Weapon::K98Bayonet,
    ] {
        let mut state = standing();
        send_both_holes(&mut state);
        kill_with(&mut state, VICTIM as u8, weapon.clone());
        next_packet(&mut state, 12);
        assert_eq!(wallshots(&state), [false], "{weapon:?}");
    }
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
        .filter(|k| k.wallshot.is_some())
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
