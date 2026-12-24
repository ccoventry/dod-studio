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
//!     cargo run --release -p native --example wallshot_check -- \
//!       [--maps DIR]... [--clips FILE] [--csv FILE] <demo, folder or @list.txt>...
//!
//! `--maps` folders hold `<map>.bsp`; `dod/maps`, `dod_downloads/maps` and
//! `dod_addon/maps` beside the demo's own folder are searched too. `--clips`
//! scores known answers: lines of `demo name,seconds,yes|no|?`, the seconds on
//! the demo player's clock, or `from-to` for a clip of several kills (a "yes"
//! clip counts when the rule marks any kill in it). `--csv` writes every kill where any rule fired.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]

mod sight;

use analysis::Analysis;
use analysis::entity_replay::{ClientDataReplay, EntityFields, EntityReplay, field_f32};
use dem::types::{Delta, EngineMessage, FrameData, MessageData, NetMessage, TempEntity};
use native::maps::bsp::Bsp;
use native::maps::bsp_entities::parse_entities;
use sight::{Sight, SightMap};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// The 2026-11 rule's window either side of the kill.
const OLD_WINDOW_SECS: f32 = 0.15;
const LINE_REACH: f32 = 24.0;
const BODY_REACH: f32 = 48.0;
/// Eyes above the origin, as the recording player's own `view_ofs` reads.
const EYES_STANDING: f32 = 22.0;
const EYES_LOW: f32 = 8.0;
/// Heights on a victim to look for, standing and low, and how far to either
/// side: the old check looked at three points on the middle line, so a
/// shoulder past a corner read as hidden.
const BODY_STANDING: [f32; 3] = [28.0, 6.0, -20.0];
const BODY_LOW: [f32; 3] = [12.0, 0.0, -12.0];
const BODY_SIDES: [f32; 3] = [0.0, -12.0, 12.0];
/// How near a listed clip's time a kill must be.
const CLIP_REACH_SECS: f32 = 1.5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pose {
    origin: [f32; 3],
    seen: bool,
    low: bool,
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
                "usehull" => self.low = value.first().is_some_and(|b| *b != 0),
                "view_ofs[2]" => self.view_ofs = field_f32(value),
                _ => {}
            }
        }
    }
}

impl Pose {
    fn eyes(&self) -> [f32; 3] {
        let up = self
            .view_ofs
            .unwrap_or(if self.low { EYES_LOW } else { EYES_STANDING });
        [self.origin[0], self.origin[1], self.origin[2] + up]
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
    frame: usize,
    secs: f32,
    killer_entity: u16,
    victim_entity: u16,
    killer: Option<Pose>,
    victim: Option<Pose>,
}

struct Raw {
    max_players: u16,
    recorder: u16,
    holes: Vec<Hole>,
    deaths: Vec<Death>,
}

/// Walks the demo for what the analyzer does not keep: every hole, and both
/// players' stance at each death.
fn read_raw(bytes: &[u8]) -> Option<Raw> {
    let demo = dem::open_demo_from_bytes(bytes).ok()?;
    let mut raw = Raw {
        max_players: 32,
        recorder: 0,
        holes: Vec::new(),
        deaths: Vec::new(),
    };
    let mut players: EntityReplay<Pose> = EntityReplay::default();
    let mut recorder: ClientDataReplay<Pose> = ClientDataReplay::default();
    let frames = demo.directory.entries.iter().flat_map(|e| &e.frames);
    for (index, frame) in frames.enumerate() {
        let FrameData::NetworkMessage(bt) = &frame.frame_data else {
            continue;
        };
        let sequence = bt.1.sequence_info.incoming_sequence;
        players.begin_frame(sequence);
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
                        }
                        _ => {}
                    }
                    players.apply(engine);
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
                        raw.deaths.push(Death {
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
    }
    Some(raw)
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
fn both_holes(holes: &[Hole], raw: &Raw, death: &Death) -> Option<(Hole, Hole)> {
    let (killer, victim) = (death.killer?.origin, death.victim?.origin);
    holes
        .iter()
        .filter(|h| h.entity == death.victim_entity && ground(h.at, victim) <= BODY_REACH)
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

fn sight_of_body(map: &SightMap, killer: &Pose, victim: &Pose) -> (Sight, usize) {
    let eyes = killer.eyes();
    let (dx, dy) = (victim.origin[0] - eyes[0], victim.origin[1] - eyes[1]);
    let length = dx.hypot(dy).max(0.001);
    let heights = if victim.low { BODY_LOW } else { BODY_STANDING };
    let mut best = Sight::World;
    let mut seen = 0;
    for up in heights {
        for side in BODY_SIDES {
            let point = [
                victim.origin[0] - dy / length * side,
                victim.origin[1] + dx / length * side,
                victim.origin[2] + up,
            ];
            let sight = map.sight(eyes, point);
            seen += usize::from(sight == Sight::Clear);
            best = best.min(sight);
        }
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
    let bytes = std::fs::read(places.into_iter().find(|p| p.is_file())?).ok()?;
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
    fn holds(&self, at: f32) -> bool {
        at >= self.from - CLIP_REACH_SECS && at <= self.to + CLIP_REACH_SECS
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
    csv: String,
}

impl Run {
    fn demo(&mut self, path: &Path) {
        let Ok(bytes) = std::fs::read(path) else {
            return eprintln!("{}: can't be read", path.display());
        };
        let (Ok(analysis), Some(raw)) = (Analysis::try_from_bytes(&bytes), read_raw(&bytes)) else {
            return eprintln!("{}: does not parse", path.display());
        };
        let map_name = analysis.demo_info.map_name.clone();
        if !self.maps.contains_key(&map_name) {
            let map = find_map(&map_name, path, &self.map_folders);
            if map.is_none() {
                eprintln!("{map_name}.bsp not found: no sight checks on it");
            }
            self.maps.insert(map_name.clone(), map);
        }
        let map = self.maps[&map_name].as_ref();
        let hltv = analysis.demo_info.demo_type == "HLTV";
        let totals = &mut self.totals[usize::from(hltv)];
        totals.demos += 1;
        *totals.max_players.entry(raw.max_players).or_default() += 1;
        let stem = path.file_stem().unwrap().to_string_lossy().to_lowercase();
        let name = |id: &Option<analysis::PlayerGlobalId>| {
            let players = &analysis.state.players;
            let player = players.iter().find(|p| Some(&p.id) == id.as_ref());
            player.map_or("?".to_string(), |p| p.name.replace(',', " "))
        };
        for clip in self.clips.iter().filter(|c| c.demo == stem) {
            let kills = analysis.state.kill_positions.iter();
            let kills = kills.filter(|k| clip.holds(k.time.viewdemo_offset.as_secs_f32()));
            let marks: Vec<bool> = kills.map(|k| k.wallshot).collect();
            let said = match marks.contains(&true) {
                true => "yes",
                false if marks.is_empty() => "no kill there",
                false => "no",
            };
            *totals.clips.entry((clip.answer.clone(), said)).or_default() += 1;
            println!(
                "clip {stem} {}-{}: known {}, rule {said}",
                clip.from, clip.to, clip.answer
            );
        }
        for kill in &analysis.state.kill_positions {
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
            let holes = both_holes(&own, &raw, death);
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
                    if both_holes(&on, &raw, death).is_some() {
                        let ms = ((on[0].secs - death.secs) * 1000.0).round() as i64;
                        *totals.other_frame.entry(ms).or_default() += 1;
                    }
                }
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
            let clip = self.clips.iter().find(|c| c.demo == stem && c.holds(at));
            let hidden = sight.is_some_and(|(best, _)| best != Sight::Clear);
            if kill.wallshot || old || hidden || clip.is_some() {
                self.csv += &format!(
                    "{stem},{map_name},{},{at:.2},{},{},{:?},{},{},{old},{},{},{},{}\n",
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
                    clip.map_or("", |c| c.answer.as_str()),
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
        csv: "demo,map,type,time,killer,victim,weapon,distance,rule,old,body in sight,\
              bullet path,wall from killer,known answer\n"
            .into(),
    };
    let (mut demos, mut csv_path) = (Vec::new(), None);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--maps" => run.map_folders.push(args.next().expect("a folder").into()),
            "--clips" => run.clips = read_clips(&args.next().expect("a file")),
            "--csv" => csv_path = args.next(),
            _ => demos.extend(demos_of(&arg)),
        }
    }
    assert!(
        !demos.is_empty(),
        "usage: wallshot_check [--maps DIR]... [--clips FILE] [--csv FILE] <demo, folder or @list>..."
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
