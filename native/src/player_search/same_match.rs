//! Rows of one match next to each other in Find by Player (#2119): the HLTV
//! demo and the POV demos of a match, both halves, whoever recorded them.
//!
//! The fast read knows no kills or sides, so the test rests on what every
//! recording of a map load shares, read from its start
//! (`super::recording::ServerStart`):
//!
//! - **Same half:** the same map, the same server, the same spawn count (the
//!   server's map loads since it started, the same in an HLTV demo as in the
//!   players' POVs), and at least [`MIN_SHARE`] of the smaller roster's
//!   SteamIDs in both, at least [`SAME_NAMES`] of them with a name in common.
//! - **Other half of the same match:** as above, but the spawn counts 1 to
//!   [`MAX_HALF_GAP`] apart (the map is loaded again between halves). A
//!   half pairs with one other half at most, the one most of its recordings
//!   agree with, then the nearest.
//!
//! The server and its spawn count are what keep rematches apart: the same
//! two teams on the same map share players, often all of them, but play on
//! another server, or on the same one at another map load. Server names
//! differ by recorder (`Philly Lan Server 1` in a POV, `Philly Lan Server 1:0`
//! in the HLTV demo; `KTP - Chicago 1 - KTP Match In Progress`, `KTP -
//! Chicago 1 - HLTV`; `icyHOT - Dallas NFO`, `icyHOT - Dallas - HLTV`), so
//! they agree when their ` - ` parts agree up to the second, or all of the
//! shorter, a part agreeing when the words of the shorter start the longer
//! ([`same_server`]). A server renamed outright between recordings (`KTP DOD
//! Match In Progress`) is another server to this test: a miss, never a
//! wrong join.
//!
//! The hard case is the same two teams meeting again on one map. dicE and
//! gskill played `dod_armory_b6` in KTP season 8 week 4 (`KTP - Chicago 1`,
//! spawn counts 35 and 36), in its week 11 semifinal (`KTP - Dallas 1`, 36
//! and 38) and at the WSOD25 LAN (`Philly Lan Server 1`, 5 and 7). The two
//! KTP matches have the same 12 SteamIDs, WSOD25 11 of them, and 42-73% of
//! the shared players kept a name; week 4's second half and week 11's first
//! share a spawn count. Players alone would join all three; the server and
//! the spawn count keep them three matches. A server restart starts its
//! spawn count again, so one server can show a count twice: gskill and
//! icyHOT's KTP season 7 gold final on `dod_harrington` and their season 8
//! week 6 meeting there were both at spawn count 3 on `KTP - Chicago 1`,
//! with the same players. Only the names kept them apart (half of the
//! players had renamed); a rematch on a restarted server with no renames
//! would be joined. It is the one such pair in the survey.
//!
//! Surveyed with `native/examples/roster_survey.rs` (2026-12-17) on 2,273
//! demo files, 1,639 recordings after copies and trims (1,300 POV by 62
//! recorders, 339 HLTV from 51 proxies): a demo library of KTP seasons 5-10,
//! the WSOD25 and WSOD26 LANs, drafts and community sets. The test made 332
//! matches of 2 or more recordings (1,452 recordings). Where their file
//! names carry a season, week, event or map number, it was checked to agree
//! within a match: 5 matches disagreed, and each was one match under two
//! names (a recorder's wrong week, a Split Maps piece named after its
//! source). The season 7/8 pair above was the one rematch joined while the
//! names were checked only between halves; none is now. It keeps apart, as misses, recordings of a server that
//! was renamed outright, a match moved to another server mid-half, and a
//! third half (overtime).
//!
//! A demo without a server (its start has no recording key), or with fewer
//! than [`MIN_IDS`] SteamIDs, is never put with another.

use super::DemoMatch;
use super::roster::{DemoType, Roster};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Fewest shared SteamIDs, over the smaller roster, for two recordings to be
/// one match: as `analysis::match_group`'s `MIN_SHARE`.
const MIN_SHARE: f64 = 0.6;
/// Share of the shared players with a name in common, for two recordings to
/// be one match. Every pair of recordings the survey put in one match had
/// 0.92 or more but one (a draft whose halves paired through their other
/// recordings); the rematches below had 0.42-0.73.
const SAME_NAMES: f64 = 0.85;
/// The most map loads between a match's two halves.
const MAX_HALF_GAP: i32 = 3;
/// Fewer SteamIDs than this and a recording is put with no other.
const MIN_IDS: usize = 2;

/// What the test reads from one row's roster.
struct Facts<'a> {
    map: String,
    server: Vec<String>,
    spawn: i32,
    /// SteamID → the names the player had, lower-cased.
    ids: HashMap<&'a str, HashSet<String>>,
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

    /// How two recordings relate.
    fn relation(&self, other: &Self) -> Relation {
        if self.map != other.map || !same_server(&self.server, &other.server) {
            return Relation::Unrelated;
        }
        let (share, common) = self.shared(other);
        if share < MIN_SHARE {
            return Relation::Unrelated;
        }
        let named = common
            .iter()
            .filter(|id| !self.ids[*id].is_disjoint(&other.ids[*id]))
            .count();
        if (named as f64) < SAME_NAMES * common.len() as f64 {
            return Relation::Unrelated;
        }
        match (self.spawn - other.spawn).abs() {
            0 => Relation::SameHalf,
            gap if gap <= MAX_HALF_GAP => Relation::OtherHalf(gap),
            _ => Relation::Unrelated,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Relation {
    Unrelated,
    SameHalf,
    /// The other half, this many map loads apart.
    OtherHalf(i32),
}

/// A server name's ` - ` parts, lower-cased, without an HLTV proxy's `:<n>`
/// on the end (a relayed proxy adds another: `Philly Lan Server 3:0:0`).
fn server_parts(name: &str) -> Vec<String> {
    let mut name = name.trim().to_lowercase();
    while let Some((head, tail)) = name.rsplit_once(':') {
        if tail.is_empty() || !tail.bytes().all(|b| b.is_ascii_digit()) {
            break;
        }
        name = head.to_string();
    }
    name.split(" - ").map(|p| p.trim().to_string()).collect()
}

/// Whether two parts of server names agree: the words of the shorter start
/// the longer (`dallas` and `dallas nfo`; not `chicago 1` and `chicago 2`).
fn same_part(a: &str, b: &str) -> bool {
    let (a, b): (Vec<&str>, Vec<&str>) = (
        a.split_whitespace().collect(),
        b.split_whitespace().collect(),
    );
    let n = a.len().min(b.len());
    n > 0 && a[..n] == b[..n]
}

/// Whether two server names name one server: their parts agree up to the
/// second, or all of the shorter. `KTP - Chicago 1` and `KTP - Chicago 1 -
/// HLTV` agree, and `icyHOT - Dallas NFO` and `icyHOT - Dallas - HLTV`;
/// `KTP - Chicago 1` and `KTP - Dallas 1` do not.
fn same_server(a: &[String], b: &[String]) -> bool {
    let agreeing = a.iter().zip(b).take_while(|(x, y)| same_part(x, y)).count();
    agreeing > 0 && agreeing >= 2.min(a.len()).min(b.len())
}

/// The rows in the order they are shown: each match's rows together where
/// its first row (by `rows`' order) was, first half first (by spawn count),
/// the HLTV demo first within a half, then by path; every row of a match of
/// two or more rows numbered in `same_match` from 1, in the order shown.
/// `roster_of` gives a row's roster by its key.
pub fn group<'a>(
    rows: Vec<DemoMatch>,
    roster_of: impl Fn(&str) -> Option<&'a Roster>,
) -> Vec<DemoMatch> {
    let facts: Vec<Option<Facts>> = rows
        .iter()
        .map(|r| roster_of(&r.key).and_then(Facts::of))
        .collect();
    let n = rows.len();

    // Halves: rows joined by a same-half relation, by union-find.
    let mut parent: Vec<usize> = (0..n).collect();
    let mut other_half: Vec<(usize, usize, i32)> = Vec::new();
    for i in 0..n {
        for j in i + 1..n {
            let (Some(a), Some(b)) = (&facts[i], &facts[j]) else {
                continue;
            };
            match a.relation(b) {
                Relation::SameHalf => {
                    let (x, y) = (root(&mut parent, i), root(&mut parent, j));
                    parent[x.max(y)] = x.min(y);
                }
                Relation::OtherHalf(gap) => other_half.push((i, j, gap)),
                Relation::Unrelated => {}
            }
        }
    }
    let half_of: Vec<usize> = (0..n).map(|i| root(&mut parent, i)).collect();

    // Halves pair into matches: most other-half votes first, then the
    // smallest gap, then the first rows; a half pairs once.
    let mut votes: BTreeMap<(usize, usize), (usize, i32)> = BTreeMap::new();
    for (i, j, gap) in other_half {
        let (a, b) = (half_of[i], half_of[j]);
        if a == b {
            continue;
        }
        let entry = votes.entry((a.min(b), a.max(b))).or_insert((0, gap));
        entry.0 += 1;
        entry.1 = entry.1.min(gap);
    }
    let mut pairs: Vec<((usize, usize), (usize, i32))> = votes.into_iter().collect();
    pairs.sort_by(|(x, (xv, xg)), (y, (yv, yg))| yv.cmp(xv).then(xg.cmp(yg)).then(x.cmp(y)));
    let mut partner: HashMap<usize, usize> = HashMap::new();
    for ((a, b), _) in pairs {
        if !partner.contains_key(&a) && !partner.contains_key(&b) {
            partner.insert(a, b);
            partner.insert(b, a);
        }
    }
    let match_of = |i: usize| {
        let half = half_of[i];
        partner.get(&half).map_or(half, |p| half.min(*p))
    };

    // Each match where its first row was; within it by spawn count, HLTV
    // first, then path.
    let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..n {
        members.entry(match_of(i)).or_default().push(i);
    }
    let mut order: Vec<Vec<usize>> = members.into_values().collect();
    order.sort_by_key(|m| m[0]);
    let spawn = |i: usize| facts[i].as_ref().map_or(0, |f| f.spawn);
    for m in &mut order {
        m.sort_by(|&a, &b| {
            spawn(a)
                .cmp(&spawn(b))
                .then(
                    (rows[a].demo_type != DemoType::Hltv)
                        .cmp(&(rows[b].demo_type != DemoType::Hltv)),
                )
                .then(rows[a].path.cmp(&rows[b].path))
        });
    }

    let mut slots: Vec<Option<DemoMatch>> = rows.into_iter().map(Some).collect();
    let mut shown = Vec::with_capacity(n);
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
