//! The per-player state changes a demo holds, read straight out of the
//! `.dem` ahead of playback (issue #1154).
//!
//! One pass over the file, a frame at a time through `dem-patch`'s own
//! frame parser ([`Frames`]), keeping only what the look-ahead uses and
//! dropping each frame as soon as it is read: the memory it needs is about
//! 1 MB of the file and the result, not the file or the whole parsed demo.
//! The result is 111-192 KB for an HLTV demo (35 measured; 155 KB for a
//! 33-minute half) and 2.6-4.0 MB for a POV demo, nearly all of it the
//! recorder's frames (38 measured; capped at 48 MB by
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
use crate::demo_file::TURNED_BACK_SECONDS;
use crate::stair_smoothing::{RecordedFrames, Sample};

/// The players' entity slots.
const PLAYERS: usize = 32;
/// The hull's origin step: the small hull's origin is this much lower.
const HULL_STEP: f32 = 18.0;
/// An origin step within this of 18 units at a flip, against the motion
/// before it, is the hull changing on the ground (`spectator_eye::crouch`
/// uses the same test on the snapshots it sees).
const STEP_TOLERANCE: f32 = 3.5;
/// Two snapshots further apart than this don't say what the motion between
/// them was.
const SNAPSHOT_GAP_SECONDS: f32 = 0.1;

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

/// The director commands DoD Studio writes into its own previews of POV
/// demos (a bookmark, a console command): neither moves a camera, so
/// neither makes a recording a spectator's (#351).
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
        format!(
            "{} ground crouches, {} body changes, {} small-hull pitch-0 run ends and {} recorded views over {:.0} s of demo ({} network frames), {} KB",
            self.crouch_downs.iter().map(Vec::len).sum::<usize>(),
            self.body_changes.iter().map(Vec::len).sum::<usize>(),
            self.pitch_resumes.iter().map(Vec::len).sum::<usize>(),
            self.recorder.len(),
            self.span.1 - self.span.0,
            self.frames,
            self.bytes() >> 10
        )
    }
}

/// Why a read gave no timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    /// The file isn't a demo, or has no directory to find its frames by.
    NotADemo,
    /// `superseded` said another demo is wanted now.
    Superseded,
}

/// Reads the demo in `file` into a [`Timeline`], a frame at a time
/// ([`Frames`]: about 1 MB of the file held at once). Stops at the first
/// frame it can't read, or where `svc_time` turns back (a map change:
/// viewdemo plays only the first map), keeping what it had. Asks
/// `superseded` every network frame and gives up once it says yes.
pub fn read<R: Read + Seek>(
    mut file: R,
    superseded: &dyn Fn() -> bool,
) -> Result<Timeline, ReadError> {
    let directory = crate::demo_file::read_directory(&mut file).ok_or(ReadError::NotADemo)?;
    read_frames(&directory, Frames::new(file), superseded)
}

/// [`read`] once the directory is in, through `frames`.
fn read_frames<R: Read + Seek>(
    directory: &[u8],
    mut frames: Frames<R>,
    superseded: &dyn Fn() -> bool,
) -> Result<Timeline, ReadError> {
    let mut reader = Reader::new();
    for (offset, _) in crate::demo_file::segments(directory) {
        if frames.seek(offset).is_err() {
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

/// One player's state as of a snapshot.
#[derive(Clone, Copy, Debug, Default)]
struct Snap {
    time: f32,
    z: f32,
    small_hull: bool,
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
    /// The two snapshots before the current one, newest last.
    older: Option<Snap>,
    newest: Option<Snap>,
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
            let snap = Snap {
                time,
                z: slot.z,
                small_hull: slot.small_hull,
            };
            if let Some(newest) = slot.newest {
                if snap.time <= newest.time {
                    continue;
                }
                if snap.small_hull && !newest.small_hull && on_ground(slot.older, newest, snap) {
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

/// Whether a flip from `newest` to `snap` came with the hull's 18-unit
/// origin step (on the ground) rather than none (in the air).
fn on_ground(older: Option<Snap>, newest: Snap, snap: Snap) -> bool {
    if snap.time - newest.time > SNAPSHOT_GAP_SECONDS {
        return false;
    }
    let motion = older
        .filter(|o| newest.time - o.time <= SNAPSHOT_GAP_SECONDS)
        .map_or(0.0, |o| newest.z - o.z);
    let expected = if snap.small_hull {
        -HULL_STEP
    } else {
        HULL_STEP
    };
    ((snap.z - newest.z - motion) - expected).abs() <= STEP_TOLERANCE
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
mod tests {
    use super::*;

    fn snap(time: f32, z: f32, small_hull: bool) -> Snap {
        Snap {
            time,
            z,
            small_hull,
        }
    }

    fn fixture() -> std::fs::File {
        std::fs::File::open(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        ))
        .unwrap()
    }

    #[test]
    fn a_flip_with_the_hull_step_is_on_the_ground() {
        let older = Some(snap(1.0, 100.0, false));
        assert!(on_ground(
            older,
            snap(1.033, 100.0, false),
            snap(1.066, 82.0, true)
        ));
    }

    #[test]
    fn a_flip_without_the_step_is_in_the_air() {
        let older = Some(snap(1.0, 100.0, false));
        assert!(!on_ground(
            older,
            snap(1.033, 110.0, false),
            snap(1.066, 119.0, true)
        ));
    }

    #[test]
    fn a_slope_is_taken_out_of_the_step() {
        // Walking down a slope 3 units a snapshot, then crouching.
        let older = Some(snap(1.0, 106.0, false));
        assert!(on_ground(
            older,
            snap(1.033, 103.0, false),
            snap(1.066, 82.0, true)
        ));
    }

    #[test]
    fn a_gap_says_nothing() {
        assert!(!on_ground(
            None,
            snap(1.0, 100.0, false),
            snap(1.3, 82.0, true)
        ));
    }

    #[test]
    fn the_next_crouch_is_looked_up_inside_the_window() {
        let mut t = Timeline {
            crouch_downs: vec![Vec::new(); PLAYERS],
            ..Default::default()
        };
        t.crouch_downs[2] = vec![10.0, 20.0, 30.0];
        assert_eq!(t.next_crouch_down(3, 9.0, 10.5), Some(10.0));
        assert_eq!(t.next_crouch_down(3, 10.0, 10.5), None);
        assert_eq!(t.next_crouch_down(3, 15.0, 25.0), Some(20.0));
        assert_eq!(t.next_crouch_down(4, 9.0, 10.5), None);
        assert_eq!(t.next_crouch_down(0, 9.0, 10.5), None);
        assert_eq!(t.next_crouch_down(99, 9.0, 10.5), None);
    }

    #[test]
    fn the_next_pitch_resume_is_looked_up_inside_the_window() {
        let mut t = Timeline {
            pitch_resumes: vec![Vec::new(); PLAYERS],
            ..Default::default()
        };
        t.pitch_resumes[2] = vec![(10.0, 357.0), (20.0, 2.5)];
        assert_eq!(t.next_pitch_resume(3, 9.0, 12.0), Some((10.0, 357.0)));
        assert_eq!(t.next_pitch_resume(3, 10.0, 12.0), None);
        assert_eq!(t.next_pitch_resume(3, 11.0, 25.0), Some((20.0, 2.5)));
        assert_eq!(t.next_pitch_resume(4, 9.0, 12.0), None);
        assert_eq!(t.next_pitch_resume(0, 9.0, 12.0), None);
    }

    /// One snapshot of a slot: in the small hull or not, at what pitch,
    /// a unit further across the ground than the last.
    fn note(slot: &mut Slot, time: f32, small_hull: bool, pitch: f32) -> Option<(f32, f32)> {
        slot.across[0] += 1.0;
        slot.small_hull = small_hull;
        slot.pitch = pitch;
        slot.note_pitch(time)
    }

    #[test]
    fn a_run_sent_at_pitch_0_ends_when_he_stops_moving() {
        let mut slot = Slot::default();
        assert_eq!(note(&mut slot, 1.0, true, 357.0), None);
        assert_eq!(note(&mut slot, 1.1, true, 0.0), None);
        // Lying still at 0 is a level look: the run ends there, at 0.
        slot.small_hull = true;
        slot.pitch = 0.0;
        assert_eq!(slot.note_pitch(1.2), Some((1.2, 0.0)));
        // Still at 0 is no run of its own.
        assert_eq!(slot.note_pitch(1.3), None);
        assert_eq!(note(&mut slot, 1.4, true, 2.0), None);
    }

    #[test]
    fn a_run_sent_at_pitch_0_in_the_small_hull_ends_with_his_pitch() {
        let mut slot = Slot::default();
        assert_eq!(note(&mut slot, 1.0, true, 357.0), None);
        assert_eq!(note(&mut slot, 1.1, true, 0.0), None);
        assert_eq!(note(&mut slot, 1.2, true, 0.0), None);
        assert_eq!(note(&mut slot, 1.3, true, 2.5), Some((1.3, 2.5)));
        // Standing at a level pitch is no run: nothing to end.
        assert_eq!(note(&mut slot, 1.4, false, 0.0), None);
        assert_eq!(note(&mut slot, 1.5, false, 1.0), None);
        // Leaving the small hull ends one, at the pitch he stands up with.
        assert_eq!(note(&mut slot, 1.6, true, 0.0), None);
        assert_eq!(note(&mut slot, 1.7, false, 0.0), Some((1.7, 0.0)));
    }

    #[test]
    fn the_summary_counts_crouched_and_prone_ends_alike() {
        let mut t = Timeline {
            pitch_resumes: vec![Vec::new(); PLAYERS],
            ..Default::default()
        };
        // One crouched player whose pitch crossed exactly level, one prone
        // player's crawl: the file can't tell them apart.
        t.pitch_resumes[0] = vec![(10.0, 1.5)];
        t.pitch_resumes[1] = vec![(12.0, 357.0)];
        let summary = t.summary();
        assert!(
            summary.contains("2 small-hull pitch-0 run ends"),
            "{summary}"
        );
    }

    #[test]
    fn body_changes_are_looked_up_inside_the_window() {
        let mut t = Timeline {
            body_changes: vec![Vec::new(); PLAYERS],
            ..Default::default()
        };
        t.body_changes[0] = vec![(1.0, 5), (1.05, 6), (1.2, 7)];
        assert_eq!(t.body_changes(1, 0.99, 1.1), &[(1.0, 5), (1.05, 6)]);
        assert_eq!(t.body_changes(1, 1.0, 1.1), &[(1.05, 6)]);
        assert!(t.body_changes(1, 1.2, 9.0).is_empty());
        assert!(t.body_changes(2, 0.0, 9.0).is_empty());
        assert!(t.body_changes(0, 0.0, 9.0).is_empty());
    }

    #[test]
    fn the_fixture_reads_as_its_recorders_own_demo() {
        // A POV recording; its `svc_serverinfo` puts the recorder in slot 2.
        let t = read(fixture(), &|| false).unwrap();
        assert_eq!(t.recording, Some(Recording::Pov { recorder: 3 }));
    }

    #[test]
    fn a_spectator_only_message_makes_it_a_spectators_recording() {
        let director = |command: u8| {
            EngineMessage::SvcDirector(dem::types::SvcDirector {
                length: 1,
                command,
                message: Vec::new(),
            })
        };
        // Studio's own bookmark and console command in a preview don't count.
        let mut reader = Reader::new();
        assert!(reader.message(&director(DRC_CMD_MESSAGE)));
        assert!(reader.message(&director(DRC_CMD_STUFFTEXT)));
        assert!(!reader.spectator_message);
        // A camera command does, and so does `svc_hltv`.
        assert!(reader.message(&director(0x04)));
        assert!(reader.spectator_message);
        let mut reader = Reader::new();
        assert!(reader.message(&EngineMessage::SvcHltv(dem::types::SvcHltv { mode: 1 })));
        assert!(reader.spectator_message);
    }

    #[test]
    fn the_first_server_info_names_the_recorder() {
        let info = |player_index: u8| {
            EngineMessage::SvcServerInfo(dem::types::SvcServerInfo {
                protocol: 48,
                spawn_count: 1,
                map_checksum: 0,
                client_dll_hash: dem::types::ByteString(Vec::new()),
                max_players: 13,
                player_index,
                is_deathmatch: 0,
                game_dir: Vec::new(),
                hostname: Vec::new(),
                map_file_name: Vec::new(),
                map_cycle: Vec::new(),
                unknown: 0,
                legacy_trailer: None,
            })
        };
        let mut reader = Reader::new();
        assert!(reader.message(&info(2)));
        assert!(reader.message(&info(5)));
        assert_eq!(reader.server_slot, Some((2, 13)));
    }

    #[test]
    fn who_made_a_recording_comes_from_its_server_info() {
        assert_eq!(
            recording(Some((2, 13)), false),
            Some(Recording::Pov { recorder: 3 })
        );
        assert_eq!(recording(Some((0, 13)), true), Some(Recording::Spectator));
        // No server info read, or a slot that can't be a player's.
        assert_eq!(recording(None, false), None);
        assert_eq!(recording(None, true), None);
        assert_eq!(recording(Some((13, 13)), false), None);
        assert_eq!(recording(Some((40, 64)), false), None);
    }

    #[test]
    fn a_real_demo_gives_a_timeline() {
        let t = read(fixture(), &|| false).unwrap();
        assert!(t.frames > 1000, "{}", t.summary());
        assert!(t.span.1 - t.span.0 > 200.0, "{}", t.summary());
        for v in &t.crouch_downs {
            assert!(v.windows(2).all(|w| w[0] < w[1]));
        }
        assert!(
            t.body_changes.iter().any(|v| v.len() > 50),
            "{}",
            t.summary()
        );
        for v in &t.body_changes {
            assert!(v.windows(2).all(|w| w[0].0 < w[1].0));
        }
    }

    /// Every network frame's recorded view in the fixture, per directory
    /// entry, in file order: a walk of its own, so a slip in the reader
    /// shows against it.
    fn recorded_views_by_entry() -> Vec<Vec<Sample>> {
        let mut file = fixture();
        let directory = crate::demo_file::read_directory(&mut file).unwrap();
        let mut frames = Frames::new(file);
        let aux = Aux::new2();
        let mut entries = Vec::new();
        for (offset, _) in crate::demo_file::segments(&directory) {
            frames.seek(offset).unwrap();
            let mut views = Vec::new();
            while let Some(frame) = frames.next_frame(&aux) {
                match frame.frame_data {
                    FrameData::NextSection => break,
                    FrameData::NetworkMessage(message) => {
                        views.push(recorded_view(&message.1.info.refparams));
                    }
                    _ => {}
                }
            }
            entries.push(views);
        }
        entries
    }

    /// The fixture as the reader keeps it: its timeline and the recorded
    /// frames as (time, body, offset drawn), in file order.
    fn kept_frames() -> (Timeline, Vec<(f32, [f32; 3], f32)>) {
        let t = read(fixture(), &|| false).unwrap();
        let kept = t.recorder.drawn().collect();
        (t, kept)
    }

    #[test]
    fn the_reader_keeps_every_recorded_view_in_file_order() {
        let (t, kept) = kept_frames();
        let entries = recorded_views_by_entry();
        // Every network frame from the recorder's first living one, the ones
        // with no parsed messages too, in file order.
        let views: Vec<&Sample> = entries
            .iter()
            .flatten()
            .skip_while(|v| !v.own_eye)
            .collect();
        assert_eq!(kept.len(), views.len(), "{}", t.summary());
        for ((time, body, _), view) in kept.iter().zip(&views) {
            assert_eq!((*time, *body), (view.time, view.body));
        }
        assert!(t.recorder.bytes() > 0);
    }

    #[test]
    fn the_readers_first_living_view_draws_its_own_recorded_eye() {
        let (_, kept) = kept_frames();
        let entries = recorded_views_by_entry();
        // Each entry's first living view is drawn at its own recorded eye
        // (the fixture's LOADING entry has none, so only the playback one's
        // is checked here; `a_second_entry_starts_from_its_own_recorded_eye`
        // checks one after another).
        let (mut index, mut started, mut entry_starts) = (0, false, 0);
        for entry in &entries {
            let mut first = true;
            for view in entry {
                started |= view.own_eye;
                if !started {
                    continue;
                }
                if first && view.own_eye {
                    let own = crate::stair_smoothing::read(view).oldz - view.body[2];
                    assert_eq!(kept[index].2, own, "entry {entry_starts} at {}", view.time);
                    first = false;
                    entry_starts += 1;
                }
                index += 1;
            }
        }
        assert_eq!(entry_starts, 1);
    }

    #[test]
    fn a_stair_frame_of_the_fixture_is_found_and_blended() {
        let (t, kept) = kept_frames();
        // Looked up at its own time and body, a frame inside a stair glide
        // gives its own offset; half way from the frame before, the blend.
        let (i, (time, body, stair)) = kept
            .iter()
            .enumerate()
            .skip(1)
            .find(|(i, (_, body, stair))| *stair < -1.0 && (body[2] - kept[i - 1].1[2]).abs() > 1.0)
            .expect("a stair step in the fixture");
        let found = t.recorder.at(*time, *body).expect("its own frame");
        assert!((found - stair).abs() < 1e-4, "{found} {stair}");
        let (_, before, before_stair) = kept[i - 1];
        let half = [0, 1, 2].map(|k| (before[k] + body[k]) / 2.0);
        let blended = t.recorder.at(*time, half).expect("half way");
        let want = (before_stair + stair) / 2.0;
        assert!((blended - want).abs() < 1e-3, "{blended} {want}");
    }

    #[test]
    fn a_second_entry_starts_from_its_own_recorded_eye() {
        // The fixture's playback entry read twice over, as two entries: the
        // second's first living view must be read off its own recorded eye,
        // not carried on from where the first ended (#1764).
        let mut file = fixture();
        let directory = crate::demo_file::read_directory(&mut file).unwrap();
        let entries: Vec<u64> = crate::demo_file::segments(&directory)
            .map(|(offset, _)| offset)
            .collect();
        let mut frames = Frames::new(file);
        let mut reader = Reader::new();
        // The LOADING entry first: it holds what the parser needs for the
        // rest (and no living view).
        for offset in [entries[0], entries[1], entries[1]] {
            frames.seek(offset).unwrap();
            // The clock starting over would end the read: a new map.
            reader.svc = None;
            // The last entry ends where the file does: `Stopped`.
            assert!(!matches!(
                reader.segment(&mut frames, &|| false),
                Segment::Superseded
            ));
        }
        let views = recorded_views_by_entry().swap_remove(1);
        let first_living = views.iter().position(|v| v.own_eye).unwrap();
        let kept: Vec<f32> = reader.recorder.drawn().map(|(_, _, s)| s).collect();
        // The first pass from its first living view, the second all of it.
        assert_eq!(kept.len(), 2 * views.len() - first_living);
        let view = &views[first_living];
        let own = crate::stair_smoothing::read(view).oldz - view.body[2];
        assert_eq!(kept[views.len()], own);
        // Carried on, it would draw something else: the case is a real one.
        let mut carried = RecordedFrames::default();
        for v in views[first_living..].iter().chain(&views[..=first_living]) {
            carried.push(v);
        }
        let carried = carried.drawn().last().unwrap().2;
        assert!((carried - own).abs() > 1.0, "{carried} {own}");
    }

    #[test]
    fn a_small_window_reads_the_same_timeline() {
        // The fixture is 10 MB: a 160 KB window refills it ~130 times, with
        // frames split across every refill.
        let whole = read(fixture(), &|| false).unwrap();
        let mut file = fixture();
        let directory = crate::demo_file::read_directory(&mut file).unwrap();
        let frames = Frames::with_window(file, 160 << 10, 80 << 10);
        let small = read_frames(&directory, frames, &|| false).unwrap();
        assert_eq!(small, whole);
    }

    #[test]
    fn a_read_stops_once_superseded() {
        let asked = std::cell::Cell::new(0);
        let superseded = || {
            asked.set(asked.get() + 1);
            asked.get() > 100
        };
        assert_eq!(read(fixture(), &superseded), Err(ReadError::Superseded));
        assert_eq!(asked.get(), 101);
    }

    #[test]
    fn a_file_that_isnt_a_demo_says_so() {
        let not_a_demo = std::io::Cursor::new(vec![0u8; 4096]);
        assert_eq!(read(not_a_demo, &|| false), Err(ReadError::NotADemo));
    }

    /// The fixture with its frames from `cut` on replaced by `tail`, and its
    /// directory kept (moved to the new end), so the read gets past the
    /// directory and into the damaged frames.
    fn with_frames_cut(cut: usize, tail: &[u8]) -> Vec<u8> {
        const DIRECTORY_AT: usize = 540;
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        ))
        .unwrap();
        let directory =
            u32::from_le_bytes(bytes[DIRECTORY_AT..DIRECTORY_AT + 4].try_into().unwrap()) as usize;
        let mut out = bytes[..cut.min(directory)].to_vec();
        out.extend_from_slice(tail);
        let moved = out.len() as u32;
        out.extend_from_slice(&bytes[directory..]);
        out[DIRECTORY_AT..DIRECTORY_AT + 4].copy_from_slice(&moved.to_le_bytes());
        out
    }

    /// xorshift64*, so a failing case reproduces.
    fn rng(seed: u64) -> impl FnMut() -> u64 {
        let mut x = seed;
        move || {
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            x.wrapping_mul(0x2545_f491_4f6c_dd1d)
        }
    }

    /// A damaged or cut-off demo must end the read, never panic: the hook's
    /// release build aborts on a panic, and this runs inside hl.exe.
    #[test]
    fn a_truncated_or_damaged_demo_ends_the_read_without_panicking() {
        let mut next = rng(0x1154);
        let len = std::fs::metadata(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        ))
        .unwrap()
        .len() as usize;
        // Small counts so CI stays quick; 240 cases of the same kinds (seed
        // 0x1154_7777) passed when this was written.
        // Cut off at points through the file, the directory kept.
        for k in 1..=4 {
            let file = with_frames_cut(544 + len * k / 5, &[]);
            let _ = read(std::io::Cursor::new(file), &|| false);
        }
        // Garbage in place of the frames from a point on.
        for _ in 0..4 {
            let cut = 544 + (next() as usize % len);
            let garbage: Vec<u8> = (0..64 << 10).map(|_| next() as u8).collect();
            let file = with_frames_cut(cut, &garbage);
            let _ = read(std::io::Cursor::new(file), &|| false);
        }
        // A few bytes flipped in the frames, the rest as recorded.
        for _ in 0..6 {
            let mut file = with_frames_cut(usize::MAX, &[]);
            let frames_end = file.len() - 4 - 92 * 2;
            for _ in 0..8 {
                let at = 544 + next() as usize % (frames_end - 544);
                file[at] ^= (next() as u8) | 1;
            }
            let _ = read(std::io::Cursor::new(file), &|| false);
        }
        // An HLDEMO header over nothing but garbage.
        let mut garbage: Vec<u8> = (0..1 << 20).map(|_| next() as u8).collect();
        garbage[..8].copy_from_slice(b"HLDEMO\0\0");
        let _ = read(std::io::Cursor::new(garbage), &|| false);
    }

    /// The survey demo, when it's there: `DOD_LOOKAHEAD_DEMO` or the PRE
    /// install's `wsod25_grp2_h1_hltv.dem`.
    #[test]
    #[ignore]
    fn the_survey_hltv_demo_gives_its_crouches() {
        let path = std::env::var("DOD_LOOKAHEAD_DEMO").unwrap_or_else(|_| {
            r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life - PRE-Anniversary for Movies\dod\wsod25_grp2_h1_hltv.dem".to_string()
        });
        let file = std::fs::File::open(&path).expect("no survey demo: set DOD_LOOKAHEAD_DEMO");
        let start = std::time::Instant::now();
        let t = read(file, &|| false).unwrap();
        eprintln!("{} in {:?}", t.summary(), start.elapsed());
        assert!(t.crouch_downs.iter().map(Vec::len).sum::<usize>() > 100);
        // dicE element's crawl ending at `svc_time` 500.42 ends in a snapshot
        // sending his real body pitch, 2.57: looking 7.7 degrees up (#1892).
        let resume = t
            .next_pitch_resume(3, 500.0, 502.0)
            .unwrap_or_else(|| panic!("no resume: {}", t.summary()));
        assert!((resume.0 - 500.42).abs() < 0.01, "{resume:?}");
        assert!((resume.1 - 2.57).abs() < 0.01, "{resume:?}");
        assert_eq!(t.recorder.len(), 0, "{}", t.summary());
        assert_eq!(t.recording, Some(Recording::Spectator));
    }

    /// Who made each demo of a pool, as this reader says (#1755's review,
    /// step 15): every demo with a directory must get an answer. Prints one
    /// `kind<TAB>file` line per demo, to set against the analyzer's
    /// `is_hltv_demo` over the same pool (`analysis/examples/weapon_anim_probe`).
    #[test]
    #[ignore = "reads every demo of a local pool: DOD_ANALYSIS_DEMOS or the PRE install's dod folder"]
    fn every_demo_of_the_pool_says_who_made_it() {
        let folder = std::env::var("DOD_ANALYSIS_DEMOS").unwrap_or_else(|_| {
            r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life - PRE-Anniversary for Movies\dod".to_string()
        });
        let mut demos: Vec<_> = std::fs::read_dir(&folder)
            .expect("no demo pool: set DOD_ANALYSIS_DEMOS")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("dem"))
            })
            .collect();
        demos.sort();
        assert!(!demos.is_empty(), "no demos in {folder}");
        let (mut spectator, mut pov, mut no_directory, mut unknown) = (0, 0, 0, Vec::new());
        for path in &demos {
            let kind = match std::fs::File::open(path).map(|file| read(file, &|| false)) {
                Ok(Ok(t)) => match t.recording {
                    Some(Recording::Spectator) => {
                        spectator += 1;
                        "spectator".to_string()
                    }
                    Some(Recording::Pov { recorder }) => {
                        pov += 1;
                        format!("pov {recorder}")
                    }
                    None => {
                        unknown.push(path.display().to_string());
                        "unknown".to_string()
                    }
                },
                Ok(Err(_)) | Err(_) => {
                    no_directory += 1;
                    "no directory".to_string()
                }
            };
            eprintln!("{kind}\t{}", path.display());
        }
        eprintln!(
            "{} demos: {spectator} spectator, {pov} POV, {no_directory} without a directory, {} not known",
            demos.len(),
            unknown.len()
        );
        assert!(unknown.is_empty(), "no answer for {unknown:?}");
    }

    /// A recorded view as the parser gives it: the recorder alive and on
    /// the ground, his eye 7 under where it stands.
    fn ref_params(spectator: i32, health: i32) -> dem::types::RefParams {
        dem::types::RefParams {
            view_origin: vec![1.0, 2.0, 100.0 + 22.0 - 7.0 + crate::pov_live_bob::NUDGE],
            view_angles: vec![0.0; 3],
            forward: vec![1.0, 0.0, 0.0],
            right: vec![0.0, -1.0, 0.0],
            up: vec![0.0, 0.0, 1.0],
            frame_time: 0.01,
            time: 12.5,
            intermission: 0,
            paused: 0,
            spectator,
            on_ground: 1,
            water_level: 0,
            sim_vel: vec![0.0; 3],
            sim_org: vec![1.0, 2.0, 100.0],
            view_height: vec![0.0, 0.0, 22.0],
            ideal_pitch: 0.0,
            cl_viewangles: vec![0.0; 3],
            health,
            crosshair_angle: vec![0.0; 3],
            view_size: 120.0,
            punch_angle: vec![0.0; 3],
            max_clients: 32,
            view_entity: 1,
            player_num: 0,
            max_entities: 900,
            demo_playback: 0,
            hardware: 1,
            smoothing: 0,
            ptr_cmd: 0,
            ptr_move_vars: 0,
            view_port: vec![0; 4],
            next_view: 0,
            only_client_draw: 0,
        }
    }

    #[test]
    fn the_recorders_view_is_read_for_the_stair_smoothing() {
        let view = recorded_view(&ref_params(0, 100));
        assert_eq!(view.time, 12.5);
        assert_eq!(view.body, [1.0, 2.0, 100.0]);
        assert!((view.eye_below + 7.0).abs() < 1e-4, "{view:?}");
        assert!(view.onground && view.own_eye && !view.smoothing);
        assert!(!recorded_view(&ref_params(0, -20)).own_eye);
        assert!(!recorded_view(&ref_params(1, 100)).own_eye);
        let mut intermission = ref_params(0, 100);
        intermission.intermission = 1;
        assert!(!recorded_view(&intermission).own_eye);
        let mut in_the_air = ref_params(0, 100);
        in_the_air.on_ground = 0;
        assert!(!recorded_view(&in_the_air).onground);
        let mut smoothing = ref_params(0, 100);
        smoothing.smoothing = 1;
        assert!(recorded_view(&smoothing).smoothing);
        // A short vector gives a NaN, not a panic.
        let mut short = ref_params(0, 100);
        short.sim_org.truncate(1);
        assert!(recorded_view(&short).body[2].is_nan());
    }
}
