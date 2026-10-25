//! How clean is each demo's recording? One CSV row per demo of connection and
//! smoothness measures, for picking test demos that were recorded on a good
//! connection (a demo recorded through packet loss warps and jitters, so what a
//! test sees in it can be wrong).
//!
//!     cargo run --release -p analysis --example recording_quality_probe -- --header
//!     cargo run --release -p analysis --example recording_quality_probe -- a.dem b.dem ...
//!
//! Measures, all from the demo itself:
//!
//! - **Lost packets:** `incoming_sequence` on each network frame is the
//!   recorder's received-packet counter. A step of more than one is a packet the
//!   recorder never got. `seq_loss_pct` is missing / expected over the playback
//!   section; `seq_gaps_min` is gap events per minute.
//! - **Scoreboard ping and loss:** `svc_pings` for the recorder's own slot. The
//!   parser in `dem-patch` reads that message as 8+8+8 bits per entry, but the
//!   wire is 5 (slot) + 12 (ping) + 7 (loss) bits, the same 25 bits in total, so
//!   this re-splits the three bytes.
//! - **Packet interval:** `svc_time` steps between packets; `svct_gaps_min` counts
//!   steps over 2.5x the median (a missed or choked update).
//! - **Frame interval:** the demo clock (`frame.time`) between network frames;
//!   `dt_p99_ms` and gaps over 50/100 ms per minute.
//! - **Origin jumps (POV only):** `refparams.sim_org` moving horizontally faster
//!   than a player can run, for one isolated frame and under a teleport's
//!   distance. That is a prediction snap: the warp a bad connection shows on
//!   screen. HLTV demos record no camera motion here, so the column is blank.
//! - **Relative frame gaps:** intervals over 2.5x the demo's median interval,
//!   which works for HLTV demos' 20-30 fps as well as POV's ~100.
//!
//! Each file is parsed in turn; a parse failure prints a `PARSEFAIL` row and
//! moves on. Run in batches of ~40 from a driver so a crash costs one batch.

use dem::open_demo_from_bytes;
use dem::types::{EngineMessage, FrameData, MessageData, NetMessage};
use std::collections::HashMap;

fn quantile(v: &mut [f32], q: f32) -> f32 {
    if v.is_empty() {
        return f32::NAN;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let i = ((v.len() - 1) as f32 * q).round() as usize;
    v[i.min(v.len() - 1)]
}

fn userinfo_fields(raw: &[u8]) -> HashMap<String, String> {
    let s = String::from_utf8_lossy(raw).to_string();
    let parts: Vec<&str> = s
        .trim_matches(|c| c == '\0' || c == '\\')
        .split('\\')
        .collect();
    parts
        .chunks(2)
        .filter(|c| c.len() == 2)
        .map(|c| (c[0].to_string(), c[1].trim_end_matches('\0').to_string()))
        .collect()
}

fn csv(s: &str) -> String {
    let s = s.replace(['"', ',', '\n', '\r'], " ");
    s.trim().to_string()
}

const HEADER: &str = "file,type,map,recorder,recorder_sid,duration_s,net_frames,fps_med,\
dt_p99_ms,gaps50_min,gaps100_min,gaps_rel_min,pkt_med_ms,svct_gaps_min,seq_loss_pct,seq_gaps_min,\
ping_med,ping_p95,loss_med,loss_nonzero_pct,ping_samples,jumps_min,jumps,\
ui_rate,ui_updaterate,ui_cmdrate,lerp_msec_med";

fn probe(path: &str) -> String {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => return format!("{},READFAIL,{}", csv(file), csv(&e.to_string())),
    };
    let demo = match open_demo_from_bytes(&bytes) {
        Ok(d) => d,
        Err(e) => return format!("{},PARSEFAIL,{}", csv(file), csv(&e.to_string())),
    };
    drop(bytes);

    let map = demo
        .header
        .map_name
        .to_str()
        .map(|s| s.trim_end_matches('\0'))
        .unwrap_or("?")
        .to_string();

    let mut is_hltv = false;
    let mut recorder_slot: Option<u8> = None;
    let mut userinfo: HashMap<u8, HashMap<String, String>> = HashMap::new();

    let mut frame_dts: Vec<f32> = Vec::new();
    let mut gaps50 = 0u32;
    let mut gaps100 = 0u32;
    let mut first_t: Option<f32> = None;
    let mut last_t = 0f32;
    let mut prev_t: Option<f32> = None;
    let mut net_frames = 0u32;

    let mut svc_times: Vec<f32> = Vec::new();
    let mut seq_prev: Option<i32> = None;
    let mut seq_first: Option<i32> = None;
    let mut seq_missing = 0i64;
    let mut seq_gap_events = 0u32;

    let mut pings: Vec<f32> = Vec::new();
    let mut losses: Vec<f32> = Vec::new();
    let mut lerps: Vec<f32> = Vec::new();

    let mut prev_org: Option<([f32; 3], f32)> = None;
    let mut jumps = 0u32;
    let mut pending_jump = false;
    let mut prev_fast = false;

    // Entry 0 is the loading section; playback is the rest.
    for (ei, entry) in demo.directory.entries.iter().enumerate() {
        for frame in &entry.frames {
            let FrameData::NetworkMessage(bt) = &frame.frame_data else {
                continue;
            };
            let nm = &bt.1;
            if let MessageData::Parsed(msgs) = &nm.messages {
                for m in msgs {
                    let NetMessage::EngineMessage(em) = m else {
                        continue;
                    };
                    match &**em {
                        EngineMessage::SvcHltv(_) | EngineMessage::SvcDirector(_) => is_hltv = true,
                        EngineMessage::SvcServerInfo(si) => recorder_slot = Some(si.player_index),
                        EngineMessage::SvcUpdateUserInfo(ui) => {
                            let f = userinfo_fields(ui.user_info.as_slice());
                            if !f.is_empty() {
                                userinfo.insert(ui.index, f);
                            }
                        }
                        EngineMessage::SvcTime(t) if ei > 0 => svc_times.push(t.time),
                        EngineMessage::SvcPings(p) if ei > 0 => {
                            for e in &p.pings {
                                let (Some(a), Some(b), Some(c)) = (e.player_id, e.ping, e.loss)
                                else {
                                    continue;
                                };
                                // Re-split 24 bits: 5 slot, 12 ping, 7 loss.
                                let v = u32::from(a) | u32::from(b) << 8 | u32::from(c) << 16;
                                let slot = (v & 0x1f) as u8;
                                let ping = (v >> 5) & 0xfff;
                                let loss = (v >> 17) & 0x7f;
                                if Some(slot) == recorder_slot {
                                    pings.push(ping as f32);
                                    losses.push(loss as f32);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            if ei == 0 {
                continue;
            }
            net_frames += 1;
            let t = frame.time;
            first_t.get_or_insert(t);
            last_t = last_t.max(t);
            if let Some(p) = prev_t {
                let dt = t - p;
                if dt > 0.0 && dt < 5.0 {
                    frame_dts.push(dt);
                    if dt > 0.05 {
                        gaps50 += 1;
                    }
                    if dt > 0.1 {
                        gaps100 += 1;
                    }
                }
            }
            prev_t = Some(t);

            let seq = nm.sequence_info.incoming_sequence;
            seq_first.get_or_insert(seq);
            if let Some(p) = seq_prev
                && seq > p
            {
                let step = i64::from(seq - p);
                if step > 1 && step < 1000 {
                    seq_missing += step - 1;
                    seq_gap_events += 1;
                }
            }
            if seq_prev.is_none_or(|p| seq > p) {
                seq_prev = Some(seq);
            }

            lerps.push(f32::from(nm.info.usercmd.lerp_msec));

            let rp = &nm.info.refparams;
            let org = if is_hltv {
                &rp.view_origin
            } else {
                &rp.sim_org
            };
            if org.len() == 3 {
                let o = [org[0], org[1], org[2]];
                let alive = is_hltv || (rp.health > 0 && rp.spectator == 0);
                if let Some((po, pt)) = prev_org {
                    let dt = t - pt;
                    let dx = o[0] - po[0];
                    let dy = o[1] - po[1];
                    let hd = (dx * dx + dy * dy).sqrt();
                    // DoD sprint is under 400 u/s; allow 500 plus slack. Above
                    // 250 units in one frame is a respawn or camera cut.
                    // Only an isolated fast frame counts: a run of them is
                    // something really moving fast (a death cam, a push).
                    let fast = alive && dt > 0.0 && dt < 0.2 && hd > 500.0 * dt + 6.0;
                    if pending_jump && !fast {
                        jumps += 1;
                    }
                    pending_jump = fast && !prev_fast && hd < 250.0;
                    if pending_jump && std::env::var_os("RQP_DEBUG").is_some() && jumps <= 30 {
                        eprintln!(
                            "jump t={t:.2} dt={:.1}ms hd={hd:.1} dz={:.1} seq={} ground={}",
                            dt * 1000.0,
                            o[2] - po[2],
                            nm.sequence_info.incoming_sequence,
                            rp.on_ground
                        );
                    }
                    prev_fast = fast;
                }
                prev_org = if alive { Some((o, t)) } else { None };
            }
        }
    }

    let dur = (last_t - first_t.unwrap_or(0.0)).max(0.001);
    let mins = dur / 60.0;
    let dt_med = quantile(&mut frame_dts.clone(), 0.5);
    let fps_med = 1.0 / dt_med;
    // Relative to the demo's own rate: an HLTV demo records at 20-30 fps, so
    // a fixed 50 ms threshold would flag its every frame.
    let gaps_rel = frame_dts.iter().filter(|d| **d > dt_med * 2.5).count();
    let dt_p99 = quantile(&mut frame_dts, 0.99) * 1000.0;

    let mut svc_dts: Vec<f32> = svc_times
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|d| *d > 0.0 && *d < 5.0)
        .collect();
    let pkt_med = quantile(&mut svc_dts.clone(), 0.5);
    let svct_gaps = svc_dts
        .iter()
        .filter(|d| **d > (pkt_med * 2.5).max(0.04))
        .count();
    svc_dts.clear();

    let seq_span = i64::from(seq_prev.unwrap_or(0) - seq_first.unwrap_or(0)).max(1);
    let seq_loss_pct = seq_missing as f32 * 100.0 / seq_span as f32;

    let ping_n = pings.len();
    let ping_med = quantile(&mut pings.clone(), 0.5);
    let ping_p95 = quantile(&mut pings, 0.95);
    let loss_nz = if losses.is_empty() {
        f32::NAN
    } else {
        losses.iter().filter(|l| **l > 0.0).count() as f32 * 100.0 / losses.len() as f32
    };
    let loss_med = quantile(&mut losses, 0.5);
    let lerp_med = quantile(&mut lerps, 0.5);

    let rec = recorder_slot.and_then(|s| userinfo.get(&s));
    let get = |k: &str| {
        rec.and_then(|f| f.get(k))
            .map(|s| csv(s))
            .unwrap_or_default()
    };
    let sid = {
        let s = get("*sid");
        if s.is_empty() { get("*fid") } else { s }
    };

    let f = |x: f32| {
        if x.is_finite() {
            format!("{x:.2}")
        } else {
            String::new()
        }
    };
    format!(
        "{},{},{},{},{},{:.0},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
        csv(file),
        if is_hltv { "HLTV" } else { "POV" },
        csv(&map),
        get("name"),
        sid,
        dur,
        net_frames,
        f(fps_med),
        f(dt_p99),
        f(gaps50 as f32 / mins),
        f(gaps100 as f32 / mins),
        f(gaps_rel as f32 / mins),
        f(pkt_med * 1000.0),
        f(svct_gaps as f32 / mins),
        f(seq_loss_pct),
        f(seq_gap_events as f32 / mins),
        f(ping_med),
        f(ping_p95),
        f(loss_med),
        f(loss_nz),
        ping_n,
        if is_hltv {
            String::new()
        } else {
            f(jumps as f32 / mins)
        },
        if is_hltv {
            String::new()
        } else {
            jumps.to_string()
        },
        get("rate"),
        get("cl_updaterate"),
        get("cl_cmdrate"),
        f(lerp_med),
    )
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: recording_quality_probe [--header] <demo>...");
        std::process::exit(2);
    }
    for a in &args {
        if a == "--header" {
            println!("{HEADER}");
            continue;
        }
        println!("{}", probe(a));
    }
}
