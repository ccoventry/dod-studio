//! Where each kill happened: both players' positions and the distance between
//! them (#448, first slice). The same entity replay feeds `travel` (how far
//! each player walked), which is why `PositionTracker` holds both.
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

use crate::bullet_path::{BulletPath, Stance};
use crate::entity_replay::{ClientDataReplay, EntityFields, EntityReplay, field_f32};
use crate::travel::Walks;
use crate::{AnalyzerEvent, AnalyzerState, player::PlayerGlobalId, time::GameTime};
use dem::types::{Delta, EngineMessage, FrameData};
use dod::{Team, UserMessage, Weapon};
use std::time::Duration;

/// The one thing the analyzer keeps per player entity. Small on purpose: this
/// is updated for every player on nearly every packet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerPose {
    /// Where the player stands, in world units.
    pub origin: [f32; 3],
    /// Some origin field has been seen. A player entity's baseline has none,
    /// so a `false` here means "position unknown", not "at 0,0,0".
    pub has_origin: bool,
    /// Standing, crouched or prone.
    pub stance: Stance,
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
    /// How far each player walked (`travel.rs`).
    pub(crate) walks: Walks,
    /// The recorder was announced on Spectators (a `PTeam`), so a later
    /// team is a join, and they stay an observer until the spawn. A team
    /// the demo never showed them leave is not a join: a recording that
    /// starts mid-life is real walking.
    recorder_spectated: bool,
}

impl PositionTracker {
    pub(crate) fn new(max_players: u8) -> Self {
        let max_players = max_players.max(1);
        Self {
            players: EntityReplay::new(1..=u16::from(max_players)),
            recorder: ClientDataReplay::default(),
            walks: Walks::new(max_players),
            recorder_spectated: false,
        }
    }

    /// How the player with this entity number holds themself; `recorder` is
    /// the recording player's own number.
    pub(crate) fn stance(&self, entity: u8, recorder: Option<u16>) -> Stance {
        let index = u16::from(entity);
        let pose = if Some(index) == recorder {
            self.recorder.current()
        } else {
            self.players.get(index)
        };
        pose.map(|p| p.stance).unwrap_or_default()
    }

    /// Notes where every player in the latest snapshot stands.
    fn follow_players(&mut self, now: Duration) {
        let Self { players, walks, .. } = self;
        for (index, pose) in players.entities() {
            if let Some(origin) = pose.known_origin() {
                walks.sighted(*index, origin, now);
            }
        }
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
                field => {
                    self.stance.apply(field, value);
                    continue;
                }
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
    /// The shot behind it, for a kill the recorder of a POV demo made, set
    /// once the demo has ended (#621). Defaulted in an entry cached before
    /// it existed.
    #[serde(default)]
    pub shot: Option<crate::recorder_shot::RecorderShot>,
    /// The way of the killing bullet, when it went through a wall or another
    /// solid object first (#621). `None` when it did not or the demo cannot
    /// show it, and in an entry cached before it existed.
    #[serde(default)]
    pub wallshot: Option<Box<BulletPath>>,
}

/// The kill of `victim` at `time`, or `None` when the demo has no such kill.
/// `kills` is `kill_positions`, in time order.
pub fn kill_at<'a>(
    kills: &'a [KillPosition],
    time: &GameTime,
    victim: &PlayerGlobalId,
) -> Option<&'a KillPosition> {
    let first = kills.partition_point(|k| k.time.frame_index < time.frame_index);
    kills[first..]
        .iter()
        .take_while(|k| k.time.frame_index == time.frame_index)
        .find(|k| k.victim.as_ref() == Some(victim))
}

pub(crate) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

impl AnalyzerState {
    /// Where the player in client slot `slot` stands in the latest snapshot,
    /// or `None` when it does not have them.
    pub(crate) fn player_origin(&self, slot: u8) -> Option<[f32; 3]> {
        let pose = if Some(slot) == self.pov_player_index {
            self.positions.recorder.current()
        } else {
            self.positions.players.get(u16::from(slot) + 1)
        };
        pose.and_then(PlayerPose::known_origin)
    }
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
            crate::travel::settle_all(state);
            state.positions = PositionTracker::new(info.max_players);
        }
        AnalyzerEvent::EngineMessage(message @ EngineMessage::SvcClientData(_)) => {
            let stored = state.positions.recorder.apply(message);
            // The recorder's own entity has no origin; this message has it.
            if stored
                && !state.replaying
                && let Some(slot) = state.pov_player_index
                && let Some(origin) = state
                    .positions
                    .recorder
                    .current()
                    .and_then(PlayerPose::known_origin)
            {
                // A spectator flies, and a player with no team yet has not
                // started: neither walks.
                let playing = state
                    .find_player_by_client_index(slot)
                    .is_some_and(|p| matches!(&p.team, Some(team) if *team != Team::Spectators));
                if playing {
                    let now = state.current_time.viewdemo_offset;
                    state
                        .positions
                        .walks
                        .sighted(u16::from(slot) + 1, origin, now);
                }
            }
        }
        AnalyzerEvent::EngineMessage(message) => {
            let stored = state.positions.players.apply(message);
            if stored && !state.replaying {
                let now = state.current_time.viewdemo_offset;
                state.positions.follow_players(now);
            }
        }
        AnalyzerEvent::Finalization => crate::travel::settle_all(state),
        AnalyzerEvent::UserMessage(UserMessage::PTeam(p))
            if state.pov_player_index.map(|slot| u16::from(slot) + 1)
                == Some(u16::from(p.client_index)) =>
        {
            if p.team == Team::Spectators {
                state.positions.recorder_spectated = true;
            } else if std::mem::take(&mut state.positions.recorder_spectated) {
                // The camera flies until the reinforcement wave spawns them.
                state
                    .positions
                    .walks
                    .restart(u16::from(p.client_index), true);
            }
        }
        AnalyzerEvent::UserMessage(UserMessage::PStatus(p)) if p.status == 0 => {
            // A spawn: the step from the old body to the spawn is no walk.
            state
                .positions
                .walks
                .restart(u16::from(p.client_index), false);
        }
        AnalyzerEvent::UserMessage(UserMessage::DeathMsg(death)) => {
            if death.victim_client_index == 0 {
                return;
            }
            state
                .positions
                .walks
                .restart(u16::from(death.victim_client_index), true);
            let by_other = death.killer_client_index != 0
                && death.killer_client_index != death.victim_client_index;
            // DeathMsg indices are entity indices: the client slot plus one.
            let origin = |client_index: u8| state.player_origin(client_index.checked_sub(1)?);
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
                shot: None,
                wallshot: None,
            };
            state.kill_positions.push(kill);
        }
        _ => {}
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::Player;
    use crate::entity_replay::tests::{changes, delta, full};
    use dod::DeathMsg;

    pub(crate) fn state_with(players: &[(u8, &str, Team)]) -> AnalyzerState {
        let mut state = AnalyzerState::default();
        for (slot, name, team) in players {
            let mut p = Player::new_mock(*slot, name);
            p.team = Some(team.clone());
            state.players.push(p);
        }
        state
    }

    pub(crate) fn at(x: f32, y: f32, z: f32) -> Delta {
        delta(&[("origin[0]", x), ("origin[1]", y), ("origin[2]", z)])
    }

    pub(crate) fn snapshot(state: &mut AnalyzerState, sequence: i32, message: EngineMessage) {
        state.positions.players.begin_frame(sequence);
        state.positions.recorder.begin_frame(sequence);
        use_position_updates(state, &AnalyzerEvent::EngineMessage(&message));
    }

    pub(crate) fn client_data(delta_sequence: Option<i32>, fields: Delta) -> EngineMessage {
        EngineMessage::SvcClientData(dem::types::SvcClientData {
            has_delta_update_mask: delta_sequence.is_some(),
            delta_update_mask: delta_sequence.map(|s| dem::nbit_num!(s & 0xff, 8)),
            client_data: fields,
            weapon_data: None,
        })
    }

    pub(crate) fn death(state: &mut AnalyzerState, killer: u8, victim: u8, weapon: Weapon) {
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
}
