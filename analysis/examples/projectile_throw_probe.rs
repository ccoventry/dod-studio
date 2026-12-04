//! Can a demo say which life a grenade or rocket kill was thrown in (#1620)?
//!
//! `kill.rs` gives a projectile kill landing just after its thrower's respawn
//! to the life before by time bounds (#1591). The idea behind #1620 is to
//! find the projectile itself: a thrown grenade or a fired rocket is an
//! entity (`w_grenade`, `w_stick`, `w_mills`, `w_bazooka_rocket`,
//! `w_pschreck_rocket`, `w_piat_rocket`) whose `entity_state_t` carries an
//! `owner`, the thrower's entity index. If the projectile that killed can be
//! found, its first appearance is the throw, and the life holding that moment
//! is the one the kill belongs to.
//!
//! For every `DeathMsg` with a projectile weapon this looks for a projectile
//! owned by the killer that leaves the entity list close to the kill (the
//! explosion removes it), and reports:
//!
//! - how many kills link to one (all kills, and in a POV demo the recorder's
//!   own, the only ones its highlights show);
//! - how many of those were seen at the throw (first seen within reach of the
//!   thrower) rather than only once they flew into the recording's view;
//! - the life the throw falls in against the one `kill.rs`'s bounds pick, and
//!   every kill where the two disagree.
//!
//! A projectile that leaves a POV recording's view and comes back keeps its
//! first sighting when it comes back away from its owner with the same model
//! and owner (a new throw appears in the thrower's hand).
//!
//!     cargo run --release -p analysis --example projectile_throw_probe -- [--list] <demo> [<demo> ...]
//!
//! Prints one TSV row per demo and the totals. `--list` adds a line per
//! unlinked kill (the recorder's in a POV demo, every one in an HLTV demo)
//! with the projectiles that left the entity list within 2 s of it, one per
//! linked kill landing within 6 s of the killer's death, and one per
//! disagreement with the bounds. A demo carrying `svc_hltv` counts as HLTV.
//! A demo whose frame times are all zero (some re-saved demos) gives
//! meaningless times and is left out of the totals in the doc.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]

use dem::bit::BitSliceCast;
use dem::open_demo_from_bytes;
use dem::types::{Delta, EngineMessage, FrameData, MessageData, NetMessage};
use std::collections::HashMap;

/// How far from its owner a new projectile can be and still be the throw
/// itself rather than one flying into view.
const ARM_REACH: f32 = 128.0;
/// How long a projectile can be out of a POV recording's view and still be
/// taken for the same one when it comes back (a fuse is under 6 s).
const RESUME_WITHIN: f32 = 6.0;
/// How far the projectile's removal may be from the kill, before and after.
const GONE_BEFORE: f32 = 0.5;
const GONE_AFTER: f32 = 1.0;
/// `kill.rs`'s bounds (#1591).
const RESPAWN_WINDOW: f32 = 2.5;
const LIFETIME_AFTER_DEATH: f32 = 5.5;

fn clean(name: &str) -> &str {
    name.trim_matches(|c: char| c == '\0' || c.is_whitespace())
}

fn field<'a>(delta: &'a Delta, name: &str) -> Option<&'a [u8]> {
    delta
        .iter()
        .find(|(k, _)| clean(k) == name)
        .map(|(_, v)| v.as_slice())
        .filter(|v| v.len() >= 4)
}

fn field_u32(delta: &Delta, name: &str) -> Option<u32> {
    field(delta, name).map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]))
}

fn field_f32(delta: &Delta, name: &str) -> Option<f32> {
    field(delta, name).map(|v| f32::from_le_bytes([v[0], v[1], v[2], v[3]]))
}

fn is_projectile_weapon(weapon: u8) -> bool {
    matches!(weapon, 13 | 14 | 39 | 29 | 30 | 31)
}

fn is_rocket_weapon(weapon: u8) -> bool {
    matches!(weapon, 29..=31)
}

fn projectile_model(name: &str) -> bool {
    [
        "w_grenade",
        "w_stick",
        "w_mills",
        "w_bazooka_rocket",
        "w_pschreck_rocket",
        "w_piat_rocket",
    ]
    .iter()
    .any(|m| name.contains(m))
}

fn models_name(models: &HashMap<u32, String>, index: u32) -> String {
    models
        .get(&index)
        .map(|m| m.rsplit('/').next().unwrap_or(m).to_string())
        .unwrap_or_else(|| format!("#{index}"))
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[derive(Default, Clone)]
struct Ent {
    model: u32,
    origin: [f32; 3],
    owner: u32,
}

#[derive(Clone)]
struct Projectile {
    model: u32,
    owner: u32,
    first_seen: f32,
    /// First seen within reach of its owner: the throw itself.
    at_throw: bool,
    gone: Option<f32>,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum State {
    #[default]
    Unknown,
    Alive,
    Dead,
}

#[derive(Default)]
struct Life {
    /// Mortality changes as `mortality.rs` makes them: (time, state).
    changes: Vec<(f32, State)>,
}

impl Life {
    fn set(&mut self, time: f32, state: State) {
        if self.changes.last().map(|c| c.1) != Some(state) {
            self.changes.push((time, state));
        }
    }
    /// Deaths up to `time`: `kill.rs` opens a new streak at each death.
    fn deaths_by(&self, time: f32) -> usize {
        self.changes
            .iter()
            .filter(|(t, s)| *s == State::Dead && *t <= time)
            .count()
    }
    /// The streak a projectile first seen at `time` was thrown in: the one
    /// running then, or, when its owner was dead (a grenade dropped at his
    /// death), the life that death ended.
    fn streak_of_throw(&self, time: f32) -> usize {
        let dead = self
            .changes
            .iter()
            .rev()
            .find(|(t, _)| *t <= time)
            .is_some_and(|(_, s)| *s == State::Dead);
        self.deaths_by(time) - usize::from(dead)
    }
    /// `kill.rs`'s `fired_in_the_life_before`, on frame times.
    fn bounds_say_before(&self, kill: f32) -> bool {
        match self.changes.as_slice() {
            [.., (_, State::Dead)] => true,
            [.., (death, State::Dead), (spawn, State::Alive)] => {
                *spawn <= kill
                    && kill - spawn <= RESPAWN_WINDOW
                    && kill - death <= LIFETIME_AFTER_DEATH
            }
            _ => false,
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Counts {
    kills: u32,
    rockets: u32,
    rockets_linked: u32,
    linked: u32,
    at_throw: u32,
    /// Linked, and the throw's life is certain: seen at the throw, or first
    /// seen before the killer's last spawn.
    decided: u32,
    before_by_link: u32,
    before_by_bounds: u32,
    disagree: u32,
    rec_kills: u32,
    rec_linked: u32,
    rec_decided: u32,
    rec_disagree: u32,
    /// Kills near a respawn: killer died within 6 s before the kill.
    near_respawn: u32,
    near_respawn_decided: u32,
}

impl Counts {
    fn add(&mut self, o: &Counts) {
        self.kills += o.kills;
        self.rockets += o.rockets;
        self.rockets_linked += o.rockets_linked;
        self.linked += o.linked;
        self.at_throw += o.at_throw;
        self.decided += o.decided;
        self.before_by_link += o.before_by_link;
        self.before_by_bounds += o.before_by_bounds;
        self.disagree += o.disagree;
        self.rec_kills += o.rec_kills;
        self.rec_linked += o.rec_linked;
        self.rec_decided += o.rec_decided;
        self.rec_disagree += o.rec_disagree;
        self.near_respawn += o.near_respawn;
        self.near_respawn_decided += o.near_respawn_decided;
    }
}

struct Kill {
    time: f32,
    killer: u8,
    victim: u8,
    weapon: u8,
    bounds_before: bool,
    deaths_by_kill: usize,
    /// Time of the killer's last death before the kill, if any.
    last_death: Option<f32>,
    /// The killer had respawned after that death when the kill landed.
    respawned: bool,
}

fn probe(path: &str, list: bool, gone_gaps: &mut Vec<f32>) -> Result<(Counts, bool), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
    let demo = open_demo_from_bytes(&bytes).map_err(|e| format!("parse {path}: {e:?}"))?;
    // An HLTV proxy's recording carries `svc_hltv` (`demo_info::is_hltv_demo`).
    let mut hltv = false;
    let mut recorder: Option<u8> = None;
    let mut models: HashMap<u32, String> = HashMap::new();
    let mut entities: HashMap<u16, Ent> = HashMap::new();
    let mut alive: HashMap<u16, Projectile> = HashMap::new();
    // Removed projectiles, kept by index for a possible return into view.
    let mut out_of_view: HashMap<u16, Projectile> = HashMap::new();
    let mut done: Vec<Projectile> = Vec::new();
    let mut lives: HashMap<u8, Life> = HashMap::new();
    let mut kills: Vec<Kill> = Vec::new();

    for entry in &demo.directory.entries {
        for frame in &entry.frames {
            let FrameData::NetworkMessage(bt) = &frame.frame_data else {
                continue;
            };
            let MessageData::Parsed(msgs) = &bt.1.messages else {
                continue;
            };
            let time = frame.time;
            for m in msgs {
                match m {
                    NetMessage::UserMessage(um) => {
                        let name = String::from_utf8_lossy(&um.name);
                        match (name.trim_end_matches('\0'), um.data.as_slice()) {
                            ("DeathMsg", [killer, victim, weapon, ..]) => {
                                // Ids 15 and 16 have no name yet (#1620).
                                if matches!(weapon, 15 | 16) {
                                    println!(
                                        "# weapon {weapon} kill t {time:.2} killer {killer} victim {victim}"
                                    );
                                }
                                if *killer > 0 && killer != victim && is_projectile_weapon(*weapon)
                                {
                                    let life = lives.entry(*killer).or_default();
                                    kills.push(Kill {
                                        time,
                                        killer: *killer,
                                        victim: *victim,
                                        weapon: *weapon,
                                        bounds_before: life.bounds_say_before(time),
                                        respawned: life
                                            .changes
                                            .last()
                                            .is_some_and(|(_, s)| *s == State::Alive),
                                        deaths_by_kill: life
                                            .changes
                                            .iter()
                                            .filter(|(_, s)| *s == State::Dead)
                                            .count(),
                                        last_death: life
                                            .changes
                                            .iter()
                                            .rev()
                                            .find(|(_, s)| *s == State::Dead)
                                            .map(|(t, _)| *t),
                                    });
                                }
                                lives.entry(*victim).or_default().set(time, State::Dead);
                            }
                            ("PStatus", [player, 0, ..]) => {
                                lives.entry(*player).or_default().set(time, State::Alive);
                            }
                            _ => {}
                        }
                    }
                    NetMessage::EngineMessage(em) => {
                        let remove =
                            |index: u16,
                             alive: &mut HashMap<u16, Projectile>,
                             out_of_view: &mut HashMap<u16, Projectile>,
                             done: &mut Vec<Projectile>| {
                                if let Some(mut p) = alive.remove(&index) {
                                    p.gone = Some(time);
                                    if let Some(old) = out_of_view.insert(index, p) {
                                        done.push(old);
                                    }
                                }
                            };
                        let update =
                            |index: u16,
                             delta: &Delta,
                             entities: &mut HashMap<u16, Ent>,
                             alive: &mut HashMap<u16, Projectile>,
                             out_of_view: &mut HashMap<u16, Projectile>,
                             done: &mut Vec<Projectile>,
                             models: &HashMap<u32, String>| {
                                let e = entities.entry(index).or_default();
                                if let Some(v) = field_u32(delta, "modelindex") {
                                    e.model = v;
                                }
                                if let Some(v) = field_u32(delta, "owner") {
                                    e.owner = v;
                                }
                                for (axis, name) in
                                    ["origin[0]", "origin[1]", "origin[2]"].iter().enumerate()
                                {
                                    if let Some(v) = field_f32(delta, name) {
                                        e.origin[axis] = v;
                                    }
                                }
                                let e = e.clone();
                                if index <= 32
                                    || !models.get(&e.model).is_some_and(|n| projectile_model(n))
                                {
                                    return;
                                }
                                if let Some(p) = alive.get_mut(&index) {
                                    if p.model == e.model {
                                        if p.owner == 0 {
                                            p.owner = e.owner;
                                        }
                                        return;
                                    }
                                    // Another model at this index: a new entity.
                                    let mut old = alive.remove(&index).unwrap();
                                    old.gone = Some(time);
                                    done.push(old);
                                }
                                let owner_at = entities
                                    .get(&(e.owner as u16))
                                    .filter(|_| (1..=32).contains(&e.owner))
                                    .map(|o| o.origin);
                                let near_owner =
                                    owner_at.is_some_and(|o| distance(o, e.origin) <= ARM_REACH);
                                // Back into view after leaving it: the same one.
                                if let Some(old) = out_of_view.remove(&index) {
                                    let same = old.model == e.model
                                        && old.owner == e.owner
                                        && old.gone.is_some_and(|g| time - g <= RESUME_WITHIN)
                                        && !near_owner;
                                    if same {
                                        let mut p = old;
                                        p.gone = None;
                                        alive.insert(index, p);
                                        return;
                                    }
                                    done.push(old);
                                }
                                alive.insert(
                                    index,
                                    Projectile {
                                        model: e.model,
                                        owner: e.owner,
                                        first_seen: time,
                                        at_throw: near_owner,
                                        gone: None,
                                    },
                                );
                            };
                        match &**em {
                            EngineMessage::SvcServerInfo(si) => {
                                recorder = Some(si.player_index + 1);
                            }
                            EngineMessage::SvcHltv(_) => hltv = true,
                            // A POV recorder's own entity has no origin: the
                            // server sends it in his clientdata instead.
                            EngineMessage::SvcClientData(cd) => {
                                if let Some(rec) = recorder {
                                    let e = entities.entry(u16::from(rec)).or_default();
                                    for (axis, name) in
                                        ["origin[0]", "origin[1]", "origin[2]"].iter().enumerate()
                                    {
                                        if let Some(v) = field_f32(&cd.client_data, name) {
                                            e.origin[axis] = v;
                                        }
                                    }
                                }
                            }
                            EngineMessage::SvcResourceList(rl) => {
                                for r in &rl.resources {
                                    if r.type_.to_u8() == 2 {
                                        models.insert(
                                            r.index.to_u32(),
                                            clean(&r.name.get_string()).to_string(),
                                        );
                                    }
                                }
                            }
                            EngineMessage::SvcPacketEntities(pe) => {
                                let present: Vec<u16> =
                                    pe.entity_states.iter().map(|es| es.entity_index).collect();
                                let dropped: Vec<u16> = alive
                                    .keys()
                                    .copied()
                                    .filter(|i| !present.contains(i))
                                    .collect();
                                for index in dropped {
                                    remove(index, &mut alive, &mut out_of_view, &mut done);
                                }
                                entities.retain(|i, _| present.contains(i));
                                for es in &pe.entity_states {
                                    update(
                                        es.entity_index,
                                        &es.delta,
                                        &mut entities,
                                        &mut alive,
                                        &mut out_of_view,
                                        &mut done,
                                        &models,
                                    );
                                }
                            }
                            EngineMessage::SvcDeltaPacketEntities(pe) => {
                                for es in &pe.entity_states {
                                    if es.remove_entity {
                                        remove(
                                            es.entity_index,
                                            &mut alive,
                                            &mut out_of_view,
                                            &mut done,
                                        );
                                        entities.remove(&es.entity_index);
                                    } else if let Some(delta) = &es.delta {
                                        update(
                                            es.entity_index,
                                            delta,
                                            &mut entities,
                                            &mut alive,
                                            &mut out_of_view,
                                            &mut done,
                                            &models,
                                        );
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    done.extend(alive.into_values());
    done.extend(out_of_view.into_values());

    let name = std::path::Path::new(path)
        .file_stem()
        .map_or(path.to_string(), |s| s.to_string_lossy().into_owned());
    let mut c = Counts::default();
    for k in &kills {
        let is_rec = !hltv && recorder == Some(k.killer);
        c.kills += 1;
        c.rockets += u32::from(is_rocket_weapon(k.weapon));
        c.rec_kills += u32::from(is_rec);
        let near = k.last_death.is_some_and(|d| k.time - d <= 6.0);
        c.near_respawn += u32::from(near);
        c.before_by_bounds += u32::from(k.bounds_before);
        // The killer's projectile leaving the entity list nearest the kill.
        let found = done
            .iter()
            .filter(|p| p.owner == u32::from(k.killer) && p.first_seen <= k.time + 0.05)
            .filter_map(|p| {
                let g = p.gone? - k.time;
                (-GONE_BEFORE..=GONE_AFTER).contains(&g).then_some((g, p))
            })
            .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
        let Some((gap, p)) = found else {
            if list && (is_rec || hltv) {
                println!(
                    "# unlinked {name} t {:.2} killer {} victim {} weapon {}",
                    k.time, k.killer, k.victim, k.weapon
                );
                // What was there: projectiles gone within 2 s of the kill.
                for p in done
                    .iter()
                    .filter(|p| p.gone.is_some_and(|g| (g - k.time).abs() <= 2.0))
                {
                    println!(
                        "#   near: owner {} model {} seen {:.2} gone {:.2} at throw {}",
                        p.owner,
                        models_name(&models, p.model),
                        p.first_seen,
                        p.gone.unwrap_or(f32::NAN),
                        p.at_throw
                    );
                }
            }
            continue;
        };
        gone_gaps.push(gap);
        c.linked += 1;
        c.rec_linked += u32::from(is_rec);
        c.rockets_linked += u32::from(is_rocket_weapon(k.weapon));
        c.at_throw += u32::from(p.at_throw);
        let life = lives.get(&k.killer);
        let streak = life.map_or(0, |l| l.streak_of_throw(p.first_seen));
        // Seen first in a streak before the kill's: thrown in it or earlier,
        // whatever the throw's exact moment. Seen first in the kill's streak
        // but not at the throw: it may have flown into view later.
        let decided = p.at_throw || streak < k.deaths_by_kill;
        if !decided {
            continue;
        }
        c.decided += 1;
        c.rec_decided += u32::from(is_rec);
        c.near_respawn_decided += u32::from(near);
        let link_before = streak < k.deaths_by_kill;
        c.before_by_link += u32::from(link_before);
        if list && near && k.time > 0.0 {
            println!(
                "# near-respawn {name} t {:.2} killer {} weapon {} thrown {:.2} died {:.2} respawned {} gone {:+.2} link {}",
                k.time,
                k.killer,
                k.weapon,
                p.first_seen,
                k.last_death.unwrap_or(f32::NAN),
                k.respawned,
                gap,
                if link_before { "before" } else { "this life" },
            );
        }
        if streak + 1 < k.deaths_by_kill {
            println!(
                "# two lives back {name} t {:.2} killer {} thrown {:.2}",
                k.time, k.killer, p.first_seen
            );
        }
        if link_before != k.bounds_before {
            c.disagree += 1;
            c.rec_disagree += u32::from(is_rec);
            if list {
                println!(
                    "# disagree {name} t {:.2} killer {} weapon {} thrown {:.2} (at throw {}) last death {:?} link {} bounds {}",
                    k.time,
                    k.killer,
                    k.weapon,
                    p.first_seen,
                    p.at_throw,
                    k.last_death,
                    if link_before { "before" } else { "this life" },
                    if k.bounds_before {
                        "before"
                    } else {
                        "this life"
                    },
                );
            }
        }
    }
    println!(
        "{name}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        if hltv { "hltv" } else { "pov" },
        c.kills,
        c.rockets,
        c.linked,
        c.at_throw,
        c.decided,
        c.before_by_link,
        c.before_by_bounds,
        c.disagree,
        c.rec_kills,
        c.rec_linked,
        c.rec_decided,
        c.rec_disagree,
        c.near_respawn,
        c.near_respawn_decided,
    );
    Ok((c, hltv))
}

fn main() {
    let mut list = false;
    let mut paths = Vec::new();
    for a in std::env::args().skip(1) {
        if a == "--list" {
            list = true;
        } else {
            paths.push(a);
        }
    }
    if paths.is_empty() {
        eprintln!("usage: projectile_throw_probe [--list] <demo> [<demo> ...]");
        std::process::exit(2);
    }
    println!(
        "demo\tkind\tkills\trockets\tlinked\tat_throw\tdecided\tbefore_link\tbefore_bounds\tdisagree\trec_kills\trec_linked\trec_decided\trec_disagree\tnear_respawn\tnear_decided"
    );
    let (mut pov, mut hltv) = (Counts::default(), Counts::default());
    let mut gaps = Vec::new();
    for path in &paths {
        match probe(path, list, &mut gaps) {
            Ok((c, true)) => hltv.add(&c),
            Ok((c, false)) => pov.add(&c),
            Err(e) => eprintln!("{e}"),
        }
    }
    for (label, c) in [("TOTAL_POV", pov), ("TOTAL_HLTV", hltv)] {
        println!(
            "{label}\t-\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            c.kills,
            c.rockets,
            c.linked,
            c.at_throw,
            c.decided,
            c.before_by_link,
            c.before_by_bounds,
            c.disagree,
            c.rec_kills,
            c.rec_linked,
            c.rec_decided,
            c.rec_disagree,
            c.near_respawn,
            c.near_respawn_decided,
        );
        println!(
            "{label} rocket kills linked: {} of {}",
            c.rockets_linked, c.rockets
        );
    }
    // Removal of the linked projectile relative to the kill, binned.
    let edges = [-0.25, -0.05, 0.001, 0.05, 0.15, 0.5];
    let mut bins = [0u32; 7];
    for g in &gaps {
        bins[edges.iter().position(|e| g < e).unwrap_or(6)] += 1;
    }
    println!(
        "projectile gone minus kill, bins <-0.25 <-0.05 <0.001 <0.05 <0.15 <0.5 >=0.5: {bins:?}"
    );
}
