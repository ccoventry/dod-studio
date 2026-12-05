//! What the recorded view does on a stair step or a duck tap, and whether
//! one falls inside a grenade's screen shake (#1745).
//!
//! `ds_view_hide_screen_shake` rebuilds the recorded eye while a shake runs
//! (`goldsrc-hooks/src/screen_effects.rs`), with the recorder's stair
//! smoothing worked out again on the recorded body
//! (`goldsrc-hooks/src/stair_smoothing.rs`). This prints, per frame, the
//! numbers that rebuild reads from the recorded `ref_params_s`: the server clock (`svc_time`, the viewdemo bar), `simorg`
//! z, `viewheight` z, `vieworg` z, the eye offset `vieworg - simorg -
//! viewheight - 1/32` (horizontal size and up), `onground`, the duck key and
//! whether a `ScreenShake` (1 s) is running.
//!
//!     cargo run --release -p analysis --example shake_step_probe -- <demo> <from s> <to s>
//!
//! `from` and `to` are on the viewdemo bar's clock, in seconds. With `--survey`
//! instead of the times it counts, for the whole demo, the frames inside a
//! shake where the recorder stepped (`simorg` z moved 4-20 units on the ground
//! in one frame) or changed duck height (`viewheight` z moved), and the
//! largest per-frame jump of `viewheight` z, and the frames with the engine's
//! view smoothing flag on. With `--model` it runs the stair smoothing on the
//! recorded body alone, synced from the recorded eye every 1.1 s outside
//! shakes, and prints how far it lands from the recorded eye. `SHOW=1` also
//! prints each frame it misses by more than a unit.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]
use dem::open_demo_from_bytes;
use dem::types::{EngineMessage, FrameData, MessageData, NetMessage};

const NUDGE: f32 = 1.0 / 32.0;

struct Row {
    svc: f32,
    time: f32,
    sim_z: f32,
    vh_z: f32,
    org_z: f32,
    eye_h: f32,
    eye_up: f32,
    onground: i32,
    duck: bool,
    health: i32,
    spectator: i32,
    shake: bool,
    rtime: f32,
    smoothing: i32,
    intermission: i32,
}

fn rows(path: &str) -> Vec<Row> {
    let bytes = std::fs::read(path).expect("read demo");
    let demo = open_demo_from_bytes(&bytes).expect("parse demo");
    let mut out = Vec::new();
    let mut svc = 0.0f32;
    let mut shake_until = f32::MIN;
    for entry in &demo.directory.entries {
        for frame in &entry.frames {
            let FrameData::NetworkMessage(bt) = &frame.frame_data else {
                continue;
            };
            if let MessageData::Parsed(msgs) = &bt.1.messages {
                for m in msgs {
                    match m {
                        NetMessage::EngineMessage(em) => {
                            if let EngineMessage::SvcTime(st) = &**em {
                                svc = st.time;
                            }
                        }
                        NetMessage::UserMessage(um) => {
                            let name = String::from_utf8_lossy(&um.name);
                            if name.trim_end_matches('\0').ends_with("ScreenShake")
                                && um.data.len() >= 4
                            {
                                let d =
                                    u16::from_le_bytes([um.data[2], um.data[3]]) as f32 / 4096.0;
                                shake_until = shake_until.max(frame.time + d);
                            }
                        }
                    }
                }
            }
            let info = &bt.1.info;
            let p = &info.refparams;
            let eye: Vec<f32> = (0..3)
                .map(|i| p.view_origin[i] - p.sim_org[i] - p.view_height[i] - NUDGE)
                .collect();
            out.push(Row {
                svc,
                time: frame.time,
                sim_z: p.sim_org[2],
                vh_z: p.view_height[2],
                org_z: p.view_origin[2],
                eye_h: eye[0].hypot(eye[1]),
                eye_up: eye[2],
                onground: p.on_ground,
                duck: info.usercmd.buttons & 4 != 0,
                health: p.health,
                spectator: p.spectator,
                shake: frame.time <= shake_until,
                rtime: p.time,
                smoothing: p.smoothing,
                intermission: p.intermission,
            });
        }
    }
    out
}

fn survey(path: &str, rows: &[Row]) {
    let mut steps = (0, 0);
    let mut ducks = (0, 0);
    let mut max_vh_jump = 0.0f32;
    for w in rows.windows(2) {
        let [a, b] = w else { continue };
        if b.health <= 0 || b.spectator != 0 || a.health <= 0 {
            continue;
        }
        let dz = (b.sim_z - a.sim_z).abs();
        let step = b.onground != 0 && a.onground != 0 && (4.0..=20.0).contains(&dz);
        let duck = (b.vh_z - a.vh_z).abs() > 1e-3;
        max_vh_jump = max_vh_jump.max((b.vh_z - a.vh_z).abs());
        if step {
            steps.0 += 1;
            steps.1 += usize::from(b.shake);
        }
        if duck {
            ducks.0 += 1;
            ducks.1 += usize::from(b.shake);
        }
    }
    let smoothed = rows.iter().filter(|r| r.smoothing != 0).count();
    println!(
        "{path}: steps {} ({} in a shake), viewheight changes {} ({} in a shake), biggest viewheight jump {:.2},          frames with the engine's view smoothing on {smoothed}",
        steps.0, steps.1, ducks.0, ducks.1, max_vh_jump
    );
}

/// The client's stair smoothing (`V_CalcRefdef`, the Half-Life SDK's): the
/// eye trails an upward step at 150 units/s, never more than 18 below.
/// `state` is (oldz, lasttime); returns the eye's offset below `sim_z`.
fn stair(state: &mut (f32, f32), r: &Row) -> f32 {
    let (oldz, last) = state;
    let up = if r.smoothing == 0 && r.onground != 0 && r.sim_z - *oldz > 0.0 {
        *oldz += (r.rtime - *last).max(0.0) * 150.0;
        *oldz = oldz.min(r.sim_z).max(r.sim_z - 18.0);
        *oldz - r.sim_z
    } else {
        *oldz = r.sim_z;
        0.0
    };
    *last = r.rtime;
    up
}

/// How well [`stair`] run on the recorded body alone, from a state synced
/// every 1.1 s (a shake's length plus the tail), matches the recorded eye
/// height outside shakes.
fn model(path: &str, rows: &[Row]) {
    let mut errors = Vec::new();
    let mut state = (0.0f32, 0.0f32);
    let mut synced_at = f32::MIN;
    let mut moving = 0;
    for w in rows.windows(2) {
        let [a, b] = w else { continue };
        // The recorder's own eye: not a death or spectator camera, which sit
        // far off the body with `health` still above 0.
        let alive =
            |r: &Row| r.health > 0 && r.spectator == 0 && r.intermission == 0 && r.eye_h <= 8.0;
        if !alive(a) || !alive(b) || a.shake || b.shake {
            synced_at = f32::MIN;
            continue;
        }
        if b.rtime - synced_at > 1.1 || b.rtime < synced_at {
            state = (a.sim_z + a.eye_up, a.rtime);
            synced_at = b.rtime;
        }
        let up = stair(&mut state, b);
        if b.eye_up.abs() > 0.01 || up.abs() > 0.01 {
            moving += 1;
            errors.push((up - b.eye_up).abs());
            if (up - b.eye_up).abs() > 1.0 && std::env::var_os("SHOW").is_some() {
                println!(
                    "  {:.3} sim {:.2} vh {:.2} eye_up {:+.2} model {:+.2} ground {} smooth {} eye_h {:.2}",
                    b.svc, b.sim_z, b.vh_z, b.eye_up, up, b.onground, b.smoothing, b.eye_h
                );
            }
        }
    }
    errors.sort_by(f32::total_cmp);
    let at = |q: usize| {
        errors
            .get(errors.len().saturating_sub(1) * q / 100)
            .copied()
            .unwrap_or(0.0)
    };
    println!(
        "{path}: {moving} frames with a stair offset; model error median {:.3} p95 {:.3} p99 {:.3} max {:.3}, over 1 unit {}",
        at(50),
        at(95),
        at(99),
        at(100),
        errors.iter().filter(|e| **e > 1.0).count()
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--model") {
        for path in args.iter().filter(|a| !a.starts_with("--")) {
            model(path, &rows(path));
        }
        return;
    }
    if args.iter().any(|a| a == "--survey") {
        for path in args.iter().filter(|a| !a.starts_with("--")) {
            survey(path, &rows(path));
        }
        return;
    }
    let path = &args[0];
    let from: f32 = args[1].parse().expect("from");
    let to: f32 = args[2].parse().expect("to");
    println!("svc\ttime\tsim_z\tvh_z\torg_z\teye_h\teye_up\tground\tduck\thp\tshake");
    for r in rows(path).iter().filter(|r| r.svc >= from && r.svc <= to) {
        println!(
            "{:.3}\t{:.3}\t{:.2}\t{:.2}\t{:.2}\t{:.2}\t{:+.2}\t{}\t{}\t{}\t{}",
            r.svc,
            r.time,
            r.sim_z,
            r.vh_z,
            r.org_z,
            r.eye_h,
            r.eye_up,
            r.onground,
            u8::from(r.duck),
            r.health,
            u8::from(r.shake)
        );
    }
}
