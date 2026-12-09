//! Where each kill happened: both players' positions and the distance between
//! them (#448, first slice).
//!
//! Positions come from the entity snapshots (`entity_replay`), read at the
//! moment the `DeathMsg` arrives. A packet carries its reliable messages
//! before its entity update, so what is read is the snapshot from the
//! previous packet: about 10ms old on the demos measured, which is nothing
//! at running speed.
//!
//! What a demo can know differs by type, and `position_field_probe` measured
//! it:
//!
//! - an HLTV demo carries every player in every snapshot, so both positions
//!   are known for every kill;
//! - a POV demo carries teammates always, but enemies only while the
//!   recording player's view could reach them. A third of kills had one side
//!   out of the snapshot on the two POV demos measured; those keep what is
//!   known and leave the rest `None` rather than guess from a stale position.
//! - the recording player's own entity never carries an origin (the client
//!   predicts its own movement), so that player's position comes from
//!   `svc_clientdata` instead. Without it, every death of the recording
//!   player sat at the world origin.

use crate::entity_replay::{ClientDataReplay, EntityFields, EntityReplay, field_f32};
use crate::{AnalyzerEvent, AnalyzerState, player::PlayerGlobalId, time::GameTime};
use dem::types::{Delta, EngineMessage, FrameData};
use dod::{Team, UserMessage, Weapon};
use std::time::Duration;

/// Two sightings of a player further apart than this are not one walk: the
/// player was out of the snapshot (a POV demo's enemy leaving view) or the
/// demo paused between them.
const TRAVEL_MAX_GAP: Duration = Duration::from_millis(250);

/// A step longer than this is a teleport, not a walk: a respawn, or a player
/// re-entering the snapshot elsewhere. Full sprint is about 3 units per 11
/// ms and a fall about 66 per 33 ms; the largest steps measured were
/// respawns of thousands (`docs/position_data_in_demos.md`).
const TRAVEL_MAX_STEP: f32 = 100.0;

/// How far one player moved while alive and in the snapshot (#448).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Travel {
    /// Straight-line steps between consecutive sightings, summed, in world
    /// units (one unit is about an inch).
    pub distance: f32,
    /// How long the player was followed, in seconds: the time the steps
    /// cover, so a standing player counts and an unseen one does not. On a
    /// POV demo an enemy is followed only while the recorder could see them.
    pub seconds: f32,
}

/// What `PositionTracker` keeps per entity index to build a `Travel`.
#[derive(Clone, Copy, Debug, Default)]
struct Walk {
    /// Where and when the player was last sighted, while that is still
    /// one walk.
    last: Option<([f32; 3], Duration)>,
    /// Dead players do not walk: a body keeps its entity for a while.
    dead: bool,
    /// Not yet handed to the `Player` in this slot.
    travel: Travel,
}

impl Walk {
    fn sighted(&mut self, origin: [f32; 3], now: Duration) {
        if self.dead {
            self.last = None;
            return;
        }
        if let Some((from, then)) = self.last {
            match now.checked_sub(then) {
                // The same moment twice (a packet and a clientdata message).
                Some(dt) if dt.is_zero() => return,
                Some(dt) if dt <= TRAVEL_MAX_GAP => {
                    let step = distance(from, origin);
                    if step <= TRAVEL_MAX_STEP {
                        self.travel.distance += step;
                        self.travel.seconds += dt.as_secs_f32();
                    }
                }
                _ => {}
            }
        }
        self.last = Some((origin, now));
    }

    fn restart(&mut self, dead: bool) {
        self.dead = dead;
        self.last = None;
    }
}

/// The one thing the analyzer keeps per player entity. Small on purpose: this
/// is updated for every player on nearly every packet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerPose {
    /// Where the player stands, in world units.
    pub origin: [f32; 3],
    /// Some origin field has been seen. A player entity's baseline has none,
    /// so a `false` here means "position unknown", not "at 0,0,0".
    pub has_origin: bool,
}

impl PlayerPose {
    /// The origin, or `None` when the demo has not shown one yet.
    pub fn known_origin(&self) -> Option<[f32; 3]> {
        self.has_origin.then_some(self.origin)
    }
}

/// Working state behind `kill_positions`. Never serialized.
#[derive(Debug, Default)]
pub(crate) struct PositionTracker {
    players: EntityReplay<PlayerPose>,
    recorder: ClientDataReplay<PlayerPose>,
    /// By entity index, 0 unused.
    walks: Vec<Walk>,
}

impl PositionTracker {
    fn new(max_players: u8) -> Self {
        let max_players = max_players.max(1);
        Self {
            players: EntityReplay::new(1..=u16::from(max_players)),
            recorder: ClientDataReplay::default(),
            walks: vec![Walk::default(); usize::from(max_players) + 1],
        }
    }

    /// Notes where every player in the latest snapshot stands.
    fn follow_players(&mut self, now: Duration) {
        let Self { players, walks, .. } = self;
        for (index, pose) in players.entities() {
            if let (Some(origin), Some(walk)) =
                (pose.known_origin(), walks.get_mut(usize::from(*index)))
            {
                walk.sighted(origin, now);
            }
        }
    }
}

/// Hands the distance walked in a client slot to the player there now. Called
/// before the slot can change hands, and at the end.
pub(crate) fn settle_travel(state: &mut AnalyzerState, slot: u8) {
    let Some(walk) = state.positions.walks.get_mut(usize::from(slot) + 1) else {
        return;
    };
    let travel = std::mem::take(&mut walk.travel);
    if travel == Travel::default() {
        return;
    }
    if let Some(player) = state.find_player_by_client_index_mut(slot) {
        player.travel.distance += travel.distance;
        player.travel.seconds += travel.seconds;
    } else if let Some(walk) = state.positions.walks.get_mut(usize::from(slot) + 1) {
        // Nobody to credit yet: keep it for the slot's first player.
        walk.travel = travel;
    }
}

fn settle_all_travel(state: &mut AnalyzerState) {
    for slot in 0..state.positions.walks.len().saturating_sub(1) {
        settle_travel(state, slot as u8);
    }
}

impl EntityFields for PlayerPose {
    fn apply(&mut self, delta: &Delta) {
        // A walk over the keys, not three `get`s: hashing three `String`
        // keys per delta measured nearly twice as slow as comparing the
        // handful a player delta carries. Names keep their NUL terminator
        // (see `entity_replay::field`), and matching only the terminated form
        // lets the length check skip most keys without reading them.
        for (key, value) in delta {
            let axis = match key.as_bytes() {
                b"origin[0]\0" => 0,
                b"origin[1]\0" => 1,
                b"origin[2]\0" => 2,
                _ => continue,
            };
            if let Some(v) = field_f32(value) {
                self.origin[axis] = v;
                self.has_origin = true;
            }
        }
    }
}

/// One kill with where both players stood.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct KillPosition {
    /// When the kill happened.
    pub time: GameTime,
    /// The weapon used.
    pub weapon: Weapon,
    /// `None` when the world or the victim themself did it.
    pub killer: Option<PlayerGlobalId>,
    /// Who died; none when the victim is unknown.
    pub victim: Option<PlayerGlobalId>,
    /// The killer's team.
    pub killer_team: Option<Team>,
    /// The victim's team.
    pub victim_team: Option<Team>,
    /// Whether the killer and victim were on the same team.
    pub teamkill: bool,
    /// World coordinates, `None` when the snapshot did not have the player.
    pub killer_origin: Option<[f32; 3]>,
    /// Where the victim stood, in world units, or none when unknown.
    pub victim_origin: Option<[f32; 3]>,
    /// Straight-line distance between the two players, in world units (one
    /// unit is about an inch). Only for a kill by another player with both
    /// positions known.
    pub distance: Option<f32>,
    /// Whether the kill was a headshot, told from the helmet event once the
    /// demo has ended (#1128). `Unknown` until then, and in an entry cached
    /// before it existed.
    #[serde(default)]
    pub headshot: crate::headshot::Headshot,
    /// Who was capping at the kill, as far as the demo says (#1132).
    /// Defaulted (all unknown) in an entry cached before it existed.
    #[serde(default)]
    pub capture_area: crate::capture_area::KillAreaTags,
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

pub fn use_position_updates(state: &mut AnalyzerState, event: &AnalyzerEvent) {
    match event {
        AnalyzerEvent::Frame(frame) => {
            if let FrameData::NetworkMessage(bt) = &frame.frame_data {
                let sequence = bt.1.sequence_info.incoming_sequence;
                state.positions.players.begin_frame(sequence);
                state.positions.recorder.begin_frame(sequence);
            }
        }
        AnalyzerEvent::EngineMessage(EngineMessage::SvcServerInfo(info)) => {
            // Entities 1..=maxplayers are players; above that, the same
            // indices below 33 are ordinary entities.
            settle_all_travel(state);
            state.positions = PositionTracker::new(info.max_players);
        }
        AnalyzerEvent::EngineMessage(message @ EngineMessage::SvcClientData(_)) => {
            state.positions.recorder.apply(message);
            // The recorder's own entity has no origin; this message has it.
            if !state.replaying
                && let Some(slot) = state.pov_player_index
                && let Some(origin) = state
                    .positions
                    .recorder
                    .current()
                    .and_then(PlayerPose::known_origin)
            {
                let now = state.current_time.viewdemo_offset;
                if let Some(walk) = state.positions.walks.get_mut(usize::from(slot) + 1) {
                    walk.sighted(origin, now);
                }
            }
        }
        AnalyzerEvent::EngineMessage(message) => {
            state.positions.players.apply(message);
            if !state.replaying
                && matches!(
                    message,
                    EngineMessage::SvcPacketEntities(_) | EngineMessage::SvcDeltaPacketEntities(_)
                )
            {
                let now = state.current_time.viewdemo_offset;
                state.positions.follow_players(now);
            }
        }
        AnalyzerEvent::Finalization => settle_all_travel(state),
        AnalyzerEvent::UserMessage(UserMessage::PStatus(p)) if p.status == 0 => {
            // A spawn: the step from the old body to the spawn is no walk.
            if let Some(walk) = state.positions.walks.get_mut(usize::from(p.client_index)) {
                walk.restart(false);
            }
        }
        AnalyzerEvent::UserMessage(UserMessage::DeathMsg(death)) => {
            if death.victim_client_index == 0 {
                return;
            }
            if let Some(walk) = state
                .positions
                .walks
                .get_mut(usize::from(death.victim_client_index))
            {
                walk.restart(true);
            }
            let by_other = death.killer_client_index != 0
                && death.killer_client_index != death.victim_client_index;
            // DeathMsg indices are entity indices: the client slot plus one.
            let recorder = state.pov_player_index.map(|slot| u16::from(slot) + 1);
            let origin = |client_index: u8| {
                let index = u16::from(client_index);
                let pose = if Some(index) == recorder {
                    state.positions.recorder.current()
                } else {
                    state.positions.players.get(index)
                };
                pose.and_then(PlayerPose::known_origin)
            };
            let victim_origin = origin(death.victim_client_index);
            let killer_origin = by_other
                .then(|| origin(death.killer_client_index))
                .flatten();

            let victim = state.find_player_by_wire_index(death.victim_client_index);
            let killer = by_other
                .then(|| state.find_player_by_wire_index(death.killer_client_index))
                .flatten();
            let victim_team = victim.and_then(|p| p.team.clone());
            let killer_team = killer.and_then(|p| p.team.clone());
            let teamkill = by_other && killer_team.is_some() && killer_team == victim_team;

            let kill = KillPosition {
                time: state.current_time.clone(),
                weapon: death.weapon.clone(),
                killer: killer.map(|p| p.id.clone()),
                victim: victim.map(|p| p.id.clone()),
                killer_team,
                victim_team,
                teamkill,
                killer_origin,
                victim_origin,
                distance: killer_origin
                    .zip(victim_origin)
                    .map(|(a, b)| distance(a, b)),
                headshot: Default::default(),
                capture_area: Default::default(),
            };
            state.kill_positions.push(kill);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Player;
    use crate::entity_replay::tests::{changes, delta, full};
    use dod::DeathMsg;

    fn state_with(players: &[(u8, &str, Team)]) -> AnalyzerState {
        let mut state = AnalyzerState::default();
        for (slot, name, team) in players {
            let mut p = Player::new_mock(*slot, name);
            p.team = Some(team.clone());
            state.players.push(p);
        }
        state
    }

    fn at(x: f32, y: f32, z: f32) -> Delta {
        delta(&[("origin[0]", x), ("origin[1]", y), ("origin[2]", z)])
    }

    fn snapshot(state: &mut AnalyzerState, sequence: i32, message: EngineMessage) {
        state.positions.players.begin_frame(sequence);
        state.positions.recorder.begin_frame(sequence);
        use_position_updates(state, &AnalyzerEvent::EngineMessage(&message));
    }

    fn client_data(delta_sequence: Option<i32>, fields: Delta) -> EngineMessage {
        EngineMessage::SvcClientData(dem::types::SvcClientData {
            has_delta_update_mask: delta_sequence.is_some(),
            delta_update_mask: delta_sequence.map(|s| dem::nbit_num!(s & 0xff, 8)),
            client_data: fields,
            weapon_data: None,
        })
    }

    fn death(state: &mut AnalyzerState, killer: u8, victim: u8, weapon: Weapon) {
        use_position_updates(
            state,
            &AnalyzerEvent::UserMessage(UserMessage::DeathMsg(DeathMsg {
                killer_client_index: killer,
                victim_client_index: victim,
                weapon,
            })),
        );
    }

    #[test]
    fn records_both_positions_and_the_distance() {
        // Client slots are 0-based, entity and DeathMsg indices 1-based.
        let mut state = state_with(&[(0, "killer", Team::Allies), (1, "victim", Team::Axis)]);
        snapshot(
            &mut state,
            1,
            full(&[(1, at(0.0, 0.0, 0.0)), (2, at(30.0, 40.0, 0.0))]),
        );
        // Only x moves: y and z carry over from the snapshot before.
        snapshot(
            &mut state,
            2,
            changes(1, &[(2, Some(delta(&[("origin[0]", 300.0)])))]),
        );
        death(&mut state, 1, 2, Weapon::K98);

        let k = &state.kill_positions[0];
        assert_eq!(k.killer_origin, Some([0.0, 0.0, 0.0]));
        assert_eq!(k.victim_origin, Some([300.0, 40.0, 0.0]));
        assert_eq!(k.distance, Some((300.0f32 * 300.0 + 40.0 * 40.0).sqrt()));
        assert_eq!(k.weapon, Weapon::K98);
        assert_eq!(k.killer_team, Some(Team::Allies));
        assert_eq!(k.victim_team, Some(Team::Axis));
        assert!(!k.teamkill);
        assert!(k.killer.as_ref().unwrap().to_string().ends_with("killer"));
        assert!(k.victim.as_ref().unwrap().to_string().ends_with("victim"));
    }

    #[test]
    fn a_suicide_has_a_death_position_and_no_distance() {
        let mut state = state_with(&[(0, "a", Team::Allies)]);
        snapshot(&mut state, 1, full(&[(1, at(5.0, 6.0, 7.0))]));
        death(&mut state, 0, 1, Weapon::Mk2Grenade);
        death(&mut state, 1, 1, Weapon::Mk2Grenade);

        for k in &state.kill_positions {
            assert_eq!(k.killer, None);
            assert_eq!(k.killer_origin, None);
            assert_eq!(k.victim_origin, Some([5.0, 6.0, 7.0]));
            assert_eq!(k.distance, None);
            assert!(!k.teamkill);
        }
        assert_eq!(state.kill_positions.len(), 2);
    }

    #[test]
    fn a_player_out_of_the_snapshot_has_no_position() {
        // A POV demo: the victim left the recording player's view before the
        // kill. Their last position is not reused.
        let mut state = state_with(&[(0, "k", Team::Allies), (1, "v", Team::Axis)]);
        snapshot(
            &mut state,
            1,
            full(&[(1, at(0.0, 0.0, 0.0)), (2, at(9.0, 9.0, 9.0))]),
        );
        snapshot(&mut state, 2, changes(1, &[(2, None)]));
        death(&mut state, 1, 2, Weapon::Garand);

        let k = &state.kill_positions[0];
        assert_eq!(k.killer_origin, Some([0.0, 0.0, 0.0]));
        assert_eq!(k.victim_origin, None);
        assert_eq!(k.distance, None);
    }

    #[test]
    fn the_recording_player_is_placed_from_client_data() {
        // POV demo recorded from slot 1 (entity 2). Its entity is in the
        // snapshot, but the server never sends it an origin.
        let mut state = state_with(&[(0, "k", Team::Allies), (1, "me", Team::Axis)]);
        state.pov_player_index = Some(1);
        snapshot(
            &mut state,
            1,
            full(&[(1, at(0.0, 0.0, 0.0)), (2, delta(&[("angles[1]", 90.0)]))]),
        );
        snapshot(&mut state, 1, client_data(None, at(10.0, 20.0, 30.0)));
        // Only x moves; y and z come from the frame it names.
        snapshot(
            &mut state,
            2,
            client_data(Some(1), delta(&[("origin[0]", 40.0)])),
        );
        death(&mut state, 1, 2, Weapon::Bar);

        let k = &state.kill_positions[0];
        assert_eq!(k.victim_origin, Some([40.0, 20.0, 30.0]));
        assert!(k.distance.is_some());
    }

    #[test]
    fn an_entity_without_an_origin_has_no_position() {
        // Not the recorder, but present with no origin ever sent: unknown,
        // not the world origin.
        let mut state = state_with(&[(0, "k", Team::Allies), (1, "v", Team::Axis)]);
        snapshot(
            &mut state,
            1,
            full(&[(1, at(5.0, 5.0, 5.0)), (2, delta(&[("angles[1]", 90.0)]))]),
        );
        death(&mut state, 1, 2, Weapon::Bar);
        assert_eq!(state.kill_positions[0].victim_origin, None);
        assert_eq!(state.kill_positions[0].distance, None);
    }

    #[test]
    fn flags_a_teamkill() {
        let mut state = state_with(&[(0, "a", Team::Axis), (1, "b", Team::Axis)]);
        snapshot(
            &mut state,
            1,
            full(&[(1, at(0.0, 0.0, 0.0)), (2, at(1.0, 0.0, 0.0))]),
        );
        death(&mut state, 1, 2, Weapon::Mp40);
        assert!(state.kill_positions[0].teamkill);
        assert_eq!(state.kill_positions[0].distance, Some(1.0));
    }

    fn tracked_state(players: &[(u8, &str, Team)]) -> AnalyzerState {
        let mut state = state_with(players);
        state.positions = PositionTracker::new(32);
        state
    }

    fn at_ms(state: &mut AnalyzerState, ms: u64, sequence: i32, entities: &[(u16, [f32; 3])]) {
        state.current_time.viewdemo_offset = Duration::from_millis(ms);
        let moved: Vec<_> = entities
            .iter()
            .map(|(i, o)| (*i, Some(at(o[0], o[1], o[2]))))
            .collect();
        let message = if sequence == 1 {
            full(
                &entities
                    .iter()
                    .map(|(i, o)| (*i, at(o[0], o[1], o[2])))
                    .collect::<Vec<_>>(),
            )
        } else {
            changes(sequence - 1, &moved)
        };
        snapshot(state, sequence, message);
    }

    fn walked(state: &mut AnalyzerState) -> Travel {
        use_position_updates(state, &AnalyzerEvent::Finalization);
        state.players[0].travel
    }

    #[test]
    fn walking_adds_up_the_steps_and_the_time_they_cover() {
        let mut state = tracked_state(&[(0, "a", Team::Allies)]);
        at_ms(&mut state, 1000, 1, &[(1, [0.0, 0.0, 0.0])]);
        at_ms(&mut state, 1010, 2, &[(1, [3.0, 4.0, 0.0])]);
        // Standing still still counts as time followed.
        at_ms(&mut state, 1020, 3, &[(1, [3.0, 4.0, 0.0])]);
        let travel = walked(&mut state);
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
        let travel = walked(&mut state);
        assert_eq!(travel.distance, 10.0);
        assert!((travel.seconds - 0.01).abs() < 1e-6);
    }

    #[test]
    fn a_dead_player_does_not_walk_until_the_spawn() {
        let mut state = tracked_state(&[(0, "a", Team::Allies), (1, "b", Team::Axis)]);
        at_ms(&mut state, 1000, 1, &[(1, [0.0; 3]), (2, [0.0; 3])]);
        at_ms(&mut state, 1010, 2, &[(1, [10.0, 0.0, 0.0]), (2, [0.0; 3])]);
        death(&mut state, 2, 1, Weapon::K98);
        // The body slides (or the entity is re-used) while dead.
        at_ms(&mut state, 1020, 3, &[(1, [30.0, 0.0, 0.0]), (2, [0.0; 3])]);
        at_ms(&mut state, 1030, 4, &[(1, [50.0, 0.0, 0.0]), (2, [0.0; 3])]);
        use_position_updates(
            &mut state,
            &AnalyzerEvent::UserMessage(
                UserMessage::new(b"PStatus", &[1, 0]).unwrap_or_else(|_| panic!("PStatus")),
            ),
        );
        // First sighting after the spawn starts a new walk, no step to it.
        at_ms(&mut state, 1040, 5, &[(1, [60.0, 0.0, 0.0]), (2, [0.0; 3])]);
        at_ms(&mut state, 1050, 6, &[(1, [62.0, 0.0, 0.0]), (2, [0.0; 3])]);
        assert_eq!(walked(&mut state).distance, 12.0);
    }

    #[test]
    fn the_distance_goes_to_the_player_in_the_slot_when_it_changes_hands() {
        let mut state = tracked_state(&[(0, "first", Team::Allies)]);
        at_ms(&mut state, 1000, 1, &[(1, [0.0; 3])]);
        at_ms(&mut state, 1010, 2, &[(1, [6.0, 0.0, 0.0])]);
        settle_travel(&mut state, 0);
        // Someone else takes slot 0.
        state.players[0].connection = crate::Connection::Disconnected;
        state.players.push(Player::new_mock(0, "second"));
        at_ms(&mut state, 1020, 3, &[(1, [8.0, 0.0, 0.0])]);
        use_position_updates(&mut state, &AnalyzerEvent::Finalization);
        assert_eq!(state.players[0].travel.distance, 6.0);
        assert_eq!(state.players[1].travel.distance, 2.0);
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
        assert_eq!(walked(&mut state).distance, 7.0);
    }

    #[test]
    fn a_replayed_stretch_is_not_walked_twice() {
        let mut state = tracked_state(&[(0, "a", Team::Allies)]);
        at_ms(&mut state, 1000, 1, &[(1, [0.0; 3])]);
        state.replaying = true;
        at_ms(&mut state, 1010, 2, &[(1, [9.0, 0.0, 0.0])]);
        assert_eq!(walked(&mut state).distance, 0.0);
    }
}
