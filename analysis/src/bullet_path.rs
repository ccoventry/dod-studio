//! What a map needs to say what a wallshot went through (#621): where the
//! killer's eyes were, how tall the victim stood, the holes on the way, and
//! what of the map had moved or broken by then.
//!
//! The holes alone say "through something solid" (`wallshot`). Whether that
//! was a wall, a corner, a window or a railing is in the map, which this crate
//! doesn't read: `native::maps::crossing` does, from a [`BulletPath`].
//!
//! - **Doors** are brush entities the demo sends with their own place and
//!   turn. Only the ones away from the map's zero are kept: the rest are where
//!   the map has them.
//! - **Broken things.** A shot-out shutter still stands in the map. An HLTV
//!   demo is sent every entity, so one that was sent and isn't any more is
//!   gone, and a breakable it hasn't sent yet had broken before. A player's demo also lacks what is out of view, so there it takes
//!   the server's `TE_BREAKMODEL`, with the middle and size of what broke.

use crate::entity_replay::{EntityFields, EntityReplay, field_f32};
use crate::{AnalyzerEvent, AnalyzerState};
use dem::bit::BitSliceCast;
use dem::types::{Delta, EngineMessage, FrameData, TempEntity};
use std::collections::BTreeMap;

/// Eyes above the origin (`docs/goldsrc_spectator_camera.md`).
const EYES_STANDING: f32 = 22.0;
const EYES_CROUCHED: f32 = 18.0;
const EYES_PRONE: f32 = -6.0;
/// The `gaitsequence`s only a prone player has (`examples/gait_probe.rs`). A
/// player on the way down or behind a deployed gun can have another, and reads
/// as crouched.
const PRONE_GAITS: [u8; 2] = [15, 16];
/// What went missing less than this before a kill, in seconds, still stands:
/// the kill's own bullet may have broken it.
const BROKEN_FOR: f32 = 0.25;
/// How far from its `TE_BREAKMODEL` a thing may leave the snapshot, in
/// seconds. In `dodstudio_benchmark_anzio.dem` it is the same packet.
const BREAK_LAG: f32 = 0.25;
/// The last entity number a demo can hold.
const LAST_ENTITY: u16 = 4095;
/// A model's `type_` in the resource list.
const MODEL: u8 = 2;

/// Where a brush entity away from the map's zero was: an open door, say.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MovedBrush {
    /// Its submodel in the map, the 5 of `*5`.
    pub model: u32,
    /// Its origin, in world units.
    pub origin: [f32; 3],
    /// How far it is turned, in degrees.
    pub yaw: f32,
}

/// A brush entity that was shot out.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GoneBrush {
    /// Its submodel in the map.
    pub model: u32,
    /// The middle and the size of what broke, when only the server's break
    /// message says so: another entity can leave a player's view at the same
    /// moment, and the map tells which one it was.
    pub broke: Option<([f32; 3], [f32; 3])>,
}

/// The way of a wallshot's bullet, for the map to judge.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BulletPath {
    /// The killer's eyes, in world units.
    pub eyes: [f32; 3],
    /// How far the victim's eyes were above their origin: 22 standing, 18
    /// crouched, -6 prone.
    pub victim_eyes: f32,
    /// The holes on the way to the victim, each where the bullet left
    /// something solid.
    pub holes: Vec<[f32; 3]>,
    /// The brush entities away from the map's zero: the doors that had moved,
    /// and any drawn around an origin of its own.
    pub moved: Vec<MovedBrush>,
    /// The ones that were shot out before.
    pub gone: Vec<GoneBrush>,
}

/// How a player holds themself, from the fields their entity carries.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stance {
    /// In the short hull: crouched or prone.
    pub low: bool,
    /// Lying down.
    pub prone: bool,
    /// The recording player's own `view_ofs[2]`; no entity carries it.
    pub view: Option<f32>,
}

impl Stance {
    /// Takes one field of a player's delta, if it is one of these.
    pub(crate) fn apply(&mut self, key: &[u8], value: &[u8]) {
        match key {
            b"usehull\0" => self.low = value.first().is_some_and(|b| *b != 0),
            b"gaitsequence\0" => {
                self.prone = value.first().is_some_and(|g| PRONE_GAITS.contains(g));
            }
            b"view_ofs[2]\0" => self.view = field_f32(value),
            _ => {}
        }
    }

    /// How far their eyes are above their origin.
    pub fn eyes(&self) -> f32 {
        self.view.unwrap_or(match (self.low, self.prone) {
            (false, _) => EYES_STANDING,
            (true, false) => EYES_CROUCHED,
            (true, true) => EYES_PRONE,
        })
    }
}

/// What is kept of every entity that is no player.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Thing {
    model_index: i32,
    origin: [f32; 3],
    yaw: f32,
}

impl EntityFields for Thing {
    fn apply(&mut self, delta: &Delta) {
        for (key, value) in delta {
            let field = match key.as_bytes() {
                b"modelindex\0" => {
                    let bytes = value.iter().take(4).rev();
                    self.model_index = bytes.fold(0, |sum, b| sum << 8 | i32::from(*b));
                    continue;
                }
                b"origin[0]\0" => &mut self.origin[0],
                b"origin[1]\0" => &mut self.origin[1],
                b"origin[2]\0" => &mut self.origin[2],
                b"angles[1]\0" => &mut self.yaw,
                _ => continue,
            };
            *field = field_f32(value).unwrap_or(*field);
        }
    }
}

/// One `TE_BREAKMODEL`, and the brushes that left the snapshot around it.
#[derive(Clone, Debug)]
struct Break {
    at: f32,
    middle: [f32; 3],
    size: [f32; 3],
    models: Vec<u32>,
}

/// Working state behind the paths. Never serialized.
#[derive(Debug)]
pub(crate) struct BrushTracker {
    is_hltv: bool,
    things: EntityReplay<Thing>,
    /// Each model index's submodel, from the demo's own list; 0 for one that
    /// is no brush entity.
    submodels: Vec<u32>,
    /// The brush entities of the latest snapshot: entity and submodel.
    there: Vec<(u16, u32)>,
    /// The submodels any snapshot had, and the frame of the first.
    sent: BTreeMap<u32, usize>,
    /// The brushes that left the snapshot, and since when.
    left: Vec<(f32, u32)>,
    breaks: Vec<Break>,
    now: f32,
    frame: usize,
}

impl Default for BrushTracker {
    fn default() -> Self {
        Self::new(false)
    }
}

impl BrushTracker {
    pub(crate) fn new(is_hltv: bool) -> Self {
        Self {
            is_hltv,
            things: EntityReplay::new(33..=LAST_ENTITY),
            submodels: Vec::new(),
            there: Vec::new(),
            sent: BTreeMap::new(),
            left: Vec::new(),
            breaks: Vec::new(),
            now: 0.0,
            frame: 0,
        }
    }

    fn begin_frame(&mut self, sequence: i32, now: f32, frame: usize) {
        self.frame = frame;
        self.things.begin_frame(sequence);
        // The clock starts again after the loading frames: what happened
        // before that is long ago.
        if now < self.now {
            let long_ago = now - BROKEN_FOR.max(BREAK_LAG);
            for at in self.left.iter_mut().map(|(at, _)| at) {
                *at = at.min(long_ago);
            }
            for broke in &mut self.breaks {
                broke.at = broke.at.min(long_ago);
            }
        }
        self.now = now;
    }

    fn apply(&mut self, message: &EngineMessage) {
        match message {
            EngineMessage::SvcServerInfo(info) => {
                *self = Self::new(self.is_hltv);
                let first = u16::from(info.max_players) + 1;
                self.things.reset(first..=LAST_ENTITY);
            }
            EngineMessage::SvcResourceList(list) => {
                for resource in list.resources.iter().filter(|r| r.type_.to_u8() == MODEL) {
                    let name = resource.name.get_string();
                    let number = name.trim_matches('\0').strip_prefix('*');
                    let Some(model) = number.and_then(|n| n.parse().ok()) else {
                        continue;
                    };
                    let index = resource.index.to_u32() as usize;
                    if self.submodels.len() <= index {
                        self.submodels.resize(index + 1, 0);
                    }
                    self.submodels[index] = model;
                }
            }
            EngineMessage::SvcTempEntity(temp) => {
                if let TempEntity::TeBreakModel(payload) = &temp.entity {
                    self.broke(payload);
                }
            }
            message => {
                if self.things.apply(message) {
                    self.note_snapshot();
                }
            }
        }
    }

    /// The submodel a thing shows, when it is a brush entity.
    fn submodel(&self, thing: &Thing) -> Option<u32> {
        let index = usize::try_from(thing.model_index).ok()?;
        self.submodels.get(index).copied().filter(|m| *m != 0)
    }

    /// Notes which brushes the new snapshot has that the last one lacked, and
    /// the other way round.
    fn note_snapshot(&mut self) {
        let brush = |(entity, thing): &(u16, Thing)| Some((*entity, self.submodel(thing)?));
        let there = || self.things.entities().iter().filter_map(brush);
        if there().eq(self.there.iter().copied()) {
            return;
        }
        let there = there().collect();
        let before = std::mem::replace(&mut self.there, there);
        let is_new = |brush: &&(u16, u32)| before.binary_search(brush).is_err();
        for (_, model) in self.there.iter().filter(is_new) {
            self.sent.entry(*model).or_insert(self.frame);
            // Sent again, it is whole again.
            self.left.retain(|(_, left)| left != model);
            for broke in &mut self.breaks {
                broke.models.retain(|left| left != model);
            }
        }
        for (_, model) in &before {
            if self.there.iter().any(|(_, there)| there == model) {
                continue;
            }
            self.left.push((self.now, *model));
            let near = self.breaks.iter_mut().rev();
            for broke in near.take_while(|b| self.now - b.at <= BREAK_LAG) {
                broke.models.push(*model);
            }
        }
    }

    /// Reads a `TE_BREAKMODEL`: the middle and the size, in eighths of a unit.
    fn broke(&mut self, payload: &[u8]) {
        let Some(payload) = payload.first_chunk::<12>() else {
            return;
        };
        let at = |i: usize| f32::from(i16::from_le_bytes([payload[i], payload[i + 1]])) / 8.0;
        let recent = self.left.iter().rev();
        let recent = recent.take_while(|(at, _)| self.now - at <= BREAK_LAG);
        self.breaks.push(Break {
            at: self.now,
            middle: [at(0), at(2), at(4)],
            size: [at(6), at(8), at(10)],
            models: recent.map(|(_, model)| *model).collect(),
        });
    }

    /// The brushes away from the map's zero, as the latest snapshot has them.
    fn moved(&self) -> Vec<MovedBrush> {
        let brush = |(_, thing): &(u16, Thing)| {
            let model = self.submodel(thing)?;
            let is_moved = thing.origin != [0.0; 3] || thing.yaw != 0.0;
            is_moved.then_some(MovedBrush {
                model,
                origin: thing.origin,
                yaw: thing.yaw,
            })
        };
        self.things.entities().iter().filter_map(brush).collect()
    }

    /// The brushes shot out by now.
    fn gone(&self) -> Vec<GoneBrush> {
        let is_old = |at: f32| self.now - at >= BROKEN_FOR;
        if self.is_hltv {
            let left = self.left.iter().filter(|(at, _)| is_old(*at));
            let gone = left.map(|(_, model)| GoneBrush {
                model: *model,
                broke: None,
            });
            return gone.collect();
        }
        let old = self.breaks.iter().filter(|b| is_old(b.at));
        let gone = old.flat_map(|b| {
            b.models.iter().map(|model| GoneBrush {
                model: *model,
                broke: Some((b.middle, b.size)),
            })
        });
        gone.collect()
    }
}

/// The path of a kill that happens now, without its holes yet.
pub(crate) fn path_now(
    state: &AnalyzerState,
    [x, y, z]: [f32; 3],
    killer: Stance,
    victim: Stance,
) -> BulletPath {
    BulletPath {
        eyes: [x, y, z + killer.eyes()],
        victim_eyes: victim.eyes(),
        holes: Vec::new(),
        moved: state.brushes.moved(),
        gone: state.brushes.gone(),
    }
}

/// Follows the brush entities, and keeps which ones the demo sent once it has
/// ended. Replayed stretches count too: later packets build on them.
pub fn use_brush_updates(state: &mut AnalyzerState, event: &AnalyzerEvent) {
    match event {
        AnalyzerEvent::Frame(frame) => {
            if let FrameData::NetworkMessage(bt) = &frame.frame_data {
                let sequence = bt.1.sequence_info.incoming_sequence;
                let now = state.current_time.real_offset.as_secs_f32();
                state.brushes.begin_frame(sequence, now, state.frame_index);
            }
        }
        AnalyzerEvent::EngineMessage(message) => state.brushes.apply(message),
        AnalyzerEvent::Finalization => {
            let tracker = &state.brushes;
            let sent = tracker
                .is_hltv
                .then(|| tracker.sent.iter().map(|(m, at)| (*m, *at)).collect());
            state.sent_brushes = sent;
        }
        _ => {}
    }
}

#[cfg(test)]
#[path = "bullet_path_tests.rs"]
mod tests;
