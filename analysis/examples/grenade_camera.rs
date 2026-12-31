//! A camera path that follows one thrown grenade, for HLAE's `mirv_campath`.
//!
//! A thrown grenade is an entity in the demo (`w_grenade`, `w_stick`,
//! `w_mills`) with an `owner`. This reads where it was in every update from
//! the throw to the blast, puts a camera on the grenade's own trail a fixed
//! distance behind it, and writes that as the XML `mirv_campath load` reads.
//! Riding the trail keeps the camera out of walls: the grenade was there.
//! Just before the blast the camera falls back along the trail, so the
//! explosion and the players it kills are in the picture.
//!
//! Clocks: every time here is the viewdemo bar's (the last `SvcTime`), which
//! is also what `mirv_campath` keys are read against while a demo plays. The
//! game draws the grenade a little late, so the path is shifted by `--interp`;
//! the blast is not (it is drawn as it arrives). The delay measured in the game
//! is 0.05 s, although `ex_interp` reads 0.1: one HLTV demo, one grenade.
//!
//! ```text
//! cargo run --release -p analysis --example grenade_camera -- <demo>
//!     lists every grenade that killed someone, with its throw and blast times
//!     (`--min-kills 0`: every grenade)
//! cargo run --release -p analysis --example grenade_camera -- <demo> --at 7:39.40 --out nade.xml
//!     writes the path for the grenade that went off nearest that time
//! ```
//!
//! The path options: `--owner <entity>` only this thrower's; `--distance 64`
//! units behind; `--height 8` units above the trail; `--interp 0.05`;
//! `--fov 90`; `--skip 0` seconds left off the start; `--hold 1.5` seconds kept
//! after the blast.
//!
//! The end view: `--end-distance 420` units back along the trail at the blast;
//! `--end-side 0` units to the right of the line to the blast (negative: left)
//! and `--end-up 0` above it; `--pull 0.7` seconds the move there takes;
//! `--drift 0` units it goes on to the same side after the blast, so the
//! picture never stands still; `--frame 0` or `1`, turns from the blast to the
//! middle of the blast and the victims. `--end-side auto` (needs `--bsp`) picks
//! the distance, side and height itself: the least sideways move from which no
//! wall hides the blast or a victim. `--show "x y z; x y z"` counts more spots
//! as victims.
//!
//! The grenade's own view: `--view grenade` puts the camera at the grenade
//! itself, looking where it flies, in place of behind it. It is a reference for
//! building a camera path in a 3D program: where the grenade is at any moment.
//! `--from <time>` and `--to <time>` set the stretch (by default whole seconds
//! around the flight): the camera waits where the grenade is let go, and stays
//! where it went off. `--spin 1` turns it as the grenade tumbles, from the
//! demo's own angles. `--bvh` is the file for the 3D program, written as HLAE
//! writes its `motion.bvh`; load the `--out` path in the game and record with
//! `mirv_camexport_mode 1` to have HLAE write the same thing from the game.
//!
//! The checks: `--bsp <map.bsp>` tests the path against the map and the brush
//! entities the demo has; `--tsv <file>` writes the grenade and camera at each
//! key; `--bvh <file> --bvh-fps <n>` writes the same path for
//! `mirv_camimport_load`.
//!
//! In the game, with an HLTV demo in `viewdemo`:
//!
//! - put the path's file name in quotes: `mirv_campath load "D:/x/nade.xml"`.
//!   Without them nothing loads and the console prints the command's help;
//! - be in the thrower's eyes (`spec_mode 4`) and switch to `spec_mode 3` at the
//!   moment of the throw. The game draws players, water and the grenade as seen
//!   from where the free camera is parked, which a path does not move (#1995):
//!   parked seconds earlier, somewhere else, they are all missing;
//! - `hud_draw 0` hides the spectator texts and the kill feed;
//! - `cl_fixtimerate 0`, or the grenade shakes in slow motion.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only tool run by hand: a panic on bad input is its error report (#1179)"
)]

use analysis::entity_replay::{EntityFields, EntityReplay, field, field_f32};
use bsp::Bsp;
use dem::bit::BitSliceCast;
use dem::open_demo_from_bytes;
use dem::types::{Delta, EngineMessage, FrameData, MessageData, NetMessage};
use std::collections::HashMap;
use std::fmt::Write as _;

// `native` builds on Windows only; the map reader is plain code.
#[path = "../../native/src/maps/bsp.rs"]
#[allow(dead_code, reason = "only the visibility half is used here")]
mod bsp;
/// The error texts `bsp.rs` takes from `native`.
mod messages {
    pub mod bsp {
        pub const SHORTER_THAN_HEADER: &str = "shorter than a map header";
        pub fn not_goldsrc_version(found: &i32, wanted: i32) -> String {
            format!("map version {found}, not {wanted}")
        }
        pub fn truncated_at(at: &usize) -> String {
            format!("cut off at byte {at}")
        }
        pub fn lump_past_end(index: &usize) -> String {
            format!("section {index} runs past the end")
        }
        pub fn could_not_read(path: &str, source: &std::io::Error) -> String {
            format!("could not read {path}: {source}")
        }
    }
    pub fn labeled(path: &str, source: &std::io::Error) -> String {
        format!("{path}: {source}")
    }
}

type V = [f64; 3];

/// A grenade missing for this long and back with the same number, model and
/// thrower is the same one (a first-person demo loses sight of it).
const SAME_WITHIN: f64 = 0.25;
/// Between two keys of the written path, in seconds.
const KEY_STEP: f64 = 0.01;
/// How far a grenade's end may be from the kill it is credited with.
const KILL_WITHIN: f64 = 0.5;
/// Smoothing of the camera's position and of what it looks at (seconds).
const SMOOTH_POSITION: f64 = 0.07;
const SMOOTH_TARGET: f64 = 0.035;
/// The path starts once the grenade is this far from where it was let go,
/// so the first frames are not inside it.
const START_CLEAR: f64 = 40.0;

#[derive(Clone, Default)]
struct Ent {
    model: u32,
    owner: u32,
    origin: [f32; 3],
    angles: [f32; 3],
    render_mode: u32,
    render_amount: u32,
}

fn u32_of(v: &[u8]) -> Option<u32> {
    v.get(..4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

impl EntityFields for Ent {
    fn apply(&mut self, delta: &Delta) {
        if let Some(v) = field(delta, "modelindex\0").and_then(u32_of) {
            self.model = v;
        }
        if let Some(v) = field(delta, "owner\0").and_then(u32_of) {
            self.owner = v;
        }
        if let Some(v) = field(delta, "rendermode\0").and_then(u32_of) {
            self.render_mode = v;
        }
        if let Some(v) = field(delta, "renderamt\0").and_then(u32_of) {
            self.render_amount = v;
        }
        for (axis, name) in ["origin[0]\0", "origin[1]\0", "origin[2]\0"]
            .iter()
            .enumerate()
        {
            if let Some(v) = field(delta, name).and_then(field_f32) {
                self.origin[axis] = v;
            }
        }
        for (axis, name) in ["angles[0]\0", "angles[1]\0", "angles[2]\0"]
            .iter()
            .enumerate()
        {
            if let Some(v) = field(delta, name).and_then(field_f32) {
                self.angles[axis] = v;
            }
        }
    }
}

fn is_grenade(model: &str) -> bool {
    ["w_grenade", "w_stick", "w_mills"]
        .iter()
        .any(|m| model.contains(m))
}

/// One grenade from its first sighting to its last.
struct Flight {
    entity: u16,
    owner: u32,
    model: String,
    /// (bar time, origin), one per entity update.
    samples: Vec<(f64, V)>,
    /// (bar time, the model's angles), the same updates.
    angles: Vec<(f64, V)>,
    /// The first update without it.
    gone: Option<f64>,
    /// Where every player stood at the throw: entity, origin.
    players: Vec<(u16, V)>,
    /// The brush entities drawn in its last update: map model, origin.
    brushes: Vec<(usize, V)>,
}

struct Kill {
    time: f64,
    killer: u8,
    victim: u8,
    /// Where the victim was in the last update before they died.
    at: Option<V>,
}

struct Read {
    hltv: bool,
    names: HashMap<u16, String>,
    flights: Vec<Flight>,
    kills: Vec<Kill>,
}

fn wide(p: [f32; 3]) -> V {
    p.map(f64::from)
}

fn read(bytes: &[u8]) -> Read {
    let demo = open_demo_from_bytes(bytes).expect("parse demo");
    let mut replay: EntityReplay<Ent> = EntityReplay::new(1..=2047);
    let mut models: HashMap<u32, String> = HashMap::new();
    let mut names: HashMap<u16, String> = HashMap::new();
    let mut open: HashMap<u16, Flight> = HashMap::new();
    let mut out = Read {
        hltv: false,
        names: HashMap::new(),
        flights: Vec::new(),
        kills: Vec::new(),
    };
    let mut clock = 0.0f64;
    for entry in &demo.directory.entries {
        for frame in &entry.frames {
            let FrameData::NetworkMessage(bt) = &frame.frame_data else {
                continue;
            };
            replay.begin_frame(bt.1.sequence_info.incoming_sequence);
            let MessageData::Parsed(messages) = &bt.1.messages else {
                continue;
            };
            let mut updated = false;
            for m in messages {
                match m {
                    NetMessage::UserMessage(um) => {
                        let name = String::from_utf8_lossy(&um.name);
                        if name.trim_end_matches('\0') == "DeathMsg"
                            && let [killer, victim, weapon, ..] = um.data.as_slice()
                            && matches!(weapon, 13 | 14 | 39)
                            && killer != victim
                        {
                            out.kills.push(Kill {
                                time: clock,
                                killer: *killer,
                                victim: *victim,
                                at: replay
                                    .get(u16::from(*victim))
                                    .map(|e| wide(e.origin))
                                    .filter(|p| *p != [0.0; 3]),
                            });
                        }
                    }
                    NetMessage::EngineMessage(em) => {
                        match &**em {
                            EngineMessage::SvcTime(t) => clock = f64::from(t.time),
                            EngineMessage::SvcHltv(_) => out.hltv = true,
                            EngineMessage::SvcServerInfo(_) => replay.reset(1..=2047),
                            EngineMessage::SvcResourceList(rl) => {
                                for r in &rl.resources {
                                    if r.type_.to_u8() == 2 {
                                        models.insert(
                                            r.index.to_u32(),
                                            r.name
                                                .get_string()
                                                .trim_matches(['\0', ' '])
                                                .to_string(),
                                        );
                                    }
                                }
                            }
                            EngineMessage::SvcUpdateUserInfo(ui) => {
                                let info = ui.user_info.to_str().unwrap_or_default();
                                let mut parts = info.trim_matches(['\0', '\\']).split('\\');
                                while let (Some(k), Some(v)) = (parts.next(), parts.next()) {
                                    if k == "name" {
                                        names.insert(u16::from(ui.index) + 1, v.to_string());
                                    }
                                }
                            }
                            _ => {}
                        }
                        updated |= replay.apply(em);
                    }
                }
            }
            if !updated {
                continue;
            }
            let mut present: Vec<u16> = Vec::new();
            for (index, e) in replay.entities() {
                if *index <= 32 {
                    continue;
                }
                let Some(model) = models.get(&e.model).filter(|m| is_grenade(m)) else {
                    continue;
                };
                present.push(*index);
                let fresh = open
                    .get(index)
                    .is_none_or(|f| f.model != *model || f.owner != e.owner);
                if fresh {
                    let players = replay
                        .entities()
                        .iter()
                        .filter(|(i, p)| *i <= 32 && p.origin != [0.0; 3])
                        .map(|(i, p)| (*i, wide(p.origin)))
                        .collect();
                    let back = out.flights.iter().rposition(|f| {
                        f.entity == *index
                            && f.owner == e.owner
                            && f.model == *model
                            && f.gone.is_some_and(|g| clock - g <= SAME_WITHIN)
                    });
                    let mut new = Flight {
                        entity: *index,
                        owner: e.owner,
                        model: model.clone(),
                        samples: Vec::new(),
                        angles: Vec::new(),
                        gone: None,
                        players,
                        brushes: Vec::new(),
                    };
                    if let Some(at) = back {
                        new = out.flights.remove(at);
                        new.gone = None;
                    }
                    if let Some(mut old) = open.insert(*index, new) {
                        old.gone = Some(clock);
                        out.flights.push(old);
                    }
                }
                let f = open.get_mut(index).expect("just inserted");
                if f.samples.last().is_none_or(|(t, _)| *t < clock) {
                    f.samples.push((clock, wide(e.origin)));
                    f.angles.push((clock, wide(e.angles)));
                }
            }
            if !present.is_empty() {
                let brushes: Vec<(usize, V)> = replay
                    .entities()
                    .iter()
                    .filter(|(_, e)| e.render_mode == 0 || e.render_amount > 0)
                    .filter_map(|(_, e)| {
                        let number = models.get(&e.model)?.strip_prefix('*')?;
                        Some((number.parse().ok()?, wide(e.origin)))
                    })
                    .collect();
                for index in &present {
                    open.get_mut(index)
                        .expect("seen just above")
                        .brushes
                        .clone_from(&brushes);
                }
            }
            let left: Vec<u16> = open
                .keys()
                .copied()
                .filter(|i| !present.contains(i))
                .collect();
            for index in left {
                let mut f = open.remove(&index).expect("key just listed");
                f.gone = Some(clock);
                out.flights.push(f);
            }
        }
    }
    out.flights.extend(open.into_values());
    out.flights
        .sort_by(|a, b| a.samples[0].0.total_cmp(&b.samples[0].0));
    out.names = names;
    out
}

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn len(a: V) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
fn lerp(a: V, b: V, f: f64) -> V {
    [
        a[0] + (b[0] - a[0]) * f,
        a[1] + (b[1] - a[1]) * f,
        a[2] + (b[2] - a[2]) * f,
    ]
}

/// A piecewise-linear curve over a rising key: held at both ends.
fn along(keys: &[(f64, V)], at: f64) -> V {
    let i = keys.partition_point(|(k, _)| *k <= at);
    if i == 0 {
        return keys[0].1;
    }
    if i == keys.len() {
        return keys[i - 1].1;
    }
    let ((k0, a), (k1, b)) = (keys[i - 1], keys[i]);
    lerp(a, b, (at - k0) / (k1 - k0))
}

/// Gaussian smoothing of evenly spaced points, the window cut at the ends.
fn smooth(points: &[V], sigma: f64) -> Vec<V> {
    let reach = (3.0 * sigma / KEY_STEP).round() as isize;
    (0..points.len() as isize)
        .map(|i| {
            // The same reach either side, so the ends don't drift inwards.
            let r = reach.min(i).min(points.len() as isize - 1 - i);
            let (mut sum, mut weight) = ([0.0; 3], 0.0);
            for j in -r..=r {
                let x = j as f64 * KEY_STEP / sigma;
                let w = (-0.5 * x * x).exp();
                let p = points[(i + j) as usize];
                for a in 0..3 {
                    sum[a] += p[a] * w;
                }
                weight += w;
            }
            sum.map(|v| v / weight)
        })
        .collect()
}

struct Options {
    distance: f64,
    height: f64,
    pull: f64,
    hold: f64,
    interp: f64,
    fov: f64,
    skip: f64,
    drift: f64,
    end: End,
}

/// Where the camera ends up at the blast.
#[derive(Clone, Copy)]
struct End {
    distance: f64,
    /// To the right of the line from the trail to the blast.
    side: f64,
    up: f64,
    /// What it turns to, in place of the blast.
    look: Option<V>,
}

/// The grenade's trail: positions over the distance flown, that distance over
/// time, and where it ended.
struct Trail {
    path: Vec<(f64, V)>,
    flown: Vec<(f64, V)>,
    end: V,
}

impl Trail {
    fn of(f: &Flight) -> Self {
        let first = f.samples[0];
        let mut path = vec![(0.0, first.1)];
        let mut flown = vec![(first.0, [0.0; 3])];
        let mut total = 0.0;
        for pair in f.samples.windows(2) {
            total += len(sub(pair[1].1, pair[0].1));
            flown.push((pair[1].0, [total, 0.0, 0.0]));
            if total > path[path.len() - 1].0 {
                path.push((total, pair[1].1));
            }
        }
        Self {
            path,
            flown,
            end: f.samples[f.samples.len() - 1].1,
        }
    }

    fn length(&self) -> f64 {
        self.path[self.path.len() - 1].0
    }

    /// The level direction to the right of the line from the end view's spot
    /// on the trail to the blast.
    fn right(&self, end: &End) -> V {
        let spot = along(&self.path, (self.length() - end.distance).max(0.0));
        let d = sub(self.end, spot);
        let flat = d[0].hypot(d[1]).max(1e-6);
        [d[1] / flat, -d[0] / flat, 0.0]
    }

    /// The camera's spot in the end view, `drift` further to its side.
    fn end_view(&self, end: &End, height: f64, drift: f64) -> V {
        let spot = along(&self.path, (self.length() - end.distance).max(0.0));
        let mut p = shifted(spot, self.right(end), end.side + drift);
        p[2] += end.up + height;
        p
    }
}

fn shifted(p: V, direction: V, by: f64) -> V {
    [
        p[0] + direction[0] * by,
        p[1] + direction[1] * by,
        p[2] + direction[2] * by,
    ]
}

fn ease(f: f64) -> f64 {
    let f = f.clamp(0.0, 1.0);
    f * f * (3.0 - 2.0 * f)
}

struct Key {
    t: f64,
    /// Where the game draws the grenade (or the blast) at `t`.
    grenade: V,
    camera: V,
    pitch: f64,
    yaw: f64,
}

/// The drift's share of its whole way at `t`: it starts gently halfway
/// through the move to the end view, so the camera never stops in between, and
/// is still going when the path ends.
fn drifted(t: f64, gone: f64, o: &Options) -> f64 {
    const EASE_IN: f64 = 0.5;
    let from = gone - o.pull / 2.0;
    let whole = gone + o.hold - from;
    let way = |x: f64| {
        if x < EASE_IN {
            x.max(0.0).powi(2) / (2.0 * EASE_IN)
        } else {
            x - EASE_IN / 2.0
        }
    };
    way(t - from) / way(whole).max(1e-6)
}

/// The camera's keys, every [`KEY_STEP`] on the viewdemo clock.
fn camera(f: &Flight, o: &Options) -> Vec<Key> {
    let gone = f.gone.unwrap_or_else(|| f.samples[f.samples.len() - 1].0);
    let trail = Trail::of(f);
    let right = trail.right(&o.end);
    let from = f.samples[0].0 + o.interp;
    let count = ((gone + o.hold - from) / KEY_STEP).ceil() as usize + 1;
    let times: Vec<f64> = (0..count).map(|i| from + i as f64 * KEY_STEP).collect();
    let drawn: Vec<V> = times
        .iter()
        .map(|t| {
            if *t < gone {
                along(&f.samples, t - o.interp)
            } else {
                trail.end
            }
        })
        .collect();
    let pulled = |t: f64| {
        if o.pull > 0.0 {
            ease((t - (gone - o.pull)) / o.pull)
        } else {
            f64::from(t >= gone)
        }
    };
    let ride: Vec<V> = times
        .iter()
        .map(|t| {
            let back = pulled(*t);
            let distance = o.distance + (o.end.distance - o.distance) * back;
            let s = along(&trail.flown, if *t < gone { t - o.interp } else { gone })[0];
            let spot = along(&trail.path, (s - distance).max(0.0));
            let side = o.end.side * back + o.drift * drifted(*t, gone, o);
            let mut c = shifted(spot, right, side);
            c[2] += o.end.up * back;
            c
        })
        .collect();
    let looked: Vec<V> = times
        .iter()
        .zip(&drawn)
        .map(|(t, p)| match o.end.look {
            // It leaves the grenade late, and arrives after the blast.
            Some(look) => lerp(*p, look, ease((t - (gone - o.pull / 2.0)) / (o.pull + 0.2))),
            None => *p,
        })
        .collect();
    let target = smooth(&looked, SMOOTH_TARGET);
    let ride = smooth(&ride, SMOOTH_POSITION);
    let start = drawn
        .iter()
        .position(|p| len(sub(*p, drawn[0])) >= START_CLEAR)
        .unwrap_or(0)
        + (o.skip / KEY_STEP).round() as usize;
    let (mut pitch, mut yaw) = (0.0, 0.0);
    (start..count)
        .map(|i| {
            let mut c = ride[i];
            c[2] += o.height;
            let d = sub(target[i], c);
            let flat = d[0].hypot(d[1]);
            if len(d) > 1.0 {
                pitch = -d[2].atan2(flat).to_degrees();
                if flat > 0.5 {
                    yaw = d[1].atan2(d[0]).to_degrees();
                }
            }
            Key {
                t: times[i],
                grenade: drawn[i],
                camera: c,
                pitch,
                yaw,
            }
        })
        .collect()
}

/// Where `p` is in a 16:9 picture: right and up of its middle, each edge at 1.
/// `None` behind the camera.
fn in_picture(camera: V, pitch: f64, yaw: f64, fov: f64, p: V) -> Option<[f64; 2]> {
    let (sp, cp) = pitch.to_radians().sin_cos();
    let (sy, cy) = yaw.to_radians().sin_cos();
    let d = sub(p, camera);
    let dot = |a: V| a[0] * d[0] + a[1] * d[1] + a[2] * d[2];
    let ahead = dot([cp * cy, cp * sy, -sp]);
    let half = (fov.to_radians() / 2.0).tan();
    (ahead > 1.0).then(|| {
        [
            dot([sy, -cy, 0.0]) / ahead / half,
            dot([sp * cy, sp * sy, cp]) / ahead / half * 16.0 / 9.0,
        ]
    })
}

fn aim(from: V, at: V) -> (f64, f64) {
    let d = sub(at, from);
    (
        -d[2].atan2(d[0].hypot(d[1])).to_degrees(),
        d[1].atan2(d[0]).to_degrees(),
    )
}

/// The map with the brush entities (doors, crates) where the demo has them.
struct Walls {
    bsp: Bsp,
    brushes: Vec<(usize, V)>,
}

impl Walls {
    fn blocked(&mut self, a: V, b: V) -> bool {
        let narrow = |p: V| p.map(|v| v as f32);
        if self.bsp.line_blocked(&narrow(a), &narrow(b)) {
            return true;
        }
        let world = self.bsp.head_node;
        let mut hit = false;
        for (model, origin) in &self.brushes {
            let Some(m) = self.bsp.models.get(*model) else {
                continue;
            };
            self.bsp.head_node = m.head_node;
            hit = self
                .bsp
                .line_blocked(&narrow(sub(a, *origin)), &narrow(sub(b, *origin)));
            if hit {
                break;
            }
        }
        self.bsp.head_node = world;
        hit
    }

    /// How much of a player at `p` shows from `camera`: knees, chest and head.
    fn shows(&mut self, camera: V, p: V) -> usize {
        [-20.0, 8.0, 28.0]
            .iter()
            .filter(|up| !self.blocked(camera, [p[0], p[1], p[2] + *up]))
            .count()
    }

    /// Whether the camera has some room around it at `p`.
    fn roomy(&mut self, p: V) -> bool {
        const ROOM: f64 = 10.0;
        (0..3).all(|axis| {
            let (mut a, mut b) = (p, p);
            a[axis] -= ROOM;
            b[axis] += ROOM;
            !self.blocked(a, b)
        })
    }
}

/// The middle of what `points` span, as seen from `camera`.
fn middle(camera: V, points: &[V]) -> V {
    let (pitch, yaw) = aim(camera, points[0]);
    let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
    let mut away = 0.0;
    for p in points {
        let (a, b) = aim(camera, *p);
        let turn = [a - pitch, (b - yaw + 180.0).rem_euclid(360.0) - 180.0];
        for i in 0..2 {
            low[i] = low[i].min(turn[i]);
            high[i] = high[i].max(turn[i]);
        }
        away += len(sub(*p, camera)) / points.len() as f64;
    }
    let a = (pitch + (low[0] + high[0]) / 2.0).to_radians();
    let b = (yaw + (low[1] + high[1]) / 2.0).to_radians();
    shifted(
        camera,
        [a.cos() * b.cos(), a.cos() * b.sin(), -a.sin()],
        away,
    )
}

/// The first key at or after `t`, or the last.
fn key_at(keys: &[Key], t: f64) -> &Key {
    &keys[keys.partition_point(|k| k.t < t).min(keys.len() - 1)]
}

/// The end view with the most of `shown` in the picture and behind no wall,
/// from the blast to the end of the drift; among equals, the smallest move.
/// Every candidate's own path is tried, so the smoothing is counted in.
/// Returns it with how many of `shown` it has whole.
fn best_end(f: &Flight, o: &Options, shown: &[V], walls: &mut Walls) -> Option<(End, usize)> {
    let trail = Trail::of(f);
    let gone = f.gone?;
    let mut best: Option<(f64, End, usize)> = None;
    let mut blast = trail.end;
    blast[2] += 4.0;
    let mut points = vec![blast];
    points.extend(shown);
    for distance in (240..=540).step_by(30).map(f64::from) {
        for side in (-10..=10).map(|n| f64::from(n) * 30.0) {
            for up in [0.0, 30.0, 60.0, 90.0] {
                let mut tried = Options { ..*o };
                tried.end = End {
                    distance,
                    side,
                    up,
                    look: None,
                };
                tried.drift = o.drift.copysign(if side == 0.0 { 1.0 } else { side });
                let there = trail.end_view(&tried.end, o.height, 0.0);
                if walls.blocked(there, blast) || !walls.roomy(there) {
                    continue;
                }
                tried.end.look = Some(middle(there, &points));
                let keys = camera(f, &tried);
                // No wall in the camera's way once it leaves the trail.
                let moving: Vec<V> = keys
                    .iter()
                    .filter(|k| k.t >= gone - o.pull)
                    .step_by(5)
                    .map(|k| k.camera)
                    .collect();
                let last = &keys[keys.len() - 1];
                if moving.windows(2).any(|w| walls.blocked(w[0], w[1])) || !walls.roomy(last.camera)
                {
                    continue;
                }
                let views = [key_at(&keys, gone), key_at(&keys, gone + 0.3), last];
                if views.iter().any(|k| walls.blocked(k.camera, blast)) {
                    continue;
                }
                // Knees, chest and head of each, the worst of the moments.
                let parts: Vec<usize> = shown
                    .iter()
                    .map(|p| {
                        views
                            .iter()
                            .map(|k| {
                                let inside = in_picture(k.camera, k.pitch, k.yaw, o.fov, *p)
                                    .is_some_and(|q| q[0].abs() < 0.9 && q[1].abs() < 0.85);
                                if inside { walls.shows(k.camera, *p) } else { 0 }
                            })
                            .min()
                            .unwrap_or(0)
                    })
                    .collect();
                let seen = parts.iter().filter(|n| **n == 3).count();
                let cost = side.abs() / 300.0 + (distance - 420.0).abs() / 400.0 + up / 300.0;
                let score = parts.iter().sum::<usize>() as f64 * 4.0 - cost;
                if best.as_ref().is_none_or(|(b, _, _)| score > *b) {
                    best = Some((score, tried.end, seen));
                }
            }
        }
    }
    best.map(|(_, end, seen)| (end, seen))
}

/// Says where each of `shown` is in the picture at the blast and at the end.
fn report_picture(
    keys: &[Key],
    gone: f64,
    fov: f64,
    shown: &[(String, V)],
    walls: &mut Option<Walls>,
) {
    for (moment, k) in [
        ("at the blast", key_at(keys, gone)),
        ("at the end", &keys[keys.len() - 1]),
    ] {
        for (name, p) in shown {
            let chest = [p[0], p[1], p[2] + 8.0];
            let place = match in_picture(k.camera, k.pitch, k.yaw, fov, chest) {
                Some([x, y]) if x.abs() <= 1.0 && y.abs() <= 1.0 => {
                    format!(
                        "in the picture, {:.0}% right and {:.0}% up of the middle",
                        x * 100.0,
                        y * 100.0
                    )
                }
                _ => "outside the picture".to_string(),
            };
            let hidden = match walls.as_mut().map(|w| w.shows(k.camera, *p)) {
                Some(3) => ", nothing in front",
                Some(0) => ", BEHIND A WALL OR CRATE",
                Some(_) => ", PARTLY BEHIND A WALL OR CRATE",
                None => "",
            };
            println!("view {moment}: {name}: {place}{hidden}");
        }
    }
}

fn campath_xml(keys: &[Key], fov: f64, hold: bool) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    // Held, the camera waits at the first key and stays at the last.
    s.push_str(if hold {
        "<campath hold=\"\">\n\t<points>\n"
    } else {
        "<campath>\n\t<points>\n"
    });
    for k in keys {
        writeln!(
            s,
            "\t\t<p t=\"{:.6}\" x=\"{:.6}\" y=\"{:.6}\" z=\"{:.6}\" fov=\"{:.6}\" rx=\"0.000000\" ry=\"{:.6}\" rz=\"{:.6}\"/>",
            k.t, k.camera[0], k.camera[1], k.camera[2], fov, k.pitch, k.yaw
        )
        .expect("write");
    }
    s.push_str("\t</points>\n</campath>\n");
    s
}

/// Angles that turn past 180 degrees, made continuous.
fn unwound(angles: &[(f64, V)]) -> Vec<(f64, V)> {
    let mut last = angles[0].1;
    angles
        .iter()
        .map(|(t, a)| {
            for i in 0..3 {
                last[i] += (a[i] - last[i] + 180.0).rem_euclid(360.0) - 180.0;
            }
            (*t, last)
        })
        .collect()
}

/// Where the grenade flies at each time: the direction of its drawn path,
/// eased over the bounces, held while it hardly moves.
fn headings(drawn: &dyn Fn(f64) -> V, from: f64, to: f64) -> Vec<(f64, V)> {
    const REACH: f64 = 0.03;
    const SLOW: f64 = 25.0;
    let count = ((to - from) / KEY_STEP).ceil() as usize + 1;
    let times: Vec<f64> = (0..count).map(|i| from + i as f64 * KEY_STEP).collect();
    let mut course: Vec<Option<V>> = times
        .iter()
        .map(|t| {
            let d = sub(drawn(t + REACH), drawn(t - REACH));
            (len(d) / (2.0 * REACH) > SLOW).then(|| d.map(|v| v / len(d)))
        })
        .collect();
    // Before the flight it looks where it will go; at rest, where it came to.
    let mut last = course.iter().flatten().next().copied();
    for c in &mut course {
        match c {
            Some(d) => last = Some(*d),
            None => *c = last,
        }
    }
    let course: Vec<V> = course
        .into_iter()
        .map(|c| c.unwrap_or([1.0, 0.0, 0.0]))
        .collect();
    let angles: Vec<(f64, V)> = times
        .iter()
        .zip(smooth(&course, SMOOTH_TARGET))
        .map(|(t, d)| {
            let (pitch, yaw) = aim([0.0; 3], d);
            (*t, [pitch, yaw, 0.0])
        })
        .collect();
    unwound(&angles)
}

/// The grenade's own camera: where it is and which way it looks at any time.
struct GrenadeView<'a> {
    flight: &'a Flight,
    interp: f64,
    turned: Vec<(f64, V)>,
}

impl<'a> GrenadeView<'a> {
    fn new(flight: &'a Flight, interp: f64, spin: bool, from: f64, to: f64) -> Self {
        let turned = if spin {
            // The engine draws a model's pitch the other way round to a view's.
            let angles: Vec<(f64, V)> = flight
                .angles
                .iter()
                .map(|(t, a)| (t + interp, [-a[0], a[1], a[2]]))
                .collect();
            unwound(&angles)
        } else {
            headings(&|t| along(&flight.samples, t - interp), from, to)
        };
        Self {
            flight,
            interp,
            turned,
        }
    }

    fn key(&self, t: f64) -> Key {
        // Where the game draws it: late by `interp`, until the blast ends it.
        let gone = self.flight.gone.unwrap_or(f64::MAX);
        let at = if t < gone {
            along(&self.flight.samples, t - self.interp)
        } else {
            self.flight.samples[self.flight.samples.len() - 1].1
        };
        let a = along(&self.turned, t);
        Key {
            t,
            grenade: at,
            camera: at,
            pitch: a[0],
            yaw: a[1],
        }
    }
}

/// A camera as HLAE's `mirv_camexport` writes it (`shared/bvhexport.cpp` and
/// the axes of `filming.cpp`): one row per frame, to the byte.
fn bvh(keys: &[Key], fps: f64) -> String {
    let mut s = String::from(
        "HIERARCHY\nROOT MdtCam\n{\n\tOFFSET 0.00 0.00 0.00\n\tCHANNELS 6 Xposition Yposition Zposition Zrotation Xrotation Yrotation\n\tEnd Site\n\t{\n\t\tOFFSET 0.00 0.00 -1.00\n\t}\n}\nMOTION\n",
    );
    writeln!(
        s,
        "Frames: {:>11}\nFrame Time: {:.6}",
        keys.len(),
        1.0 / fps
    )
    .expect("write");
    for k in keys {
        let p = k.camera;
        writeln!(
            s,
            "{:.6} {:.6} {:.6} {:.6} {:.6} {:.6}",
            -p[1], p[2], -p[0], -0.0, -k.pitch, k.yaw
        )
        .expect("write");
    }
    s
}

/// The keys of a written path at every frame, for a view that has no exact one.
fn at_frames(keys: &[Key], fps: f64) -> Vec<Key> {
    let curve =
        |get: &dyn Fn(&Key) -> V| -> Vec<(f64, V)> { keys.iter().map(|k| (k.t, get(k))).collect() };
    let (camera, grenade) = (curve(&|k| k.camera), curve(&|k| k.grenade));
    let turned = unwound(&curve(&|k| [k.pitch, k.yaw, 0.0]));
    let (from, to) = (keys[0].t, keys[keys.len() - 1].t);
    (0..=((to - from) * fps + 1e-6).floor() as usize)
        .map(|i| {
            let t = from + i as f64 / fps;
            let a = along(&turned, t);
            Key {
                t,
                grenade: along(&grenade, t),
                camera: along(&camera, t),
                pitch: a[0],
                yaw: a[1],
            }
        })
        .collect()
}

/// The grenade and the camera at each key.
fn tsv(keys: &[Key]) -> String {
    let mut s = String::from("t\tgx\tgy\tgz\tcx\tcy\tcz\tpitch\tyaw\n");
    for k in keys {
        writeln!(
            s,
            "{:.4}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.4}\t{:.4}",
            k.t,
            k.grenade[0],
            k.grenade[1],
            k.grenade[2],
            k.camera[0],
            k.camera[1],
            k.camera[2],
            k.pitch,
            k.yaw
        )
        .expect("write");
    }
    s
}

fn bar(t: f64) -> String {
    format!("{}:{:05.2}", (t / 60.0).floor(), t.rem_euclid(60.0))
}

fn seconds(text: &str) -> f64 {
    text.split(':').fold(0.0, |total, part| {
        total * 60.0 + part.parse::<f64>().expect("a time like 7:39.40 or 459.4")
    })
}

fn check_map(
    walls: &mut Walls,
    f: &Flight,
    keys: &[Key],
    kills: &[&Kill],
    names: &HashMap<u16, String>,
) {
    let narrow = |p: V| p.map(|v| v as f32);
    let inside = keys
        .iter()
        .filter(|k| walls.blocked(k.camera, k.camera))
        .count();
    let hidden: Vec<f64> = keys
        .iter()
        .filter(|k| {
            let mut g = k.grenade;
            g[2] += 2.0;
            walls.blocked(k.camera, g)
        })
        .map(|k| k.t)
        .collect();
    println!(
        "map: {} brush entities (doors, crates) at the blast tested too",
        walls.brushes.len()
    );
    println!(
        "map: camera inside a wall in {inside} of {} keys; grenade behind a wall in {}{}",
        keys.len(),
        hidden.len(),
        hidden.first().map_or(String::new(), |a| format!(
            " ({} to {})",
            bar(*a),
            bar(hidden[hidden.len() - 1])
        ))
    );
    let bsp = &walls.bsp;
    // Entities are drawn only if they can be seen from the spectator's own
    // spot (`cl.simorg`), which a campath does not move. Which player's eye
    // covers the shot?
    let mut wanted: Vec<V> = keys.iter().step_by(5).map(|k| k.grenade).collect();
    wanted.extend(kills.iter().filter_map(|k| k.at));
    for (index, origin) in &f.players {
        let eye = [origin[0], origin[1], origin[2] + 22.0];
        let Some(row) = bsp.pvs_row(bsp.leaf_at(&narrow(eye))) else {
            continue;
        };
        let seen = wanted
            .iter()
            .filter(|p| Bsp::pvs_contains(&row, bsp.leaf_at(&narrow([p[0], p[1], p[2] + 2.0]))))
            .count();
        println!(
            "map: from player {index} ({}) at the throw, {seen} of {} points of the shot are drawn",
            names.get(index).map_or("?", |n| n),
            wanted.len()
        );
    }
}

fn main() {
    let mut positional = Vec::new();
    let mut named: HashMap<String, String> = HashMap::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if let Some(name) = a.strip_prefix("--") {
            let value = args
                .next()
                .unwrap_or_else(|| panic!("--{name} needs a value"));
            named.insert(name.to_string(), value);
        } else {
            positional.push(a);
        }
    }
    let known = [
        "at",
        "out",
        "owner",
        "distance",
        "height",
        "end-distance",
        "pull",
        "hold",
        "interp",
        "fov",
        "bsp",
        "min-kills",
        "end-side",
        "end-up",
        "drift",
        "frame",
        "view",
        "from",
        "to",
        "spin",
        "skip",
        "show",
        "tsv",
        "bvh",
        "bvh-fps",
    ];
    for name in named.keys() {
        assert!(known.contains(&name.as_str()), "unknown option --{name}");
    }
    let number = |name: &str, default: f64| {
        named
            .get(name)
            .map_or(default, |v| v.parse().expect("a number"))
    };
    let path = positional
        .first()
        .expect("usage: grenade_camera <demo> [--at <m:ss.cc> --out <file.xml>]");
    let demo = read(&std::fs::read(path).expect("read demo"));
    let name = |i: u32| demo.names.get(&(i as u16)).map_or("?", |n| n.as_str());
    let kills_of = |f: &Flight| -> Vec<&Kill> {
        demo.kills
            .iter()
            .filter(|k| {
                u32::from(k.killer) == f.owner
                    && f.gone.is_some_and(|g| (g - k.time).abs() <= KILL_WITHIN)
            })
            .collect()
    };
    let owner = named
        .get("owner")
        .map(|v| v.parse::<u32>().expect("an entity number"));
    let ours = |f: &&Flight| owner.is_none_or(|o| o == f.owner) && f.samples.len() > 1;
    println!("{} demo", if demo.hltv { "HLTV" } else { "first-person" });
    let Some(at) = named.get("at") else {
        println!("throw\tblast\tkills\tupdates\tlongest gap\tthrower\tmodel\tvictims");
        for f in demo.flights.iter().filter(ours) {
            let kills = kills_of(f);
            if kills.len() < number("min-kills", 1.0) as usize {
                continue;
            }
            let gap = f
                .samples
                .windows(2)
                .map(|w| w[1].0 - w[0].0)
                .fold(0.0, f64::max);
            println!(
                "{}\t{}\t{}\t{}\t{gap:.3}\t{} ({})\t{}\t{}",
                bar(f.samples[0].0),
                f.gone.map_or("-".to_string(), bar),
                kills.len(),
                f.samples.len(),
                name(f.owner),
                f.owner,
                f.model,
                kills
                    .iter()
                    .map(|k| name(u32::from(k.victim)))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        return;
    };
    let at = seconds(at);
    let f = demo
        .flights
        .iter()
        .filter(ours)
        .filter(|f| f.gone.is_some())
        // The one with kills first, so a second grenade landing beside it
        // is not taken for it.
        .min_by(|a, b| {
            let score = |f: &Flight| {
                (f.gone.unwrap_or(f64::MAX) - at).abs()
                    + if kills_of(f).is_empty() { 0.5 } else { 0.0 }
            };
            score(a).total_cmp(&score(b))
        })
        .expect("no grenade in this demo");
    let auto = named.get("end-side").is_some_and(|v| v == "auto");
    let mut o = Options {
        distance: number("distance", 64.0),
        height: number("height", 8.0),
        pull: number("pull", 0.7),
        hold: number("hold", 1.5),
        interp: number("interp", 0.05),
        fov: number("fov", 90.0),
        skip: number("skip", 0.0),
        drift: number("drift", 0.0).abs(),
        end: End {
            distance: number("end-distance", 420.0),
            side: if auto { 0.0 } else { number("end-side", 0.0) },
            up: number("end-up", 0.0),
            look: None,
        },
    };
    let mut walls = named.get("bsp").map(|map| Walls {
        bsp: Bsp::from_file(std::path::Path::new(map)).expect("read map"),
        brushes: f.brushes.clone(),
    });
    let gone = f.gone.expect("filtered above");
    assert!(
        (gone - at).abs() < 2.0,
        "the nearest blast is at {}, not near {}",
        bar(gone),
        bar(at)
    );
    let kills = kills_of(f);
    let fps = number("bvh-fps", 300.0);
    match named.get("view").map(String::as_str) {
        None | Some("chase") => {}
        Some("grenade") => {
            let first = f.samples[0].0;
            let time = |name: &str, default: f64| named.get(name).map_or(default, |v| seconds(v));
            let from = time("from", first.floor() - 1.0);
            let to = time("to", gone.ceil() + 1.0);
            assert!(from < to, "--from is after --to");
            let spin = number("spin", 0.0) != 0.0;
            let view = GrenadeView::new(f, o.interp, spin, from, to);
            let every = |step: f64| -> Vec<Key> {
                (0..=((to - from) / step + 1e-6).floor() as usize)
                    .map(|i| view.key(from + i as f64 * step))
                    .collect()
            };
            println!(
                "grenade {} thrown by player {} ({}): let go at {}, goes off at {}",
                f.model,
                f.owner,
                name(f.owner),
                bar(first + o.interp),
                bar(gone)
            );
            if let Some(out) = named.get("out") {
                std::fs::write(out, campath_xml(&every(KEY_STEP), o.fov, true))
                    .expect("write path");
            }
            if let Some(out) = named.get("tsv") {
                std::fs::write(out, tsv(&every(KEY_STEP))).expect("write tsv");
            }
            if let Some(out) = named.get("bvh") {
                let rows = every(1.0 / fps);
                std::fs::write(out, bvh(&rows, fps)).expect("write bvh");
                let row = |t: f64| ((t - from) * fps).round() as i64;
                println!(
                    "bvh: {} frames at {fps} a second, frame 0 is {}; let go at frame {}, goes off at frame {}",
                    rows.len(),
                    bar(from),
                    row(first + o.interp),
                    row(gone)
                );
            }
            return;
        }
        Some(other) => panic!("--view {other}: chase or grenade"),
    }
    let mut shown: Vec<(String, V)> = kills
        .iter()
        .filter_map(|k| Some((name(u32::from(k.victim)).to_string(), k.at?)))
        .collect();
    for (i, spot) in named
        .get("show")
        .iter()
        .flat_map(|v| v.split(';'))
        .enumerate()
    {
        let n: Vec<f64> = spot
            .split_whitespace()
            .map(|v| v.parse().expect("--show \"x y z; x y z\""))
            .collect();
        shown.push((
            format!("spot {}", i + 1),
            n.try_into().expect("--show \"x y z; x y z\""),
        ));
    }
    let trail = Trail::of(f);
    let spots: Vec<V> = shown.iter().map(|(_, p)| *p).collect();
    if auto {
        let walls = walls
            .as_mut()
            .expect("--end-side auto needs --bsp <map.bsp>");
        match best_end(f, &o, &spots, walls) {
            Some((end, seen)) => {
                println!(
                    "end view: --end-distance {} --end-side {} --end-up {}: {seen} of {} wholly in the picture, nothing in front",
                    end.distance,
                    end.side,
                    end.up,
                    spots.len()
                );
                o.end = end;
            }
            None => println!("end view: no open spot found, so it stays on the trail"),
        }
    } else if number("frame", 0.0) != 0.0 {
        let mut points = vec![trail.end];
        points.extend(&spots);
        o.end.look = Some(middle(trail.end_view(&o.end, o.height, 0.0), &points));
    }
    if o.end.side < 0.0 {
        o.drift = -o.drift;
    }
    let keys = camera(f, &o);
    println!(
        "grenade {} thrown by player {} ({}): seen from {} to {}, {} updates, {:.0} units flown",
        f.model,
        f.owner,
        name(f.owner),
        bar(f.samples[0].0),
        bar(gone),
        f.samples.len(),
        f.samples
            .windows(2)
            .map(|w| len(sub(w[1].1, w[0].1)))
            .sum::<f64>()
    );
    for k in &kills {
        println!(
            "kill at {}: player {} ({}), {}",
            bar(k.time),
            k.victim,
            name(u32::from(k.victim)),
            k.at.map_or("position not in the demo".to_string(), |p| format!(
                "{:.0} units from the blast",
                len(sub(p, f.samples[f.samples.len() - 1].1))
            ))
        );
    }
    let near = keys
        .iter()
        .filter(|k| k.t < gone)
        .map(|k| len(sub(k.camera, k.grenade)))
        .fold(f64::MAX, f64::min);
    println!(
        "path: {} keys from {} to {}; the camera comes within {near:.0} units of the grenade",
        keys.len(),
        bar(keys[0].t),
        bar(keys[keys.len() - 1].t)
    );
    report_picture(&keys, gone, o.fov, &shown, &mut walls);
    if let Some(walls) = &mut walls {
        check_map(walls, f, &keys, &kills, &demo.names);
    }
    if let Some(out) = named.get("out") {
        std::fs::write(out, campath_xml(&keys, o.fov, false)).expect("write path");
    }
    if let Some(out) = named.get("bvh") {
        std::fs::write(out, bvh(&at_frames(&keys, fps), fps)).expect("write bvh");
    }
    if let Some(out) = named.get("tsv") {
        std::fs::write(out, tsv(&keys)).expect("write tsv");
    }
}
