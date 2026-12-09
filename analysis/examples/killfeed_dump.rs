//! Prints every kill in a demo as tab-separated lines, for the kill-feed
//! picture generator (`tools/killfeed_png.py`):
//!
//!     viewdemo_seconds  killer  killer_team  victim  victim_team  weapon_index  headshot
//!
//! `weapon_index` is the `DeathMsg` weapon byte, the index into the game's
//! `d_*` sprite table. Team is `allies`, `axis` or `-`.
//!
//!     cargo run --release -p analysis --example killfeed_dump -- <demo.dem>
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]

use analysis::{Analysis, Team};

fn team(t: Option<&Team>) -> &'static str {
    match t {
        Some(Team::Allies) => "allies",
        Some(Team::Axis) => "axis",
        _ => "-",
    }
}

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("usage: killfeed_dump <demo.dem>");
    let bytes = std::fs::read(&path).expect("read");
    let a = Analysis::try_from_bytes(&bytes).expect("parse");
    let state = &a.state;
    let name = |id: Option<&analysis::PlayerGlobalId>| -> String {
        id.and_then(|id| state.players.iter().find(|p| &p.id == id))
            .map(|p| p.name.replace('\t', " "))
            .unwrap_or_default()
    };
    eprintln!(
        "{} players, {} kills",
        state.players.len(),
        state.kill_positions.len()
    );
    // `--streaks`: one line per life with 4+ kills instead, to pick a highlight.
    if std::env::args().any(|a| a == "--streaks") {
        for p in &state.players {
            for s in p.kill_streaks.iter().filter(|s| s.kills.len() >= 4) {
                let t = |i: usize| s.kills[i].0.viewdemo_offset.as_secs_f64();
                println!(
                    "{}\t{}\t{:.3}\t{:.3}",
                    s.kills.len(),
                    p.name,
                    t(0),
                    t(s.kills.len() - 1)
                );
            }
        }
        return;
    }
    for k in &state.kill_positions {
        println!(
            "{:.3}\t{}\t{}\t{}\t{}\t{}\t{:?}",
            k.time.viewdemo_offset.as_secs_f64(),
            name(k.killer.as_ref()),
            team(k.killer_team.as_ref()),
            name(k.victim.as_ref()),
            team(k.victim_team.as_ref()),
            k.weapon.clone() as u8,
            k.headshot,
        );
    }
}
