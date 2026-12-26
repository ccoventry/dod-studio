//! Scans demos as the Master Demo Queue does and writes what telling two
//! copies of one recording needs (#1963), as JSON for
//! `studio/scripts/copy_survey.mjs`:
//!
//!     cargo run --release -p native --example copy_scan_dump -- <out.json> <folder or demo>...
//!
//! Reads the analyzer cache of test builds and examples, in the temp folder
//! (`native::analyzer_cache_root`, #2030), not Studio's: the first run analyses
//! every demo and saves it there, a later one reads it back. A folder's own
//! demos only, not its subfolders'; a byte-identical copy (same file key) is
//! left out, as a scan leaves it out.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]

use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn demos_in(arg: &Path) -> Vec<PathBuf> {
    if arg.is_file() {
        return vec![arg.to_path_buf()];
    }
    let mut demos: Vec<_> = std::fs::read_dir(arg)
        .expect("folder")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dem")))
        .collect();
    demos.sort();
    demos
}

/// One demo with the fields `same_highlight.js` and `scan_version.js` read.
fn scan(path: &Path, file_key: &str) -> Result<Value, String> {
    let ((tickrate, streaks, is_pov, _, playback_frames, _, _), analysis) =
        native::patch::scanner::scan_demo_for_highlights_with_analysis(path)?;
    let recorder = native::player_index::players_in(&analysis)
        .players
        .into_iter()
        .find(|p| p.recorder);
    let streaks: Vec<Value> = streaks
        .iter()
        .map(|s| {
            let first_tick = s.kills.first().map_or(s.start_tick, |k| k.0);
            let facts = native::clip_facts::streak_facts(&analysis, None, s.player_index, first_tick)
                .unwrap_or_default();
            json!({
                "player_index": s.player_index, "steam_id": s.steam_id, "target_player": s.target_player,
                "kills": s.kills, "victims": facts.victims, "spectated": s.spectated,
                "viewdemo_times": s.viewdemo_times, "headshots": facts.headshots, "flag_tags": facts.flag_tags,
                "shots": facts.shots,
                "start_index": s.start_index, "end_index": s.end_index,
            })
        })
        .collect();
    let modified = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs());
    Ok(json!({
        "path": path.to_string_lossy(), "name": path.file_name().map(|n| n.to_string_lossy()),
        "tickrate": tickrate, "is_pov": is_pov, "playback_frames": playback_frames, "file_key": file_key,
        "map_name": analysis.demo_info.map_name, "modified_unix_secs": modified,
        "no_camera_data": analysis.demo_info.no_camera_data,
        "recorder_id": recorder.as_ref().map(|p| p.id.clone()), "recorder_name": recorder.map(|p| p.name),
        "teams": [], "signon_maps": analysis.state.signon_maps, "damage": analysis.demo_info.damage,
        "highlights_version": analysis::highlights::HIGHLIGHTS_VERSION, "streaks": streaks,
    }))
}

fn main() {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let out = args
        .next()
        .expect("usage: copy_scan_dump <out.json> <folder or demo>...");
    let files: Vec<PathBuf> = args.flat_map(|a| demos_in(&a)).collect();
    let mut keys = std::collections::HashSet::new();
    let (mut demos, mut identical, mut failed) = (Vec::new(), 0, 0);
    for (i, file) in files.iter().enumerate() {
        let key = native::utils::demo_hasher::read_head(file).map(|(size, head)| {
            let key = native::utils::demo_hasher::demo_key_of_head(&head, size);
            native::utils::demo_hasher::key_text(key)
        });
        let Some(key) = key else {
            failed += 1;
            continue;
        };
        if !keys.insert(key.clone()) {
            identical += 1;
            continue;
        }
        match scan(file, &key) {
            Ok(demo) => demos.push(demo),
            Err(why) => {
                failed += 1;
                eprintln!("{}: {why}", file.display());
            }
        }
        eprint!("\r{} of {}", i + 1, files.len());
    }
    std::fs::write(
        &out,
        serde_json::to_vec(&json!({ "demos": demos })).unwrap(),
    )
    .expect("out.json");
    println!(
        "\n{} demos written, {identical} byte-identical copies left out, {failed} not readable",
        demos.len()
    );
}
