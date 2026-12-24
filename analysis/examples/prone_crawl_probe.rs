//! What moves a player's view while he crawls prone, in a POV demo and in an
//! HLTV demo (issue #1892).
//!
//! The in-eye camera of a spectator is built from the watched player's
//! replicated origin and angles (`V_GetInEyePos`: pitch x -3, yaw and roll as
//! sent) and a velocity smoothed from his snapshots (`V_CalcSpectatorRefdef`),
//! then `V_CalcNormalRefdef` bobs and rolls it live. The player's own view is
//! whatever his client recorded. This prints the raw material for laying the
//! two side by side, as tab-separated rows:
//!
//! - `F time vx vy vz pitch yaw roll sx sy sz velx vely velz onground vh_z
//!   cl_pitch cl_yaw cl_roll punch_p punch_y punch_r` -- every frame's own
//!   header (`vieworg`, `viewangles`, `simorg`, `simvel`, `viewheight[2]`,
//!   `cl_viewangles`, `punchangle`; meaningful in a POV demo only);
//! - `E time entity ox oy oz ax ay az usehull gait sequence blend0 blend1
//!   ctrl0 ctrl1 ctrl2 ctrl3` -- every player entity (1-32) in every
//!   snapshot, with fields carried over from the last update;
//! - `P time player` -- the recording player (`refparams.player_num + 1`),
//!   when it changes;
//! - `N entity name` -- a player's name, from userinfo;
//! - `S time server_time` -- `svc_time`, the clock `viewdemo` and
//!   `ds_demo_seek_to` go by.
//!
//!     cargo run --release -p analysis --example prone_crawl_probe -- <demo> > rows.tsv
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]
use dem::open_demo_from_bytes;
use dem::types::{Delta, EngineMessage, FrameData, MessageData, NetMessage};
use std::collections::HashMap;
use std::io::Write;

fn clean(name: &str) -> &str {
    name.trim_matches(|c: char| c == '\0' || c.is_whitespace())
}

fn raw(delta: &Delta, name: &str) -> Option<u32> {
    let (_, v) = delta.iter().find(|(k, _)| clean(k) == name)?;
    Some(u32::from_le_bytes([
        *v.first()?,
        v.get(1).copied().unwrap_or(0),
        v.get(2).copied().unwrap_or(0),
        v.get(3).copied().unwrap_or(0),
    ]))
}

#[derive(Clone, Copy, Default)]
struct Player {
    origin: [f32; 3],
    angles: [f32; 3],
    usehull: u32,
    gait: u32,
    sequence: u32,
    /// `blending[0..2]` and `controller[0..4]`, in [`BYTES`]' order.
    bytes: [u32; 6],
}

const ORIGIN: [&str; 3] = ["origin[0]", "origin[1]", "origin[2]"];
const ANGLES: [&str; 3] = ["angles[0]", "angles[1]", "angles[2]"];
const BYTES: [&str; 6] = [
    "blending[0]",
    "blending[1]",
    "controller[0]",
    "controller[1]",
    "controller[2]",
    "controller[3]",
];

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("usage: prone_crawl_probe <demo>");
    let bytes = std::fs::read(path).expect("read demo");
    let demo = open_demo_from_bytes(&bytes).expect("parse demo");
    let mut players: HashMap<u16, Player> = HashMap::new();
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    let mut recorder = 0u16;

    let update = |out: &mut dyn Write,
                  players: &mut HashMap<u16, Player>,
                  time: f32,
                  entity: u16,
                  d: &Delta| {
        if !(1..=32).contains(&entity) {
            return;
        }
        let p = players.entry(entity).or_default();
        for axis in 0..3 {
            if let Some(v) = raw(d, ORIGIN[axis]) {
                p.origin[axis] = f32::from_bits(v);
            }
            if let Some(v) = raw(d, ANGLES[axis]) {
                p.angles[axis] = f32::from_bits(v);
            }
        }
        if let Some(v) = raw(d, "usehull") {
            p.usehull = v;
        }
        if let Some(v) = raw(d, "gaitsequence") {
            p.gait = v;
        }
        if let Some(v) = raw(d, "sequence") {
            p.sequence = v;
        }
        for (slot, name) in BYTES.iter().enumerate() {
            if let Some(v) = raw(d, name) {
                p.bytes[slot] = v;
            }
        }
        writeln!(
            out,
            "E\t{time:.4}\t{entity}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{}\t{}\t{}\t{}",
            p.origin[0],
            p.origin[1],
            p.origin[2],
            p.angles[0],
            p.angles[1],
            p.angles[2],
            p.usehull,
            p.gait,
            p.sequence,
            p.bytes.map(|b| b.to_string()).join("\t"),
        )
        .unwrap();
    };

    for entry in &demo.directory.entries {
        for frame in &entry.frames {
            let FrameData::NetworkMessage(bt) = &frame.frame_data else {
                continue;
            };
            let time = frame.time;
            let info = &bt.1.info;
            let p = &info.refparams;
            let player = u16::try_from(p.player_num + 1).unwrap_or(0);
            if player != recorder {
                recorder = player;
                writeln!(out, "P\t{time:.4}\t{player}").unwrap();
            }
            let g = |v: &Vec<f32>, i: usize| v.get(i).copied().unwrap_or(0.0);
            writeln!(
                out,
                "F\t{time:.4}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.2}\t{:.2}\t{:.2}\t{}\t{:.2}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}",
                g(&p.view_origin, 0),
                g(&p.view_origin, 1),
                g(&p.view_origin, 2),
                g(&p.view_angles, 0),
                g(&p.view_angles, 1),
                g(&p.view_angles, 2),
                g(&p.sim_org, 0),
                g(&p.sim_org, 1),
                g(&p.sim_org, 2),
                g(&p.sim_vel, 0),
                g(&p.sim_vel, 1),
                g(&p.sim_vel, 2),
                p.on_ground,
                g(&p.view_height, 2),
                g(&p.cl_viewangles, 0),
                g(&p.cl_viewangles, 1),
                g(&p.cl_viewangles, 2),
                g(&p.punch_angle, 0),
                g(&p.punch_angle, 1),
                g(&p.punch_angle, 2),
            )
            .unwrap();
            let MessageData::Parsed(msgs) = &bt.1.messages else {
                continue;
            };
            for m in msgs {
                let NetMessage::EngineMessage(em) = m else {
                    continue;
                };
                match &**em {
                    EngineMessage::SvcTime(st) => {
                        writeln!(out, "S\t{time:.4}\t{:.4}", st.time).unwrap();
                    }
                    EngineMessage::SvcUpdateUserInfo(ui) => {
                        let text = String::from_utf8_lossy(ui.user_info.as_slice()).to_string();
                        let parts: Vec<&str> = text
                            .trim_matches(|c| c == '\0' || c == '\\')
                            .split('\\')
                            .collect();
                        for pair in parts.chunks(2) {
                            if pair.len() == 2 && pair[0] == "name" {
                                writeln!(out, "N\t{}\t{}", u16::from(ui.index) + 1, pair[1])
                                    .unwrap();
                            }
                        }
                    }
                    EngineMessage::SvcPacketEntities(pe) => {
                        for es in &pe.entity_states {
                            update(&mut out, &mut players, time, es.entity_index, &es.delta);
                        }
                    }
                    EngineMessage::SvcDeltaPacketEntities(pe) => {
                        for es in &pe.entity_states {
                            if let Some(delta) = &es.delta {
                                update(&mut out, &mut players, time, es.entity_index, delta);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}
