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
//! reliable and the holes are not, so it can come one packet later. The packet
//! before the kill's counts too, each packet's holes by themselves.
//!
//! `true` is evidence; `false` is only "not shown". A demo that lacks a
//! player's position, or whose recording dropped the holes, cannot say.
//! `docs/highlight_finding.md` has the measurements.

use crate::{AnalyzerEvent, AnalyzerState};
use dem::types::{EngineMessage, FrameData, TempEntity};
use dod::UserMessage;
use std::time::Duration;

/// How far sideways a hole may be from the killer-victim line, in world
/// units. The killing bullet's holes measured under 10 off it, the only other
/// hole between two players on a kill's frame 130.
const LINE_REACH: f32 = 24.0;
/// How far above or below that line: the line runs from the killer's origin,
/// and their eyes are up to 22 units higher.
const LINE_HEIGHT: f32 = 48.0;
/// How far from the victim's origin, along the ground, a hole on them may be:
/// their box's corner is 23 units out, and a player runs about 11 in the
/// 33 ms between two frames of an HLTV demo. A hole marked as theirs further
/// off is the bullet reaching the wall behind them.
const BODY_REACH: f32 = 48.0;

/// How old the packet before the kill's may be for its holes to count. Most
/// packets are 7 to 37 ms apart in the demos measured, and the fastest gun
/// fires a round every 50 ms or so. A late `DeathMsg` after a longer gap
/// reads as no wallshot.
const PACKET_REACH: Duration = Duration::from_millis(45);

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
}

/// Working state behind `KillPosition::wallshot`. Never serialized.
#[derive(Debug, Default)]
pub(crate) struct WallshotTracker {
    max_players: u16,
    /// The packet being read.
    packet: Packet,
    /// The one before it.
    last_packet: Packet,
    kills: Vec<FrameKill>,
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

/// Whether one packet's `holes` show a bullet from `killer` that went through
/// something solid before it reached the victim.
fn went_through_a_wall(
    holes: &[Hole],
    max_players: u16,
    killer: [f32; 3],
    victim: [f32; 3],
    victim_entity: u16,
) -> bool {
    holes
        .iter()
        .filter(|hole| hole.entity == victim_entity)
        .filter(|hole| ground_distance(hole.at, victim) <= BODY_REACH)
        .any(|on_victim| {
            holes.iter().any(|hole| {
                let on_a_player = (1..=max_players).contains(&hole.entity);
                !on_a_player && is_between(hole.at, killer, on_victim.at)
            })
        })
}

/// Judges the finished frame's kills.
fn settle_frame(state: &mut AnalyzerState) {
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
        let WallshotTracker {
            max_players,
            packet,
            last_packet,
            ..
        } = &state.wallshots;
        let shown_by = |packet: &Packet| {
            let holes = &packet.holes;
            went_through_a_wall(holes, *max_players, killer, victim, kill.victim_entity)
        };
        position.wallshot = shown_by(packet)
            || (packet.at.abs_diff(last_packet.at) <= PACKET_REACH && shown_by(last_packet));
    }
}

/// Starts a packet that came now; the one read so far becomes the last one.
fn start_packet(state: &mut AnalyzerState) {
    let next = Packet {
        at: state.current_time.real_offset,
        holes: Vec::new(),
    };
    let tracker = &mut state.wallshots;
    tracker.last_packet = std::mem::replace(&mut tracker.packet, next);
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
                state.wallshots.packet.holes.extend(hole_from(payload));
            }
        }
        AnalyzerEvent::UserMessage(UserMessage::DeathMsg(death))
            // `use_position_updates` pushed a kill for this message.
            if death.victim_client_index != 0 =>
        {
            if let Some(index) = state.kill_positions.len().checked_sub(1) {
                state.wallshots.kills.push(FrameKill {
                    index,
                    victim_entity: u16::from(death.victim_client_index),
                });
            }
        }
        _ => {}
    }
}

#[cfg(test)]
#[path = "wallshot_tests.rs"]
mod tests;
