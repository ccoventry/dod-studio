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
//! game draws entities `ex_interp` seconds late (0.1 by default), so the path
//! is shifted by `--interp`; the blast is not (it is drawn as it arrives).
//!
//! ```text
//! cargo run --release -p analysis --example grenade_camera -- <demo>
//!     lists every grenade that killed someone, with its throw and blast times
//!     (`--min-kills 0`: every grenade)
//! cargo run --release -p analysis --example grenade_camera -- <demo> --at 7:39.40 --out nade.xml
//!     writes the path for the grenade that went off nearest that time
//! ```
//!
//! Options: `--owner <entity>` only this thrower's; `--distance 64` units
//! behind; `--height 8` units above the trail; `--end-distance 220` at the
//! blast; `--pull 0.7` seconds that move takes; `--hold 1.5` seconds kept
//! after the blast; `--interp 0.1`; `--fov 90`; `--bsp <map.bsp>` checks the
//! path against the map; `--tsv <file>` the grenade and camera at each key;
//! `--bvh <file> --bvh-fps <n>` the same path for `mirv_camimport_load`.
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
        for (axis, name) in ["origin[0]\0", "origin[1]\0", "origin[2]\0"]
            .iter()
            .enumerate()
        {
            if let Some(v) = field(delta, name).and_then(field_f32) {
                self.origin[axis] = v;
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
    /// The first update without it.
    gone: Option<f64>,
    /// Where every player stood at the throw: entity, origin.
    players: Vec<(u16, V)>,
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
                        gone: None,
                        players,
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
    end_distance: f64,
    pull: f64,
    hold: f64,
    interp: f64,
    fov: f64,
}

struct Key {
    t: f64,
    /// Where the game draws the grenade (or the blast) at `t`.
    grenade: V,
    camera: V,
    pitch: f64,
    yaw: f64,
}

/// The camera's keys, every [`KEY_STEP`] on the viewdemo clock.
fn camera(f: &Flight, o: &Options) -> Vec<Key> {
    let gone = f.gone.unwrap_or_else(|| f.samples[f.samples.len() - 1].0);
    let first = f.samples[0].0;
    // Distance flown at each sample, and the trail as a curve over it.
    let mut flown = vec![(first, [0.0; 3])];
    let mut trail = vec![(0.0, f.samples[0].1)];
    let mut total = 0.0;
    for pair in f.samples.windows(2) {
        total += len(sub(pair[1].1, pair[0].1));
        flown.push((pair[1].0, [total, 0.0, 0.0]));
        if total > trail[trail.len() - 1].0 {
            trail.push((total, pair[1].1));
        }
    }
    let end = f.samples[f.samples.len() - 1].1;
    let from = first + o.interp;
    let count = ((gone + o.hold - from) / KEY_STEP).ceil() as usize + 1;
    let times: Vec<f64> = (0..count).map(|i| from + i as f64 * KEY_STEP).collect();
    let drawn: Vec<V> = times
        .iter()
        .map(|t| {
            if *t < gone {
                along(&f.samples, t - o.interp)
            } else {
                end
            }
        })
        .collect();
    let ride: Vec<V> = times
        .iter()
        .map(|t| {
            let back = if o.pull > 0.0 {
                ((t - (gone - o.pull)) / o.pull).clamp(0.0, 1.0)
            } else {
                f64::from(*t >= gone)
            };
            let ease = back * back * (3.0 - 2.0 * back);
            let distance = o.distance + (o.end_distance - o.distance) * ease;
            let s = along(&flown, if *t < gone { t - o.interp } else { gone })[0];
            along(&trail, (s - distance).max(0.0))
        })
        .collect();
    let target = smooth(&drawn, SMOOTH_TARGET);
    let ride = smooth(&ride, SMOOTH_POSITION);
    let start = drawn
        .iter()
        .position(|p| len(sub(*p, drawn[0])) >= START_CLEAR)
        .unwrap_or(0);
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

fn campath_xml(keys: &[Key], fov: f64) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<campath>\n\t<points>\n");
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

/// HLAE's own BVH layout (axes measured in #1329): one row per frame.
fn bvh(keys: &[Key], fps: f64) -> String {
    let curve =
        |get: &dyn Fn(&Key) -> V| -> Vec<(f64, V)> { keys.iter().map(|k| (k.t, get(k))).collect() };
    let position = curve(&|k| k.camera);
    // A full turn would jump at 180 degrees, so the yaw is unwound first.
    let mut turned = Vec::new();
    let mut yaw = keys[0].yaw;
    for k in keys {
        yaw += (k.yaw - yaw + 180.0).rem_euclid(360.0) - 180.0;
        turned.push((k.t, [k.pitch, yaw, 0.0]));
    }
    let (from, to) = (keys[0].t, keys[keys.len() - 1].t);
    let frames = ((to - from) * fps).floor() as usize + 1;
    let mut s = String::from(
        "HIERARCHY\r\nROOT MdtCam\r\n{\r\n\tOFFSET 0.00 0.00 0.00\r\n\tCHANNELS 6 Xposition Yposition Zposition Zrotation Xrotation Yrotation\r\n\tEnd Site\r\n\t{\r\n\t\tOFFSET 0.00 0.00 -1.00\r\n\t}\r\n}\r\nMOTION\r\n",
    );
    write!(s, "Frames: {frames}\r\nFrame Time: {:.6}\r\n", 1.0 / fps).expect("write");
    for i in 0..frames {
        let t = from + i as f64 / fps;
        let (p, a) = (along(&position, t), along(&turned, t));
        write!(
            s,
            "{:.6} {:.6} {:.6} {:.6} {:.6} {:.6}\r\n",
            -p[1], p[2], -p[0], 0.0, -a[0], a[1]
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

fn check_map(bsp: &Bsp, f: &Flight, keys: &[Key], kills: &[&Kill], names: &HashMap<u16, String>) {
    let narrow = |p: V| p.map(|v| v as f32);
    let inside = keys
        .iter()
        .filter(|k| bsp.line_blocked(&narrow(k.camera), &narrow(k.camera)))
        .count();
    let hidden: Vec<f64> = keys
        .iter()
        .filter(|k| {
            let mut g = k.grenade;
            g[2] += 2.0;
            bsp.line_blocked(&narrow(k.camera), &narrow(g))
        })
        .map(|k| k.t)
        .collect();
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
    let o = Options {
        distance: number("distance", 64.0),
        height: number("height", 8.0),
        end_distance: number("end-distance", 220.0),
        pull: number("pull", 0.7),
        hold: number("hold", 1.5),
        interp: number("interp", 0.1),
        fov: number("fov", 90.0),
    };
    let gone = f.gone.expect("filtered above");
    assert!(
        (gone - at).abs() < 2.0,
        "the nearest blast is at {}, not near {}",
        bar(gone),
        bar(at)
    );
    let keys = camera(f, &o);
    let kills = kills_of(f);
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
    if let Some(map) = named.get("bsp") {
        let bsp = Bsp::from_file(std::path::Path::new(map)).expect("read map");
        check_map(&bsp, f, &keys, &kills, &demo.names);
    }
    if let Some(out) = named.get("out") {
        std::fs::write(out, campath_xml(&keys, o.fov)).expect("write path");
    }
    if let Some(out) = named.get("bvh") {
        std::fs::write(out, bvh(&keys, number("bvh-fps", 300.0))).expect("write bvh");
    }
    if let Some(out) = named.get("tsv") {
        let mut s = String::from("t\tgx\tgy\tgz\tcx\tcy\tcz\tpitch\tyaw\n");
        for k in &keys {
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
        std::fs::write(out, s).expect("write tsv");
    }
}
