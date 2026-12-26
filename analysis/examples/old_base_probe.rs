//! Does a demo hold updates that name a packet the server no longer had, and
//! what does `viewdemo` build from them (part of #2297, `server_frames`)?
//!
//! Per demo, one line: its entity updates, how many name a packet 64 or more
//! back, and how many of all of them hold another number of entities than they
//! declare, by the name (`Core.dll` as it ships) and with the names repointed
//! (the hook's fix). Then each old-named update: the packet it names, the one
//! the server really had in that slot and whether the demo recorded it, and
//! both counts. An HLTV demo is left as it is, as the hook leaves it.
//!
//! Reads the demos and writes nothing. A folder means every `.dem` in it.
//!
//!     cargo run --release -p analysis --example old_base_probe -- <demo or folder>...
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]

use analysis::server_frames::{Built, SERVER_FRAMES, ViewdemoWorld, packets_back};
use dem::bit::BitSliceCast;
use dem::types::{Demo, EngineMessage, FrameData, MessageData, NetMessage};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Old-named updates listed per demo.
const LISTED: usize = 40;

/// One update that names a packet the server no longer had.
struct OldName {
    /// The server clock, which the demo bar shows.
    svc_time: f32,
    sequence: u32,
    back: u32,
    /// Entities the update lists.
    listed: usize,
    by_name: Option<Built>,
    repointed: Option<Built>,
}

#[derive(Default)]
struct Survey {
    is_hltv: bool,
    updates: usize,
    old_client_data: usize,
    old: Vec<OldName>,
    short_by_name: usize,
    short_repointed: usize,
    recorded: BTreeSet<u32>,
}

/// Whether an update holds another number of entities than it declares.
fn is_off(built: Option<Built>) -> bool {
    built.is_none_or(|b| b.declared != b.held)
}

fn survey(demo: &Demo) -> Survey {
    let mut found = Survey::default();
    let mut stock = ViewdemoWorld::stock();
    let mut fixed = ViewdemoWorld::repointed();
    let mut svc_time = 0.0;
    for frame in demo.directory.entries.iter().flat_map(|e| &e.frames) {
        let FrameData::NetworkMessage(packet) = &frame.frame_data else {
            continue;
        };
        let MessageData::Parsed(messages) = &packet.1.messages else {
            continue;
        };
        let sequence = packet.1.sequence_info.incoming_sequence as u32;
        fixed.begin_packet(sequence);
        for message in messages {
            let NetMessage::EngineMessage(message) = message else {
                continue;
            };
            let old_name = match &**message {
                EngineMessage::SvcHltv(_) => {
                    found.is_hltv = true;
                    continue;
                }
                EngineMessage::SvcTime(time) => {
                    svc_time = time.time;
                    continue;
                }
                EngineMessage::SvcClientData(client) => {
                    let name = client.delta_update_mask.as_ref().map(|n| n.to_u8());
                    let is_old = name.is_some_and(|n| packets_back(sequence, n) >= SERVER_FRAMES);
                    found.old_client_data += usize::from(is_old);
                    continue;
                }
                EngineMessage::SvcPacketEntities(_) => None,
                EngineMessage::SvcDeltaPacketEntities(update) => {
                    let back = packets_back(sequence, update.delta_sequence.to_u8());
                    (back >= SERVER_FRAMES).then_some((back, update.entity_states.len()))
                }
                _ => continue,
            };
            let by_name = stock.build(sequence, message);
            let repointed = fixed.build(sequence, message);
            found.updates += 1;
            found.recorded.insert(sequence);
            found.short_by_name += usize::from(is_off(by_name));
            found.short_repointed += usize::from(is_off(repointed));
            if let Some((back, listed)) = old_name {
                found.old.push(OldName {
                    svc_time,
                    sequence,
                    back,
                    listed,
                    by_name,
                    repointed,
                });
            }
        }
    }
    found
}

fn count(built: Option<Built>) -> String {
    built.map_or_else(|| "-".into(), |b| b.held.to_string())
}

fn print(demo: &Path, found: &Survey) {
    println!(
        "{}{}: {} updates, {} old names ({} in client data), off by name {}, off repointed {}",
        demo.display(),
        if found.is_hltv { " (HLTV)" } else { "" },
        found.updates,
        found.old.len(),
        found.old_client_data,
        found.short_by_name,
        found.short_repointed,
    );
    for update in found.old.iter().take(LISTED) {
        // 0 is the update's own slot: the server compared it with itself.
        let back = update.back % SERVER_FRAMES;
        let in_slot = update.sequence.wrapping_sub(back);
        let stand_in = found
            .recorded
            .range(..=in_slot.min(update.sequence.wrapping_sub(1)))
            .next_back();
        println!(
            "  {:.2}s packet {} names {} ({} back); the slot held {} ({}), uses {}; lists {}, declares {}, by name {}, repointed {}",
            update.svc_time,
            update.sequence,
            update.sequence.wrapping_sub(update.back),
            update.back,
            in_slot,
            if back != 0 && found.recorded.contains(&in_slot) {
                "recorded"
            } else {
                "not recorded"
            },
            stand_in.map_or_else(|| "-".into(), u32::to_string),
            update.listed,
            update
                .by_name
                .map_or_else(|| "-".into(), |b| b.declared.to_string()),
            count(update.by_name),
            count(update.repointed),
        );
    }
}

fn demos(argument: &Path) -> Vec<PathBuf> {
    if !argument.is_dir() {
        return vec![argument.to_path_buf()];
    }
    let mut found: Vec<PathBuf> = std::fs::read_dir(argument)
        .expect("read the folder")
        .flatten()
        .map(|entry| entry.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dem")))
        .collect();
    found.sort();
    found
}

fn main() {
    let arguments: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    assert!(
        !arguments.is_empty(),
        "usage: old_base_probe <demo or folder>..."
    );
    for demo in arguments.iter().flat_map(|a| demos(a)) {
        let read = std::fs::read(&demo)
            .map_err(|e| e.to_string())
            .and_then(|bytes| dem::open_demo_from_bytes(&bytes).map_err(|e| e.to_string()));
        match read {
            Ok(parsed) => print(&demo, &survey(&parsed)),
            Err(why) => println!("{}: not read ({why})", demo.display()),
        }
    }
}
