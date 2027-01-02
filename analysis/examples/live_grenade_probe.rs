//! Does a recording show who picked up a live grenade, and that the next one
//! thrown is the same one?
//!
//! For `ds_spec_grenade_cam`, which stays with one grenade from its first
//! throw to its blast: a player who primes a grenade rolls it out, which
//! lights its fuse, catches it with USE and throws it again, and anyone else
//! in reach can pick a live one up too. In the recording the grenade entity
//! leaves, and another appears later.
//!
//! Every thrown grenade (`w_grenade`, `w_stick`, `w_mills`) that leaves the
//! recording ended one of these ways:
//!
//! - **blast**: `events/effects/explosion.sc` with the grenade's own entity,
//!   in the update it left in;
//! - **blast later**: the same, but the recording stopped being sent the
//!   grenade some time before;
//! - **pickup**: `items/weaponpickup.wav` played on a player within reach, or
//!   on the recorder of a POV demo, who has no place in it;
//! - **lost**: none of these.
//!
//! A grenade can also be left out for a while and come back, under the same
//! number and owner: that is one grenade with a gap. A recording whose clock
//! starts again is read as two.
//!
//! After a pickup it follows the holder: their next grenade, or the blast in
//! their hand. The fuse is the proof that it is the same one: from the first
//! throw to the blast is the same time for every grenade that never changed
//! hands, so a chain that ends at that age was one grenade.
//!
//! Only a grenade with the throw sound as it appears is known to be seen from
//! its first throw. The others were already out (a second throw whose first
//! one was missed, or a POV demo coming within sight of one), so their ages
//! are counted apart.
//!
//! Last, it puts the hook's own rules (`spectator_grenade/ride.rs`) on every
//! grenade seen from its first throw, and counts how each ride ends. One that
//! ends at a blast at another age than the fuse's followed the wrong grenade.
//!
//!     cargo run --release -p analysis --example live_grenade_probe -- <demo or folder>... [--list]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]

use analysis::entity_replay::{EntityFields, EntityReplay, field, field_f32};
use dem::bit::BitSliceCast;
use dem::open_demo_from_bytes;
use dem::types::{Delta, EngineMessage, FrameData, MessageData, NetMessage};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[path = "../../goldsrc-hooks/src/spectator_grenade/ride.rs"]
#[allow(dead_code, reason = "the hook uses the rest")]
mod ride;

/// How far from a grenade a player's origin can be when they pick it up.
const REACH: f32 = 128.0;
/// Two updates this close are the same moment (a sound can come one early).
const SAME_MOMENT: f64 = 0.06;
/// No grenade lives longer than this after its first throw.
const LONGEST_FUSE: f64 = 7.0;
/// From the first throw to the blast, for a blast nothing else ties to the
/// grenade (one that went off in the hand).
const FUSE: std::ops::RangeInclusive<f64> = 4.5..=5.6;
/// A freed entity's number is given out again only after this long: one back
/// later and beside its thrower is their next grenade.
const NUMBER_RESTS: f64 = 0.5;
/// How far a grenade gets between the recording losing it and its blast.
const UNSEEN_REACH: f32 = 400.0;
/// How long a player is taken for dead after their `DeathMsg`.
const DEAD: f64 = 3.0;
/// The clock going back by more than this starts the recording again.
const CLOCK_RESTART: f64 = 1.0;

#[derive(Clone, Default)]
struct Ent {
    model: u32,
    owner: u32,
    held: u32,
    origin: [f32; 3],
}

fn u32_of(v: &[u8]) -> Option<u32> {
    v.get(..4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

impl EntityFields for Ent {
    fn apply(&mut self, delta: &Delta) {
        for (name, slot) in [
            ("modelindex\0", &mut self.model),
            ("owner\0", &mut self.owner),
            ("weaponmodel\0", &mut self.held),
        ] {
            if let Some(v) = field(delta, name).and_then(u32_of) {
                *slot = v;
            }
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

fn clean(name: &str) -> String {
    name.trim_matches(|c: char| c == '\0' || c.is_whitespace())
        .to_string()
}

fn is_grenade(model: &str) -> bool {
    ["w_grenade", "w_stick", "w_mills"]
        .iter()
        .any(|m| model.contains(m))
}

fn is_held_grenade(model: &str) -> bool {
    ["p_grenade", "p_stick", "p_mills"]
        .iter()
        .any(|m| model.contains(m))
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f32>()
        .sqrt()
}

/// One grenade entity from its first update to its last.
struct Flight {
    entity: u16,
    owner: u32,
    from: f64,
    gone: f64,
    end: [f32; 3],
    /// Each time it was left out and came back: for how long.
    gaps: Vec<f64>,
    /// Every player in the last update: number, origin, held model.
    players: Vec<(u32, [f32; 3], String)>,
}

#[derive(Default)]
struct Read {
    hltv: bool,
    flights: Vec<Flight>,
    /// Blasts: time, entity, where.
    blasts: Vec<(f64, u32, [f32; 3])>,
    /// Pickup sounds: time, player.
    pickups: Vec<(f64, u32)>,
    /// Throw sounds: time, player.
    throws: Vec<(f64, u32)>,
    /// Grenades as they appear: time, entity, thrower.
    opened: Vec<(f64, u16, u32)>,
    /// What each player holds, at every change: time, player, a grenade.
    hands: Vec<(f64, u32, bool)>,
    /// The recording player's number (an HLTV demo's is the proxy's).
    recorder: u32,
    /// How many player slots the server has: every higher number is a thing's,
    /// a grenade's too (17 on a server of 16 or fewer).
    slots: u16,
    deaths: Vec<(f64, u32)>,
    /// Player number to team, as the last `PTeam` said.
    teams: Vec<(f64, u32, u8)>,
    /// Rides under way, and how each one that is over went: from when, and
    /// everything that happened.
    riding: Vec<(f64, ride::Ride, Vec<ride::News>)>,
    /// First throws the recording hasn't shown in the air yet: from when, by
    /// whom, and the rules waiting for them.
    unseen: Vec<(f64, u32, ride::Ride)>,
    rides: Vec<(f64, Vec<ride::News>)>,
}

/// Everything a recording says of its grenades, one part for each start of its
/// clock.
fn read(bytes: &[u8]) -> Option<Vec<Read>> {
    let demo = open_demo_from_bytes(bytes).ok()?;
    let mut replay: EntityReplay<Ent> = EntityReplay::new(1..=2047);
    let mut models: HashMap<u32, String> = HashMap::new();
    let mut sounds: HashMap<u32, String> = HashMap::new();
    let mut events: HashMap<u32, String> = HashMap::new();
    let mut open: HashMap<u16, Flight> = HashMap::new();
    let mut out = Read::default();
    let mut parts = Vec::new();
    let mut clock = 0.0f64;
    for frame in demo.directory.entries.iter().flat_map(|e| &e.frames) {
        let FrameData::NetworkMessage(bt) = &frame.frame_data else {
            continue;
        };
        replay.begin_frame(bt.1.sequence_info.incoming_sequence);
        let MessageData::Parsed(messages) = &bt.1.messages else {
            continue;
        };
        let mut updated = false;
        for m in messages {
            let em = match m {
                NetMessage::UserMessage(um) => {
                    let name = clean(&String::from_utf8_lossy(&um.name));
                    match (name.as_str(), um.data.as_slice()) {
                        ("DeathMsg", [_, victim, ..]) => {
                            out.deaths.push((clock, u32::from(*victim)));
                        }
                        ("PTeam", [player, team, ..]) => {
                            out.teams.push((clock, u32::from(*player), *team));
                        }
                        _ => {}
                    }
                    continue;
                }
                NetMessage::EngineMessage(em) => em,
            };
            match &**em {
                EngineMessage::SvcTime(t) => {
                    let now = f64::from(t.time);
                    if now < clock - CLOCK_RESTART {
                        open.clear();
                        let next = Read {
                            hltv: out.hltv,
                            recorder: out.recorder,
                            slots: out.slots,
                            ..Read::default()
                        };
                        parts.push(std::mem::replace(&mut out, next));
                    }
                    clock = now;
                }
                EngineMessage::SvcHltv(_) => out.hltv = true,
                EngineMessage::SvcServerInfo(info) => {
                    replay.reset(1..=2047);
                    out.recorder = u32::from(info.player_index) + 1;
                    out.slots = u16::from(info.max_players);
                }
                EngineMessage::SvcResourceList(rl) => {
                    for r in &rl.resources {
                        let into = match r.type_.to_u8() {
                            0 => &mut sounds,
                            2 => &mut models,
                            5 => &mut events,
                            _ => continue,
                        };
                        into.insert(r.index.to_u32(), clean(&r.name.get_string()));
                    }
                }
                EngineMessage::SvcSound(s) => {
                    let index = s
                        .sound_index_long
                        .as_ref()
                        .or(s.sound_index_short.as_ref())
                        .map(|b| b.to_u32());
                    let player = s.entity_index.to_u32();
                    match index.and_then(|i| sounds.get(&i)) {
                        Some(n) if n.contains("weaponpickup") => {
                            out.pickups.push((clock, player));
                            for (_, ride, _) in &mut out.riding {
                                ride.note_pickup(player as i32);
                            }
                            for (_, _, ride) in &mut out.unseen {
                                ride.note_pickup(player as i32);
                            }
                        }
                        Some(n) if n.contains("grenthrow") => {
                            out.throws.push((clock, player));
                            for (_, ride, _) in &mut out.riding {
                                ride.note_throw(player as i32);
                            }
                            let mut ride = ride::Ride::new();
                            ride.note_throw(player as i32);
                            out.unseen.push((clock, player, ride));
                        }
                        _ => {}
                    }
                }
                EngineMessage::SvcEvent(e) => {
                    for event in &e.events {
                        let Some(delta) = &event.delta else { continue };
                        if !events
                            .get(&event.event_index.to_u32())
                            .is_some_and(|n| n.contains("explosion"))
                        {
                            continue;
                        }
                        let entity = field(delta, "entindex\0").and_then(u32_of).unwrap_or(0);
                        let at = ["origin[0]\0", "origin[1]\0", "origin[2]\0"]
                            .map(|n| field(delta, n).and_then(field_f32).unwrap_or(0.0));
                        out.blasts.push((clock, entity, at));
                        for (_, ride, _) in &mut out.riding {
                            ride.note_blast(entity as i32, at);
                        }
                    }
                }
                _ => {}
            }
            updated |= replay.apply(em);
        }
        if !updated {
            continue;
        }
        follow(&mut open, &mut out, replay.entities(), &models, clock);
        ride_on(&mut out, replay.entities(), &models, clock);
    }
    parts.push(out);
    let hltv = parts.iter().any(|part| part.hltv);
    for part in &mut parts {
        part.hltv = hltv;
        part.flights.sort_by(|a, b| a.from.total_cmp(&b.from));
    }
    Some(parts)
}

/// Whether `player` stands within reach of `at`, or has no place.
fn beside(players: &[(u32, [f32; 3], String)], player: u32, at: [f32; 3]) -> bool {
    players
        .iter()
        .find(|(n, ..)| *n == player)
        .is_none_or(|(_, origin, _)| apart(*origin, at) <= REACH)
}

/// Opens, moves and closes the grenades of one update.
fn follow(
    open: &mut HashMap<u16, Flight>,
    out: &mut Read,
    entities: &[(u16, Ent)],
    models: &HashMap<u32, String>,
    clock: f64,
) {
    let players: Vec<(u32, [f32; 3], String)> = entities
        .iter()
        .filter(|(i, p)| *i <= out.slots && p.origin != [0.0; 3])
        .map(|(i, p)| {
            let held = models.get(&p.held).cloned().unwrap_or_default();
            (u32::from(*i), p.origin, held)
        })
        .collect();
    for (player, _, held) in &players {
        let grenade = is_held_grenade(held);
        let before = out.hands.iter().rfind(|(_, p, _)| p == player);
        if before.map(|(.., was)| *was) != Some(grenade) {
            out.hands.push((clock, *player, grenade));
        }
    }
    let mut present = Vec::new();
    for (index, e) in entities {
        if *index <= out.slots || !models.get(&e.model).is_some_and(|m| is_grenade(m)) {
            continue;
        }
        present.push(*index);
        if open.get(index).is_some_and(|f| f.owner != e.owner) {
            let mut old = open.remove(index).expect("just seen");
            old.gone = clock;
            out.flights.push(old);
        }
        let flight = open.entry(*index).or_insert_with(|| {
            let back = out.flights.iter().rposition(|f| {
                f.entity == *index
                    && f.owner == e.owner
                    && clock - f.from <= LONGEST_FUSE
                    && (clock - f.gone < NUMBER_RESTS || !beside(&players, e.owner, e.origin))
                    && end_of(out, f) == End::Lost
            });
            let back = back.map(|at| {
                let mut flight = out.flights.remove(at);
                flight.gaps.push(clock - flight.gone);
                flight
            });
            if back.is_none() {
                out.opened.push((clock, *index, e.owner));
            }
            back.unwrap_or(Flight {
                entity: *index,
                owner: e.owner,
                from: clock,
                gone: 0.0,
                end: e.origin,
                gaps: Vec::new(),
                players: Vec::new(),
            })
        });
        flight.end = e.origin;
        flight.players.clone_from(&players);
    }
    let left: Vec<u16> = open
        .keys()
        .copied()
        .filter(|i| !present.contains(i))
        .collect();
    for index in left {
        let mut flight = open.remove(&index).expect("key just listed");
        flight.gone = clock;
        // The update that takes it away is the one the holder is seen in.
        flight.players.clone_from(&players);
        out.flights.push(flight);
    }
}

/// Starts a ride on every grenade just thrown for the first time, and takes
/// the others one update on.
fn ride_on(out: &mut Read, entities: &[(u16, Ent)], models: &HashMap<u32, String>, clock: f64) {
    // One can come an update after its throw sound, or before.
    let fresh = |t: f64| clock - t <= SAME_MOMENT;
    let new: Vec<(u16, u32)> = out
        .opened
        .extract_if(.., |(opened, _, owner)| {
            out.throws
                .iter()
                .any(|(t, p)| p == owner && (t - *opened).abs() <= SAME_MOMENT)
        })
        .map(|(_, index, owner)| (index, owner))
        .collect();
    out.opened.retain(|(opened, ..)| fresh(*opened));
    if out.riding.is_empty() && new.is_empty() && out.unseen.is_empty() {
        return;
    }
    let (mut grenades, mut people) = (Vec::new(), Vec::new());
    for (index, e) in entities {
        let is_player = *index <= out.slots;
        let (index, owner) = (i32::from(*index), e.owner as i32);
        if is_player {
            let dead = out
                .deaths
                .iter()
                .any(|(t, p)| *p as i32 == index && (0.0..DEAD).contains(&(clock - t)));
            people.push(ride::Person {
                index,
                origin: (e.origin != [0.0; 3]).then_some(e.origin),
                looking: [0.0; 2],
                holds_grenade: !dead && models.get(&e.held).is_some_and(|m| is_held_grenade(m)),
            });
        } else if models.get(&e.model).is_some_and(|m| is_grenade(m)) {
            grenades.push(ride::Grenade {
                index,
                owner,
                drawn: e.origin,
                newest: e.origin,
            });
        }
    }
    let recorder = out.recorder;
    for (index, owner) in new {
        let only: Vec<ride::Grenade> = grenades
            .iter()
            .filter(|g| g.index == i32::from(index))
            .copied()
            .collect();
        let whose = ride::Whose::Player(i32::try_from(owner).ok());
        let mut ride = ride::Ride::new();
        ride.step(&frame(clock, whose, &only, &people, recorder));
        out.riding.push((clock, ride, Vec::new()));
    }
    // A first throw the recording never shows in the air.
    for (from, player, mut ride) in std::mem::take(&mut out.unseen) {
        let whose = ride::Whose::Player(i32::try_from(player).ok());
        let theirs = |g: &ride::Grenade| whose == ride::Whose::Player(Some(g.owner));
        if grenades.iter().any(theirs) || clock - from > ride::GAP_SECONDS + SAME_MOMENT {
            continue;
        }
        ride.step(&frame(clock, whose, &[], &people, recorder));
        if ride.waits() {
            out.unseen.push((from, player, ride));
        } else {
            out.riding.push((from, ride, Vec::new()));
        }
    }
    for (_, ride, news) in &mut out.riding {
        let whose = ride::Whose::Player(None);
        ride.step(&frame(clock, whose, &grenades, &people, recorder));
        // The hook moves the view with the hand; the holder's place will do.
        let holder = ride.holder().and_then(|by| {
            people
                .iter()
                .find(|p| p.index == by && p.holds_grenade)
                .and_then(|p| p.origin)
        });
        if let Some(at) = holder {
            ride.held_at(at, [0.0; 2]);
        }
        news.extend(ride.take_news());
    }
    let over = |news: &[ride::News]| {
        matches!(
            news.last(),
            Some(
                ride::News::WentOff { .. }
                    | ride::News::EndedUnseen { .. }
                    | ride::News::Lost { .. }
            )
        )
    };
    for (from, _, news) in out.riding.extract_if(.., |(.., news)| over(news)) {
        out.rides.push((from, news));
    }
}

fn frame<'a>(
    time: f64,
    whose: ride::Whose,
    grenades: &'a [ride::Grenade],
    people: &'a [ride::Person],
    recorder: u32,
) -> ride::Frame<'a> {
    ride::Frame {
        time,
        whose,
        grenades,
        people,
        recorder: i32::try_from(recorder).ok(),
        viewer: None,
        sounds_heard: true,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum End {
    Blast,
    /// Its blast came at this time, after the recording lost it.
    BlastLater(f64),
    /// Picked up by this player.
    Pickup(u32),
    Lost,
}

fn end_of(r: &Read, f: &Flight) -> End {
    if r.blasts
        .iter()
        .any(|(t, e, _)| (t - f.gone).abs() <= SAME_MOMENT && *e == u32::from(f.entity))
    {
        return End::Blast;
    }
    let near = |p: u32| {
        f.players
            .iter()
            .find(|(i, ..)| *i == p)
            .map(|(_, at, _)| apart(*at, f.end))
    };
    let pickup = r
        .pickups
        .iter()
        .filter(|(t, _)| (t - f.gone).abs() <= SAME_MOMENT)
        .map(|(_, p)| (*p, near(*p)))
        // A POV demo has no place for its recorder.
        .filter(|(p, d)| d.map_or(*p == r.recorder, |d| d <= REACH))
        .min_by(|a, b| a.1.unwrap_or(REACH).total_cmp(&b.1.unwrap_or(REACH)))
        .map(|(p, _)| End::Pickup(p));
    let later = || {
        r.blasts
            .iter()
            .find(|(t, e, at)| {
                *t > f.gone
                    && *t - f.from <= LONGEST_FUSE
                    && *e == u32::from(f.entity)
                    // Further off, the number has gone to another grenade.
                    && apart(*at, f.end) <= UNSEEN_REACH
            })
            .map(|(t, ..)| End::BlastLater(*t))
    };
    pickup.or_else(later).unwrap_or(End::Lost)
}

/// Whether the throw sound came as the grenade appeared: a first throw.
fn first_thrown(r: &Read, f: &Flight) -> bool {
    r.throws
        .iter()
        .any(|(t, p)| *p == f.owner && (t - f.from).abs() <= SAME_MOMENT)
}

/// The longest `player` was seen with something else in hand between two
/// times.
fn longest_without(r: &Read, player: u32, from: f64, to: f64) -> f64 {
    let mut longest = 0.0f64;
    let mut since = None;
    for (t, p, grenade) in &r.hands {
        if *p != player || *t > to {
            continue;
        }
        if let Some(start) = since.take() {
            longest = longest.max(t - start);
        }
        if !grenade {
            since = Some(t.max(from));
        }
    }
    since.map_or(longest, |start| longest.max(to - start))
}

/// Counts by name, printed in order.
#[derive(Default)]
struct Tally(BTreeMap<String, u32>);

impl Tally {
    fn add(&mut self, what: impl Into<String>) {
        *self.0.entry(what.into()).or_default() += 1;
    }
}

#[derive(Default)]
struct Found {
    tally: Tally,
    /// First throw to blast, never picked up; and through pickups.
    plain: Vec<f64>,
    passed: Vec<f64>,
    /// The same, for one already out when it was first seen.
    seen_late: Vec<f64>,
    /// The longest a holder had something else in hand before the next throw.
    empty: Vec<f64>,
    /// Seconds held, per pickup that was thrown again.
    held: Vec<f64>,
    /// How long after the recording lost it a grenade's blast came, and how
    /// far from where it was last.
    late: Vec<f64>,
    late_far: Vec<f64>,
    /// How long grenades were left out for before they came back.
    gaps: Vec<f64>,
    /// Ages at the end of grenades seen from their first throw and lost.
    lost: Vec<f64>,
}

fn team(r: &Read, player: u32, at: f64) -> Option<u8> {
    r.teams
        .iter()
        .rfind(|(t, p, _)| *p == player && *t <= at)
        .map(|(_, _, team)| *team)
}

fn survey(name: &str, r: &Read, list: bool, found: &mut Found) {
    let kind = if r.hltv { "HLTV" } else { "POV" };
    for f in &r.flights {
        found.gaps.extend(&f.gaps);
    }
    for (from, news) in &r.rides {
        let how = match news.last() {
            Some(ride::News::WentOff { heard: false, .. }) => "the fuse, no blast in the demo",
            Some(ride::News::WentOff { age, .. }) if FUSE.contains(age) => "its blast",
            Some(ride::News::WentOff { .. }) => "a blast at the wrong age",
            Some(ride::News::Lost { .. }) => "lost",
            _ => "never thrown again",
        };
        found.tally.add(format!("{kind} ride ends with: {how}"));
        if matches!(news[..], [ride::News::TakenInHand { .. }, ..]) {
            found.tally.add(format!(
                "{kind} ride from a throw never seen ends with: {how}"
            ));
        }
        let expected = how == "its blast" || how.starts_with("the fuse");
        if list || !expected {
            println!("{kind} ride {name} {from:.2}: {how} -- {news:?}");
        }
    }
    let ends: Vec<End> = r.flights.iter().map(|f| end_of(r, f)).collect();
    // Which flight each was picked up from, so a chain starts at its first.
    let mut continues = vec![false; r.flights.len()];
    let mut next_of = vec![None; r.flights.len()];
    for (i, f) in r.flights.iter().enumerate() {
        let End::Pickup(holder) = ends[i] else {
            continue;
        };
        next_of[i] = r.flights.iter().enumerate().skip(i + 1).find_map(|(j, n)| {
            (n.owner == holder && n.from >= f.gone - 0.001 && n.from - f.gone < LONGEST_FUSE)
                .then_some(j)
        });
        if let Some(j) = next_of[i] {
            continues[j] = true;
        }
    }
    for (i, first) in r.flights.iter().enumerate() {
        match ends[i] {
            End::Blast => found.tally.add(format!("{kind} grenade: blast")),
            End::BlastLater(t) => {
                found.tally.add(format!("{kind} grenade: blast later"));
                found.late.push(t - first.gone);
                let blast = r
                    .blasts
                    .iter()
                    .find(|(at, e, _)| *at == t && *e == u32::from(first.entity));
                found
                    .late_far
                    .extend(blast.map(|(.., at)| f64::from(apart(*at, first.end))));
            }
            End::Lost => {
                found.tally.add(format!("{kind} grenade: lost"));
                let taken = r.pickups.iter().any(|(t, p)| {
                    (first.gone + SAME_MOMENT..first.from + LONGEST_FUSE).contains(t)
                        && first.players.iter().any(|(n, at, h)| {
                            n == p && is_held_grenade(h) && apart(*at, first.end) <= 2.0 * REACH
                        })
                });
                if taken {
                    found
                        .tally
                        .add(format!("{kind} lost, and a pickup near it later"));
                }
            }
            End::Pickup(p) => {
                let whose = if p == first.owner {
                    "the thrower"
                } else if team(r, p, first.gone) == team(r, first.owner, first.gone)
                    && team(r, p, first.gone).is_some()
                {
                    "a teammate"
                } else {
                    "someone else, not known to be a teammate"
                };
                found.tally.add(format!("{kind} picked up by {whose}"));
                let nearest = first
                    .players
                    .iter()
                    .min_by(|a, b| apart(a.1, first.end).total_cmp(&apart(b.1, first.end)))
                    .map(|(n, ..)| *n);
                found.tally.add(format!(
                    "{kind} pickup: the nearest player {} the sound's",
                    if nearest == Some(p) { "is" } else { "is not" }
                ));
                let held = first.players.iter().find(|(n, ..)| *n == p).map_or(
                    "not in the recording",
                    |(_, _, h)| {
                        if is_held_grenade(h) {
                            "a grenade"
                        } else {
                            "something else"
                        }
                    },
                );
                if let Some(next) = next_of[i].map(|j| &r.flights[j])
                    && first.players.iter().any(|(n, ..)| *n == p)
                {
                    found
                        .empty
                        .push(longest_without(r, p, first.gone, next.from));
                }
                found.tally.add(format!(
                    "{kind} in the holder's hand in that update: {held}"
                ));
            }
        }
        if continues[i] {
            continue;
        }
        chain(name, kind, r, (i, &ends, &next_of), list, found);
    }
}

/// Follows one grenade from its first throw to the end of what is known.
fn chain(
    name: &str,
    kind: &str,
    r: &Read,
    (start, ends, next_of): (usize, &[End], &[Option<usize>]),
    list: bool,
    found: &mut Found,
) {
    let lit = r.flights[start].from;
    let from_the_throw = first_thrown(r, &r.flights[start]);
    let mut at = start;
    let mut told = vec![format!(
        "{} by {}",
        r.flights[at].entity, r.flights[at].owner
    )];
    let outcome = loop {
        let f = &r.flights[at];
        match ends[at] {
            End::Blast => break ("blast", Some(f.gone)),
            End::BlastLater(t) => break ("blast", Some(t)),
            End::Lost => {
                if from_the_throw {
                    found.lost.push(f.gone - lit);
                }
                break ("lost in flight", None);
            }
            End::Pickup(holder) => {
                told.push(format!("{:.2} picked up by {holder}", f.gone - lit));
                let dead = r
                    .deaths
                    .iter()
                    .find(|(t, v)| *v == holder && *t >= f.gone && *t - lit < LONGEST_FUSE)
                    .map(|(t, _)| *t);
                // A blast that names no grenade still in the recording.
                let in_hand = r.blasts.iter().find(|(t, e, _)| {
                    *t >= f.gone
                        && FUSE.contains(&(*t - lit))
                        && !r
                            .flights
                            .iter()
                            .any(|g| u32::from(g.entity) == *e && (g.gone - t).abs() <= SAME_MOMENT)
                });
                match next_of[at].map(|j| (j, &r.flights[j])) {
                    Some((j, n)) if n.from - lit < LONGEST_FUSE => {
                        found.held.push(n.from - f.gone);
                        let sound = r
                            .throws
                            .iter()
                            .any(|(t, p)| *p == holder && (t - n.from).abs() <= SAME_MOMENT);
                        found.tally.add(format!(
                            "{kind} thrown again {} the throw sound",
                            if sound { "with" } else { "without" }
                        ));
                        found.tally.add(format!(
                            "{kind} thrown again under {} entity number",
                            if n.entity == f.entity {
                                "the same"
                            } else {
                                "another"
                            }
                        ));
                        told.push(format!(
                            "{:.2} {} by {}{}",
                            n.from - lit,
                            n.entity,
                            n.owner,
                            if sound { " (sound)" } else { "" }
                        ));
                        at = j;
                    }
                    _ => {
                        break match (in_hand, dead) {
                            (Some((t, ..)), _) => ("blast, no grenade seen", Some(*t)),
                            (None, Some(_)) => ("holder died, no grenade seen", None),
                            _ => ("never seen again", None),
                        };
                    }
                }
            }
        }
    };
    let changed_hands = at != start || matches!(ends[start], End::Pickup(_));
    found.tally.add(format!(
        "{kind} {} {} ends: {}",
        if from_the_throw {
            "seen from its first throw,"
        } else {
            "first seen already out,"
        },
        if changed_hands {
            "picked up,"
        } else {
            "never picked up,"
        },
        outcome.0
    ));
    if let Some(t) = outcome.1 {
        let age = t - lit;
        told.push(format!("{age:.2} {}", outcome.0));
        if outcome.0 == "blast" {
            if !from_the_throw {
                found.seen_late.push(age);
            } else if changed_hands {
                found.passed.push(age);
            } else {
                found.plain.push(age);
            }
        }
    } else {
        told.push(outcome.0.to_string());
    }
    if list && changed_hands {
        println!("{name} {lit:.2}: {}", told.join(", "));
    }
}

fn spread(values: &mut [f64]) -> String {
    if values.is_empty() {
        return "none".to_string();
    }
    values.sort_by(f64::total_cmp);
    let at = |q: f64| values[((values.len() - 1) as f64 * q) as usize];
    format!(
        "{} of them: {:.2} least, {:.2} at 1%, {:.2} at 5%, {:.2} median, {:.2} at 95%, {:.2} at 99%, {:.2} most",
        values.len(),
        at(0.0),
        at(0.01),
        at(0.05),
        at(0.5),
        at(0.95),
        at(0.99),
        at(1.0)
    )
}

fn demos(path: &Path) -> Vec<PathBuf> {
    if !path.is_dir() {
        return vec![path.to_path_buf()];
    }
    let mut out: Vec<PathBuf> = std::fs::read_dir(path)
        .expect("read folder")
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dem")))
        .collect();
    out.sort();
    out
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let list = args.iter().any(|a| a == "--list");
    let mut demos_read = Tally::default();
    let mut by_kind: BTreeMap<&str, Found> = BTreeMap::new();
    for path in args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .flat_map(|a| demos(Path::new(a)))
    {
        let name = path
            .file_stem()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let Some(parts) = std::fs::read(&path).ok().and_then(|b| read(&b)) else {
            demos_read.add("not read");
            continue;
        };
        let kind = if parts[0].hltv { "HLTV" } else { "POV" };
        demos_read.add(format!("{kind} demos"));
        if parts.len() > 1 {
            demos_read.add(format!("{kind} demos whose clock starts again"));
        }
        for part in &parts {
            survey(&name, part, list, by_kind.entry(kind).or_default());
        }
    }
    for (what, n) in &demos_read.0 {
        println!("{n:6}  {what}");
    }
    for (kind, found) in &mut by_kind {
        for (what, n) in &found.tally.0 {
            println!("{n:6}  {what}");
        }
        for (what, values) in [
            ("first throw to blast, never picked up", &mut found.plain),
            ("first throw to blast, picked up between", &mut found.passed),
            ("first seen already out, to the blast", &mut found.seen_late),
            ("seconds in the hand", &mut found.held),
            (
                "longest with something else in hand before the next throw",
                &mut found.empty,
            ),
            ("left out and back, seconds", &mut found.gaps),
            ("blast later, seconds after it was lost", &mut found.late),
            (
                "blast later, units from where it was lost",
                &mut found.late_far,
            ),
            (
                "lost for good, seconds after the first throw",
                &mut found.lost,
            ),
        ] {
            println!("{kind} {what}: {}", spread(values));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server of 14 players can give a grenade number 17.
    #[test]
    fn a_grenade_right_above_the_player_slots_is_followed() {
        let models = HashMap::from([(5, "models/w_grenade.mdl".to_string())]);
        let thrown = Ent {
            model: 5,
            owner: 3,
            origin: [64.0, 0.0, 0.0],
            ..Ent::default()
        };
        let mut out = Read {
            slots: 14,
            throws: vec![(10.0, 3)],
            ..Read::default()
        };
        let mut open = HashMap::new();
        let entities = [(17, thrown)];
        follow(&mut open, &mut out, &entities, &models, 10.0);
        ride_on(&mut out, &entities, &models, 10.0);
        assert!(open.contains_key(&17));
        let [(_, ride, _)] = &out.riding[..] else {
            panic!("{} rides", out.riding.len());
        };
        assert_eq!(ride.rides(), Some(17));
    }

    /// The hook's rules on a real demo: CI has no other check of them on one.
    #[test]
    fn every_ride_in_the_tracked_demo_ends_at_its_own_blast() {
        let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test-fixtures/ci_fixture.dem");
        let parts = read(&std::fs::read(demo).unwrap()).unwrap();
        let rides: Vec<_> = parts.iter().flat_map(|part| &part.rides).collect();
        assert_eq!(rides.len(), 4, "{rides:?}");
        for (from, news) in rides {
            assert!(
                matches!(
                    news.last(),
                    Some(ride::News::WentOff { age, heard: true }) if (5.0..=5.2).contains(age)
                ),
                "{from:.2}: {news:?}"
            );
        }
    }
}
