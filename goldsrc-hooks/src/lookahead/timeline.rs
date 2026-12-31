//! The per-player state changes a demo holds, read straight out of the
//! `.dem` ahead of playback (issue #1154).
//!
//! One pass over the file, a frame at a time through `dem-patch`'s own
//! frame parser ([`Frames`]), keeping only what the look-ahead uses and
//! dropping each frame as soon as it is read: the memory it needs is about
//! 1 MB of the file and the result, not the file or the whole parsed demo.
//! The result is 111-192 KB for an HLTV demo (35 measured; 155 KB for a
//! 33-minute half) and about 4-6 MB for a POV demo, nearly all of it the
//! recorder's frames (38 measured; capped at 38 MB by
//! `crate::stair_smoothing`).
//!
//! Times are `svc_time`, the server clock every network frame opens with,
//! which is the demo player's world clock (`crate::demo_seek::clock`). The
//! game's own clock is not: `crate::lookahead` maps between the two.
//!
//! A POV demo's frames also carry the recorder's own view, and with it the
//! body his client smoothed stair steps on: [`Timeline::recorder`] keeps each
//! frame's smoothing for `ds_view_hide_screen_shake` (`crate::stair_smoothing`,
//! #1745), on the client clock that view carries.

use std::io::{Read, Seek};

use dem::types::{Aux, Delta, EngineMessage, FrameData, MessageData, NetMessage};

use super::frames::Frames;
use crate::demo_file::{Section, TURNED_BACK_SECONDS};
use crate::plural::counted;
use crate::spectator_eye::crouch::{Snapshot, is_ground_flip};
use crate::stair_smoothing::{RecordedFrames, Sample};

/// The players' entity slots.
const PLAYERS: usize = 32;

/// What the look-ahead knows about the whole demo.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Timeline {
    /// For each player slot (index 0 is entity 1), the `svc_time` of every
    /// snapshot that first shows him in the small hull after a crouch on
    /// the ground, in order.
    pub crouch_downs: Vec<Vec<f32>>,
    /// For each player slot, every change of his body `sequence`:
    /// (`svc_time`, new sequence index), in order. Indices, not labels: the
    /// hook names them from the model it draws him with.
    pub body_changes: Vec<Vec<(f32, u16)>>,
    /// For each player slot, every snapshot that ends a run of small-hull
    /// snapshots sent at pitch 0 while his origin moves across the ground,
    /// which is how the server sends a prone player who is moving (#1892):
    /// (`svc_time`, the body pitch that snapshot sends, 0..360 as decoded),
    /// in order. The end is a snapshot with a real pitch, or one at 0 with
    /// him standing still (lying still at 0 is a level look). The file has
    /// no labels to tell prone from crouched: a crouched player moving with
    /// his pitch exactly level ends a run the same way, so many of these are
    /// a crouched player's, and only the run the hook asks about matters.
    pub pitch_resumes: Vec<Vec<(f32, f32)>>,
    /// The recorder's stair smoothing on every network frame from his first
    /// living one, as his client drew it: a POV demo's; empty for an HLTV
    /// demo.
    pub(crate) recorder: RecordedFrames,
    /// Who made the recording, from its own messages; `None` when the read
    /// never reached its `svc_serverinfo`.
    pub recording: Option<Recording>,
    /// Network frames read.
    pub frames: usize,
    /// The `svc_time` span read, first to last.
    pub span: (f32, f32),
}

/// Who made a recording, as its own messages say. `anim_fix` needs it to
/// tell a POV demo forced to HLTV (`dem_forcehltv 1`), where the engine
/// reports a spectator as for a real HLTV demo, from a spectator's own
/// recording, and to know whose animations the POV demo holds (#1755).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recording {
    /// An HLTV proxy's, or a spectator client's on one: it carries
    /// `svc_hltv` or a director command that moves a camera (the rule
    /// `analysis`'s `is_hltv_message` applies). Every proxy and spectator
    /// recording surveyed has `svc_hltv` (#1755's round 3).
    Spectator,
    /// A player's own: neither. `recorder` is his entity, the
    /// `svc_serverinfo` player slot + 1: the fixture's slot is 2, and its
    /// recorded views hold `view_entity` 3 and `player_num` 2 (the slot)
    /// once playback starts; the LOADING frames hold 0. The first server
    /// info is kept: a slot does not change inside one recording.
    Pov { recorder: i32 },
}

/// The director commands DoD Studio writes into its own copies of POV demos
/// (a batch's console command, and the bookmark of a Launch Preview copy
/// made before #2269): neither moves a camera, so neither makes a recording
/// a spectator's (#351).
const DRC_CMD_MESSAGE: u8 = 0x06;
const DRC_CMD_STUFFTEXT: u8 = 0x0A;

impl Timeline {
    /// The first ground crouch of entity `entity` whose flip comes after
    /// `after` and no later than `until`, both `svc_time`.
    pub fn next_crouch_down(&self, entity: i32, after: f32, until: f32) -> Option<f32> {
        let slot = usize::try_from(entity).ok()?.checked_sub(1)?;
        let times = self.crouch_downs.get(slot)?;
        let i = times.partition_point(|t| *t <= after);
        times.get(i).copied().filter(|t| *t <= until)
    }

    /// Entity `entity`'s body changes after `after` and no later than
    /// `until`, both `svc_time`.
    pub fn body_changes(&self, entity: i32, after: f32, until: f32) -> &[(f32, u16)] {
        let Some(changes) = usize::try_from(entity)
            .ok()
            .and_then(|e| e.checked_sub(1))
            .and_then(|slot| self.body_changes.get(slot))
        else {
            return &[];
        };
        let from = changes.partition_point(|c| c.0 <= after);
        let to = changes.partition_point(|c| c.0 <= until);
        &changes[from..to.max(from)]
    }

    /// The first snapshot after `after` and no later than `until`, both
    /// `svc_time`, that ends one of entity `entity`'s runs of zeroed body
    /// pitch: when, and the pitch it sends.
    pub fn next_pitch_resume(&self, entity: i32, after: f32, until: f32) -> Option<(f32, f32)> {
        let slot = usize::try_from(entity).ok()?.checked_sub(1)?;
        let resumes = self.pitch_resumes.get(slot)?;
        let i = resumes.partition_point(|r| r.0 <= after);
        resumes.get(i).copied().filter(|r| r.0 <= until)
    }

    /// The bytes the timeline holds.
    pub fn bytes(&self) -> usize {
        let downs: usize = self
            .crouch_downs
            .iter()
            .map(|v| v.capacity() * std::mem::size_of::<f32>())
            .sum();
        let bodies: usize = self
            .body_changes
            .iter()
            .map(|v| v.capacity() * std::mem::size_of::<(f32, u16)>())
            .sum();
        let resumes: usize = self
            .pitch_resumes
            .iter()
            .map(|v| v.capacity() * std::mem::size_of::<(f32, f32)>())
            .sum();
        downs + bodies + resumes + self.recorder.bytes()
    }

    /// One line on what it holds, for the hook log and `ds_debug_status`.
    pub fn summary(&self) -> String {
        let crouches: usize = self.crouch_downs.iter().map(Vec::len).sum();
        let bodies: usize = self.body_changes.iter().map(Vec::len).sum();
        let resumes: usize = self.pitch_resumes.iter().map(Vec::len).sum();
        format!(
            "{}, {}, {} and {} over {:.0} s of demo ({}), {} KB",
            counted(crouches, "ground crouch", "ground crouches"),
            counted(bodies, "body change", "body changes"),
            counted(
                resumes,
                "small-hull pitch-0 run end",
                "small-hull pitch-0 run ends"
            ),
            counted(self.recorder.len(), "recorded view", "recorded views"),
            self.span.1 - self.span.0,
            counted(self.frames, "network frame", "network frames"),
            self.bytes() >> 10
        )
    }
}

/// Why a read gave no timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    /// The file isn't a demo.
    NotADemo,
    /// `superseded` said another demo is wanted now.
    Superseded,
}

/// Reads the demo in `file` into a [`Timeline`], a frame at a time
/// ([`Frames`]: about 1 MB of the file held at once). Stops at the first
/// frame it can't read, or where `svc_time` turns back (a map change:
/// viewdemo plays only the first map), keeping what it had, so a demo cut off
/// before its end reads up to the cut. Asks `superseded` every network frame
/// and gives up once it says yes.
pub fn read<R: Read + Seek>(
    mut file: R,
    superseded: &dyn Fn() -> bool,
) -> Result<Timeline, ReadError> {
    let sections = crate::demo_file::sections(&mut file).ok_or(ReadError::NotADemo)?;
    read_frames(&sections, Frames::new(file), superseded)
}

/// [`read`] once it is known where the frames are, through `frames`.
fn read_frames<R: Read + Seek>(
    sections: &[Section],
    mut frames: Frames<R>,
    superseded: &dyn Fn() -> bool,
) -> Result<Timeline, ReadError> {
    let mut reader = Reader::new();
    for section in sections {
        if frames.start(*section).is_err() {
            break;
        }
        match reader.segment(&mut frames, superseded) {
            Segment::Ended => {}
            Segment::Stopped => break,
            Segment::Superseded => return Err(ReadError::Superseded),
        }
    }
    Ok(reader.finish())
}

/// How reading one directory entry's frames ended.
enum Segment {
    /// At its end: on to the next.
    Ended,
    /// At a frame it can't read, or the clock turning back: the timeline is
    /// what has been read.
    Stopped,
    Superseded,
}

/// One player slot as the frames go by.
#[derive(Clone, Copy, Debug, Default)]
struct Slot {
    present: bool,
    z: f32,
    small_hull: bool,
    sequence: u16,
    /// `angles[0]`, the body's pitch.
    pitch: f32,
    /// `origin[0]`, `origin[1]`: where he is across the ground.
    across: [f32; 2],
    /// Where he was across the ground at his last snapshot.
    noted_across: Option<[f32; 2]>,
    /// Whether his last snapshot was in the small hull with a pitch of
    /// exactly 0.
    pitch_zeroed: bool,
    /// The sequence last recorded in the timeline.
    recorded_sequence: Option<u16>,
    /// The two snapshots before the current one, newest last, timed by
    /// `svc_time`.
    older: Option<Snapshot>,
    newest: Option<Snapshot>,
}

struct Reader {
    aux: dem::types::AuxRefCell,
    slots: [Slot; PLAYERS],
    downs: Vec<Vec<f32>>,
    bodies: Vec<Vec<(f32, u16)>>,
    resumes: Vec<Vec<(f32, f32)>>,
    recorder: RecordedFrames,
    /// The first `svc_serverinfo`'s (player slot, maxclients).
    server_slot: Option<(u8, u8)>,
    /// A message only a spectator's recording carries was read.
    spectator_message: bool,
    svc: Option<f32>,
    first: Option<f32>,
    frames: usize,
}

impl Reader {
    fn new() -> Self {
        Self {
            aux: Aux::new2(),
            slots: [Slot::default(); PLAYERS],
            downs: vec![Vec::new(); PLAYERS],
            bodies: vec![Vec::new(); PLAYERS],
            resumes: vec![Vec::new(); PLAYERS],
            recorder: RecordedFrames::default(),
            server_slot: None,
            spectator_message: false,
            svc: None,
            first: None,
            frames: 0,
        }
    }

    /// Reads one directory entry's frames, from where `frames` was put. The
    /// recorder's smoothing starts the entry afresh
    /// (`RecordedFrames::new_segment`).
    fn segment<R: Read + Seek>(
        &mut self,
        frames: &mut Frames<R>,
        superseded: &dyn Fn() -> bool,
    ) -> Segment {
        self.recorder.new_segment();
        loop {
            let Some(frame) = frames.next_frame(&self.aux) else {
                return Segment::Stopped;
            };
            match frame.frame_data {
                FrameData::NextSection => return Segment::Ended,
                FrameData::NetworkMessage(message) => {
                    if superseded() {
                        return Segment::Superseded;
                    }
                    self.recorder
                        .push(&recorded_view(&message.1.info.refparams));
                    if let MessageData::Parsed(messages) = &message.1.messages {
                        self.frames += 1;
                        for m in messages {
                            if let NetMessage::EngineMessage(em) = m
                                && !self.message(em)
                            {
                                return Segment::Stopped;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// One engine message; false once the clock has turned back.
    fn message(&mut self, em: &EngineMessage) -> bool {
        match em {
            EngineMessage::SvcTime(t) => {
                let t = t.time;
                if !t.is_finite() {
                    return true;
                }
                if self.svc.is_some_and(|last| t < last - TURNED_BACK_SECONDS) {
                    return false;
                }
                self.first.get_or_insert(t);
                self.svc = Some(t);
            }
            EngineMessage::SvcPacketEntities(pe) => {
                for slot in &mut self.slots {
                    slot.present = false;
                }
                for es in &pe.entity_states {
                    self.apply(es.entity_index, Some(&es.delta));
                }
                self.snapshot();
            }
            EngineMessage::SvcDeltaPacketEntities(pe) => {
                for es in &pe.entity_states {
                    if es.remove_entity {
                        if let Some(slot) = slot_of(&mut self.slots, es.entity_index) {
                            slot.present = false;
                        }
                    } else {
                        self.apply(es.entity_index, es.delta.as_ref());
                    }
                }
                self.snapshot();
            }
            EngineMessage::SvcServerInfo(info) => {
                self.server_slot
                    .get_or_insert((info.player_index, info.max_players));
            }
            EngineMessage::SvcHltv(_) => self.spectator_message = true,
            EngineMessage::SvcDirector(d)
                if d.command != DRC_CMD_MESSAGE && d.command != DRC_CMD_STUFFTEXT =>
            {
                self.spectator_message = true;
            }
            _ => {}
        }
        true
    }

    fn apply(&mut self, entity: u16, delta: Option<&Delta>) {
        let Some(slot) = slot_of(&mut self.slots, entity) else {
            return;
        };
        slot.present = true;
        let Some(delta) = delta else { return };
        if let Some(z) = field(delta, "origin[2]") {
            slot.z = f32::from_bits(z);
        }
        for (axis, name) in ["origin[0]", "origin[1]"].into_iter().enumerate() {
            if let Some(v) = field(delta, name) {
                slot.across[axis] = f32::from_bits(v);
            }
        }
        if let Some(h) = field(delta, "usehull") {
            slot.small_hull = h == 1;
        }
        if let Some(s) = field(delta, "sequence") {
            slot.sequence = u16::try_from(s).unwrap_or(u16::MAX);
        }
        if let Some(p) = field(delta, "angles[0]") {
            slot.pitch = f32::from_bits(p);
        }
    }

    /// Every present player as of this packet: a flip into the small hull on
    /// the ground is a crouch.
    fn snapshot(&mut self) {
        let Some(time) = self.svc else { return };
        for (k, slot) in self.slots.iter_mut().enumerate() {
            if !slot.present {
                slot.older = None;
                slot.newest = None;
                slot.pitch_zeroed = false;
                slot.noted_across = None;
                continue;
            }
            if slot.recorded_sequence != Some(slot.sequence) {
                slot.recorded_sequence = Some(slot.sequence);
                self.bodies[k].push((time, slot.sequence));
            }
            let snap = Snapshot {
                msg_time: time,
                z: slot.z,
                small_hull: slot.small_hull,
            };
            if let Some(newest) = slot.newest {
                if snap.msg_time <= newest.msg_time {
                    continue;
                }
                if snap.small_hull && !newest.small_hull && is_ground_flip(slot.older, newest, snap)
                {
                    self.downs[k].push(time);
                }
            }
            if let Some(resume) = slot.note_pitch(time) {
                self.resumes[k].push(resume);
            }
            slot.older = slot.newest;
            slot.newest = Some(snap);
        }
    }

    fn finish(self) -> Timeline {
        let mut downs = self.downs;
        for v in &mut downs {
            v.shrink_to_fit();
        }
        let mut bodies = self.bodies;
        for v in &mut bodies {
            v.shrink_to_fit();
        }
        let mut resumes = self.resumes;
        for v in &mut resumes {
            v.shrink_to_fit();
        }
        let mut recorder = self.recorder;
        recorder.finish();
        Timeline {
            crouch_downs: downs,
            body_changes: bodies,
            pitch_resumes: resumes,
            recorder,
            recording: recording(self.server_slot, self.spectator_message),
            frames: self.frames,
            span: (self.first.unwrap_or(0.0), self.svc.unwrap_or(0.0)),
        }
    }
}

/// Who made the recording: a spectator's when a spectator-only message was
/// read, else a POV demo's recorder from `server_slot` (player slot,
/// maxclients). `None` without a server info, or with a slot past
/// maxclients or the player slots: nothing to say whose demo it is.
fn recording(server_slot: Option<(u8, u8)>, spectator_message: bool) -> Option<Recording> {
    let (slot, max_players) = server_slot?;
    if spectator_message {
        return Some(Recording::Spectator);
    }
    (slot < max_players && usize::from(slot) < PLAYERS).then(|| Recording::Pov {
        recorder: i32::from(slot) + 1,
    })
}

/// What the stair smoothing reads off a network frame's recorded view.
fn recorded_view(view: &dem::types::RefParams) -> Sample {
    // The parser's vectors are three long; a short one gives a NaN, which
    // the smoothing and its lookup skip, rather than a panic.
    let axis = |v: &[f32], i: usize| v.get(i).copied().unwrap_or(f32::NAN);
    let body = [0, 1, 2].map(|i| axis(&view.sim_org, i));
    Sample {
        time: view.time,
        body,
        eye: [0, 1, 2].map(|i| axis(&view.view_origin, i)),
        eye_below: axis(&view.view_origin, 2)
            - body[2]
            - axis(&view.view_height, 2)
            - crate::pov_live_bob::NUDGE,
        onground: view.on_ground != 0,
        own_eye: view.health > 0 && view.spectator == 0 && view.intermission == 0,
        smoothing: view.smoothing != 0,
    }
}

impl Slot {
    /// Notes this snapshot's pitch: the end of a run sent at pitch 0 in the
    /// small hull while he moves (`spectator_eye::prone_pitch::sent_as_zero`,
    /// the hook's own rule with the small hull for prone and his origin for
    /// moving, #1892), when it is one: when, and the pitch it sends.
    fn note_pitch(&mut self, time: f32) -> Option<(f32, f32)> {
        let moved = self
            .noted_across
            .is_some_and(|was| crate::spectator_eye::prone_pitch::moved_across(was, self.across));
        self.noted_across = Some(self.across);
        let zeroed =
            crate::spectator_eye::prone_pitch::sent_as_zero(self.small_hull, moved, self.pitch);
        let ended = (self.pitch_zeroed && !zeroed).then_some((time, self.pitch));
        self.pitch_zeroed = zeroed;
        ended
    }
}

fn slot_of(slots: &mut [Slot; PLAYERS], entity: u16) -> Option<&mut Slot> {
    slots.get_mut(usize::from(entity).checked_sub(1)?)
}

fn field(delta: &Delta, name: &str) -> Option<u32> {
    // Delta keys come off the wire with their C string's NUL.
    let v = delta.get(name).or_else(|| {
        delta
            .iter()
            .find(|(k, _)| k.trim_end_matches('\0') == name)
            .map(|(_, v)| v)
    })?;
    let mut b = [0u8; 4];
    for (i, x) in v.iter().take(4).enumerate() {
        b[i] = *x;
    }
    Some(u32::from_le_bytes(b))
}

#[cfg(test)]
#[path = "timeline_tests.rs"]
mod tests;
