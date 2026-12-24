//! Whether a POV demo carries the recorder's own `PStatus` (#1566).
//!
//! DoD's `PStatus` user message (`BYTE player, BYTE status`, 1 dead) writes
//! `g_PlayerExtraInfo[].status`/`.dead` (`docs/goldsrc_player_info.md`).
//! Played as HLTV with the camera in-eye on the recorder, a stale "dead" for
//! him makes DoD's own dead-target switch move the camera four seconds
//! later. This counts, per demo, the `PStatus` messages naming the recorder
//! and those naming everyone else, with the recorder's last status, so the
//! claim rests on many recorders, not one.
//!
//! Prints one TSV row per demo: `slot` (the recorder's client slot), `own`
//! (messages naming him) and `own_last` (his last status, -1 for none),
//! `others` (messages naming anyone else) and `players` (how many others
//! were named). With `PS_LIST=1` it also lists his own, with frame times.
//!
//!     cargo run --release -p analysis --example pstatus_probe -- <demo> [<demo> ...]

use dem::open_demo_from_bytes;
use dem::types::{EngineMessage, FrameData, MessageData, NetMessage};
use std::collections::BTreeSet;

#[derive(Default)]
struct Counts {
    slot: Option<u8>,
    own: u32,
    own_last: i32,
    others: u32,
    players: BTreeSet<u8>,
}

fn probe(path: &str) -> Result<Counts, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
    let demo = open_demo_from_bytes(&bytes).map_err(|e| format!("parse {path}: {e:?}"))?;
    let mut c = Counts {
        own_last: -1,
        ..Counts::default()
    };
    for entry in &demo.directory.entries {
        for frame in &entry.frames {
            let FrameData::NetworkMessage(bt) = &frame.frame_data else {
                continue;
            };
            let MessageData::Parsed(msgs) = &bt.1.messages else {
                continue;
            };
            for m in msgs {
                match m {
                    NetMessage::EngineMessage(em) => {
                        if let EngineMessage::SvcServerInfo(si) = &**em {
                            c.slot = Some(si.player_index);
                        }
                    }
                    NetMessage::UserMessage(um) => {
                        let name = String::from_utf8_lossy(&um.name);
                        if name.trim_end_matches('\0') != "PStatus" || um.data.len() < 2 {
                            continue;
                        }
                        let (player, status) = (um.data[0], um.data[1]);
                        // `player` is an entity index, the slot plus one.
                        if c.slot.map(|s| s + 1) == Some(player) {
                            c.own += 1;
                            c.own_last = i32::from(status);
                            if std::env::var_os("PS_LIST").is_some() {
                                eprintln!("  own PStatus {status} at frame time {:.2}", frame.time);
                            }
                        } else {
                            c.others += 1;
                            c.players.insert(player);
                        }
                    }
                }
            }
        }
    }
    Ok(c)
}

fn main() {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    if paths.is_empty() {
        eprintln!("usage: pstatus_probe <demo> [<demo> ...]");
        std::process::exit(2);
    }
    println!("demo\tslot\town\town_last\tothers\tplayers");
    for path in &paths {
        let name = std::path::Path::new(path)
            .file_stem()
            .map_or(path.clone(), |s| s.to_string_lossy().into_owned());
        match probe(path) {
            Ok(c) => println!(
                "{name}\t{}\t{}\t{}\t{}\t{}",
                c.slot.map_or(-1, i32::from),
                c.own,
                c.own_last,
                c.others,
                c.players.len()
            ),
            Err(e) => eprintln!("{name}: {e}"),
        }
    }
}
