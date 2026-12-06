//! The crouch ease replayed over real HLTV demos (#1791): every player's
//! snapshots, drawn the way the game interpolates them, through
//! [`CrouchEase`] frame by frame, against a reference that knows exactly
//! which part of each hull step the drawn origin shows. How the replay works
//! and what it found are in `docs/goldsrc_spectator_camera.md` ("Measuring
//! the reach rule").
//!
//!     cargo test --release -p goldsrc-hooks --lib crouch_replay -- --ignored --nocapture
//!
//! Demos come from `DOD_ANALYSIS_DEMOS` (one or more folders, `;`-separated),
//! else the PRE and POST installs' `dod` folders. Each of [`DEMOS`] found in
//! one of them is read; the test fails when none is.

use super::*;
use dem::open_demo_from_bytes;
use dem::types::{Delta, EngineMessage, FrameData, MessageData, NetMessage};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

/// The survey's 13 HLTV demos: 157 player-halves of 97 player names.
const DEMOS: [&str; 13] = [
    "wsod25_grp1_h1_hltv.dem",
    "wsod25_grp2_h1_hltv.dem",
    "wsod25_grp3_h1_hltv.dem",
    "wsod25_grp4_h1_hltv.dem",
    "wsod25_grp5_h1_hltv.dem",
    "wsod25_ply1_m2_h1_hltv.dem",
    "wsod25_ply3_m1_h1_hltv.dem",
    "ktps9qf-dice_clinic_m1_armory_h1_hltv.dem",
    "ktps9qf-dice_clinic_m2_harr_h1_hltv.dem",
    "hltv-ktps5-wk5-gold-saints-over-vs-bandits-half1.dem",
    "hltv-ktps5-wk5-gold-saints-over-vs-bandits-half2.dem",
    "HLTV-2403031054-dod_saints_b5.dem",
    "philan_day1_hltv-draft-forgotten_vs_lanballers_rr2_half1.dem",
];

/// Frames whose `shown` is further than this from the reference are bad.
const BAD_UNITS: f32 = 2.0;

/// One snapshot of one player, on the demo's `svc_time` clock.
#[derive(Clone, Copy, Debug)]
struct Snap {
    t: f32,
    z: f32,
    small: bool,
}

/// One replay setting: the frame rate, the chance of a hitch on each frame
/// and its length, how late after its `msg_time` a snapshot is seen, and
/// `ex_interp`.
struct Setting {
    fps: f32,
    hitch_chance: f32,
    hitch: (f32, f32),
    late: f32,
    interp: f32,
}

const fn setting(fps: f32, hitch_chance: f32, late: f32, interp: f32) -> Setting {
    Setting {
        fps,
        hitch_chance,
        hitch: (0.03, 0.15),
        late,
        interp,
    }
}

const SETTINGS: [Setting; 12] = [
    setting(20.0, 0.0, 0.0, 0.1),
    setting(20.0, 0.0, 0.02, 0.1),
    setting(30.0, 0.0, 0.02, 0.1),
    setting(60.0, 0.0, 0.0, 0.1),
    setting(60.0, 0.0, 0.02, 0.1),
    setting(60.0, 0.02, 0.02, 0.1),
    setting(144.0, 0.0, 0.02, 0.1),
    setting(144.0, 0.01, 0.02, 0.1),
    setting(300.0, 0.003, 0.02, 0.1),
    setting(20.0, 0.0, 0.02, 0.05),
    setting(60.0, 0.02, 0.02, 0.05),
    setting(144.0, 0.0, 0.02, 0.05),
];

fn demo_folders() -> Vec<PathBuf> {
    match std::env::var_os("DOD_ANALYSIS_DEMOS") {
        Some(v) => std::env::split_paths(&v).collect(),
        None => [
            "Half-Life - PRE-Anniversary for Movies",
            "Half-Life - POST-Anniversary for Movies",
        ]
        .iter()
        .map(|install| {
            PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\common")
                .join(install)
                .join("dod")
        })
        .collect(),
    }
}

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

/// Every player's snapshots in the demo's playback, on the `svc_time` clock,
/// for each player who changed hull at least once.
fn player_streams(bytes: &[u8]) -> Vec<(String, Vec<Snap>)> {
    let demo = open_demo_from_bytes(bytes).unwrap();
    let mut names: HashMap<u16, String> = HashMap::new();
    let mut state: HashMap<u16, (f32, bool)> = HashMap::new();
    let mut streams: HashMap<u16, Vec<Snap>> = HashMap::new();
    let mut svc: Option<(f32, f32)> = None;
    let mut last_frame_time = f32::NEG_INFINITY;
    for entry in &demo.directory.entries {
        for frame in &entry.frames {
            let FrameData::NetworkMessage(bt) = &frame.frame_data else {
                continue;
            };
            let time = frame.time;
            // The loading segment comes first; only the playback after it
            // counts.
            if time + 50.0 < last_frame_time {
                streams.clear();
                svc = None;
            }
            last_frame_time = time;
            let MessageData::Parsed(msgs) = &bt.1.messages else {
                continue;
            };
            for m in msgs {
                let NetMessage::EngineMessage(em) = m else {
                    continue;
                };
                let clock = svc.map(|(server, at)| server + (time - at));
                let mut update = |entity: u16, d: &Delta| {
                    if !(1..=32).contains(&entity) {
                        return;
                    }
                    let s = state.entry(entity).or_insert((0.0, false));
                    if let Some(v) = raw(d, "origin[2]") {
                        s.0 = f32::from_bits(v);
                    }
                    if let Some(v) = raw(d, "usehull") {
                        s.1 = v == 1;
                    }
                    let Some(t) = clock else {
                        return;
                    };
                    let stream = streams.entry(entity).or_default();
                    if stream.last().is_none_or(|last| t > last.t) {
                        stream.push(Snap {
                            t,
                            z: s.0,
                            small: s.1,
                        });
                    }
                };
                match &**em {
                    EngineMessage::SvcTime(st) => svc = Some((st.time, time)),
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
                        }
                    }
                    EngineMessage::SvcPacketEntities(pe) => {
                        for es in &pe.entity_states {
                            update(es.entity_index, &es.delta);
                        }
                    }
                    EngineMessage::SvcDeltaPacketEntities(pe) => {
                        for es in &pe.entity_states {
                            if let Some(delta) = &es.delta {
                                update(es.entity_index, delta);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    let mut out: Vec<(String, Vec<Snap>)> = streams
        .into_iter()
        .filter(|(_, s)| s.windows(2).any(|w| w[0].small != w[1].small))
        .map(|(e, s)| (names.get(&e).cloned().unwrap_or_default(), s))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// `note_snapshot`'s ground test, on snapshot `k` against the two before it.
fn is_ground_flip(s: &[Snap], k: usize) -> bool {
    let (new, old) = (s[k], s[k - 1]);
    let motion = if k >= 2 && old.t - s[k - 2].t <= SNAPSHOT_GAP_SECONDS {
        old.z - s[k - 2].z
    } else {
        0.0
    };
    let expected = if new.small { -HULL_STEP } else { HULL_STEP };
    new.t - old.t <= SNAPSHOT_GAP_SECONDS
        && ((new.z - old.z - motion) - expected).abs() <= STEP_TOLERANCE
}

/// What `shown` is with the render time known: a ground step from snapshot
/// `a` to `b` shows `(r - a) / (b - a)` of itself at render time `r`.
struct Reference {
    base: f32,
    /// (start, end, into the small hull)
    pending: VecDeque<(f32, f32, bool)>,
    next: usize,
}

impl Reference {
    fn new() -> Self {
        Self {
            base: 0.0,
            pending: VecDeque::new(),
            next: 0,
        }
    }

    fn reset(&mut self, small: bool, arrived: usize) {
        self.pending.clear();
        self.base = if small { HULL_STEP } else { 0.0 };
        self.next = arrived + 1;
    }

    fn shown(&mut self, s: &[Snap], arrived: usize, r: f32) -> f32 {
        while self.next <= arrived {
            let k = self.next;
            self.next += 1;
            if k == 0 || s[k].small == s[k - 1].small {
                continue;
            }
            if is_ground_flip(s, k) {
                self.pending.push_back((s[k - 1].t, s[k].t, s[k].small));
            } else {
                self.pending.clear();
                self.base = if s[k].small { HULL_STEP } else { 0.0 };
            }
        }
        while let Some(&(a, b, small)) = self.pending.front() {
            if r >= b {
                self.base = if small { HULL_STEP } else { 0.0 };
                self.pending.pop_front();
                continue;
            }
            if r <= a {
                return self.base;
            }
            let f = (r - a) / (b - a);
            return if small {
                HULL_STEP * f
            } else {
                HULL_STEP * (1.0 - f)
            };
        }
        self.base
    }
}

/// A small xorshift, so every run replays the same frame times.
struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Frames and bad frames of one stream under one setting.
fn replay(s: &[Snap], setting: &Setting, seed: u64) -> (u64, u64) {
    let mut rng = Rng(seed | 1);
    let mut ease = CrouchEase::new();
    let mut reference = Reference::new();
    let (mut frames, mut bad) = (0u64, 0u64);
    let mut arrived = 0usize;
    let mut lo = 0usize;
    let end = f64::from(s[s.len() - 1].t);
    let mut t = f64::from(s[0].t + setting.late);
    while t <= end {
        while arrived + 1 < s.len() && f64::from(s[arrived + 1].t + setting.late) <= t {
            arrived += 1;
        }
        // The drawn origin: a lerp at the render time over the snapshots
        // seen so far; past the newest it carries on along the last two for
        // up to a fifth of their gap, then holds (as the game's does, see
        // the test `Sim::drawn`).
        let r = (t - f64::from(setting.interp)) as f32;
        lo = lo.min(arrived);
        while lo < arrived && s[lo + 1].t <= r {
            lo += 1;
        }
        let drawn_z = if lo < arrived {
            let (a, b) = (s[lo], s[lo + 1]);
            a.z + (b.z - a.z) * ((r - a.t) / (b.t - a.t)).clamp(0.0, 1.0)
        } else if lo > 0 {
            let (a, b) = (s[lo - 1], s[lo]);
            a.z + (b.z - a.z) * ((r - a.t) / (b.t - a.t)).clamp(0.0, 1.2)
        } else {
            s[lo].z
        };
        let snapshot = |k: usize| Snapshot {
            msg_time: s[k].t,
            z: s[k].z,
            small_hull: s[k].small,
        };
        let frame = Frame {
            time: t,
            target: 3,
            drawn_z,
            snapshot: snapshot(arrived),
            previous: snapshot(arrived.saturating_sub(1)),
            upcoming_down: None,
        };
        if ease.starts_over(&frame) {
            reference.reset(s[arrived].small, arrived);
        }
        let shown = ease.eye_height(&frame) - STAND_EYE + ease.depth;
        let truth = reference.shown(s, arrived, r);
        frames += 1;
        bad += u64::from((shown - truth).abs() > BAD_UNITS);
        let mut dt = 1.0 / setting.fps;
        if setting.hitch_chance > 0.0 && rng.unit() < setting.hitch_chance {
            dt += setting.hitch.0 + (setting.hitch.1 - setting.hitch.0) * rng.unit();
        }
        t += f64::from(dt);
    }
    (frames, bad)
}

#[test]
#[ignore]
fn crouch_replay_over_real_hltv_demos() {
    let folders = demo_folders();
    let mut streams = vec![];
    let mut demos = 0;
    for name in DEMOS {
        let Some(path) = folders.iter().map(|f| f.join(name)).find(|p| p.is_file()) else {
            println!("not found: {name}");
            continue;
        };
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        demos += 1;
        for (player, s) in player_streams(&bytes) {
            if s.len() >= 10 {
                streams.push((name, player, s));
            }
        }
    }
    assert!(
        demos > 0,
        "none of the survey's demos in {folders:?} (set DOD_ANALYSIS_DEMOS)"
    );
    let mut players: Vec<&str> = streams.iter().map(|(_, p, _)| p.as_str()).collect();
    players.sort_unstable();
    players.dedup();
    let seconds: f32 = streams
        .iter()
        .map(|(_, _, s)| s[s.len() - 1].t - s[0].t)
        .sum();
    println!(
        "{demos} demos, {} player-halves, {} player names, {:.1} hours",
        streams.len(),
        players.len(),
        seconds / 3600.0
    );
    println!("fps\thitch chance\tlate (s)\tex_interp\tframes\tbad frames");
    for setting in &SETTINGS {
        let (mut frames, mut bad) = (0, 0);
        for (i, (_, _, s)) in streams.iter().enumerate() {
            let (f, b) = replay(s, setting, i as u64 * 31 + 7);
            frames += f;
            bad += b;
        }
        println!(
            "{}\t{}\t{}\t{}\t{frames}\t{bad}",
            setting.fps, setting.hitch_chance, setting.late, setting.interp
        );
    }
}
