//! Which kills were shot through a wall or another solid object (#621), told
//! from the bullet holes the server sent with the shot.
//!
//! When a bullet goes through something and carries on, the server sends a
//! `TE_GUNSHOTDECAL` for each surface after the first one it hit, with the
//! entity that surface belongs to (0 is the world). A victim hit directly is
//! that first surface. A victim hit through a wall gives two holes in the
//! shot's packet, both on the line from the killer:
//!
//! - one on the victim;
//! - one on the wall's far side, between the killer and that hole.
//!
//! Both are asked for. Holes around a kill are common and mean nothing by
//! themselves: a shot that missed into cover, a shot of the same burst a
//! tenth of a second before, or the bullet leaving the victim and marking the
//! wall behind them.
//!
//! The kill's `DeathMsg` is usually in the shot's own packet, but it is
//! reliable and the holes are not, so it can come some packets later. The
//! packets just before the kill's are looked at too, newest first, each one's
//! holes by themselves; the first with a hole on the victim is taken for the
//! shot's.
//!
//! `Some` is evidence; `None` is only "not shown". A demo that lacks a
//! player's position, or whose recording dropped the holes, cannot say.
//! `docs/highlight_finding.md` has the measurements.

use crate::bullet_path::{BulletPath, path_now};
use crate::{AnalyzerEvent, AnalyzerState};
use dem::types::{EngineMessage, FrameData, TempEntity};
use dod::{DeathMsg, UserMessage, Weapon};
use std::collections::VecDeque;
use std::time::Duration;

/// How far sideways a hole may be from the killer-victim line, in world
/// units: the holes between the two players on 215 kills' frames measured
/// under 10 off it.
const LINE_REACH: f32 = 24.0;
/// How far above or below that line: the line runs from the killer's origin,
/// and their eyes are up to 22 units higher.
const LINE_HEIGHT: f32 = 48.0;
/// How far from the victim's origin, along the ground, a hole on them may be:
/// their box's corner is 23 units out, and a player runs about 11 in the
/// 33 ms between two frames of an HLTV demo, 25 in 75 ms. A hole marked as
/// theirs further off is the bullet reaching the wall behind them.
const BODY_REACH: f32 = 48.0;

/// How old a packet may be for its holes to count as the killing shot's. In
/// 36 POV demos, holes that show a wallshot came 46 to 75 ms before 20 kills
/// and that long after only 3, so most of the 20 look like the kill's own with
/// a late `DeathMsg`. At 76 to 100 ms it is 9 and 5. The automatic guns in them
/// fire no faster than a round in 98 ms, so it is not the burst's last shot.
const PACKET_REACH: Duration = Duration::from_millis(75);
/// The same for an HLTV demo, where 14 kills have them 63 to 75 ms before and
/// 9 after, and for the MG42, which fires a round every 50 ms, and the MG34.
const SHORT_PACKET_REACH: Duration = Duration::from_millis(45);
/// The most packets kept, for a damaged demo whose clock stands still.
const MOST_PACKETS: usize = 32;

/// One `TE_GUNSHOTDECAL`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hole {
    at: [f32; 3],
    /// The entity it is on: 0 is the world, 1 to the server's player limit a
    /// player, above that a door, a breakable or another brush entity.
    entity: u16,
}

/// One packet's holes and when it came.
#[derive(Debug, Default)]
struct Packet {
    at: Duration,
    holes: Vec<Hole>,
}

/// A kill on the current frame, waiting for the frame's holes: a frame can
/// carry them after its `DeathMsg`.
#[derive(Debug)]
struct FrameKill {
    /// Its place in `kill_positions`.
    index: usize,
    victim_entity: u16,
    /// The players and the map's brushes as they were, without the holes.
    path: BulletPath,
}

/// Working state behind `KillPosition::wallshot`. Never serialized.
#[derive(Debug, Default)]
pub(crate) struct WallshotTracker {
    max_players: u16,
    is_hltv: bool,
    /// The packets with holes that are recent enough to count, oldest first.
    /// The last one is the packet being read, holes or not.
    packets: VecDeque<Packet>,
    kills: Vec<FrameKill>,
}

impl WallshotTracker {
    pub(crate) fn new(is_hltv: bool) -> Self {
        Self {
            is_hltv,
            ..Default::default()
        }
    }
}

/// Reads a `TE_GUNSHOTDECAL` payload: three coordinates in eighths of a unit,
/// the entity and the decal's index.
fn hole_from(payload: &[u8]) -> Option<Hole> {
    let word = |at: usize| {
        Some(i16::from_le_bytes([
            *payload.get(at)?,
            *payload.get(at + 1)?,
        ]))
    };
    let coord = |at: usize| Some(f32::from(word(at)?) / 8.0);
    Some(Hole {
        at: [coord(0)?, coord(2)?, coord(4)?],
        entity: u16::try_from(word(6)?).ok()?,
    })
}

fn ground_distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Whether `point` lies between `from` and `to`, near the line joining them.
fn is_between(point: [f32; 3], from: [f32; 3], to: [f32; 3]) -> bool {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let length = dx.hypot(dy);
    if length <= f32::EPSILON {
        return false;
    }
    let (px, py) = (point[0] - from[0], point[1] - from[1]);
    let along = (px * dx + py * dy) / (length * length);
    let sideways = (px * dy - py * dx).abs() / length;
    let height = point[2] - (from[2] + (to[2] - from[2]) * along);
    along > 0.0 && along < 1.0 && sideways <= LINE_REACH && height.abs() <= LINE_HEIGHT
}

/// The holes of one packet that a bullet from `killer` left where it came out
/// of something solid before it reached the victim: none when it went through
/// nothing. `None` when `holes` show no bullet that hit the victim at all.
fn holes_on_the_way(
    holes: &[Hole],
    max_players: u16,
    killer: [f32; 3],
    victim: [f32; 3],
    victim_entity: u16,
) -> Option<Vec<[f32; 3]>> {
    let on_victim: Vec<&Hole> = holes
        .iter()
        .filter(|hole| hole.entity == victim_entity)
        .filter(|hole| ground_distance(hole.at, victim) <= BODY_REACH)
        .collect();
    if on_victim.is_empty() {
        return None;
    }
    let on_the_way = holes.iter().filter(|hole| {
        let on_a_player = (1..=max_players).contains(&hole.entity);
        let is_before = |body: &&Hole| is_between(hole.at, killer, body.at);
        !on_a_player && on_victim.iter().any(is_before)
    });
    Some(on_the_way.map(|hole| hole.at).collect())
}

/// How far back a kill with `weapon` looks for its shot's packet.
fn packet_reach(weapon: &Weapon, is_hltv: bool) -> Duration {
    match weapon {
        Weapon::Mg42 | Weapon::Mg34 => SHORT_PACKET_REACH,
        _ if is_hltv => SHORT_PACKET_REACH,
        _ => PACKET_REACH,
    }
}

/// Judges the finished frame's kills.
fn settle_frame(state: &mut AnalyzerState) {
    let now = state.wallshots.packets.back().map(|packet| packet.at);
    for kill in std::mem::take(&mut state.wallshots.kills) {
        let Some(position) = state.kill_positions.get_mut(kill.index) else {
            continue;
        };
        if !position.weapon.fires_bullets() {
            continue;
        }
        let Some((killer, victim)) = position.killer_origin.zip(position.victim_origin) else {
            continue;
        };
        let tracker = &state.wallshots;
        let reach = packet_reach(&position.weapon, tracker.is_hltv);
        let holes = tracker
            .packets
            .iter()
            .rev()
            .filter(|packet| now.is_some_and(|now| now - packet.at <= reach))
            .find_map(|packet| {
                let holes = &packet.holes;
                let players = tracker.max_players;
                holes_on_the_way(holes, players, killer, victim, kill.victim_entity)
            })
            .unwrap_or_default();
        position.wallshot =
            (!holes.is_empty()).then(|| Box::new(BulletPath { holes, ..kill.path }));
    }
}

/// Starts a packet that came now, and drops the ones that are too old or that
/// a clock stepping back left in the future.
fn start_packet(state: &mut AnalyzerState) {
    let now = state.current_time.real_offset;
    let packets = &mut state.wallshots.packets;
    packets.retain(|packet| {
        !packet.holes.is_empty() && packet.at <= now && now - packet.at <= PACKET_REACH
    });
    if packets.len() >= MOST_PACKETS {
        packets.pop_front();
    }
    packets.push_back(Packet {
        at: now,
        holes: Vec::new(),
    });
}

/// The path of the kill `death` tells of, which `kill_positions` holds at
/// `index`, without its holes.
fn path_of(state: &AnalyzerState, index: usize, death: &DeathMsg) -> BulletPath {
    let Some(killer_at) = state.kill_positions[index].killer_origin else {
        return BulletPath::default();
    };
    // `DeathMsg` counts entities: the client slot plus one.
    let recorder = state.pov_player_index.map(|slot| u16::from(slot) + 1);
    let stance = |entity: u8| state.positions.stance(entity, recorder);
    let killer = stance(death.killer_client_index);
    let victim = stance(death.victim_client_index);
    path_now(state, killer_at, killer, victim)
}

/// Sets `wallshot` on the kills in `kill_positions`. Runs after
/// `use_position_updates`, which pushes them.
pub fn use_wallshot_updates(state: &mut AnalyzerState, event: &AnalyzerEvent) {
    match event {
        AnalyzerEvent::Frame(frame) => {
            settle_frame(state);
            if let FrameData::NetworkMessage(_) = &frame.frame_data {
                start_packet(state);
            }
        }
        AnalyzerEvent::Finalization => settle_frame(state),
        AnalyzerEvent::EngineMessage(EngineMessage::SvcServerInfo(info)) => {
            state.wallshots.max_players = u16::from(info.max_players);
        }
        AnalyzerEvent::EngineMessage(EngineMessage::SvcTempEntity(temp)) => {
            if let TempEntity::TeGunshotDecal(payload) = &temp.entity {
                let packets = &mut state.wallshots.packets;
                if packets.is_empty() {
                    packets.push_back(Packet::default());
                }
                if let Some(packet) = packets.back_mut() {
                    packet.holes.extend(hole_from(payload));
                }
            }
        }
        AnalyzerEvent::UserMessage(UserMessage::DeathMsg(death))
            // `use_position_updates` pushed a kill for this message.
            if death.victim_client_index != 0 =>
        {
            if let Some(index) = state.kill_positions.len().checked_sub(1) {
                let path = path_of(state, index, death);
                state.wallshots.kills.push(FrameKill {
                    index,
                    victim_entity: u16::from(death.victim_client_index),
                    path,
                });
            }
        }
        _ => {}
    }
}

#[cfg(test)]
#[path = "wallshot_tests.rs"]
mod tests;
