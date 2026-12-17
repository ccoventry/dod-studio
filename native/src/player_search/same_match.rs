//! Rows of one match next to each other in Find by Player (#2119): the HLTV
//! demo and the POV demos of a match, both halves, whoever recorded them.
//!
//! The fast read knows no kills or sides, so the test rests on what every
//! recording of a map load shares, read from its start
//! (`super::recording::ServerStart`):
//!
//! - **One server run:** at least [`SAME_RUN`] of the players two
//!   recordings share, and whose user ids both starts give, carry the same
//!   user id. A user id is the server's connection counter: a player keeps
//!   it across map loads while they stay connected, and gets another after a
//!   reconnect or a server restart. One server run needs no name check, of
//!   the server or of the players: a server renamed mid-match stays one
//!   match.
//! - **Same half:** the same map, the same spawn count (the server's map
//!   loads since it started, the same in an HLTV demo as in the players'
//!   POVs), at least [`MIN_SHARE`] of the smaller roster's SteamIDs in both,
//!   and one server run. When the user ids cannot tell (fewer than
//!   [`MIN_IDS`] shared players with one in both starts), the same server
//!   name and at least [`SAME_NAMES_WITHOUT_KILLS`] of the shared players
//!   with a name in common instead.
//! - **Other half of the same match:** as above, but the spawn counts 1 to
//!   [`MAX_HALF_GAP`] apart (the map is loaded again between halves). Players
//!   often reconnect between halves, so user ids that differ do not keep two
//!   halves apart: the server name and the players' names decide then. A
//!   half pairs with one other half at most ([`pair_halves`]).
//!
//! The server, its spawn count and the user ids are what keep rematches
//! apart: the same two teams on the same map share players, often all of
//! them, but play on another server, at another map load, or after a
//! restart. dicE and gskill played `dod_armory_b6` in KTP season 8 week 4
//! (`KTP - Chicago 1`, spawn counts 35 and 36), in its week 11 semifinal
//! (`KTP - Dallas 1`, 36 and 38) and at the WSOD25 LAN (`Philly Lan Server
//! 1`, 5 and 7): the two KTP matches have the same 12 SteamIDs, WSOD25 11
//! of them, and 42-73% of the shared players kept a name; week 4's second
//! half and week 11's first share a spawn count. A server restart starts
//! its spawn count again and walks its map cycle from the top, so one
//! server can show a map at one count on many days: gskill and icyHOT's
//! KTP season 7 gold final on `dod_harrington` and their season 8 week 6
//! meeting there were both at spawn count 3 on `KTP - Chicago 1`, with the
//! same players. Their user ids differ (and half of the players renamed).
//!
//! Server names differ by recorder (`Philly Lan Server 1` in a POV, `Philly
//! Lan Server 1:0` in the HLTV demo; `KTP - Chicago 1 - KTP Match In
//! Progress`, `KTP - Chicago 1 - HLTV`; `icyHOT - Dallas NFO`, `icyHOT -
//! Dallas - HLTV`): see [`same_server`]. They matter only where the user
//! ids cannot tell.
//!
//! What the test cannot tell:
//!
//! - **A rematch straight after on the same server:** the second half of
//!   one game and the first half of the next, 1 to [`MAX_HALF_GAP`] map
//!   loads apart, same players, same user ids (nobody left). Listed as one
//!   match when only those two halves are listed; with both halves of both
//!   games listed, they pair in time order.
//! - **A match moved to another server:** two server runs, two matches.
//! - **A demo recorded across several map loads** is placed by its first.
//!
//! Surveyed with `native/examples/same_match_survey.rs` (2026-12-17; its
//! README line says how to run it again) on 2,273 demo files, 1,639
//! recordings after copies and trims (1,300 POV, 339 HLTV from 51 proxies;
//! KTP seasons 5-10, the WSOD25 and WSOD26 LANs, drafts and community
//! sets): 343 matches of 2 or more recordings (1,484 recordings), 320 of
//! them as the names-only rule made them. The user ids joined 22 matches
//! across a server renamed mid-match (`KTP DOD Match In Progress`, `TPG
//! DOD Match In Progress` and others, mostly a recorder's own two halves)
//! and split one 19-second recording from before a server restart off a
//! WSOD26 draft half at the same count; every changed match was checked by
//! its file names. Where file names carry a season, week, event or map
//! number, they agreed within every match but 5, each one match under two
//! names.
//!
//! A demo without a server (its start has no recording key), or with fewer
//! than [`MIN_IDS`] SteamIDs, is never put with another.

use super::DemoMatch;
use super::roster::{DemoType, Roster};
use analysis::MIN_SHARE;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

/// Share of the shared players with a name in common, for two recordings to
/// be one match when the user ids cannot tell. `analysis::match_group` asks
/// 0.75, but it has kills and sides too; here the names are the only check
/// beside the server, so they are held higher. Every pair of recordings the
/// survey put in one match had 0.92 or more but one; rematches months apart
/// had 0.42-0.73. 0.8 still pairs halves with two renames among 12 players
/// or one among 6.
const SAME_NAMES_WITHOUT_KILLS: f64 = 0.8;
/// Share of the shared players (with a user id in both starts) whose user
/// ids agree, for two recordings to be one server run. In the survey, pairs
/// of one half at one spawn count: 2,473 of 2,483 at 0.5 or more (players
/// reconnect between two recordings' starts), the other 10 at 0.3 and put
/// together through the half's other recordings; pairs at one count kept
/// apart (other occasions): 111, all 0.2 or less.
const SAME_RUN: f64 = 0.5;
/// The most map loads between a match's two halves.
const MAX_HALF_GAP: u32 = 3;
/// Fewer SteamIDs than this and a recording is put with no other; fewer
/// shared players with a user id in both starts and the user ids say
/// nothing.
const MIN_IDS: usize = 2;
/// What splits a server name into parts: `KTP - Chicago 1 - HLTV`.
const SERVER_PART_SEPARATOR: &str = " - ";
/// The fewest parts two server names of different lengths must agree on:
/// `KTP` alone names no server against `KTP - Dallas 1`.
const SERVER_PARTS_COMPARED: usize = 2;
/// The part an HLTV proxy adds to its server's name.
const HLTV_PART: &str = "hltv";

/// What the test reads from one row's roster.
struct Facts<'a> {
    map: String,
    /// The server name's parts, each as its words ([`server_parts`]).
    server: Vec<Vec<String>>,
    spawn: i32,
    /// SteamID → the names the player had, lower-cased.
    ids: HashMap<&'a str, HashSet<String>>,
    /// SteamID → user id at the start.
    user_ids: &'a BTreeMap<String, i32>,
}

/// What the user ids say about two recordings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Run {
    /// One server run.
    Same,
    /// Another server run, or the players reconnected.
    Other,
    /// Too few shared players with a user id in both.
    Unknown,
}

impl<'a> Facts<'a> {
    fn of(roster: &'a Roster) -> Option<Self> {
        let server = roster.server.as_ref()?;
        let ids: HashMap<&str, HashSet<String>> = roster
            .players
            .iter()
            .filter_map(|p| {
                let id = p.steam_id.as_deref()?;
                Some((id, p.names.iter().map(|n| n.to_lowercase()).collect()))
            })
            .collect();
        (ids.len() >= MIN_IDS).then(|| Self {
            map: roster.map.to_lowercase(),
            server: server_parts(&server.name),
            spawn: server.spawn_count,
            ids,
            user_ids: &server.user_ids,
        })
    }

    /// The share of the smaller roster's SteamIDs both hold, and those IDs.
    fn shared(&self, other: &Self) -> (f64, Vec<&'a str>) {
        let common: Vec<&str> = self
            .ids
            .keys()
            .filter(|id| other.ids.contains_key(*id))
            .copied()
            .collect();
        let smaller = self.ids.len().min(other.ids.len()).max(1);
        (common.len() as f64 / smaller as f64, common)
    }

    /// Whether the `common` players' user ids make two recordings one
    /// server run.
    fn run(&self, other: &Self, common: &[&str]) -> Run {
        let pairs: Vec<(i32, i32)> = common
            .iter()
            .filter_map(|id| Some((*self.user_ids.get(*id)?, *other.user_ids.get(*id)?)))
            .collect();
        if pairs.len() < MIN_IDS {
            return Run::Unknown;
        }
        let same = pairs.iter().filter(|(a, b)| a == b).count();
        if same as f64 >= SAME_RUN * pairs.len() as f64 {
            Run::Same
        } else {
            Run::Other
        }
    }

    /// Whether at least [`SAME_NAMES_WITHOUT_KILLS`] of the `common` players
    /// have a name in common.
    fn names_agree(&self, other: &Self, common: &[&str]) -> bool {
        let named = common
            .iter()
            .filter(|id| !self.ids[*id].is_disjoint(&other.ids[*id]))
            .count();
        named as f64 >= SAME_NAMES_WITHOUT_KILLS * common.len() as f64
    }

    /// How two recordings relate.
    fn relation(&self, other: &Self) -> Relation {
        let gap = self.spawn.abs_diff(other.spawn);
        if self.map != other.map || gap > MAX_HALF_GAP {
            return Relation::Unrelated;
        }
        let (share, common) = self.shared(other);
        if share < MIN_SHARE {
            return Relation::Unrelated;
        }
        let one_occasion = match self.run(other, &common) {
            Run::Same => true,
            // A restart at the same count: another occasion.
            Run::Other if gap == 0 => false,
            // Reconnects between halves, or nothing to go by.
            Run::Other | Run::Unknown => {
                same_server(&self.server, &other.server) && self.names_agree(other, &common)
            }
        };
        match (one_occasion, gap) {
            (false, _) => Relation::Unrelated,
            (true, 0) => Relation::SameHalf,
            (true, gap) => Relation::OtherHalf(gap),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Relation {
    Unrelated,
    SameHalf,
    /// The other half, this many map loads apart.
    OtherHalf(u32),
}

/// A server name's [`SERVER_PART_SEPARATOR`] parts, lower-cased, each as its
/// words, without an HLTV proxy's `:<n>` on the end (a relayed proxy adds
/// another: `Philly Lan Server 3:0:0`) or its last ` - HLTV` part.
fn server_parts(name: &str) -> Vec<Vec<String>> {
    let mut name = name.trim().to_lowercase();
    while let Some((head, tail)) = name.rsplit_once(':') {
        if tail.is_empty() || !tail.bytes().all(|b| b.is_ascii_digit()) {
            break;
        }
        name = head.to_string();
    }
    let mut parts: Vec<Vec<String>> = name
        .split(SERVER_PART_SEPARATOR)
        .map(|p| p.split_whitespace().map(str::to_string).collect())
        .collect();
    if parts.len() > 1 && parts.last().is_some_and(|p| p == &[HLTV_PART]) {
        parts.pop();
    }
    parts
}

/// Whether a word numbers a server: `2`, `#2`.
fn is_server_number(word: &str) -> bool {
    let digits = word.strip_prefix('#').unwrap_or(word);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Whether two parts of server names agree: the words of the shorter start
/// the longer, and the longer's next word is not a number (`dallas` and
/// `dallas nfo`; not `chicago` and `chicago 2`, nor `chicago 1` and
/// `chicago 2`).
fn same_part(a: &[String], b: &[String]) -> bool {
    let n = a.len().min(b.len());
    let longer = if a.len() > b.len() { a } else { b };
    n > 0 && a[..n] == b[..n] && !longer.get(n).is_some_and(|w| is_server_number(w))
}

/// Whether two server names name one server: every part of the shorter
/// agrees with the longer's ([`same_part`]), and names of different lengths
/// agree on at least [`SERVER_PARTS_COMPARED`] parts. `KTP - Chicago 1` and
/// `KTP - Chicago 1 - KTP Match In Progress` agree, and `icyHOT - Dallas
/// NFO` and `icyHOT - Dallas - HLTV`; `KTP - Chicago 1` and `KTP - Dallas 1`
/// do not, nor `KTP` and `KTP - Dallas 1`.
fn same_server(a: &[Vec<String>], b: &[Vec<String>]) -> bool {
    let n = a.len().min(b.len());
    if n == 0 || (a.len() != b.len() && n < SERVER_PARTS_COMPARED) {
        return false;
    }
    a.iter().zip(b).all(|(x, y)| same_part(x, y))
}

/// The rows in the order they are shown: each match's rows together where
/// its first row (by `rows`' order) was, first half first (by spawn count),
/// the HLTV demo first within a half, then by path; every row of a match of
/// two or more rows numbered in `same_match` from 1, in the order shown.
/// `roster_of` gives a row's roster by its key. When `cancel` is set the
/// rows come back as they went in, unnumbered.
pub fn group<'a>(
    rows: Vec<DemoMatch>,
    roster_of: impl Fn(&str) -> Option<&'a Roster>,
    cancel: &AtomicBool,
) -> Vec<DemoMatch> {
    let facts: Vec<Option<Facts>> = rows
        .iter()
        .map(|r| roster_of(&r.key).and_then(Facts::of))
        .collect();
    let Some((half_of, links)) = halves(&facts, cancel) else {
        return rows;
    };
    let spawn: Vec<i32> = facts
        .iter()
        .map(|f| f.as_ref().map_or(0, |f| f.spawn))
        .collect();
    let partner = pair_halves(&half_of, &spawn, &links);
    let match_of: Vec<usize> = half_of
        .iter()
        .map(|&half| partner.get(&half).map_or(half, |p| half.min(*p)))
        .collect();
    let types: Vec<DemoType> = rows.iter().map(|r| r.demo_type).collect();
    let paths: Vec<&str> = rows.iter().map(|r| r.path.as_str()).collect();
    let order = shown_order(&match_of, &spawn, &types, &paths);
    number(rows, order)
}

/// Two rows the test calls halves of one match, this many map loads apart.
type OtherHalfLink = (usize, usize, u32);

/// Each row's half (the lowest row of the rows joined by a same-half
/// relation, by union-find), and every other-half relation between rows.
/// Only rows of one map within [`MAX_HALF_GAP`] map loads are compared, so
/// the cost grows with the rows, not their square. `None` when `cancel` is
/// set between maps.
fn halves(
    facts: &[Option<Facts>],
    cancel: &AtomicBool,
) -> Option<(Vec<usize>, Vec<OtherHalfLink>)> {
    let mut by_map: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, f) in facts.iter().enumerate() {
        if let Some(f) = f {
            by_map.entry(f.map.as_str()).or_default().push(i);
        }
    }
    let mut parent: Vec<usize> = (0..facts.len()).collect();
    let mut links = Vec::new();
    for rows in by_map.values_mut() {
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        let spawn = |i: usize| facts[i].as_ref().map_or(0, |f| f.spawn);
        rows.sort_by_key(|&i| (spawn(i), i));
        for (at, &i) in rows.iter().enumerate() {
            for &j in &rows[at + 1..] {
                if spawn(j).abs_diff(spawn(i)) > MAX_HALF_GAP {
                    break;
                }
                let (Some(a), Some(b)) = (&facts[i], &facts[j]) else {
                    continue;
                };
                match a.relation(b) {
                    Relation::SameHalf => {
                        let (x, y) = (root(&mut parent, i), root(&mut parent, j));
                        parent[x.max(y)] = x.min(y);
                    }
                    Relation::OtherHalf(gap) => links.push((i.min(j), i.max(j), gap)),
                    Relation::Unrelated => {}
                }
            }
        }
    }
    let half_of = (0..facts.len()).map(|i| root(&mut parent, i)).collect();
    Some((half_of, links))
}

/// Two halves that might be one match, and how well.
struct HalfPair {
    halves: (usize, usize),
    /// Other-half relations between their rows.
    votes: usize,
    /// Pairs of rows there are: the rows of one half times the other's.
    row_pairs: usize,
    /// The fewest map loads between them.
    gap: u32,
    /// The earlier half's spawn count.
    earlier: i32,
}

impl HalfPair {
    /// The share of the rows' pairs that call the two halves one match.
    fn agreement(&self) -> f64 {
        self.votes as f64 / self.row_pairs.max(1) as f64
    }
}

/// The most halves linked to each other whose best pairing is searched for
/// in full; a bigger knot (a public server's many loads of one map with the
/// same regulars) is paired greedily ([`greedy_pairs`]).
const MAX_HALVES_SEARCHED: usize = 10;

/// Each half's partner, both ways; a half pairs once. Among the halves
/// linked to each other, the pairing chosen pairs the most halves, then
/// has the most agreement (the share of each pair's rows that call them one
/// match, not how many rows there are: a half recorded by many must not win
/// over the right one), then the fewest map loads between partners, then
/// the most rows agreeing, then the earlier loads. So four map loads of the
/// same players in a row pair first with second and third with fourth
/// whatever the files are called, and a short false start before a
/// well-recorded first half does not take that half from its second.
/// `half_of` and `spawn` are per row, `links` [`halves`]' relations.
fn pair_halves(half_of: &[usize], spawn: &[i32], links: &[OtherHalfLink]) -> HashMap<usize, usize> {
    let mut rows_in: HashMap<usize, usize> = HashMap::new();
    for &half in half_of {
        *rows_in.entry(half).or_default() += 1;
    }
    let mut candidates: BTreeMap<(usize, usize), HalfPair> = BTreeMap::new();
    for &(i, j, gap) in links {
        let (a, b) = (half_of[i], half_of[j]);
        if a == b {
            continue;
        }
        let halves = (a.min(b), a.max(b));
        let pair = candidates.entry(halves).or_insert_with(|| HalfPair {
            halves,
            votes: 0,
            row_pairs: rows_in[&a] * rows_in[&b],
            gap,
            earlier: spawn[a].min(spawn[b]),
        });
        pair.votes += 1;
        pair.gap = pair.gap.min(gap);
    }
    let mut partner = HashMap::new();
    for knot in knots(candidates.into_values().collect()) {
        let chosen = if knot.halves > MAX_HALVES_SEARCHED {
            greedy_pairs(knot.pairs)
        } else {
            best_pairs(&knot.pairs)
        };
        for (a, b) in chosen {
            partner.insert(a, b);
            partner.insert(b, a);
        }
    }
    partner
}

/// Halves linked to each other by candidate pairs, and those pairs.
struct Knot {
    halves: usize,
    pairs: Vec<HalfPair>,
}

/// The candidate pairs split into knots: halves no pair links stay apart.
fn knots(pairs: Vec<HalfPair>) -> Vec<Knot> {
    let mut parent: HashMap<usize, usize> = HashMap::new();
    fn find(parent: &mut HashMap<usize, usize>, h: usize) -> usize {
        let up = *parent.entry(h).or_insert(h);
        if up == h {
            return h;
        }
        let top = find(parent, up);
        parent.insert(h, top);
        top
    }
    for pair in &pairs {
        let (x, y) = (
            find(&mut parent, pair.halves.0),
            find(&mut parent, pair.halves.1),
        );
        parent.insert(x.max(y), x.min(y));
    }
    let mut knots: BTreeMap<usize, Knot> = BTreeMap::new();
    let halves: Vec<usize> = parent.keys().copied().collect();
    for h in halves {
        let top = find(&mut parent, h);
        knots
            .entry(top)
            .or_insert(Knot {
                halves: 0,
                pairs: Vec::new(),
            })
            .halves += 1;
    }
    for pair in pairs {
        let top = find(&mut parent, pair.halves.0);
        if let Some(knot) = knots.get_mut(&top) {
            knot.pairs.push(pair);
        }
    }
    knots.into_values().collect()
}

/// How good a choice of pairs is, compared as [`pair_halves`] says.
#[derive(Clone, Copy, Default)]
struct Score {
    pairs: usize,
    agreement: f64,
    gap: u32,
    votes: usize,
    earlier: i64,
}

impl Score {
    fn with(self, pair: &HalfPair) -> Self {
        Self {
            pairs: self.pairs + 1,
            agreement: self.agreement + pair.agreement(),
            gap: self.gap + pair.gap,
            votes: self.votes + pair.votes,
            earlier: self.earlier + i64::from(pair.earlier),
        }
    }

    /// Whether this score beats `other`; a sum of shares is compared to a
    /// millionth, past which two are the same.
    fn beats(&self, other: &Self) -> bool {
        const SAME_SHARE: f64 = 1e-6;
        let by_agreement = if (self.agreement - other.agreement).abs() < SAME_SHARE {
            std::cmp::Ordering::Equal
        } else if self.agreement > other.agreement {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Less
        };
        self.pairs
            .cmp(&other.pairs)
            .then(by_agreement)
            .then(other.gap.cmp(&self.gap))
            .then(self.votes.cmp(&other.votes))
            .then(other.earlier.cmp(&self.earlier))
            .is_gt()
    }
}

/// The best choice of `pairs` with no half twice, by trying every one (a
/// knot of at most [`MAX_HALVES_SEARCHED`] halves); the first found wins a
/// tie.
fn best_pairs(pairs: &[HalfPair]) -> Vec<(usize, usize)> {
    fn search(
        pairs: &[HalfPair],
        at: usize,
        used: &mut HashSet<usize>,
        chosen: &mut Vec<usize>,
        score: Score,
        best: &mut (Score, Vec<usize>),
    ) {
        if at == pairs.len() {
            if score.beats(&best.0) {
                *best = (score, chosen.clone());
            }
            return;
        }
        let (a, b) = pairs[at].halves;
        if !used.contains(&a) && !used.contains(&b) {
            used.extend([a, b]);
            chosen.push(at);
            search(pairs, at + 1, used, chosen, score.with(&pairs[at]), best);
            chosen.pop();
            used.remove(&a);
            used.remove(&b);
        }
        search(pairs, at + 1, used, chosen, score, best);
    }
    let mut best = (Score::default(), Vec::new());
    search(
        pairs,
        0,
        &mut HashSet::new(),
        &mut Vec::new(),
        Score::default(),
        &mut best,
    );
    best.1.into_iter().map(|i| pairs[i].halves).collect()
}

/// A big knot's pairs, best first by agreement, then gap, then the earlier,
/// each taken when neither half has a partner yet.
fn greedy_pairs(mut pairs: Vec<HalfPair>) -> Vec<(usize, usize)> {
    // x.votes / x.row_pairs > y.votes / y.row_pairs, without division.
    pairs.sort_by(|x, y| {
        (y.votes * x.row_pairs)
            .cmp(&(x.votes * y.row_pairs))
            .then(x.gap.cmp(&y.gap))
            .then(x.earlier.cmp(&y.earlier))
            .then(x.halves.cmp(&y.halves))
    });
    let mut paired = HashSet::new();
    let mut chosen = Vec::new();
    for HalfPair { halves: (a, b), .. } in pairs {
        if !paired.contains(&a) && !paired.contains(&b) {
            paired.extend([a, b]);
            chosen.push((a, b));
        }
    }
    chosen
}

/// The rows' indexes, a match at a time: each match where its first row
/// was, its rows by spawn count, the HLTV demo first, then by path.
fn shown_order(
    match_of: &[usize],
    spawn: &[i32],
    types: &[DemoType],
    paths: &[&str],
) -> Vec<Vec<usize>> {
    let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, &m) in match_of.iter().enumerate() {
        members.entry(m).or_default().push(i);
    }
    let mut order: Vec<Vec<usize>> = members.into_values().collect();
    order.sort_by_key(|m| m[0]);
    for m in &mut order {
        m.sort_by(|&a, &b| {
            spawn[a]
                .cmp(&spawn[b])
                .then((types[a] != DemoType::Hltv).cmp(&(types[b] != DemoType::Hltv)))
                .then(paths[a].cmp(paths[b]))
        });
    }
    order
}

/// `rows` in `order`, each match of two or more rows numbered from 1.
fn number(rows: Vec<DemoMatch>, order: Vec<Vec<usize>>) -> Vec<DemoMatch> {
    let mut slots: Vec<Option<DemoMatch>> = rows.into_iter().map(Some).collect();
    let mut shown = Vec::with_capacity(slots.len());
    let mut number = 0;
    for m in order {
        let label = (m.len() > 1).then(|| {
            number += 1;
            number
        });
        for i in m {
            if let Some(mut row) = slots[i].take() {
                row.same_match = label;
                shown.push(row);
            }
        }
    }
    shown
}

fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

#[cfg(test)]
#[path = "same_match_tests.rs"]
mod tests;
