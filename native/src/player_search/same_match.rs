//! Rows of one match next to each other in Find by Player (#2119): the HLTV
//! demo and the POV demos of a match, both halves, whoever recorded them.
//!
//! The fast read knows no kills or sides, so the test rests on what every
//! recording of a map load shares, read from its start
//! (`super::recording::ServerStart`):
//!
//! - **One server run:** at least [`SAME_RUN`] of the players two
//!   recordings share, and whose user ids both starts give, carry the same
//!   user id and at least [`MIN_USER_IDS_AGREEING`] of them do, or at least
//!   [`MANY_USER_IDS_AGREEING`] of them do on 1 in [`MANY_ONE_IN`] or more. A
//!   user id is the server's connection counter: a player keeps it across map loads
//!   while they stay connected, and gets another after a reconnect or a
//!   server restart. One server run needs no name check, of the server or
//!   of the players: a server renamed mid-match stays one match.
//! - **Another server run:** fewer than [`OTHER_RUN`] of them agree.
//! - **Same half:** the same map, the same spawn count (the server's map
//!   loads since it started, the same in an HLTV demo as in the players'
//!   POVs), at least [`MIN_SHARE`] of the smaller roster's SteamIDs in both,
//!   and one server run. When the user ids cannot tell (fewer than
//!   [`MIN_IDS`] shared players with one in both starts, or a share between
//!   [`OTHER_RUN`] and [`SAME_RUN`]: most of the players reconnected between
//!   the two recordings' starts), the same server name and at least
//!   [`SAME_NAMES_WITHOUT_KILLS`] of the shared players with a name in
//!   common instead. Names are compared by their letters and digits only,
//!   lower-cased ([`name_key`]): a team that changes its tag's punctuation
//!   between halves (`pb&j m00cat`, `pb j m00cat`) keeps its names. A name of symbols only keeps its trimmed,
//!   lower-cased text, so the same symbols agree and different ones do not.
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
//! - **Two days of a restarted server with a small comparison:** a server
//!   restarted daily (counting user ids from 1 again), with the same name,
//!   the same map at the same spawn count and the same players, where only 2
//!   to 4 of the shared players carry a user id in both starts and one agrees
//!   by chance (1 of 2 to 4 reads "cannot tell", not "another run"): the
//!   server name and the names then join the two days. The survey found no
//!   such pair (no pair of other occasions had fewer than 5 compared ids);
//!   `a_small_comparison_with_one_agreeing_user_id_lets_the_names_decide`
//!   pins it.
//! - **A demo recorded across several map loads** is placed by its first.
//! - **A false start beside both halves and a fourth load of the map** with
//!   the same players (overtime, or a rematch's first half): pairing the
//!   neighbours pairs every load, so the false start takes the first half
//!   and the second half pairs with the fourth load. Without the fourth load
//!   the false start stays apart ([`pair_halves`]).
//!
//! Surveyed with `native/examples/same_match_survey.rs` (2026-12-17; its
//! README line says how to run it again) on 2,273 demo files, 1,639
//! recordings after copies and trims (1,300 POV, 339 HLTV from 51 proxies;
//! KTP seasons 5-10, the WSOD25 and WSOD26 LANs, drafts and community
//! sets). Grouped all at once, the library holds 343 matches of 2 or more
//! recordings (1,485 recordings; the name rule joined one WSOD25 draft half,
//! whose team's tag lost an `&`, to its other half, the only change in any
//! match list). 22 of them hold a server renamed
//! mid-match (`KTP DOD Match In Progress`, `TPG DOD Match In Progress` and
//! others, mostly a recorder's own two halves) and are one match only by
//! the user ids; a 19-second recording from before a server restart is
//! kept off a WSOD26 draft half at the same count by them. Where file names
//! carry a season, week, event or map number, they agreed within every
//! match but 5, each one match under two names.
//!
//! Those counts are for the whole library at once, but a search groups only
//! the rows it lists, and a match the library holds together through its
//! other recordings can come apart in a shorter list. The survey's
//! `--per-player` run groups each player's own rows (166 players in 10 or
//! more recordings): with every recording they are in listed, none of the
//! 68,423 pairs the whole library holds together comes apart; with the
//! default ticks (their own POV demos and the HLTV demos), none of the 3,271
//! does either: one HLTV demo of a draft half, whose server name differs
//! outright (`CORY'S BBJ - NY - HLTV` against `Cory's BBJ - New York -
//! nineteeneleven.org`), is held to its POVs by 4 of 12 user ids agreeing
//! ([`MANY_USER_IDS_AGREEING`]), a rule that changes no other match in the
//! library (the match lists with and without it are identical). The POST and
//! stock installs' 683 recordings give the same: 0 of 29,101 and 0 of 867.
//!
//! A demo without a server (its start has no recording key), or with fewer
//! than [`MIN_IDS`] SteamIDs, is never put with another.

use super::DemoMatch;
use super::recording::ServerStart;
use super::roster::{DemoType, Roster};
use analysis::{MIN_SHARE, name_key};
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
/// reconnect between two recordings' starts), the other 10 at exactly 1 in
/// 3 (1 of 3 or 4 of 12).
const SAME_RUN: f64 = 0.5;
/// Share under which the user ids make two recordings another server run.
/// Between this and [`SAME_RUN`] the server name and the players' names
/// decide. In the survey (both pools), pairs at one spawn count of other
/// occasions agreed on 1 of 5 (0.2) at most, 97 of them on none; pairs of
/// one half on 1 of 3 at least.
const OTHER_RUN: f64 = 0.25;
/// The fewest agreeing user ids that make one server run on their own:
/// user ids are small numbers (a restarted server counts from 1 again), so
/// one player with the same id on two occasions can be chance.
const MIN_USER_IDS_AGREEING: usize = 2;
/// With this many user ids agreeing, a share of 1 in [`MANY_ONE_IN`] is one
/// server run (#2119): three players with the same small id on two
/// occasions is not chance the way one is. In the survey, pairs at one spawn
/// count of other occasions never had 3 agreeing; the one pair kind this
/// joins is a draft half whose HLTV demo's server name differs outright from
/// its POVs' (4 of 12 agree).
const MANY_USER_IDS_AGREEING: usize = 3;
/// The share, as 1 in this many, that [`MANY_USER_IDS_AGREEING`] needs.
const MANY_ONE_IN: usize = 3;
/// The most map loads between a match's two halves.
pub const MAX_HALF_GAP: u32 = 3;
/// Fewer SteamIDs than this and a recording is put with no other; fewer
/// shared players with a user id in both starts and the user ids say
/// nothing.
pub const MIN_IDS: usize = 2;
/// What splits a server name into parts: `KTP - Chicago 1 - HLTV`.
const SERVER_PART_SEPARATOR: &str = " - ";
/// The fewest parts two server names of different lengths must agree on:
/// `KTP` alone names no server against `KTP - Dallas 1`.
const SERVER_PARTS_COMPARED: usize = 2;
/// The fewest words a one-part server name needs to agree with a longer
/// name that starts with it: `KTP LAN 4` names a server, so it agrees with
/// `KTP LAN 4 - KTP - PENDING` (a match plugin adds the parts); `KTP` alone
/// does not.
const ONE_PART_MIN_WORDS: usize = 2;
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
    /// Too few shared players with a user id in both, or too few agreeing
    /// to tell.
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
                let names = p
                    .names
                    .iter()
                    .map(|n| name_key(n))
                    .filter(|n| !n.is_empty())
                    .collect();
                Some((id, names))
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
        let of = pairs.len() as f64;
        let by_share = same >= MIN_USER_IDS_AGREEING && same as f64 >= SAME_RUN * of;
        // Integer test: 4 of 12 is exactly 1 in 3, which a float share of
        // 0.333... would miss.
        let by_many = same >= MANY_USER_IDS_AGREEING && same * MANY_ONE_IN >= pairs.len();
        if by_share || by_many {
            Run::Same
        } else if (same as f64) < OTHER_RUN * of {
            Run::Other
        } else {
            Run::Unknown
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
            // Reconnects between halves or between two recordings' starts,
            // or too little to go by.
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

/// A recording as [`Recorded::same_time`] compares it with another, from its roster or
/// from its start alone.
pub struct Recorded<'a> {
    facts: Facts<'a>,
    /// How many map loads it goes through, its first one counted.
    loads: u32,
}

impl<'a> Recorded<'a> {
    /// `None` for a roster that is never put with another (the module doc).
    pub fn of_roster(roster: &'a Roster) -> Option<Self> {
        Facts::of(roster).map(|facts| Self::through(facts, roster.maps.len()))
    }

    /// From what [`super::recording::read_start`] gives. It names no players, so only
    /// their user ids can tell that another recording is of the same server run.
    pub fn of_start(map: &str, server: &'a ServerStart, loads: usize) -> Option<Self> {
        let ids: HashMap<&str, HashSet<String>> = server
            .user_ids
            .keys()
            .map(|id| (id.as_str(), HashSet::new()))
            .collect();
        (ids.len() >= MIN_IDS).then(|| {
            let facts = Facts {
                map: map.to_lowercase(),
                server: server_parts(&server.name),
                spawn: server.spawn_count,
                ids,
                user_ids: &server.user_ids,
            };
            Self::through(facts, loads)
        })
    }

    fn through(facts: Facts<'a>, loads: usize) -> Self {
        Self {
            facts,
            loads: u32::try_from(loads).unwrap_or(u32::MAX).max(1),
        }
    }

    /// Whether it begins on an earlier map load of one server than `other`.
    pub fn begins_before(&self, other: &Self) -> bool {
        self.facts.spawn < other.facts.spawn
    }

    /// Whether the two recorded the same half: they begin on one map load, or the earlier
    /// one goes on through the load the other begins on, as an HLTV demo of a whole match
    /// does.
    pub fn same_time(&self, other: &Self) -> bool {
        match self.facts.relation(&other.facts) {
            Relation::SameHalf => true,
            Relation::OtherHalf(gap) => {
                let earlier = if self.facts.spawn < other.facts.spawn {
                    self
                } else {
                    other
                };
                gap < earlier.loads
            }
            Relation::Unrelated => false,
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
/// agree on at least [`SERVER_PARTS_COMPARED`] parts, or the shorter is one
/// part of at least [`ONE_PART_MIN_WORDS`] words equal to the longer's
/// first part in full. `KTP - Chicago 1` and `KTP - Chicago 1 - KTP Match
/// In Progress` agree, and `icyHOT - Dallas NFO` and `icyHOT - Dallas -
/// HLTV`, and `KTP LAN 4` and `KTP LAN 4 - KTP - PENDING`; `KTP - Chicago
/// 1` and `KTP - Dallas 1` do not, nor `KTP` and `KTP - Dallas 1`, nor `KTP
/// LAN 4` and `KTP LAN 1 - KTP - PENDING`.
fn same_server(a: &[Vec<String>], b: &[Vec<String>]) -> bool {
    let n = a.len().min(b.len());
    if n == 0 {
        return false;
    }
    if a.len() != b.len() && n < SERVER_PARTS_COMPARED {
        let (short, long) = if a.len() < b.len() { (a, b) } else { (b, a) };
        return short[0].len() >= ONE_PART_MIN_WORDS && short[0] == long[0];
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
    let Some(Halves { half_of, links, .. }) = halves(&facts, cancel) else {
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

/// What [`halves`] finds.
struct Halves {
    /// Each row's half: the lowest row of the rows joined by a same-half
    /// relation.
    half_of: Vec<usize>,
    /// Every other-half relation between rows.
    links: Vec<OtherHalfLink>,
    /// How many pairs of rows were compared (for the tests, which bound the
    /// work by it).
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "read only by the tests that bound the work")
    )]
    compared: usize,
}

/// Each row's half (by union-find over the same-half relations), and every
/// other-half relation between rows. Only rows of one map within
/// [`MAX_HALF_GAP`] map loads are compared, so the cost grows with the
/// rows, not their square. `None` when `cancel` is set, read once per row.
fn halves(facts: &[Option<Facts>], cancel: &AtomicBool) -> Option<Halves> {
    let mut by_map: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, f) in facts.iter().enumerate() {
        if let Some(f) = f {
            by_map.entry(f.map.as_str()).or_default().push(i);
        }
    }
    let mut parent: Vec<usize> = (0..facts.len()).collect();
    let mut links = Vec::new();
    let mut compared = 0;
    for rows in by_map.values_mut() {
        let spawn = |i: usize| facts[i].as_ref().map_or(0, |f| f.spawn);
        rows.sort_by_key(|&i| (spawn(i), i));
        for (at, &i) in rows.iter().enumerate() {
            // A one-map list at nearby counts is one bucket: read cancel
            // per row, not per map.
            if cancel.load(Ordering::Acquire) {
                return None;
            }
            for &j in &rows[at + 1..] {
                if spawn(j).abs_diff(spawn(i)) > MAX_HALF_GAP {
                    break;
                }
                let (Some(a), Some(b)) = (&facts[i], &facts[j]) else {
                    continue;
                };
                compared += 1;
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
    Some(Halves {
        half_of,
        links,
        compared,
    })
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
/// well-recorded first half does not take that half from its second. With a
/// fourth load after the second half the false start does take it, since
/// two pairs of neighbours pair more halves than one: the two wishes
/// collide, and the fast read cannot tell a false start from a first half.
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
