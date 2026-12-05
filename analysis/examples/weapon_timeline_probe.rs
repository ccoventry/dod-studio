//! Prints one player's weapon and body timeline from an HLTV demo: every
//! held-model change, every body-sequence and gait change (named from the
//! player model's own sequence list), on the demo's clock.
//!
//! Written for #1746 (a quick-switching player whose first-person gun
//! animations went missing): `goldsrc-hooks`' anim_fix reads these replicated
//! signals, so this shows what it had to work with around
//! each switch.
//!
//!     cargo run --release -p analysis --example weapon_timeline_probe -- <demo> <name substring> <game dir> [from s] [to s]
//!
//! `<game dir>` is the mod folder the player models are read from (the
//! install's `dod`).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]

use dem::bit::BitSliceCast;
use dem::open_demo_from_bytes;
use dem::types::{EngineMessage, FrameData, MessageData, NetMessage};
use std::collections::HashMap;
use std::path::Path;

/// Delta field names arrive NUL-padded off the wire; trim before comparing.
fn delta_u32(delta: &dem::types::Delta, key: &str) -> Option<u32> {
    delta
        .iter()
        .find(|(k, _)| k.trim_matches(|c: char| c == '\0' || c.is_whitespace()) == key)
        .and_then(|(_, v)| (v.len() >= 4).then(|| u32::from_le_bytes([v[0], v[1], v[2], v[3]])))
}

fn short(name: &str) -> String {
    name.rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .trim_end_matches(".mdl")
        .to_string()
}

/// A studio model's sequence labels: `numseq` at 164, `seqindex` at 168,
/// 176-byte `mstudioseqdesc_t` records whose first 32 bytes are the label.
fn sequence_labels(path: &Path) -> Vec<String> {
    let Ok(b) = std::fs::read(path) else {
        return Vec::new();
    };
    if b.len() < 172 {
        return Vec::new();
    }
    let rd = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize;
    let (num, index) = (rd(164), rd(168));
    (0..num)
        .filter_map(|i| {
            let o = index + i * 176;
            let raw = b.get(o..o + 32)?;
            let end = raw.iter().position(|&c| c == 0).unwrap_or(32);
            Some(String::from_utf8_lossy(&raw[..end]).into_owned())
        })
        .collect()
}

#[derive(Default, Clone)]
struct State {
    weaponmodel: Option<u32>,
    sequence: Option<u32>,
    gait: Option<u32>,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!("usage: weapon_timeline_probe <demo> <name substring> <game dir> [from] [to]");
        std::process::exit(2);
    }
    let (path, who, game) = (&args[0], args[1].to_lowercase(), Path::new(&args[2]));
    let from: f32 = args.get(3).and_then(|a| a.parse().ok()).unwrap_or(0.0);
    let to: f32 = args.get(4).and_then(|a| a.parse().ok()).unwrap_or(f32::MAX);

    let bytes = std::fs::read(path).expect("read demo");
    let demo = open_demo_from_bytes(&bytes).expect("parse demo");

    let mut models: HashMap<u32, String> = HashMap::new();
    let mut names: HashMap<u16, String> = HashMap::new();
    // The model a player's body is drawn with comes from his userinfo, not
    // the entity's `modelindex` (which is the shared `player.mdl`).
    let mut player_models: HashMap<u16, String> = HashMap::new();
    let mut labels: HashMap<String, Vec<String>> = HashMap::new();
    let mut state: HashMap<u16, State> = HashMap::new();

    for entry in &demo.directory.entries {
        for frame in &entry.frames {
            let FrameData::NetworkMessage(bt) = &frame.frame_data else {
                continue;
            };
            let MessageData::Parsed(msgs) = &bt.1.messages else {
                continue;
            };
            let t = frame.time;
            for m in msgs {
                let NetMessage::EngineMessage(em) = m else {
                    continue;
                };
                let deltas: Vec<(u16, &dem::types::Delta)> = match &**em {
                    EngineMessage::SvcResourceList(rl) => {
                        for r in &rl.resources {
                            if r.type_.to_u8() == 2 {
                                models.insert(r.index.to_u32(), r.name.get_string());
                            }
                        }
                        continue;
                    }
                    EngineMessage::SvcUpdateUserInfo(ui) => {
                        let text = String::from_utf8_lossy(ui.user_info.as_slice()).to_string();
                        let parts: Vec<&str> = text
                            .trim_matches(|c| c == '\0' || c == '\\')
                            .split('\\')
                            .collect();
                        for pair in parts.chunks(2) {
                            if pair.len() == 2 && pair[0] == "name" {
                                names.insert(u16::from(ui.index) + 1, pair[1].to_string());
                            }
                            if pair.len() == 2 && pair[0] == "model" {
                                player_models.insert(u16::from(ui.index) + 1, pair[1].to_string());
                            }
                        }
                        continue;
                    }
                    EngineMessage::SvcPacketEntities(pe) => pe
                        .entity_states
                        .iter()
                        .map(|es| (es.entity_index, &es.delta))
                        .collect(),
                    EngineMessage::SvcDeltaPacketEntities(pe) => pe
                        .entity_states
                        .iter()
                        .filter_map(|es| es.delta.as_ref().map(|d| (es.entity_index, d)))
                        .collect(),
                    _ => continue,
                };
                for (idx, d) in deltas {
                    if idx == 0 || idx > 32 {
                        continue;
                    }
                    let watched = names
                        .get(&idx)
                        .is_some_and(|n| n.to_lowercase().contains(&who));
                    let s = state.entry(idx).or_default();
                    let before = s.clone();
                    if let Some(v) = delta_u32(d, "weaponmodel") {
                        s.weaponmodel = Some(v);
                    }
                    if let Some(v) = delta_u32(d, "sequence") {
                        s.sequence = Some(v);
                    }
                    if let Some(v) = delta_u32(d, "gaitsequence") {
                        s.gait = Some(v);
                    }
                    if !watched || t < from || t > to {
                        continue;
                    }
                    let pm = player_models.get(&idx).cloned().unwrap_or_default();
                    let label = |seq: Option<u32>, labels: &mut HashMap<String, Vec<String>>| {
                        let Some(seq) = seq else {
                            return "?".to_string();
                        };
                        let list = labels.entry(pm.clone()).or_insert_with(|| {
                            sequence_labels(
                                &game
                                    .join("models/player")
                                    .join(&pm)
                                    .join(format!("{pm}.mdl")),
                            )
                        });
                        list.get(seq as usize)
                            .cloned()
                            .unwrap_or_else(|| format!("#{seq}"))
                    };
                    if s.weaponmodel != before.weaponmodel {
                        let n = s
                            .weaponmodel
                            .and_then(|w| models.get(&w))
                            .map(|n| short(n))
                            .unwrap_or_default();
                        println!("{t:9.3}  HELD   {n}  (entity {idx})");
                    }
                    if s.sequence != before.sequence {
                        println!("{t:9.3}  BODY   {}", label(s.sequence, &mut labels));
                    }
                    if s.gait != before.gait {
                        println!("{t:9.3}  GAIT   {}", label(s.gait, &mut labels));
                    }
                }
            }
        }
    }
}
