//! R&D for #2119: which recordings Find by Player's same-match test
//! (`player_search::same_match`) puts in one match, over a demo library, so
//! a change to the rule can be checked against the same numbers.
//!
//!     cargo run --release -p native --example same_match_survey -- [source ...] [--list | --per-player]
//!
//! Each source is a folder (its demos, recursively), a `.txt` list of demo
//! paths, or a `.jsonl` file `roster_survey` wrote (no demo is read then).
//! With no source: the folder in `DOD_ANALYSIS_DEMOS`, else the PRE
//! install's `dod\` folder. One row per recording (its biggest file), as the
//! app folds trims and copies.
//!
//! Prints the counts, every match with its files, servers and spawn counts,
//! the user-id table (of the SteamIDs two recordings on one map share, how
//! many carry the same user id at both starts) and the near misses (one map,
//! within the most map loads between halves, the share of SteamIDs a match
//! needs, not put together). These are for the whole library grouped at
//! once. `--list` prints only one `match<TAB>path|path|...` line per match,
//! sorted, for comparing two runs.
//!
//! `--per-player` measures what a search lists instead: the app groups only
//! the rows one search finds, and a match the whole library holds together
//! through its other recordings can come apart in a shorter list. For each
//! player (by SteamID) in [`PER_PLAYER_MIN_RECORDINGS`] or more recordings
//! it groups (a) the rows Find by Player's default ticks list (the POV
//! demos they recorded and the HLTV demos they are in) and (b) every
//! recording they are in, and counts the pairs of rows the whole library
//! puts in one match that the player's own list keeps apart (lost), and the
//! other way round (gained), with every lost pair's servers and files.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]

use analysis::MIN_SHARE;
use native::player_search::DemoMatch;
use native::player_search::matching::MatchKind;
use native::player_search::roster::{DemoType, Roster, read_roster};
use native::player_search::same_match::{self, MAX_HALF_GAP, MIN_IDS};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const PRE_DOD: &str =
    r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life - PRE-Anniversary for Movies\dod";
/// The fewest recordings a player is in for `--per-player` to search them.
const PER_PLAYER_MIN_RECORDINGS: usize = 10;

struct Demo {
    path: String,
    size: u64,
    roster: Roster,
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn demos_in(folder: &Path, into: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            demos_in(&path, into);
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dem"))
        {
            into.push(path);
        }
    }
}

fn read(path: &Path, cancel: &AtomicBool) -> Option<Demo> {
    let size = std::fs::metadata(path).ok()?.len();
    let roster = read_roster(path, cancel).ok()?;
    Some(Demo {
        path: path.display().to_string(),
        size,
        roster,
    })
}

/// Every demo the sources name, read or taken from a survey's lines.
fn load(sources: &[String]) -> (usize, Vec<Demo>) {
    let cancel = AtomicBool::new(false);
    let mut paths = Vec::new();
    let mut demos = Vec::new();
    let mut files = 0;
    for source in sources {
        let path = Path::new(source);
        if path.is_dir() {
            demos_in(path, &mut paths);
        } else if source.ends_with(".jsonl") {
            let text = std::fs::read_to_string(path).expect("the survey reads");
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                files += 1;
                let v: serde_json::Value = serde_json::from_str(line).unwrap();
                let Some(roster) = v.get("roster") else {
                    continue;
                };
                demos.push(Demo {
                    path: v["path"].as_str().unwrap().to_string(),
                    size: v["size"].as_u64().unwrap_or(0),
                    roster: serde_json::from_value(roster.clone()).unwrap(),
                });
            }
        } else {
            let text = std::fs::read_to_string(path).expect("the list reads");
            paths.extend(
                text.lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(PathBuf::from),
            );
        }
    }
    files += paths.len();
    demos.extend(paths.iter().filter_map(|p| read(p, &cancel)));
    (files, demos)
}

/// One per recording, its biggest file; a demo with no key is one of its own.
fn recordings(demos: Vec<Demo>) -> Vec<Demo> {
    let mut by_recording: BTreeMap<String, Demo> = BTreeMap::new();
    for demo in demos {
        let key = demo
            .roster
            .recording
            .clone()
            .unwrap_or_else(|| format!("nokey:{}:{}", demo.size, demo.path));
        match by_recording.get(&key) {
            Some(held) if held.size >= demo.size => {}
            _ => {
                by_recording.insert(key, demo);
            }
        }
    }
    let mut demos: Vec<Demo> = by_recording.into_values().collect();
    demos.sort_by(|a, b| a.path.cmp(&b.path));
    demos
}

fn row(demo: &Demo) -> DemoMatch {
    DemoMatch {
        path: demo.path.clone(),
        copies: Vec::new(),
        key: demo.path.clone(),
        end: None,
        kind: MatchKind::Recorded,
        demo_type: demo.roster.demo_type,
        map: demo.roster.map.clone(),
        maps: demo.roster.maps.clone(),
        length_secs: demo.roster.length_secs,
        recorder_name: None,
        recorder_id: None,
        recorder_names: Vec::new(),
        hltv_name: None,
        player_name: String::new(),
        other_lengths: Vec::new(),
        same_match: None,
    }
}

/// SteamID → lower-cased names.
fn ids(r: &Roster) -> HashMap<&str, HashSet<String>> {
    r.players
        .iter()
        .filter_map(|p| {
            let id = p.steam_id.as_deref()?;
            Some((id, p.names.iter().map(|n| n.to_lowercase()).collect()))
        })
        .collect()
}

/// Of two rosters: the share of the smaller's SteamIDs both hold, the share
/// of those with a name in common, and (same, of) the shared players with a
/// user id at both starts.
fn overlap(a: &Roster, b: &Roster) -> (f64, f64, (usize, usize)) {
    let (ia, ib) = (ids(a), ids(b));
    let common: Vec<&str> = ia
        .keys()
        .filter(|id| ib.contains_key(*id))
        .copied()
        .collect();
    let smaller = ia.len().min(ib.len()).max(1);
    let named = common
        .iter()
        .filter(|id| !ia[*id].is_disjoint(&ib[*id]))
        .count();
    let (ua, ub) = (
        a.server.as_ref().map(|s| &s.user_ids),
        b.server.as_ref().map(|s| &s.user_ids),
    );
    let both: Vec<(i32, i32)> = common
        .iter()
        .filter_map(|id| Some((*ua?.get(*id)?, *ub?.get(*id)?)))
        .collect();
    let same = both.iter().filter(|(x, y)| x == y).count();
    (
        common.len() as f64 / smaller as f64,
        named as f64 / common.len().max(1) as f64,
        (same, both.len()),
    )
}

/// Path → match number, for `demos` grouped on their own, in path order as
/// a search's rows come.
fn labels<'a>(demos: &[&'a Demo]) -> HashMap<&'a str, usize> {
    let by_path: HashMap<&str, &Demo> = demos.iter().map(|d| (d.path.as_str(), *d)).collect();
    let mut rows: Vec<DemoMatch> = demos.iter().map(|d| row(d)).collect();
    rows.sort_by(|a, b| a.path.cmp(&b.path));
    let shown = same_match::group(
        rows,
        |row| by_path.get(row.key.as_str()).map(|d| &d.roster),
        &AtomicBool::new(false),
    );
    shown
        .iter()
        .filter_map(|r| {
            Some((
                by_path.get_key_value(r.path.as_str())?.0.to_owned(),
                r.same_match?,
            ))
        })
        .collect()
}

/// A pair of rows' servers, spawn counts, map and files, on one line.
fn pair_line(a: &Demo, b: &Demo) -> String {
    let (sa, sb) = (
        a.roster.server.as_ref().unwrap(),
        b.roster.server.as_ref().unwrap(),
    );
    format!(
        "{} #{} <> {} #{} | {} | {} <> {}",
        sa.name,
        sa.spawn_count,
        sb.name,
        sb.spawn_count,
        a.roster.map,
        file_name(&a.path),
        file_name(&b.path)
    )
}

/// `--per-player`: each player's own lists grouped against the whole
/// library's grouping (the module doc says what is counted).
fn per_player(demos: &[Demo]) {
    let all: Vec<&Demo> = demos.iter().collect();
    let whole = labels(&all);
    println!(
        "{} recordings, {} in a match in the whole library",
        demos.len(),
        whole.len()
    );
    let mut in_demos: BTreeMap<&str, Vec<&Demo>> = BTreeMap::new();
    for d in demos {
        for p in &d.roster.players {
            if let Some(id) = p.steam_id.as_deref() {
                in_demos.entry(id).or_default().push(d);
            }
        }
    }
    const LISTS: [&str; 2] = [
        "default ticks (own POV + HLTV)",
        "every recording they are in",
    ];
    // Per list: pairs together in the whole library, of them apart in the
    // player's list, together only in the player's list.
    let mut totals = [(0usize, 0usize, 0usize); 2];
    let mut players_hit = [BTreeSet::new(), BTreeSet::new()];
    let mut lost_pairs = [BTreeSet::new(), BTreeSet::new()];
    let mut players = 0;
    for (id, theirs) in &in_demos {
        if theirs.len() < PER_PLAYER_MIN_RECORDINGS {
            continue;
        }
        players += 1;
        let default_ticks: Vec<&Demo> = theirs
            .iter()
            .copied()
            .filter(|d| {
                d.roster.demo_type == DemoType::Hltv
                    || d.roster.recorder().and_then(|r| r.steam_id.as_deref()) == Some(*id)
            })
            .collect();
        for (which, rows) in [&default_ticks, theirs].into_iter().enumerate() {
            let own = labels(rows);
            for (i, a) in rows.iter().enumerate() {
                for b in &rows[i + 1..] {
                    let (wa, wb) = (whole.get(a.path.as_str()), whole.get(b.path.as_str()));
                    let (oa, ob) = (own.get(a.path.as_str()), own.get(b.path.as_str()));
                    let whole_together = wa.is_some() && wa == wb;
                    let own_together = oa.is_some() && oa == ob;
                    if whole_together {
                        totals[which].0 += 1;
                    }
                    if whole_together && !own_together {
                        totals[which].1 += 1;
                        players_hit[which].insert(*id);
                        lost_pairs[which].insert(pair_line(a, b));
                    }
                    if !whole_together && own_together {
                        totals[which].2 += 1;
                    }
                }
            }
        }
    }
    println!("{players} players in {PER_PLAYER_MIN_RECORDINGS} or more recordings");
    for (which, name) in LISTS.iter().enumerate() {
        let (together, lost, gained) = totals[which];
        println!(
            "{name}: {together} pairs of rows one match in the whole library; {lost} of them apart in the player's own list ({} players); {gained} together only in the player's own list",
            players_hit[which].len()
        );
    }
    for (which, name) in LISTS.iter().enumerate() {
        println!(
            "\nDistinct pairs lost, {name} ({}):",
            lost_pairs[which].len()
        );
        for line in &lost_pairs[which] {
            println!("  {line}");
        }
    }
}

fn main() {
    let mut sources: Vec<String> = std::env::args().skip(1).collect();
    let list_only = sources.iter().any(|s| s == "--list");
    let by_player = sources.iter().any(|s| s == "--per-player");
    sources.retain(|s| s != "--list" && s != "--per-player");
    if sources.is_empty() {
        sources.push(std::env::var("DOD_ANALYSIS_DEMOS").unwrap_or_else(|_| PRE_DOD.to_string()));
    }
    let (files, demos) = load(&sources);
    let read = demos.len();
    let demos = recordings(demos);
    if by_player {
        per_player(&demos);
        return;
    }
    let by_path: HashMap<&str, &Demo> = demos.iter().map(|d| (d.path.as_str(), d)).collect();
    let started = std::time::Instant::now();
    let shown = same_match::group(
        demos.iter().map(row).collect(),
        |row| by_path.get(row.key.as_str()).map(|d| &d.roster),
        &AtomicBool::new(false),
    );
    let took = started.elapsed();
    let mut matches: BTreeMap<usize, Vec<&Demo>> = BTreeMap::new();
    for r in &shown {
        if let Some(n) = r.same_match {
            matches.entry(n).or_default().push(by_path[r.path.as_str()]);
        }
    }
    if list_only {
        let lines: BTreeSet<String> = matches
            .values()
            .map(|m| {
                let mut paths: Vec<&str> = m.iter().map(|d| d.path.as_str()).collect();
                paths.sort_unstable();
                paths.join("|")
            })
            .collect();
        for line in lines {
            println!("match\t{line}");
        }
        return;
    }

    let hltv = demos
        .iter()
        .filter(|d| d.roster.demo_type == DemoType::Hltv)
        .count();
    let recorders: HashSet<&str> = demos
        .iter()
        .filter_map(|d| d.roster.recorder()?.steam_id.as_deref())
        .collect();
    let proxies: HashSet<&str> = demos
        .iter()
        .filter_map(|d| d.roster.hltv_name.as_deref())
        .collect();
    let no_server = demos.iter().filter(|d| d.roster.server.is_none()).count();
    let few_ids = demos
        .iter()
        .filter(|d| ids(&d.roster).len() < MIN_IDS)
        .count();
    let no_user_ids = demos
        .iter()
        .filter(|d| {
            d.roster
                .server
                .as_ref()
                .is_some_and(|s| s.user_ids.is_empty())
        })
        .count();
    let in_matches: usize = matches.values().map(Vec::len).sum();
    println!(
        "{files} files, {read} read, {} recordings ({hltv} HLTV from {} proxy names; POV by {} recorders with a SteamID)",
        demos.len(),
        proxies.len(),
        recorders.len()
    );
    println!(
        "{no_server} without a server, {few_ids} with under {MIN_IDS} SteamIDs, {no_user_ids} with a server but no user ids at the start"
    );
    println!(
        "{} matches of 2 or more recordings, holding {in_matches} recordings; grouped in {took:?}",
        matches.len()
    );

    println!("\n== MATCHES: spawn count | server | user ids at the start | type | map | file ==");
    for (n, members) in &matches {
        println!("Match {n}: {} recordings", members.len());
        for d in members {
            let s = d.roster.server.as_ref().unwrap();
            println!(
                "    {:>4} | {:<44} | {:>2} | {:<4} | {} | {}",
                s.spawn_count,
                s.name,
                s.user_ids.len(),
                if d.roster.demo_type == DemoType::Hltv {
                    "HLTV"
                } else {
                    "POV"
                },
                d.roster.map,
                file_name(&d.path)
            );
        }
    }

    let match_of: HashMap<&str, usize> = shown
        .iter()
        .filter_map(|r| r.same_match.map(|n| (r.path.as_str(), n)))
        .collect();
    let together = |a: &Demo, b: &Demo| {
        matches!(
            (match_of.get(a.path.as_str()), match_of.get(b.path.as_str())),
            (Some(x), Some(y)) if x == y
        )
    };
    let mut table: BTreeMap<(&str, String), usize> = BTreeMap::new();
    let mut near: Vec<String> = Vec::new();
    for (i, a) in demos.iter().enumerate() {
        for b in &demos[i + 1..] {
            let (Some(sa), Some(sb)) = (&a.roster.server, &b.roster.server) else {
                continue;
            };
            if a.roster.map.to_lowercase() != b.roster.map.to_lowercase() {
                continue;
            }
            let (share, names, (same, of)) = overlap(&a.roster, &b.roster);
            if share < MIN_SHARE {
                continue;
            }
            let gap = sa.spawn_count.abs_diff(sb.spawn_count);
            let joined = together(a, b);
            let relation = match (joined, gap) {
                (true, 0) => "joined, same count",
                (true, _) => "joined, other half",
                (false, 0) => "apart, same count",
                (false, _) => "apart, other count",
            };
            let tenths = if of < MIN_IDS {
                "no user ids to compare".to_string()
            } else {
                format!("{:.1}", (same as f64 / of as f64 * 10.0).floor() / 10.0)
            };
            *table.entry((relation, tenths)).or_default() += 1;
            if !joined && gap <= MAX_HALF_GAP {
                near.push(format!(
                    "  names {names:.2} user ids {same}/{of} | {} #{} <> {} #{} | {} | {} <> {}",
                    sa.name,
                    sa.spawn_count,
                    sb.name,
                    sb.spawn_count,
                    a.roster.map,
                    file_name(&a.path),
                    file_name(&b.path)
                ));
            }
        }
    }
    println!(
        "\n== USER IDS: pairs on one map sharing {MIN_SHARE} of their SteamIDs, by the share of those (with a user id at both starts) whose user ids agree =="
    );
    for ((relation, tenths), count) in &table {
        println!("  {count:>6}  {relation:<20} {tenths}");
    }
    println!(
        "\n== NEAR MISSES: within {MAX_HALF_GAP} map loads, not put together ({}) ==",
        near.len()
    );
    for line in near {
        println!("{line}");
    }
}
