//! How well do the wallshot rules do on real demos (#621)?
//!
//! For every gun kill with both players' positions it asks four things and
//! counts how they agree:
//!
//! - **rule**: `KillPosition::wallshot`, the analyzer's rule: in the shot's
//!   packet, a hole on a wall between the players and one on the victim.
//! - **old**: the 2026-11 rule, any hole between the two within 0.15 s.
//! - **sight**: what the map puts between the killer's eyes and the victim's
//!   body: nothing, an object or the world. Needs the map's `.bsp`.
//! - **bullet path**: the same for the one line the bullet took, eyes to the
//!   hole on the victim. For a `rule` kill this is the independent proof: the
//!   map must be solid somewhere on it.
//!
//! ```text
//! cargo run --release -p native --example wallshot_check --
//!     [--maps DIR]... [--clips FILE] [--explain] [--look] [--all] [--csv FILE]
//!     <demo, folder or @list.txt>...
//! ```
//!
//! `--maps` folders hold `<map>.bsp`; `dod/maps`, `dod_downloads/maps` and
//! `dod_addon/maps` beside the demo's own folder are searched too. `--clips`
//! scores known answers: lines of `demo name,seconds,yes|no|?`, the seconds on
//! the demo player's clock: the nearest kill is scored. `from-to` is a clip of
//! several kills, and counts as a yes when the rule marks any of them. In a POV
//! demo only the recorder's kills are looked at. `--csv` writes every kill
//! where any rule fired, with `--all` every placed gun kill; `--explain` prints the holes around each known clip
//! and `--look` draws the solid its bullet went through.
//!
//! The tables at the end split kills by how much of the victim the map lets
//! the killer see over the half second before (`Seen`). The server checks a
//! bullet against where the victim stood a moment earlier, so a victim who has
//! just run behind a corner reads as hidden without any wallshot.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]

mod crossing;
mod look;
mod sight;

use analysis::Analysis;
use analysis::entity_replay::{ClientDataReplay, EntityFields, EntityReplay, field_f32};
use crossing::{CrossMap, Crossed, Kind, Live, Placed};
use dem::bit::BitSliceCast;
use dem::types::{Delta, EngineMessage, FrameData, MessageData, NetMessage, TempEntity};
use dod::Weapon;
use native::maps::bsp::Bsp;
use native::maps::bsp_entities::parse_entities;
use sight::{Sight, SightMap};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

/// The 2026-11 rule's window either side of the kill.
const OLD_WINDOW_SECS: f32 = 0.15;
const LINE_REACH: f32 = 24.0;
const LINE_HEIGHT: f32 = 48.0;
const BODY_REACH: f32 = 48.0;
/// Eyes above the origin (`docs/goldsrc_spectator_camera.md`).
const EYES_STANDING: f32 = 22.0;
const EYES_CROUCHED: f32 = 18.0;
const EYES_PRONE: f32 = -6.0;
/// The `gaitsequence`s only a prone player has (`gait_probe.rs`). A player on
/// the way down or behind a deployed gun can have another, and reads as
/// crouched.
const PRONE_GAITS: [u8; 2] = [15, 16];
/// Heights on a victim to look for, standing and low, and how far to either
/// side: the old check looked at three points on the middle line, so a
/// shoulder past a corner read as hidden.
const BODY_STANDING: [f32; 3] = [28.0, 6.0, -20.0];
const BODY_CROUCHED: [f32; 3] = [22.0, 5.0, -12.0];
const BODY_PRONE: [f32; 3] = [-2.0, -8.0, -14.0];
const BODY_SIDES: [f32; 3] = [0.0, -12.0, 12.0];
/// How near a listed clip's time a kill must be.
const CLIP_REACH_SECS: f32 = 1.5;
/// How long before a kill the players' places are looked at too.
const BEFORE_SECS: [f32; 5] = [0.0, 0.1, 0.2, 0.3, 0.5];
/// Up to this long before the kill, the packet before it counts.
const PACKET_REACH_MS: f32 = 75.0;
/// The rule before 2026-12-25 looked at the kill's packet and the one before
/// it, when that was at most this much older.
const PACKET_REACH_BEFORE_MS: f32 = 45.0;
/// The same in an HLTV demo and for the fastest guns, as the rule has it.
const PACKET_REACH_SHORT_MS: f32 = 45.0;
/// The gap from which a solid is a wall and not a corner. The kills judged in
/// game on 2026-12-24 were corners up to 13 units from an edge.
const WALL_GAP: u32 = 16;
/// The same for a door: it is 48 wide or so, and its middle is still a door.
const DOOR_GAP: u32 = 6;
/// From this many of the 9 body points on, the victim is in plain view.
const IN_VIEW: usize = 6;
/// A brush that broke less than this before a kill still counts: the kill's own
/// bullet may have gone through it.
const BROKEN_FOR: f32 = 0.25;
/// `MAX_PACKET_ENTITIES`.
const FULL_SNAPSHOT: usize = 256;
/// How far from a kill `--explain` lists holes.
const EXPLAIN_MS: f32 = 200.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pose {
    origin: [f32; 3],
    seen: bool,
    low: bool,
    prone: bool,
    view_ofs: Option<f32>,
}

impl EntityFields for Pose {
    fn apply(&mut self, delta: &Delta) {
        for (key, value) in delta {
            match key.trim_end_matches('\0') {
                "origin[0]" => {
                    self.origin[0] = field_f32(value).unwrap_or(self.origin[0]);
                    self.seen = true;
                }
                "origin[1]" => self.origin[1] = field_f32(value).unwrap_or(self.origin[1]),
                "origin[2]" => self.origin[2] = field_f32(value).unwrap_or(self.origin[2]),
                "gaitsequence" => {
                    self.prone = value.first().is_some_and(|g| PRONE_GAITS.contains(g));
                }
                "usehull" => self.low = value.first().is_some_and(|b| *b != 0),
                "view_ofs[2]" => self.view_ofs = field_f32(value),
                _ => {}
            }
        }
    }
}

impl Pose {
    fn eyes(&self) -> [f32; 3] {
        let up = self.view_ofs.unwrap_or(match (self.low, self.prone) {
            (false, _) => EYES_STANDING,
            (true, false) => EYES_CROUCHED,
            (true, true) => EYES_PRONE,
        });
        [self.origin[0], self.origin[1], self.origin[2] + up]
    }

    /// Heights on the body to look for. The recording player's own state has
    /// no `usehull`, but it has the eyes.
    fn body(&self) -> [f32; 3] {
        let eyes = self.eyes()[2] - self.origin[2];
        match () {
            () if eyes < 0.0 => BODY_PRONE,
            () if self.low || eyes <= EYES_CROUCHED => BODY_CROUCHED,
            () => BODY_STANDING,
        }
    }
}

/// A brush entity as the demo sends it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Thing {
    model: i32,
    origin: [f32; 3],
    yaw: f32,
    mode: i32,
    amt: i32,
}

fn field_i32(value: &[u8]) -> i32 {
    match value {
        [] => 0,
        [a] => i32::from(*a),
        [a, b] | [a, b, _] => i32::from(i16::from_le_bytes([*a, *b])),
        [a, b, c, d, ..] => i32::from_le_bytes([*a, *b, *c, *d]),
    }
}

impl EntityFields for Thing {
    fn apply(&mut self, delta: &Delta) {
        for (key, value) in delta {
            match key.trim_end_matches('\0') {
                "modelindex" => self.model = field_i32(value),
                "origin[0]" => self.origin[0] = field_f32(value).unwrap_or(self.origin[0]),
                "origin[1]" => self.origin[1] = field_f32(value).unwrap_or(self.origin[1]),
                "origin[2]" => self.origin[2] = field_f32(value).unwrap_or(self.origin[2]),
                "angles[1]" => self.yaw = field_f32(value).unwrap_or(self.yaw),
                "rendermode" => self.mode = field_i32(value),
                "renderamt" => self.amt = field_i32(value),
                _ => {}
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Hole {
    frame: usize,
    secs: f32,
    at: [f32; 3],
    entity: u16,
}

struct Death {
    /// The packet before the kill's: its frame and time.
    last_packet: Option<(usize, f32)>,
    frame: usize,
    secs: f32,
    killer_entity: u16,
    victim_entity: u16,
    killer: Option<Pose>,
    victim: Option<Pose>,
    /// The brush entities the demo had then.
    live: Live,
    /// Killer and victim at each of `BEFORE_SECS`.
    before: Vec<(Pose, Pose)>,
}

struct Raw {
    max_players: u16,
    recorder: u16,
    holes: Vec<Hole>,
    deaths: Vec<Death>,
    /// Each brush entity's submodel in the map, by its number in the demo.
    submodels: HashMap<u16, u32>,
    /// The most entities a snapshot had; at `FULL_SNAPSHOT` it leaves some out.
    most_entities: usize,
    /// The brush entities missing at the end, and how many things broke.
    gone: Vec<u32>,
    broken: usize,
}

/// Walks the demo for what the analyzer does not keep: every hole, and both
/// players' stance at each death.
fn read_raw(bytes: &[u8], hltv: bool) -> Option<Raw> {
    let demo = dem::open_demo_from_bytes(bytes).ok()?;
    let mut raw = Raw {
        max_players: 32,
        recorder: 0,
        holes: Vec::new(),
        deaths: Vec::new(),
        submodels: HashMap::new(),
        most_entities: 0,
        gone: Vec::new(),
        broken: 0,
    };
    let mut things: EntityReplay<Thing> = EntityReplay::new(33..=4095);
    // Model index to the map's submodel, from the demo's own list.
    let mut submodels: HashMap<i32, u32> = HashMap::new();
    // The brush entities the last snapshot had, since when each earlier one is
    // missing, and what broke: when, its middle and its size.
    let mut there: HashSet<u32> = HashSet::new();
    let mut gone: HashMap<u32, f32> = HashMap::new();
    let mut broken: Vec<(f32, [f32; 3], [f32; 3])> = Vec::new();
    let mut players: EntityReplay<Pose> = EntityReplay::default();
    let mut recorder: ClientDataReplay<Pose> = ClientDataReplay::default();
    let mut past: VecDeque<(f32, Vec<(u16, Pose)>)> = VecDeque::new();
    let frames = demo.directory.entries.iter().flat_map(|e| &e.frames);
    let (mut packet, mut last_packet) = (None, None);
    for (index, frame) in frames.enumerate() {
        let FrameData::NetworkMessage(bt) = &frame.frame_data else {
            continue;
        };
        last_packet = packet.replace((index, frame.time)).or(last_packet);
        let sequence = bt.1.sequence_info.incoming_sequence;
        players.begin_frame(sequence);
        things.begin_frame(sequence);
        recorder.begin_frame(sequence);
        let MessageData::Parsed(messages) = &bt.1.messages else {
            continue;
        };
        for message in messages {
            match message {
                NetMessage::EngineMessage(engine) => {
                    match &**engine {
                        EngineMessage::SvcServerInfo(info) => {
                            raw.max_players = u16::from(info.max_players);
                            raw.recorder = u16::from(info.player_index) + 1;
                            players.reset(1..=raw.max_players);
                            things.reset(raw.max_players + 1..=4095);
                            (there, gone, broken) = Default::default();
                        }
                        EngineMessage::SvcResourceList(list) => {
                            for r in list.resources.iter().filter(|r| r.type_.to_u8() == 2) {
                                let name = r.name.get_string();
                                let name = name.trim_matches('\0');
                                let number = name.strip_prefix('*').and_then(|n| n.parse().ok());
                                if let Some(number) = number {
                                    submodels.insert(r.index.to_u32() as i32, number);
                                }
                            }
                        }
                        EngineMessage::SvcTempEntity(temp) => {
                            if let TempEntity::TeGunshotDecal(p) = &temp.entity {
                                let word = |i: usize| i16::from_le_bytes([p[i], p[i + 1]]);
                                raw.holes.push(Hole {
                                    frame: index,
                                    secs: frame.time,
                                    at: [0, 2, 4].map(|i| f32::from(word(i)) / 8.0),
                                    entity: word(6) as u16,
                                });
                            }
                            if let TempEntity::TeBreakModel(p) = &temp.entity
                                && p.len() >= 12
                            {
                                let word = |i: usize| i16::from_le_bytes([p[i], p[i + 1]]);
                                let at =
                                    |words: [usize; 3]| words.map(|i| f32::from(word(i)) / 8.0);
                                broken.push((frame.time, at([0, 2, 4]), at([6, 8, 10])));
                            }
                        }
                        _ => {}
                    }
                    players.apply(engine);
                    if things.apply(engine) {
                        let entities = things.entities().len() + players.entities().len();
                        raw.most_entities = raw.most_entities.max(entities);
                        let all = things.entities().iter();
                        let now: HashSet<u32> = all
                            .filter_map(|(_, t)| submodels.get(&t.model).copied())
                            .collect();
                        gone.retain(|model, _| !now.contains(model));
                        if entities >= FULL_SNAPSHOT {
                            // What no longer fits is left out, not gone.
                            there.extend(now);
                        } else {
                            for model in there.difference(&now) {
                                gone.entry(*model).or_insert(frame.time);
                            }
                            there = now;
                        }
                    }
                    recorder.apply(engine);
                }
                NetMessage::UserMessage(user) => {
                    if user.name.starts_with(b"DeathMsg")
                        && let [killer, victim, ..] = user.data[..]
                    {
                        let pose = |entity: u8| {
                            let entity = u16::from(entity);
                            let pose = if entity == raw.recorder {
                                recorder.current().or(players.get(entity))
                            } else {
                                players.get(entity)
                            };
                            pose.copied().filter(|p| p.seen)
                        };
                        let at = |entity: u8, secs: f32| {
                            let then = past.iter().rev().find(|(t, _)| *t <= secs)?;
                            let mut all = then.1.iter();
                            Some(all.find(|(e, _)| *e == u16::from(entity))?.1)
                        };
                        let before = BEFORE_SECS.iter().filter_map(|ago| {
                            let secs = frame.time - ago;
                            Some((at(killer, secs)?, at(victim, secs)?))
                        });
                        let numbers = things.entities().iter();
                        raw.submodels.extend(
                            numbers.filter_map(|(e, t)| Some((*e, *submodels.get(&t.model)?))),
                        );
                        let placed = things.entities().iter().filter_map(|(_, t)| {
                            let placed = Placed {
                                origin: t.origin,
                                yaw: t.yaw,
                                mode: t.mode,
                                amt: t.amt,
                            };
                            Some((*submodels.get(&t.model)?, placed))
                        });
                        raw.deaths.push(Death {
                            live: Live {
                                placed: placed.collect(),
                                gone: gone
                                    .iter()
                                    .filter(|(_, since)| hltv && frame.time - **since >= BROKEN_FOR)
                                    .map(|(model, _)| *model)
                                    .collect(),
                                broken: broken
                                    .iter()
                                    .filter(|(at, ..)| frame.time - at >= BROKEN_FOR)
                                    .map(|(_, middle, size)| (*middle, *size))
                                    .collect(),
                            },
                            last_packet,
                            before: before.collect(),
                            frame: index,
                            secs: frame.time,
                            killer_entity: u16::from(killer),
                            victim_entity: u16::from(victim),
                            killer: pose(killer),
                            victim: pose(victim),
                        });
                    }
                }
            }
        }
        let recorder_pose = recorder.current().filter(|p| p.seen);
        let poses = (1..=raw.max_players).filter_map(|e| {
            let own = recorder_pose.filter(|_| e == raw.recorder);
            let pose = own.or(players.get(e)).filter(|p| p.seen)?;
            Some((e, *pose))
        });
        past.push_back((frame.time, poses.collect()));
        while past.front().is_some_and(|(t, _)| *t < frame.time - 1.0) {
            past.pop_front();
        }
    }
    raw.gone = gone.into_keys().collect();
    raw.gone.sort_unstable();
    raw.broken = broken.len();
    Some(raw)
}

fn place(at: [f32; 3]) -> String {
    at.map(|x| x.round().to_string()).join(" ")
}

fn ground(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// How far along `from`→`to` a point is (0 to 1) and how far off the line.
fn along(point: [f32; 3], from: [f32; 3], to: [f32; 3]) -> (f32, f32) {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let length = dx.hypot(dy).max(0.001);
    let (px, py) = (point[0] - from[0], point[1] - from[1]);
    (
        (px * dx + py * dy) / (length * length),
        (px * dy - py * dx).abs() / length,
    )
}

/// The rule's two holes, among `holes`: the wall's and the victim's.
fn both_holes(holes: &[Hole], raw: &Raw, death: &Death, reach: f32) -> Option<(Hole, Hole)> {
    let (killer, victim) = (death.killer?.origin, death.victim?.origin);
    holes
        .iter()
        .filter(|h| h.entity == death.victim_entity && ground(h.at, victim) <= reach)
        .find_map(|v| {
            let wall = holes.iter().find(|h| {
                let (part, off) = along(h.at, killer, v.at);
                !(1..=raw.max_players).contains(&h.entity)
                    && part > 0.0
                    && part < 1.0
                    && off <= LINE_REACH
            })?;
            Some((*wall, *v))
        })
}

/// The holes the rule goes by: those on the wall, in the newest packet that has
/// one on the victim, and the victim's.
fn shot_holes(near: &[Hole], raw: &Raw, death: &Death, reach_ms: f32) -> Option<Vec<Hole>> {
    let victim = death.victim?.origin;
    let killer = death.killer?.origin;
    let of_victim =
        |h: &&Hole| h.entity == death.victim_entity && ground(h.at, victim) <= BODY_REACH;
    let last = near
        .iter()
        .filter(|h| h.frame <= death.frame && (death.secs - h.secs) * 1000.0 <= reach_ms + 0.5)
        .rfind(of_victim)?;
    let packet: Vec<&Hole> = near.iter().filter(|h| h.frame == last.frame).collect();
    let on_wall = |h: &&&Hole| {
        !(1..=raw.max_players).contains(&h.entity)
            && packet.iter().copied().filter(of_victim).any(|v| {
                let (part, off) = along(h.at, killer, v.at);
                let line = killer[2] + (v.at[2] - killer[2]) * part;
                part > 0.0
                    && part < 1.0
                    && off <= LINE_REACH
                    && (h.at[2] - line).abs() <= LINE_HEIGHT
            })
    };
    let mut wall: Vec<Hole> = packet.iter().filter(on_wall).map(|h| **h).collect();
    wall.dedup_by(|a, b| a.at == b.at);
    (!wall.is_empty()).then_some(wall)
}

/// What the map makes of a rule kill, by the most solid thing its bullet went
/// through.
#[derive(Clone, Debug)]
struct Verdict {
    /// "wall", "corner", "in view" when the victim is, "see-through", or
    /// "nothing there" when the map has no solid at any of the holes.
    class: &'static str,
    /// The gap of the most solid thing; 99 past the widest step.
    gap: u32,
    /// Body points of 9 with nothing but glass or railings before them.
    shown: usize,
    /// One line for each hole.
    lines: Vec<String>,
    /// The hole of the most solid thing.
    hole: Option<[f32; 3]>,
}

fn verdict(
    map: &CrossMap,
    holes: &[Hole],
    raw: &Raw,
    death: &Death,
    live: &Live,
) -> Option<Verdict> {
    let (killer, victim) = (death.killer?, death.victim?);
    let eyes = killer.eyes();
    // Whether it is a wall, the gap and the hole.
    let mut best: Option<(bool, u32, [f32; 3])> = None;
    let mut any = false;
    let mut lines = Vec::new();
    for hole in holes {
        let to = ground(hole.at, victim.origin);
        let on = match raw.submodels.get(&hole.entity) {
            Some(model) => format!("on *{model}"),
            None => format!("on {}", hole.entity),
        };
        let Some(Crossed {
            crossing,
            gap,
            label,
        }) = map.crossed(live, eyes, hole.at)
        else {
            lines.push(format!("{on} {to:.0}u before: nothing there"));
            continue;
        };
        any = true;
        let wide = gap.unwrap_or(99);
        if matches!(crossing.kind, Kind::Solid | Kind::Unseen) {
            let least = match label.starts_with("func_door") {
                true => DOOR_GAP,
                false => WALL_GAP,
            };
            let found = (wide >= least, wide, hole.at);
            if best.is_none_or(|b| (b.0, b.1) < (found.0, found.1)) {
                best = Some(found);
            }
        }
        lines.push(format!(
            "{on} {to:.0}u before: {:?} thick {:.0} gap {wide} {label}",
            crossing.kind,
            crossing.to - crossing.from,
        ));
    }
    let shown = body_points(eyes, &victim)
        .filter(|p| !map.hidden(live, eyes, *p))
        .count();
    Some(Verdict {
        class: match best {
            Some(_) if shown >= IN_VIEW => "in view",
            Some((true, ..)) => "wall",
            Some(_) => "corner",
            None if any => "see-through",
            None => "nothing there",
        },
        gap: best.map_or(0, |b| b.1),
        shown,
        lines,
        hole: best.map(|b| b.2),
    })
}

/// Every hole near the kill, one line each: when, on what, how far along the
/// killer-victim line and off it, and how far from the victim.
fn explain(raw: &Raw, death: &Death, killer: &Pose, victim: &Pose) {
    let mut frame = None;
    for hole in &raw.holes {
        let ms = ((hole.secs - death.secs) * 1000.0).round();
        if ms.abs() > EXPLAIN_MS {
            continue;
        }
        let (part, off) = along(hole.at, killer.origin, victim.origin);
        let line = killer.origin[2] + (victim.origin[2] - killer.origin[2]) * part;
        let on = match hole.entity {
            0 => "world".to_string(),
            e if e == death.victim_entity => "VICTIM".to_string(),
            e if e == death.killer_entity => "killer".to_string(),
            e if e <= raw.max_players => format!("player {e}"),
            e => format!("brush {e}"),
        };
        let same = if frame == Some(hole.frame) { " " } else { "|" };
        frame = Some(hole.frame);
        println!(
            "  {same}{ms:>5} ms {on:<10} at {:>5.0} of the way, off {off:>4.0}, up {:>4.0}, {:>4.0} from the victim",
            part * 100.0,
            hole.at[2] - line,
            ground(hole.at, victim.origin),
        );
    }
}

/// How much of the victim the map lets the killer see around the shot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Seen {
    /// Nothing at any time in the last half second.
    Never,
    /// Nothing at the shot or 0.1 s before it, something earlier.
    Earlier,
    /// 1 to 5 of the 9 points at the shot or 0.1 s before it.
    Partly,
    /// 6 or more.
    Open,
}

fn seen_around(map: &SightMap, death: &Death) -> (Seen, Vec<usize>) {
    let points = |(killer, victim): &(Pose, Pose)| sight_of_body(map, killer, victim).1;
    let seen: Vec<usize> = death.before.iter().map(points).collect();
    let at_shot = seen.iter().take(2).max().copied().unwrap_or(0);
    let said = match (at_shot, seen.iter().any(|n| *n > 0)) {
        (0, false) => Seen::Never,
        (0, true) => Seen::Earlier,
        (1..=5, _) => Seen::Partly,
        _ => Seen::Open,
    };
    (said, seen)
}

/// Why the rule says no: what the shot's packet and the one before it lack.
/// `near` is every hole within 0.15 s.
fn why_not(near: &[Hole], raw: &Raw, death: &Death) -> &'static str {
    let (Some(killer), Some(victim)) = (death.killer, death.victim) else {
        return "no position";
    };
    let is_wall = |h: &Hole| !(1..=raw.max_players).contains(&h.entity);
    let between = |h: &&Hole| {
        let (part, off) = along(h.at, killer.origin, victim.origin);
        is_wall(h) && part > 0.0 && part < 1.0 && off <= LINE_REACH
    };
    let packet: Vec<Hole> = near
        .iter()
        .filter(|h| {
            let ms = (h.secs - death.secs) * 1000.0;
            h.frame == death.frame || (-PACKET_REACH_MS..0.0).contains(&ms)
        })
        .copied()
        .collect();
    let on_victim = |h: &&Hole| h.entity == death.victim_entity;
    let wall = packet.iter().any(|h| between(&h));
    match (wall, packet.iter().any(|h| on_victim(&h))) {
        (true, true) => "wall and a victim hole, not paired",
        (true, false) => "wall only",
        (false, true) => "victim only",
        _ if !packet.is_empty() => "only holes elsewhere",
        _ if near.iter().any(|h| between(&h)) => "none, but a wall hole within 0.15 s",
        _ if !near.is_empty() => "none, others within 0.15 s",
        _ => "no holes within 0.15 s",
    }
}

/// Nine points on a victim, as seen from `eyes`.
fn body_points(eyes: [f32; 3], victim: &Pose) -> impl Iterator<Item = [f32; 3]> {
    let origin = victim.origin;
    let (dx, dy) = (victim.origin[0] - eyes[0], victim.origin[1] - eyes[1]);
    let length = dx.hypot(dy).max(0.001);
    let heights = victim.body();
    heights.into_iter().flat_map(move |up| {
        BODY_SIDES.into_iter().map(move |side| {
            [
                origin[0] - dy / length * side,
                origin[1] + dx / length * side,
                origin[2] + up,
            ]
        })
    })
}

fn sight_of_body(map: &SightMap, killer: &Pose, victim: &Pose) -> (Sight, usize) {
    let eyes = killer.eyes();
    let mut best = Sight::World;
    let mut seen = 0;
    for point in body_points(eyes, victim) {
        let sight = map.sight(eyes, point);
        seen += usize::from(sight == Sight::Clear);
        best = best.min(sight);
    }
    (best, seen)
}

fn find_map(name: &str, demo: &Path, folders: &[PathBuf]) -> Option<SightMap> {
    let file = format!("{name}.bsp");
    let mut places: Vec<PathBuf> = folders.iter().map(|f| f.join(&file)).collect();
    for base in demo.ancestors().skip(1).take(3) {
        places.push(base.join("maps").join(&file));
        for game in ["dod", "dod_downloads", "dod_addon"] {
            places.push(base.join(game).join("maps").join(&file));
        }
    }
    let place = places.into_iter().find(|p| p.is_file())?;
    let bytes = std::fs::read(&place).ok()?;
    eprintln!("map {}, {} bytes", place.display(), bytes.len());
    let entities = parse_entities(&bytes).unwrap_or_default();
    Some(SightMap::new(Bsp::parse(&bytes).ok()?, &entities))
}

#[derive(Default)]
struct Totals {
    demos: usize,
    gun_kills: usize,
    no_position: usize,
    rule: usize,
    old: usize,
    old_only: usize,
    /// Kills with the rule's holes on another frame, by how many ms after the
    /// kill (negative: before it). Up to 45 ms before, in the packet before, the rule counts them.
    other_frame: BTreeMap<i64, usize>,
    /// The same within 100 ms, by gun.
    other_frame_by_gun: BTreeMap<String, BTreeMap<i64, usize>>,
    /// Kills the longer look-back marks and the last rule did not (true), and
    /// the other way round, by `Seen`.
    changed: BTreeMap<(bool, Seen), usize>,
    /// Holes between the two players on the kill's frame, by how far off the
    /// line, in steps of 10 units.
    off_line: BTreeMap<u32, usize>,
    /// The player limit each demo's server info gives.
    max_players: BTreeMap<u16, usize>,
    /// (rule, sight) to kills, where the map was found.
    against_sight: BTreeMap<(bool, String), usize>,
    /// What the map has on the bullet's own path, for the rule's kills.
    path: BTreeMap<String, usize>,
    /// Kills by whether the rule fired and how many of 9 body points show.
    shown: BTreeMap<(bool, usize), usize>,
    /// Each rule, tried rules included, to its kills by `Seen`.
    by_seen: BTreeMap<&'static str, BTreeMap<Seen, usize>>,
    /// Why the rule says no, by whose kill it is and `Seen`.
    why: BTreeMap<(Seen, &'static str, &'static str), usize>,
    /// How far off the bullet's line a clear view is, the rule's kills.
    edges: BTreeMap<(Seen, Option<u32>), usize>,
    /// Brush entities on the bullet's line, the rule's kills.
    objects: BTreeMap<String, usize>,
    /// The rule's kills by what the map makes of them, the gap and how much of
    /// the victim shows.
    classes: BTreeMap<(&'static str, u32, &'static str), usize>,
    /// Known clips by answer, class and gap.
    known_classes: BTreeMap<(String, &'static str, u32), usize>,
    /// Rule kills with a brush entity on the line to the victim that the demo
    /// did not send then: a broken crate still stands in the map.
    unsent: usize,
    /// Rule kills the map check reads differently once what is broken is left
    /// out.
    shot_out: usize,
    /// Rule kills whose holes this tool did not find again.
    lost: usize,
    /// (known answer, rule) to clips.
    clips: BTreeMap<(String, &'static str), usize>,
}

struct Clip {
    demo: String,
    from: f32,
    to: f32,
    answer: String,
}

impl Clip {
    /// A demo's file name can carry the map after the listed name.
    fn is_in(&self, stem: &str) -> bool {
        stem.strip_prefix(&self.demo)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with("_dod_"))
    }

    fn holds(&self, at: f32) -> bool {
        let reach = if self.from == self.to {
            CLIP_REACH_SECS
        } else {
            0.05
        };
        at >= self.from - reach && at <= self.to + reach
    }
}

fn read_clips(path: &str) -> Vec<Clip> {
    let text = std::fs::read_to_string(path).expect("the clips file");
    let line = |line: &str| {
        let mut cells = line.split(',').map(str::trim);
        let demo = cells.next()?;
        let secs = cells.next()?;
        let (from, to) = secs.split_once('-').unwrap_or((secs, secs));
        Some(Clip {
            demo: demo.trim_end_matches(".dem").to_lowercase(),
            from: from.trim().parse().ok()?,
            to: to.trim().parse().ok()?,
            answer: cells.next()?.to_lowercase(),
        })
    };
    text.lines().filter_map(line).collect()
}

struct Run {
    totals: [Totals; 2],
    maps: HashMap<String, Option<SightMap>>,
    map_folders: Vec<PathBuf>,
    clips: Vec<Clip>,
    explain: bool,
    look: bool,
    all: bool,
    csv: String,
}

impl Run {
    fn demo(&mut self, path: &Path) {
        let Ok(bytes) = std::fs::read(path) else {
            return eprintln!("{}: can't be read", path.display());
        };
        let Ok(analysis) = Analysis::try_from_bytes(&bytes) else {
            return eprintln!("{}: does not parse", path.display());
        };
        let hltv = analysis.demo_info.demo_type == "HLTV";
        let Some(raw) = read_raw(&bytes, hltv) else {
            return eprintln!("{}: does not parse", path.display());
        };
        println!(
            "brushes {}: {} things broke, missing at the end {:?}, most entities {}",
            path.file_stem().unwrap().to_string_lossy(),
            raw.broken,
            raw.gone,
            raw.most_entities,
        );
        let map_name = analysis.demo_info.map_name.clone();
        if !self.maps.contains_key(&map_name) {
            let map = find_map(&map_name, path, &self.map_folders);
            if map.is_none() {
                eprintln!("{map_name}.bsp not found: no sight checks on it");
            }
            self.maps.insert(map_name.clone(), map);
        }
        let map = self.maps[&map_name].as_ref();
        let cross_map = map.map(|m| CrossMap::new(&m.bsp, &m.entities));
        let totals = &mut self.totals[usize::from(hltv)];
        totals.demos += 1;
        *totals.max_players.entry(raw.max_players).or_default() += 1;
        let stem = path.file_stem().unwrap().to_string_lossy().to_lowercase();
        let name = |id: &Option<analysis::PlayerGlobalId>| {
            let players = &analysis.state.players;
            let player = players.iter().find(|p| Some(&p.id) == id.as_ref());
            player.map_or("?".to_string(), |p| p.name.replace(',', " "))
        };
        // Each clip's own kills, by place in `kill_positions`.
        let by_recorder = |kill: &analysis::KillPosition| {
            raw.deaths.iter().any(|d| {
                (d.secs - kill.time.real_offset.as_secs_f32()).abs() < 0.001
                    && d.killer_entity == raw.recorder
                    && d.victim.map(|v| v.origin) == kill.victim_origin
            })
        };
        let mut known: HashMap<usize, &str> = HashMap::new();
        for clip in self.clips.iter().filter(|c| c.is_in(&stem)) {
            let at = |i: &usize| {
                let kill = &analysis.state.kill_positions[*i];
                kill.time.viewdemo_offset.as_secs_f32()
            };
            let mut kills: Vec<usize> = (0..analysis.state.kill_positions.len())
                .filter(|i| clip.holds(at(i)))
                .filter(|i| hltv || by_recorder(&analysis.state.kill_positions[*i]))
                .collect();
            if clip.from == clip.to {
                kills.sort_by(|a, b| {
                    let off = |i| (at(i) - clip.from).abs();
                    off(a).total_cmp(&off(b))
                });
                kills.truncate(1);
            }
            known.extend(kills.iter().map(|i| (*i, clip.answer.as_str())));
            let marks = kills
                .iter()
                .map(|i| analysis.state.kill_positions[*i].wallshot);
            let said = match marks.reduce(|a, b| a || b) {
                Some(true) => "yes",
                Some(false) => "no",
                None => "no kill there",
            };
            *totals.clips.entry((clip.answer.clone(), said)).or_default() += 1;
            println!(
                "clip {stem} {}-{}: known {}, rule {said}, kills at {:?}",
                clip.from,
                clip.to,
                clip.answer,
                kills.iter().map(at).collect::<Vec<_>>(),
            );
        }
        for (index, kill) in analysis.state.kill_positions.iter().enumerate() {
            if kill.killer.is_none() || !kill.weapon.fires_bullets() {
                continue;
            }
            totals.gun_kills += 1;
            // The raw walk's frames are counted alike; two deaths on one frame
            // are told apart by where the victim stood.
            let Some(death) = raw.deaths.iter().find(|d| {
                (d.secs - kill.time.real_offset.as_secs_f32()).abs() < 0.001
                    && d.killer_entity != 0
                    && d.killer_entity != d.victim_entity
                    && d.victim.map(|v| v.origin) == kill.victim_origin
            }) else {
                totals.no_position += 1;
                continue;
            };
            let (Some(killer), Some(victim)) = (death.killer, death.victim) else {
                totals.no_position += 1;
                continue;
            };
            let near: Vec<Hole> = raw
                .holes
                .iter()
                .filter(|h| (h.secs - death.secs).abs() <= OLD_WINDOW_SECS)
                .copied()
                .collect();
            let old = near.iter().any(|h| {
                let (part, off) = along(h.at, killer.origin, victim.origin);
                h.entity != death.victim_entity && (0.0..=1.0).contains(&part) && off <= LINE_REACH
            });
            let own: Vec<Hole> = near
                .iter()
                .filter(|h| h.frame == death.frame)
                .copied()
                .collect();
            let holes = both_holes(&own, &raw, death, BODY_REACH);
            totals.rule += usize::from(kill.wallshot);
            totals.old += usize::from(old);
            totals.old_only += usize::from(old && !kill.wallshot);
            for hole in &own {
                let (part, off) = along(hole.at, killer.origin, victim.origin);
                let to_victim = ground(killer.origin, victim.origin) * (1.0 - part);
                if part > 0.0 && to_victim > BODY_REACH && hole.entity != death.victim_entity {
                    *totals.off_line.entry(off as u32 / 10 * 10).or_default() += 1;
                }
            }
            if holes.is_none() {
                let mut frames: Vec<usize> = near.iter().map(|h| h.frame).collect();
                frames.dedup();
                for frame in frames.into_iter().filter(|f| *f != death.frame) {
                    let on: Vec<Hole> = near.iter().filter(|h| h.frame == frame).copied().collect();
                    if both_holes(&on, &raw, death, BODY_REACH).is_some() {
                        let ms = ((on[0].secs - death.secs) * 1000.0).round() as i64;
                        *totals.other_frame.entry(ms).or_default() += 1;
                        if ms.abs() <= 100 {
                            let gun = format!("{:?}", kill.weapon);
                            let by_ms = totals.other_frame_by_gun.entry(gun).or_default();
                            *by_ms.entry(ms).or_default() += 1;
                        }
                    }
                }
            }
            let reach = match hltv || matches!(kill.weapon, Weapon::Mg42 | Weapon::Mg34) {
                true => PACKET_REACH_SHORT_MS,
                false => PACKET_REACH_MS,
            };
            let shot = shot_holes(&near, &raw, death, reach).filter(|_| kill.wallshot);
            totals.lost += usize::from(kill.wallshot && shot.is_none());
            let judged = cross_map
                .as_ref()
                .zip(shot.as_ref())
                .and_then(|(map, shot)| verdict(map, shot, &raw, death, &death.live));
            // The same with everything standing, as the check had it before.
            let whole = Live {
                placed: death.live.placed.clone(),
                ..Live::default()
            };
            let before = cross_map
                .as_ref()
                .zip(shot.as_ref())
                .and_then(|(map, shot)| verdict(map, shot, &raw, death, &whole));
            if let Some((was, now)) = before.zip(judged.as_ref())
                && (was.class, was.gap, was.shown) != (now.class, now.gap, now.shown)
            {
                totals.shot_out += 1;
                println!(
                    "shot out {stem} {:.2}: {} gap {} shown {} was {} gap {} shown {}",
                    kill.time.viewdemo_offset.as_secs_f32(),
                    now.class,
                    now.gap,
                    now.shown,
                    was.class,
                    was.gap,
                    was.shown,
                );
            }
            let sight = map.map(|m| sight_of_body(m, &killer, &victim));
            let path_sight = map.zip(holes).map(|(m, (_, v))| {
                // A step short of the hole, which sits on the victim's box.
                m.sight(killer.eyes(), v.at)
            });
            if let Some((best, seen)) = sight {
                let key = (kill.wallshot, format!("{best:?}"));
                *totals.against_sight.entry(key).or_default() += 1;
                *totals.shown.entry((kill.wallshot, seen)).or_default() += 1;
            }
            if let Some(path_sight) = path_sight.filter(|_| kill.wallshot) {
                *totals.path.entry(format!("{path_sight:?}")).or_default() += 1;
            }
            let at = kill.time.viewdemo_offset.as_secs_f32();
            let known = known.get(&index).copied();
            if let Some((map, _)) = cross_map.as_ref().zip(judged.as_ref()) {
                let line = map.crossings(&death.live, killer.eyes(), victim.origin);
                let unsent = |c: &crossing::Crossing| {
                    c.model != 0 && !death.live.placed.contains_key(&c.model)
                };
                totals.unsent += usize::from(line.iter().any(unsent));
            }
            if let Some(v) = &judged {
                let shown = match v.shown {
                    0 => "hidden",
                    1..=5 => "partly",
                    _ => "in view",
                };
                *totals.classes.entry((v.class, v.gap, shown)).or_default() += 1;
                if let Some(answer) = known {
                    let key = (answer.to_string(), v.class, v.gap);
                    *totals.known_classes.entry(key).or_default() += 1;
                    println!(
                        "went {stem} {at:.2} {:?} {:.0}u known {answer}: {} gap {} shown {}/9",
                        kill.weapon,
                        ground(killer.origin, victim.origin),
                        v.class,
                        v.gap,
                        v.shown,
                    );
                    for line in &v.lines {
                        println!("  hole {line}");
                    }
                    if let Some((map, hole)) = cross_map.as_ref().zip(v.hole).filter(|_| self.look)
                    {
                        look::look(map, &death.live, killer.eyes(), hole);
                    }
                    let (eyes, end) = (killer.eyes(), victim.origin);
                    let line = cross_map
                        .iter()
                        .flat_map(|m| m.crossings(&death.live, eyes, end));
                    for c in line {
                        println!(
                            "  on the line {:.0}-{:.0} {:?} *{}",
                            c.from, c.to, c.kind, c.model
                        );
                    }
                }
            }
            let whose = match !hltv && death.killer_entity == raw.recorder {
                true => "recorder's",
                false => "others'",
            };
            let why = why_not(&near, &raw, death);
            let around = map.map(|m| seen_around(m, death));
            let shown_on = |frame: usize| {
                let on: Vec<Hole> = near.iter().filter(|h| h.frame == frame).copied().collect();
                let ms = on.first().map(|h| ((h.secs - death.secs) * 1000.0).round());
                both_holes(&on, &raw, death, BODY_REACH).and(ms)
            };
            let before = holes.is_some()
                || death.last_packet.is_some_and(|(frame, secs)| {
                    (death.secs - secs) * 1000.0 <= PACKET_REACH_BEFORE_MS
                        && shown_on(frame).is_some()
                });
            if before != kill.wallshot {
                let seen = around.as_ref().map(|(seen, _)| *seen);
                if let Some(seen) = seen {
                    *totals.changed.entry((kill.wallshot, seen)).or_default() += 1;
                }
                let mut frames: Vec<usize> = near.iter().map(|h| h.frame).collect();
                frames.dedup();
                let ms: Vec<f32> = frames.into_iter().filter_map(shown_on).collect();
                println!(
                    "changed {stem} {at:.2} {:?} ({whose}): now {}, seen {seen:?}, both holes at {ms:?} ms, known {}",
                    kill.weapon,
                    kill.wallshot,
                    known.unwrap_or("-"),
                );
            }
            // The bullet's own line where the holes give it, else to the middle.
            let line_end = holes.map_or(victim.origin, |(_, v)| v.at);
            let line = map.map(|m| {
                let eyes = killer.eyes();
                (
                    m.edge(eyes, line_end),
                    m.thickness(eyes, line_end),
                    m.object_between(eyes, line_end),
                )
            });
            if let Some((seen, _)) = &around {
                let mut frames: Vec<usize> = near.iter().map(|h| h.frame).collect();
                frames.dedup();
                let pair = |reach: f32, all: bool| {
                    frames.iter().any(|f| {
                        let on: Vec<Hole> =
                            near.iter().filter(|h| h.frame == *f).copied().collect();
                        let ms = (on[0].secs - death.secs) * 1000.0;
                        let same = *f == death.frame || (-PACKET_REACH_MS..0.0).contains(&ms);
                        (all || same) && both_holes(&on, &raw, death, reach).is_some()
                    })
                };
                let tried = [
                    ("all gun kills", true),
                    ("rule", kill.wallshot),
                    (
                        "tried: victim hole within 96",
                        !kill.wallshot && pair(96.0, false),
                    ),
                    (
                        "tried: any other shot in 0.15 s",
                        !kill.wallshot && pair(BODY_REACH, true),
                    ),
                    (
                        "tried: wall hole alone",
                        !kill.wallshot && why == "wall only",
                    ),
                ];
                for (name, _) in tried.into_iter().filter(|(_, said)| *said) {
                    let row = totals.by_seen.entry(name).or_default();
                    *row.entry(*seen).or_default() += 1;
                }
                if !kill.wallshot {
                    *totals.why.entry((*seen, whose, why)).or_default() += 1;
                } else if let Some((edge, _, object)) = line.filter(|_| holes.is_some()) {
                    *totals.edges.entry((*seen, edge)).or_default() += 1;
                    if let Some(object) = object {
                        *totals.objects.entry(object.to_string()).or_default() += 1;
                    }
                }
            }
            if self.explain && known.is_some() {
                println!(
                    "\nkill {stem} {at:.2} {} > {} {:?} {:.0}u ({whose}), rule {}, old {old}, known {}, body {}",
                    name(&kill.killer),
                    name(&kill.victim),
                    kill.weapon,
                    ground(killer.origin, victim.origin),
                    kill.wallshot,
                    known.unwrap_or("-"),
                    sight.map_or("?".into(), |(best, seen)| format!("{best:?} {seen}/9")),
                );
                println!(
                    "  seen {around:?}, (edge, thickness, object) {line:?}, {}",
                    if kill.wallshot { "" } else { why }
                );
                explain(&raw, death, &killer, &victim);
            }
            let hidden = sight.is_some_and(|(best, _)| best != Sight::Clear);
            let shown_why = match kill.wallshot {
                true => String::new(),
                false => why.replace(',', ";"),
            };
            if self.all || kill.wallshot || old || hidden || known.is_some() {
                self.csv += &format!(
                    "{stem},{map_name},{},{at:.2},{},{},{:?},{},{},{old},{},{},{},{},{whose},{},{},{},{},{},{},{},{}\n",
                    analysis.demo_info.demo_type,
                    name(&kill.killer),
                    name(&kill.victim),
                    kill.weapon,
                    kill.distance.unwrap_or_default().round(),
                    kill.wallshot,
                    sight.map_or("?".into(), |(best, seen)| format!("{best:?} {seen}/9")),
                    path_sight.map_or("?".into(), |s| format!("{s:?}")),
                    holes.map_or("?".into(), |(w, _)| ground(w.at, killer.origin)
                        .round()
                        .to_string()),
                    known.unwrap_or(""),
                    around
                        .as_ref()
                        .map_or("?".into(), |(s, _)| format!("{s:?}")),
                    line.map_or("?".into(), |(e, _, _)| format!("{e:?}")),
                    line.map_or("?".into(), |(_, t, _)| t.to_string()),
                    shown_why,
                    judged.as_ref().map_or(",,,".to_string(), |v| {
                        let lines = v.lines.join(" + ").replace([',', '"'], ";");
                        format!("{},{},{},{lines}", v.class, v.gap, v.shown)
                    }),
                    place(killer.eyes()),
                    place(victim.origin),
                    judged
                        .as_ref()
                        .and_then(|v| v.hole)
                        .map_or(String::new(), place),
                );
            }
        }
    }

    fn report(&self) {
        for (kind, t) in ["POV", "HLTV"].iter().zip(&self.totals) {
            if t.demos == 0 {
                continue;
            }
            println!(
                "\n{kind}: {} demos, {} gun kills, {} without both positions",
                t.demos, t.gun_kills, t.no_position
            );
            println!("  rule says wallshot: {}", t.rule);
            println!(
                "  old rule: {}, of them not by the rule: {}",
                t.old, t.old_only
            );
            println!(
                "  rule's holes on another frame, ms from the kill: {:?}",
                t.other_frame
            );
            println!("  the same within 100 ms, by gun:");
            for (gun, by) in &t.other_frame_by_gun {
                println!("    {gun}: {by:?}");
            }
            println!(
                "  changed by the longer look-back, by (now, seen): {:?}",
                t.changed
            );
            println!(
                "  holes between the players, units off the line: {:?}",
                t.off_line
            );
            println!("  player limits the demos give: {:?}", t.max_players);
            println!("  the map on the bullet's path, rule kills: {:?}", t.path);
            println!(
                "  the map between eyes and body, by (rule, sight): {:?}",
                t.against_sight
            );
            println!(
                "  body points in sight of 9, by (rule, points): {:?}",
                t.shown
            );
            println!("  known clips, by (answer, rule): {:?}", t.clips);
            println!("  each rule's kills by what the killer could see:");
            for (name, by) in &t.by_seen {
                println!("    {name}: {by:?}");
            }
            println!(
                "  the rule's kills by (class, gap, victim), {} lost:",
                t.lost
            );
            for (key, n) in &t.classes {
                println!("    {key:?}: {n}");
            }
            println!("  known clips by (answer, class, gap):");
            for (key, n) in &t.known_classes {
                println!("    {key:?}: {n}");
            }
            println!(
                "  with a brush the demo did not send on the line: {}",
                t.unsent
            );
            println!("  read differently without what is broken: {}", t.shot_out);
            println!("  units off the bullet's line to a clear view, rule kills:");
            for ((seen, edge), n) in &t.edges {
                println!("    {seen:?} {edge:?}: {n}");
            }
            println!("  brush entities on the bullet's line, rule kills:");
            for (object, n) in &t.objects {
                println!("    {object}: {n}");
            }
            println!("  why the rule said no:");
            for ((seen, whose, why), n) in &t.why {
                println!("    {seen:?}, {whose} kill, {why}: {n}");
            }
        }
    }
}

/// The demos an argument names: a file, a folder's own demos or a list.
fn demos_of(arg: &str) -> Vec<PathBuf> {
    if let Some(list) = arg.strip_prefix('@') {
        let text = std::fs::read_to_string(list).expect("the list of demos");
        return text.lines().map(|l| PathBuf::from(l.trim())).collect();
    }
    let path = PathBuf::from(arg);
    if !path.is_dir() {
        return vec![path];
    }
    let mut demos: Vec<PathBuf> = std::fs::read_dir(&path)
        .expect("the demo folder")
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dem")))
        .collect();
    demos.sort();
    demos
}

fn main() {
    let mut run = Run {
        totals: Default::default(),
        maps: HashMap::new(),
        map_folders: Vec::new(),
        clips: Vec::new(),
        explain: false,
        look: false,
        all: false,
        csv: "demo,map,type,time,killer,victim,weapon,distance,rule,old,body in sight,\
              bullet path,wall from killer,known answer,whose,seen,edge,thickness,why not,class,gap,shown,holes,\
              killer eyes,victim at,hole at\n"
            .into(),
    };
    let (mut demos, mut csv_path) = (Vec::new(), None);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--maps" => run.map_folders.push(args.next().expect("a folder").into()),
            "--clips" => run.clips = read_clips(&args.next().expect("a file")),
            "--explain" => run.explain = true,
            "--look" => run.look = true,
            "--all" => run.all = true,
            "--csv" => csv_path = args.next(),
            _ => demos.extend(demos_of(&arg)),
        }
    }
    assert!(
        !demos.is_empty(),
        "usage: wallshot_check [--maps DIR]... [--clips FILE] [--explain] [--look] [--all] [--csv FILE] <demo, folder or @list>..."
    );
    for (i, demo) in demos.iter().enumerate() {
        eprintln!("{}/{} {}", i + 1, demos.len(), demo.display());
        run.demo(demo);
    }
    run.report();
    if let Some(path) = csv_path {
        std::fs::write(&path, &run.csv).expect("write the csv");
        println!("\nwrote {path}");
    }
}
