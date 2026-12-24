//! What `PStatus`'s status byte means, and when grenade and rocket kills land
//! around their killer's death and respawn, measured against the kill feed
//! (#1591).
//!
//! DoD's `PStatus` user message is `BYTE player, BYTE status`. A grenade kill
//! landing in the same update as its thrower's respawn `PStatus` joined his
//! new life's highlight. This walks each demo's `DeathMsg` and `PStatus`
//! messages in order and sorts every `PStatus` by its status byte and by what
//! the kill feed says about that player at that moment: `dead` (his last
//! `DeathMsg` as a victim has had no `PStatus 0` since) or `alive`. For a
//! `PStatus` naming a dead player it also bins the seconds since his death,
//! and it counts the `PStatus` messages that land within 50 ms of a kill the
//! player scored.
//!
//! Prints one TSV row per demo and status value, then the totals, and a
//! histogram of projectile kills by seconds since the killer's respawn (for a
//! killer who died before it). Lines starting `# ` list each such kill under
//! 3 s, with the seconds since the death too; `## ` lines list every
//! projectile kill by a killer still dead. With `PS_WINDOW=<from>:<to>`
//! (frame seconds) it also lists every `DeathMsg`, `PStatus` and `CurWeapon`
//! in that window.
//!
//!     cargo run --release -p analysis --example pstatus_status_probe -- <demo> [<demo> ...]

use dem::open_demo_from_bytes;
use dem::types::{FrameData, MessageData, NetMessage};
use std::collections::{BTreeMap, HashMap};

/// Per status value: how often it named a dead or a living player, how long
/// after the death for the dead ones, and how many came with the player's
/// own kill.
#[derive(Default, Clone)]
struct Tally {
    while_dead: u32,
    while_alive: u32,
    unknown: u32,
    /// Seconds since death, binned: <2, 2-4, 4-15, 15+.
    dead_gap: [u32; 4],
    with_own_kill: u32,
}

#[derive(Default)]
struct Life {
    dead_since: Option<f32>,
    known: bool,
    last_kill: Option<f32>,
    /// Frame time of his last `PStatus 0`, and whether he died before it.
    spawned_at: Option<f32>,
    died_before_spawn: bool,
    /// Frame time of the death before that spawn.
    died_at: f32,
}

/// Projectile kills by how long after the killer's last spawn they land, for
/// a killer who died before that spawn: same frame, <0.5, 0.5-1, 1-2, 2-3,
/// 3-5, 5-10, 10+ s.
#[derive(Default)]
struct SpawnGaps([u32; 8]);

fn spawn_gap_bin(gap: f32) -> usize {
    [0.001, 0.5, 1.0, 2.0, 3.0, 5.0, 10.0]
        .iter()
        .position(|edge| gap < *edge)
        .unwrap_or(7)
}

fn is_projectile(weapon: u8) -> bool {
    matches!(weapon, 13 | 14 | 39 | 29 | 30 | 31)
}

fn gap_bin(gap: f32) -> usize {
    match gap {
        g if g < 2.0 => 0,
        g if g < 4.0 => 1,
        g if g < 15.0 => 2,
        _ => 3,
    }
}

fn window() -> Option<(f32, f32)> {
    let w = std::env::var("PS_WINDOW").ok()?;
    let (a, b) = w.split_once(':')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn probe(path: &str, gaps: &mut SpawnGaps) -> Result<BTreeMap<u8, Tally>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
    let demo = open_demo_from_bytes(&bytes).map_err(|e| format!("parse {path}: {e:?}"))?;
    let win = window();
    let mut tallies: BTreeMap<u8, Tally> = BTreeMap::new();
    let mut lives: HashMap<u8, Life> = HashMap::new();
    for entry in &demo.directory.entries {
        for frame in &entry.frames {
            let FrameData::NetworkMessage(bt) = &frame.frame_data else {
                continue;
            };
            let MessageData::Parsed(msgs) = &bt.1.messages else {
                continue;
            };
            let t = frame.time;
            let listed = win.is_some_and(|(a, b)| t >= a && t <= b);
            for m in msgs {
                let NetMessage::UserMessage(um) = m else {
                    continue;
                };
                let name = String::from_utf8_lossy(&um.name);
                let name = name.trim_end_matches('\0');
                match (name, um.data.as_slice()) {
                    ("DeathMsg", [killer, victim, weapon, ..]) => {
                        if listed {
                            println!(
                                "  {t:8.2}  DeathMsg killer {killer} victim {victim} weapon {weapon}"
                            );
                        }
                        let life = lives.entry(*victim).or_default();
                        life.dead_since = Some(t);
                        life.known = true;
                        if killer != victim {
                            let k = lives.entry(*killer).or_default();
                            k.last_kill = Some(t);
                            if is_projectile(*weapon)
                                && let Some(dead) = k.dead_since
                            {
                                println!(
                                    "## projectile {:.2}s after death, killer still dead: {path} t {t:.2} weapon {weapon}",
                                    t - dead
                                );
                            }
                            if is_projectile(*weapon)
                                && k.dead_since.is_none()
                                && k.died_before_spawn
                                && let Some(spawn) = k.spawned_at
                            {
                                let gap = t - spawn;
                                gaps.0[spawn_gap_bin(gap)] += 1;
                                if gap < 3.0 {
                                    println!(
                                        "# projectile {gap:.2}s after spawn, {:.2}s after death: {path} t {t:.2} killer {killer} weapon {weapon}",
                                        t - k.died_at
                                    );
                                }
                            }
                        }
                    }
                    // A POV demo's recorder: which weapon he holds (state,
                    // weapon id, clip), to tell a grenade he threw after
                    // his respawn from one thrown before.
                    ("CurWeapon", [state, weapon, clip, ..]) if listed => {
                        println!("  {t:8.2}  CurWeapon state {state} weapon {weapon} clip {clip}");
                    }
                    ("PStatus", [player, status, ..]) => {
                        let life = lives.entry(*player).or_default();
                        if listed {
                            let state = match (life.known, life.dead_since) {
                                (false, _) => "unknown".to_string(),
                                (true, Some(d)) => format!("dead {:.2}s", t - d),
                                (true, None) => "alive".to_string(),
                            };
                            println!(
                                "  {t:8.2}  PStatus player {player} status {status} ({state})"
                            );
                        }
                        let tally = tallies.entry(*status).or_default();
                        match (life.known, life.dead_since) {
                            (false, _) => tally.unknown += 1,
                            (true, Some(d)) => {
                                tally.while_dead += 1;
                                tally.dead_gap[gap_bin(t - d)] += 1;
                            }
                            (true, None) => tally.while_alive += 1,
                        }
                        if life.last_kill.is_some_and(|k| (t - k).abs() <= 0.05) {
                            tally.with_own_kill += 1;
                        }
                        if *status == 0 {
                            if let Some(dead) = life.dead_since {
                                life.died_at = dead;
                                life.spawned_at = Some(t);
                                life.died_before_spawn = true;
                            }
                            life.dead_since = None;
                            life.known = true;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(tallies)
}

fn print_row(name: &str, status: u8, t: &Tally) {
    println!(
        "{name}\t{status}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        t.while_dead,
        t.while_alive,
        t.unknown,
        t.dead_gap[0],
        t.dead_gap[1],
        t.dead_gap[2],
        t.dead_gap[3],
        t.with_own_kill
    );
}

fn main() {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    if paths.is_empty() {
        eprintln!("usage: pstatus_status_probe <demo> [<demo> ...]");
        std::process::exit(2);
    }
    println!("demo\tstatus\tdead\talive\tunknown\tgap<2\tgap2-4\tgap4-15\tgap15+\twith_own_kill");
    let mut total: BTreeMap<u8, Tally> = BTreeMap::new();
    let mut gaps = SpawnGaps::default();
    for path in &paths {
        let name = std::path::Path::new(path)
            .file_stem()
            .map_or(path.clone(), |s| s.to_string_lossy().into_owned());
        match probe(path, &mut gaps) {
            Ok(tallies) => {
                for (status, t) in &tallies {
                    print_row(&name, *status, t);
                    let sum = total.entry(*status).or_default();
                    sum.while_dead += t.while_dead;
                    sum.while_alive += t.while_alive;
                    sum.unknown += t.unknown;
                    for i in 0..4 {
                        sum.dead_gap[i] += t.dead_gap[i];
                    }
                    sum.with_own_kill += t.with_own_kill;
                }
            }
            Err(e) => eprintln!("{name}: {e}"),
        }
    }
    for (status, t) in &total {
        print_row("TOTAL", *status, t);
    }
    println!(
        "projectile kills after a respawn, by seconds since it: same-frame <0.5 0.5-1 1-2 2-3 3-5 5-10 10+ = {:?}",
        gaps.0
    );
}
