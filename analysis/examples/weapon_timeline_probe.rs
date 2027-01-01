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
//! install's `dod`). An empty name substring (`""`) prints every player.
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

/// Player entities are 1 to `maxclients`, at most 32 in GoldSrc.
const MAX_PLAYER_ENTITY: u16 = 32;
/// A studio model starts with "IDST".
const STUDIO_MAGIC: &[u8; 4] = b"IDST";
/// More sequences than any shipped model has: a header past this is not one.
const MAX_SEQUENCES: usize = 512;
/// Size of one `mstudioseqdesc_t` record.
const SEQUENCE_RECORD_BYTES: usize = 176;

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
/// Empty for a file that is not a studio model or whose count is not
/// credible, so a wrong path never walks billions of records.
fn sequence_labels(path: &Path) -> Vec<String> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    if bytes.len() < 172 || !bytes.starts_with(STUDIO_MAGIC) {
        return Vec::new();
    }
    let read_u32 = |at: usize| {
        u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize
    };
    let (count, index) = (read_u32(164), read_u32(168));
    if count > MAX_SEQUENCES {
        return Vec::new();
    }
    (0..count)
        .filter_map(|i| {
            let at = index + i * SEQUENCE_RECORD_BYTES;
            let raw = bytes.get(at..at + 32)?;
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
            let FrameData::NetworkMessage(network) = &frame.frame_data else {
                continue;
            };
            let MessageData::Parsed(messages) = &network.1.messages else {
                continue;
            };
            let time = frame.time;
            for message in messages {
                let NetMessage::EngineMessage(engine_message) = message else {
                    continue;
                };
                let deltas: Vec<(u16, &dem::types::Delta)> = match &**engine_message {
                    EngineMessage::SvcResourceList(list) => {
                        for resource in &list.resources {
                            if resource.type_.to_u8() == 2 {
                                models.insert(resource.index.to_u32(), resource.name.get_string());
                            }
                        }
                        continue;
                    }
                    EngineMessage::SvcUpdateUserInfo(user_info) => {
                        let text =
                            String::from_utf8_lossy(user_info.user_info.as_slice()).to_string();
                        let parts: Vec<&str> = text
                            .trim_matches(|c| c == '\0' || c == '\\')
                            .split('\\')
                            .collect();
                        let entity = u16::from(user_info.index) + 1;
                        for pair in parts.chunks(2) {
                            if pair.len() == 2 && pair[0] == "name" {
                                names.insert(entity, pair[1].to_string());
                            }
                            if pair.len() == 2 && pair[0] == "model" {
                                player_models.insert(entity, pair[1].to_string());
                            }
                        }
                        continue;
                    }
                    EngineMessage::SvcPacketEntities(packet) => packet
                        .entity_states
                        .iter()
                        .map(|entity| (entity.entity_index, &entity.delta))
                        .collect(),
                    EngineMessage::SvcDeltaPacketEntities(packet) => packet
                        .entity_states
                        .iter()
                        .filter_map(|entity| {
                            entity.delta.as_ref().map(|d| (entity.entity_index, d))
                        })
                        .collect(),
                    _ => continue,
                };
                for (index, delta) in deltas {
                    if index == 0 || index > MAX_PLAYER_ENTITY {
                        continue;
                    }
                    let watched = names
                        .get(&index)
                        .is_some_and(|name| name.to_lowercase().contains(&who));
                    let player = state.entry(index).or_default();
                    let before = player.clone();
                    if let Some(v) = delta_u32(delta, "weaponmodel") {
                        player.weaponmodel = Some(v);
                    }
                    if let Some(v) = delta_u32(delta, "sequence") {
                        player.sequence = Some(v);
                    }
                    if let Some(v) = delta_u32(delta, "gaitsequence") {
                        player.gait = Some(v);
                    }
                    if !watched || time < from || time > to {
                        continue;
                    }
                    let player_model = player_models.get(&index).cloned().unwrap_or_default();
                    let label =
                        |sequence: Option<u32>, labels: &mut HashMap<String, Vec<String>>| {
                            let Some(sequence) = sequence else {
                                return "?".to_string();
                            };
                            let list = labels.entry(player_model.clone()).or_insert_with(|| {
                                sequence_labels(
                                    &game
                                        .join("models/player")
                                        .join(&player_model)
                                        .join(format!("{player_model}.mdl")),
                                )
                            });
                            list.get(sequence as usize)
                                .cloned()
                                .unwrap_or_else(|| format!("#{sequence}"))
                        };
                    if player.weaponmodel != before.weaponmodel {
                        let held = player
                            .weaponmodel
                            .and_then(|w| models.get(&w))
                            .map(|name| short(name))
                            .unwrap_or_default();
                        println!("{time:9.3}  HELD   {held}  (entity {index})");
                    }
                    if player.sequence != before.sequence {
                        println!("{time:9.3}  BODY   {}", label(player.sequence, &mut labels));
                    }
                    if player.gait != before.gait {
                        println!("{time:9.3}  GAIT   {}", label(player.gait, &mut labels));
                    }
                }
            }
        }
    }
}
