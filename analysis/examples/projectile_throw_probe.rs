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
//! of the matching kind (a grenade for a grenade kill, a rocket for a rocket
//! kill) owned by the killer that leaves the entity list close to the kill
//! (the explosion removes it), and reports:
//!
//! - how many kills link to one (all kills, and in a POV demo the recorder's
//!   own, the only ones its highlights show), and how many had more than one
//!   candidate;
//! - how many of those were seen at the throw (first seen within reach of the
//!   thrower) rather than only once they flew into the recording's view;
//! - the life the throw falls in against the one the bounds pick, and every
//!   kill where the two disagree.
//!
//! What it counts, and what it doesn't model:
//!
//! - A kill counts once per recording: six POV demos and the HLTV demo of one
//!   half count one grenade seven times. Byte-identical files are read once
//!   (`# duplicate` lines). For kills near a death the `--list` lines carry
//!   the map, killer, victim and weapon, so recordings of one moment can be
//!   grouped.
//! - Team kills are left out, as `kill.rs` leaves them out of streaks (teams
//!   from `PTeam`; a kill whose teams aren't both known counts).
//! - The bounds are `kill.rs`'s `fired_in_the_life_before` re-implemented on
//!   frame times and per slot: round resets (which open a new streak for
//!   everyone) and reconnects into another slot are not modelled.
//! - A projectile that leaves a POV recording's view and comes back with the
//!   same model and owner, away from its owner, within 6 s is taken for the
//!   same one. That can join two grenades, so the life is decided from the
//!   sighting that started its current stretch in view; the figures with the
//!   merged first sighting are printed beside it (`merged` columns).
//! - A demo whose frame times are all zero (some re-saved demos) has no
//!   usable clock: it prints `# zero frame times` and stays out of the totals.
//!
//!     cargo run --release -p analysis --example projectile_throw_probe -- [--list] <demo> [<demo> ...]
//!
//! Prints one TSV row per demo and the totals. `--list` adds a line per
//! unlinked kill (the recorder's in a POV demo, every one in an HLTV demo)
//! with the victim's position and the projectiles that left the entity list
//! within 2 s of it; one per linked kill landing within 6 s of the killer's
//! death; and one per disagreement with the bounds. A demo carrying
//! `svc_hltv` counts as HLTV. `# weapon` lines name every kill with weapon
//! id 15 or 16, which `dod/src/lib.rs` leaves unnamed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]

use analysis::fnv1a::fnv1a_hash;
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
/// A linked kill this soon after the killer's death is listed with `--list`.
const NEAR_DEATH: f32 = 6.0;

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

fn read_origin(delta: &Delta, origin: &mut [f32; 3]) {
    for (axis, name) in ["origin[0]", "origin[1]", "origin[2]"].iter().enumerate() {
        if let Some(v) = field_f32(delta, name) {
            origin[axis] = v;
        }
    }
}

fn is_projectile_weapon(weapon: u8) -> bool {
    matches!(weapon, 13 | 14 | 39 | 29..=31)
}

fn is_rocket_weapon(weapon: u8) -> bool {
    matches!(weapon, 29..=31)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Grenade,
    Rocket,
}

/// A grenade, of either side (a player can throw the other side's), or a
/// rocket, by its world model.
fn projectile_kind(model: &str) -> Option<Kind> {
    if ["w_grenade", "w_stick", "w_mills"]
        .iter()
        .any(|m| model.contains(m))
    {
        Some(Kind::Grenade)
    } else if ["w_bazooka_rocket", "w_pschreck_rocket", "w_piat_rocket"]
        .iter()
        .any(|m| model.contains(m))
    {
        Some(Kind::Rocket)
    } else {
        None
    }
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
    kind: Kind,
    owner: u32,
    /// First sighting, carried over a return into view.
    first_seen: f32,
    at_throw: bool,
    /// First sighting of the stretch in view it is in now (or ended in).
    stretch_seen: f32,
    stretch_at_throw: bool,
    gone: Option<f32>,
    last_origin: [f32; 3],
}

#[derive(Default, Clone, Copy, PartialEq)]
enum State {
    #[default]
    Unknown,
    Alive,
    Dead,
}

/// A player's mortality changes as `mortality.rs` makes them: (time, state).
#[derive(Default)]
struct Life {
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

struct Kill {
    time: f32,
    killer: u8,
    victim: u8,
    weapon: u8,
    team_kill: bool,
    bounds_before: bool,
    /// The killer had respawned after his last death when the kill landed.
    respawned: bool,
    deaths_by_kill: usize,
    last_death: Option<f32>,
    victim_origin: Option<[f32; 3]>,
}

/// Everything one pass over a demo collects: entities, projectiles, lives
/// and the projectile kills.
#[derive(Default)]
struct Tracker {
    hltv: bool,
    recorder: Option<u8>,
    map: String,
    max_time: f32,
    models: HashMap<u32, String>,
    /// Player names by entity index.
    names: HashMap<u8, String>,
    /// `PTeam`'s team byte by entity index.
    teams: HashMap<u8, u8>,
    entities: HashMap<u16, Ent>,
    alive: HashMap<u16, Projectile>,
    /// Removed projectiles, kept by index for a possible return into view.
    out_of_view: HashMap<u16, Projectile>,
    done: Vec<Projectile>,
    lives: HashMap<u8, Life>,
    kills: Vec<Kill>,
}

impl Tracker {
    fn read(bytes: &[u8], name: &str) -> Result<Self, String> {
        let demo = open_demo_from_bytes(bytes).map_err(|e| format!("cannot parse: {e:?}"))?;
        let mut t = Tracker::default();
        for entry in &demo.directory.entries {
            for frame in &entry.frames {
                let FrameData::NetworkMessage(bt) = &frame.frame_data else {
                    continue;
                };
                let MessageData::Parsed(msgs) = &bt.1.messages else {
                    continue;
                };
                t.max_time = t.max_time.max(frame.time);
                for m in msgs {
                    match m {
                        NetMessage::UserMessage(um) => {
                            let msg = String::from_utf8_lossy(&um.name);
                            let msg = msg.trim_end_matches('\0');
                            t.on_user_message(frame.time, msg, &um.data, name);
                        }
                        NetMessage::EngineMessage(em) => t.on_engine_message(frame.time, em),
                    }
                }
            }
        }
        let alive: Vec<Projectile> = t.alive.drain().map(|(_, p)| p).collect();
        t.done.extend(alive);
        let out: Vec<Projectile> = t.out_of_view.drain().map(|(_, p)| p).collect();
        t.done.extend(out);
        Ok(t)
    }

    fn on_user_message(&mut self, time: f32, msg: &str, data: &[u8], name: &str) {
        match (msg, data) {
            ("DeathMsg", [killer, victim, weapon, ..]) => {
                if matches!(weapon, 15 | 16) {
                    println!("# weapon {weapon} {name} t {time:.2}");
                }
                if *killer > 0 && killer != victim && is_projectile_weapon(*weapon) {
                    self.add_kill(time, *killer, *victim, *weapon);
                }
                self.lives
                    .entry(*victim)
                    .or_default()
                    .set(time, State::Dead);
            }
            ("PStatus", [player, 0, ..]) => {
                self.lives
                    .entry(*player)
                    .or_default()
                    .set(time, State::Alive);
            }
            ("PTeam", [player, team, ..]) => {
                self.teams.insert(*player, *team);
            }
            _ => {}
        }
    }

    fn add_kill(&mut self, time: f32, killer: u8, victim: u8, weapon: u8) {
        let team_kill = match (self.teams.get(&killer), self.teams.get(&victim)) {
            (Some(a), Some(b)) => a == b && (1..=2).contains(a),
            _ => false,
        };
        let victim_origin = self
            .entities
            .get(&u16::from(victim))
            .map(|e| e.origin)
            .filter(|o| *o != [0.0; 3]);
        let life = self.lives.entry(killer).or_default();
        self.kills.push(Kill {
            time,
            killer,
            victim,
            weapon,
            team_kill,
            bounds_before: life.bounds_say_before(time),
            respawned: life.changes.last().is_some_and(|(_, s)| *s == State::Alive),
            deaths_by_kill: life.deaths_by(f32::INFINITY),
            last_death: life
                .changes
                .iter()
                .rev()
                .find(|(_, s)| *s == State::Dead)
                .map(|(t, _)| *t),
            victim_origin,
        });
    }

    fn on_engine_message(&mut self, time: f32, em: &EngineMessage) {
        match em {
            EngineMessage::SvcServerInfo(si) => {
                self.recorder = Some(si.player_index + 1);
                let map = String::from_utf8_lossy(&si.map_file_name);
                self.map = clean(&map)
                    .trim_start_matches("maps/")
                    .trim_end_matches(".bsp")
                    .to_string();
            }
            EngineMessage::SvcHltv(_) => self.hltv = true,
            EngineMessage::SvcUpdateUserInfo(ui) => {
                let info = ui.user_info.to_str().unwrap_or_default();
                let mut parts = info.trim_matches(['\0', '\\']).split('\\');
                while let (Some(k), Some(v)) = (parts.next(), parts.next()) {
                    if k == "name" {
                        self.names.insert(ui.index + 1, v.to_string());
                    }
                }
            }
            // A POV recorder's own entity has no origin: the server sends it
            // in his clientdata instead.
            EngineMessage::SvcClientData(cd) => {
                if let Some(rec) = self.recorder {
                    let e = self.entities.entry(u16::from(rec)).or_default();
                    read_origin(&cd.client_data, &mut e.origin);
                }
            }
            EngineMessage::SvcResourceList(rl) => {
                for r in &rl.resources {
                    if r.type_.to_u8() == 2 {
                        self.models
                            .insert(r.index.to_u32(), clean(&r.name.get_string()).to_string());
                    }
                }
            }
            EngineMessage::SvcPacketEntities(pe) => {
                // A full packet: whatever it leaves out is gone.
                let present: Vec<u16> = pe.entity_states.iter().map(|es| es.entity_index).collect();
                let dropped: Vec<u16> = self
                    .alive
                    .keys()
                    .copied()
                    .filter(|i| !present.contains(i))
                    .collect();
                for index in dropped {
                    self.remove(index, time);
                }
                self.entities.retain(|i, _| present.contains(i));
                for es in &pe.entity_states {
                    self.update(es.entity_index, &es.delta, time);
                }
            }
            EngineMessage::SvcDeltaPacketEntities(pe) => {
                for es in &pe.entity_states {
                    if es.remove_entity {
                        self.remove(es.entity_index, time);
                        self.entities.remove(&es.entity_index);
                    } else if let Some(delta) = &es.delta {
                        self.update(es.entity_index, delta, time);
                    }
                }
            }
            _ => {}
        }
    }

    /// A projectile left the entity list: exploded, or out of view.
    fn remove(&mut self, index: u16, time: f32) {
        if let Some(mut p) = self.alive.remove(&index) {
            p.gone = Some(time);
            if let Some(old) = self.out_of_view.insert(index, p) {
                self.done.push(old);
            }
        }
    }

    fn update(&mut self, index: u16, delta: &Delta, time: f32) {
        let e = self.entities.entry(index).or_default();
        if let Some(v) = field_u32(delta, "modelindex") {
            e.model = v;
        }
        if let Some(v) = field_u32(delta, "owner") {
            e.owner = v;
        }
        read_origin(delta, &mut e.origin);
        let e = e.clone();
        if index <= 32 {
            return;
        }
        let Some(kind) = self.models.get(&e.model).and_then(|n| projectile_kind(n)) else {
            return;
        };
        if let Some(p) = self.alive.get_mut(&index) {
            if p.model == e.model {
                if p.owner == 0 {
                    p.owner = e.owner;
                }
                p.last_origin = e.origin;
                return;
            }
            // Another model at this index: a new entity.
            let mut old = self.alive.remove(&index).unwrap();
            old.gone = Some(time);
            self.done.push(old);
        }
        let near_owner = self
            .entities
            .get(&(e.owner as u16))
            .filter(|_| (1..=32).contains(&e.owner))
            .is_some_and(|o| distance(o.origin, e.origin) <= ARM_REACH);
        // Back into view after leaving it: taken for the same one, its
        // first sighting kept, a new stretch started.
        if let Some(old) = self.out_of_view.remove(&index) {
            let same = old.model == e.model
                && old.owner == e.owner
                && old.gone.is_some_and(|g| time - g <= RESUME_WITHIN)
                && !near_owner;
            if same {
                let mut p = old;
                p.gone = None;
                p.stretch_seen = time;
                p.stretch_at_throw = false;
                p.last_origin = e.origin;
                self.alive.insert(index, p);
                return;
            }
            self.done.push(old);
        }
        self.alive.insert(
            index,
            Projectile {
                model: e.model,
                kind,
                owner: e.owner,
                first_seen: time,
                at_throw: near_owner,
                stretch_seen: time,
                stretch_at_throw: near_owner,
                gone: None,
                last_origin: e.origin,
            },
        );
    }

    fn model_name(&self, index: u32) -> String {
        self.models
            .get(&index)
            .map(|m| m.rsplit('/').next().unwrap_or(m).to_string())
            .unwrap_or_else(|| format!("#{index}"))
    }

    fn name_of(&self, index: u8) -> String {
        self.names
            .get(&index)
            .map(|n| n.replace(char::is_whitespace, "_"))
            .unwrap_or_else(|| format!("#{index}"))
    }
}

#[derive(Default, Clone, Copy)]
struct Counts {
    kills: u32,
    team_kills: u32,
    rockets: u32,
    rockets_linked: u32,
    linked: u32,
    /// Linked kills with more than one candidate projectile.
    several_candidates: u32,
    at_throw: u32,
    /// Linked, and the throw's life is certain: seen at the throw, or first
    /// seen in a life before the kill's. From the current stretch's sighting.
    decided: u32,
    disagree: u32,
    /// The same from the first sighting carried over a return into view.
    decided_merged: u32,
    disagree_merged: u32,
    rec_kills: u32,
    rec_linked: u32,
    rec_decided: u32,
    /// Decided kills landing within 6 s of the killer's death, and of those
    /// the ones after his respawn.
    near_death: u32,
    after_respawn: u32,
    /// Of `near_death`: first seen before the death, in its update, or while
    /// the killer was dead.
    seen_before_death: u32,
    seen_at_death: u32,
    seen_while_dead: u32,
    two_lives_back: u32,
}

impl Counts {
    fn fields(&self) -> [u32; 20] {
        [
            self.kills,
            self.team_kills,
            self.rockets,
            self.rockets_linked,
            self.linked,
            self.several_candidates,
            self.at_throw,
            self.decided,
            self.disagree,
            self.decided_merged,
            self.disagree_merged,
            self.rec_kills,
            self.rec_linked,
            self.rec_decided,
            self.near_death,
            self.after_respawn,
            self.seen_before_death,
            self.seen_at_death,
            self.seen_while_dead,
            self.two_lives_back,
        ]
    }

    fn add(&mut self, o: &Counts) {
        self.kills += o.kills;
        self.team_kills += o.team_kills;
        self.rockets += o.rockets;
        self.rockets_linked += o.rockets_linked;
        self.linked += o.linked;
        self.several_candidates += o.several_candidates;
        self.at_throw += o.at_throw;
        self.decided += o.decided;
        self.disagree += o.disagree;
        self.decided_merged += o.decided_merged;
        self.disagree_merged += o.disagree_merged;
        self.rec_kills += o.rec_kills;
        self.rec_linked += o.rec_linked;
        self.rec_decided += o.rec_decided;
        self.near_death += o.near_death;
        self.after_respawn += o.after_respawn;
        self.seen_before_death += o.seen_before_death;
        self.seen_at_death += o.seen_at_death;
        self.seen_while_dead += o.seen_while_dead;
        self.two_lives_back += o.two_lives_back;
    }

    const HEADER: &'static str = "kills\tteam_kills\trockets\trockets_linked\tlinked\tseveral\tat_throw\tdecided\tdisagree\tdecided_merged\tdisagree_merged\trec_kills\trec_linked\trec_decided\tnear_death\tafter_respawn\tseen_before_death\tseen_at_death\tseen_while_dead\ttwo_back";

    fn row(&self) -> String {
        self.fields().map(|v| v.to_string()).join("\t")
    }
}

/// Links each projectile kill to the killer's projectile of the right kind
/// leaving the entity list nearest it, and compares the life it was thrown in
/// with the bounds'. Returns the counts and each link's removal-minus-kill.
fn link_kills(t: &Tracker, name: &str, list: bool) -> (Counts, Vec<f32>) {
    let mut c = Counts::default();
    let mut gaps = Vec::new();
    for k in &t.kills {
        if k.team_kill {
            c.team_kills += 1;
            continue;
        }
        let is_rec = !t.hltv && t.recorder == Some(k.killer);
        let rocket = is_rocket_weapon(k.weapon);
        c.kills += 1;
        c.rockets += u32::from(rocket);
        c.rec_kills += u32::from(is_rec);
        let want = if rocket { Kind::Rocket } else { Kind::Grenade };
        let candidates: Vec<(f32, &Projectile)> = t
            .done
            .iter()
            .filter(|p| {
                p.owner == u32::from(k.killer) && p.kind == want && p.first_seen <= k.time + 0.05
            })
            .filter_map(|p| {
                let g = p.gone? - k.time;
                (-GONE_BEFORE..=GONE_AFTER).contains(&g).then_some((g, p))
            })
            .collect();
        let Some(&(gap, p)) = candidates
            .iter()
            .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
        else {
            if list && (is_rec || t.hltv) {
                print_unlinked(t, name, k);
            }
            continue;
        };
        gaps.push(gap);
        c.linked += 1;
        c.several_candidates += u32::from(candidates.len() > 1);
        c.rockets_linked += u32::from(rocket);
        c.rec_linked += u32::from(is_rec);
        c.at_throw += u32::from(p.stretch_at_throw);
        let life = t.lives.get(&k.killer);
        let streak_at = |seen: f32| life.map_or(0, |l| l.streak_of_throw(seen));

        let merged = streak_at(p.first_seen);
        if p.at_throw || merged < k.deaths_by_kill {
            c.decided_merged += 1;
            c.disagree_merged += u32::from((merged < k.deaths_by_kill) != k.bounds_before);
        }

        // Seen first in a streak before the kill's: thrown in it or earlier,
        // whatever the throw's exact moment. Seen first in the kill's streak
        // but not at the throw: it may have flown into view later.
        let streak = streak_at(p.stretch_seen);
        if !(p.stretch_at_throw || streak < k.deaths_by_kill) {
            continue;
        }
        c.decided += 1;
        c.rec_decided += u32::from(is_rec);
        let link_before = streak < k.deaths_by_kill;
        c.two_lives_back += u32::from(streak + 1 < k.deaths_by_kill);
        if let Some(death) = k.last_death.filter(|d| k.time - d <= NEAR_DEATH) {
            c.near_death += 1;
            c.after_respawn += u32::from(k.respawned);
            if p.stretch_seen < death {
                c.seen_before_death += 1;
            } else if p.stretch_seen == death {
                c.seen_at_death += 1;
            } else {
                c.seen_while_dead += 1;
            }
            if list {
                println!(
                    "# near-death {name} map {} t {:.2} killer {} victim {} weapon {} thrown {:.2} died {:.2} respawned {} gone {:+.2} link {}",
                    t.map,
                    k.time,
                    t.name_of(k.killer),
                    t.name_of(k.victim),
                    k.weapon,
                    p.stretch_seen,
                    death,
                    k.respawned,
                    gap,
                    if link_before { "before" } else { "this life" },
                );
            }
        }
        if link_before != k.bounds_before {
            c.disagree += 1;
            if list {
                println!(
                    "# disagree {name} t {:.2} killer {} weapon {} thrown {:.2} (at throw {}) last death {:?} link {} bounds {}",
                    k.time,
                    k.killer,
                    k.weapon,
                    p.stretch_seen,
                    p.stretch_at_throw,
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
    (c, gaps)
}

/// An unlinked kill, with what was there: the projectiles that left the
/// entity list within 2 s of it, their owners, and how far from the victim
/// they were last seen.
fn print_unlinked(t: &Tracker, name: &str, k: &Kill) {
    println!(
        "# unlinked {name} t {:.2} killer {} victim {} weapon {} victim_at {:?}",
        k.time, k.killer, k.victim, k.weapon, k.victim_origin
    );
    for p in t
        .done
        .iter()
        .filter(|p| p.gone.is_some_and(|g| (g - k.time).abs() <= 2.0))
    {
        println!(
            "#   near: owner {} model {} seen {:.2} gone {:.2} at throw {} from victim {}",
            p.owner,
            t.model_name(p.model),
            p.first_seen,
            p.gone.unwrap_or(f32::NAN),
            p.at_throw,
            k.victim_origin.map_or("?".to_string(), |v| format!(
                "{:.0}",
                distance(v, p.last_origin)
            ))
        );
    }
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
    println!("demo\tkind\t{}", Counts::HEADER);
    let (mut pov, mut hltv) = (Counts::default(), Counts::default());
    let (mut pov_demos, mut hltv_demos) = (0u32, 0u32);
    let mut gaps = Vec::new();
    let mut seen: HashMap<u64, String> = HashMap::new();
    for path in &paths {
        let name = std::path::Path::new(path)
            .file_stem()
            .map_or(path.clone(), |s| s.to_string_lossy().into_owned());
        let Ok(bytes) = std::fs::read(path) else {
            eprintln!("read {path} failed");
            continue;
        };
        let hash = fnv1a_hash(&bytes);
        if let Some(first) = seen.get(&hash) {
            println!("# duplicate {name} of {first}");
            continue;
        }
        seen.insert(hash, name.clone());
        let tracker = match Tracker::read(&bytes, &name) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("parse {name}: {}", e.lines().next().unwrap_or_default());
                continue;
            }
        };
        if tracker.max_time < 1.0 {
            println!("# zero frame times {name}");
            continue;
        }
        // Who recorded it, and where: to count recorders and matches.
        let recorder = match tracker.recorder {
            Some(r) if !tracker.hltv => tracker.name_of(r),
            _ => "-".to_string(),
        };
        println!("# demo {name} map {} recorder {recorder}", tracker.map);
        let (c, demo_gaps) = link_kills(&tracker, &name, list);
        let kind = if tracker.hltv { "hltv" } else { "pov" };
        println!("{name}\t{kind}\t{}", c.row());
        gaps.extend(demo_gaps);
        if tracker.hltv {
            hltv.add(&c);
            hltv_demos += 1;
        } else {
            pov.add(&c);
            pov_demos += 1;
        }
    }
    println!("TOTAL_POV\t{pov_demos}\t{}", pov.row());
    println!("TOTAL_HLTV\t{hltv_demos}\t{}", hltv.row());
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
