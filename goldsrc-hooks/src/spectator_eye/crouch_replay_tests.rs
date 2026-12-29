//! The crouch ease replayed over real HLTV demos (#1791): every player's
//! snapshots, drawn the way the game interpolates them, through
//! [`CrouchEase`] frame by frame, against a reference that knows exactly
//! which part of each hull step the drawn origin shows. Each setting runs
//! twice, without the look-ahead and with it (#1900): with it, the frames
//! where the player stands are also checked for a camera sunk with no
//! ground crouch coming, or off POV's curve with one coming, going by a read
//! of each flip that knows what comes after it ([`settles_into_a_crouch`]).
//! How the replay works and what it found are in
//! `docs/goldsrc_spectator_camera.md` ("Measuring it").
//!
//!     cargo test --release -p goldsrc-hooks --lib crouch_replay -- --ignored --nocapture
//!
//! A second ignored test, [`crouch_motion_split_over_real_hltv_demos`],
//! re-measures the survey behind [`CROUCH_MOTION_LIMIT`].
//!
//! Demos come from `DOD_ANALYSIS_DEMOS` (one or more folders, `;`-separated),
//! else the PRE and POST installs' `dod` folders. Each of [`DEMOS`] and
//! [`FIXTURES`] found in one of them is read; the test fails when none is.
//! [`the_fixture_demos_players_keep_the_step_out_of_the_camera`] is a short
//! run over the tracked ones that needs no installs.

use super::tests::pushed;
use super::*;
use dem::open_demo_from_bytes;
use dem::types::{Delta, EngineMessage, FrameData, MessageData, NetMessage};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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

/// The tracked demos in `test-fixtures/`: POV recordings, for the other
/// players in them.
const FIXTURES: [&str; 2] = ["ci_fixture.dem", "dodstudio_benchmark_anzio.dem"];

/// Frames whose `shown` is further than this from the reference are bad.
const BAD_UNITS: f32 = 2.0;

/// One snapshot of one player, on the demo's `svc_time` clock.
#[derive(Clone, Copy, Debug)]
struct Snap {
    t: f32,
    /// `origin[0]` and `origin[1]`.
    across: [f32; 2],
    z: f32,
    small: bool,
    /// Its history entry's time (`curstate.animtime`), on the same clock.
    entry_at: f32,
}

/// One replay setting: the frame rate, the chance of a hitch on each frame
/// and its length, how late after its `msg_time` a snapshot is seen,
/// `ex_interp`, and how far the engine's own timing is from what the ease
/// takes it to be.
#[derive(Debug)]
struct Setting {
    fps: f32,
    hitch_chance: f32,
    hitch: (f32, f32),
    late: f32,
    interp: f32,
    /// The engine draws this much after the clock less `ex_interp`: up to a
    /// snapshot either way in game (`prone_pitch`).
    draws_off: f32,
}

const fn setting(fps: f32, hitch_chance: f32, late: f32, interp: f32) -> Setting {
    Setting {
        fps,
        hitch_chance,
        hitch: (0.03, 0.15),
        late,
        interp,
        draws_off: 0.0,
    }
}

const fn drawing_off(draws_off: f32, setting: Setting) -> Setting {
    Setting {
        draws_off,
        ..setting
    }
}

const SETTINGS: [Setting; 16] = [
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
    drawing_off(-0.03, setting(144.0, 0.0, 0.02, 0.1)),
    drawing_off(-0.015, setting(144.0, 0.0, 0.02, 0.1)),
    drawing_off(0.015, setting(144.0, 0.0, 0.02, 0.1)),
    drawing_off(0.03, setting(144.0, 0.0, 0.02, 0.1)),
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
    let mut state: HashMap<u16, ([f32; 3], bool, f32)> = HashMap::new();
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
                    let s = state.entry(entity).or_insert(([0.0; 3], false, 0.0));
                    for (axis, name) in ["origin[0]", "origin[1]", "origin[2]"]
                        .into_iter()
                        .enumerate()
                    {
                        if let Some(v) = raw(d, name) {
                            s.0[axis] = f32::from_bits(v);
                        }
                    }
                    if let Some(v) = raw(d, "usehull") {
                        s.1 = v == 1;
                    }
                    // Sent as hundredths of a second before the packet's own
                    // `svc_time`, cut to one.
                    if let (Some(v), Some((server, _))) = (raw(d, "animtime"), svc) {
                        let hundredths = (server * 100.0).floor() - f32::from_bits(v);
                        s.2 = hundredths / 100.0;
                    }
                    let Some(t) = clock else {
                        return;
                    };
                    let stream = streams.entry(entity).or_default();
                    if stream.last().is_none_or(|last| t > last.t) {
                        stream.push(Snap {
                            t,
                            across: [s.0[0], s.0[1]],
                            z: s.0[2],
                            small: s.1,
                            entry_at: s.2,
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

impl Snap {
    fn snapshot(self) -> Snapshot {
        Snapshot {
            msg_time: self.t,
            z: self.z,
            small_hull: self.small,
        }
    }

    fn origin(self) -> [f32; 3] {
        [self.across[0], self.across[1], self.z]
    }

    /// As the hook reads it.
    fn seen(self) -> Seen {
        Seen {
            snapshot: self.snapshot(),
            entry: Entry {
                time: self.entry_at,
                origin: self.origin(),
            },
        }
    }
}

/// The ease's ground test ([`is_ground_flip`]), on snapshot `k` against the
/// two before it.
fn ground_flip_at(s: &[Snap], k: usize) -> bool {
    let older = k.checked_sub(2).map(|o| s[o].snapshot());
    is_ground_flip(older, s[k - 1].snapshot(), s[k].snapshot())
}

/// The engine's side of a replay: the position history it draws the origin
/// from, and how much of the hull's step each of its entries stands for.
struct Engine<'a> {
    snaps: &'a [Snap],
    /// The snapshots with an entry, in the order they were pushed: one whose
    /// animtime did not change gets none.
    pushed: Vec<usize>,
    /// The last flip in the air, or snapshot the ease started over at: every
    /// entry before it stands for its hull.
    settled: usize,
}

impl<'a> Engine<'a> {
    fn new(snaps: &'a [Snap]) -> Self {
        Self {
            snaps,
            pushed: vec![0],
            settled: 0,
        }
    }

    /// Snapshot `k` arrives, the one after the last.
    fn arrive(&mut self, k: usize) {
        let s = self.snaps;
        if self
            .pushed
            .last()
            .is_none_or(|&last| s[last].entry_at != s[k].entry_at)
        {
            self.pushed.push(k);
        }
        if s[k].small != s[k - 1].small && !ground_flip_at(s, k) {
            self.settled = k;
        }
    }

    /// The two snapshots drawn between at render time `r`, and how far: from
    /// the newest back, the first entry before it and the one pushed after.
    /// Past the newest it carries on along the last two for up to a fifth of
    /// their gap, then holds (see the test `Sim::between`).
    fn between(&self, r: f32) -> (usize, usize, f32) {
        let s = self.snaps;
        let older = self.pushed.iter().rposition(|&k| s[k].entry_at < r);
        let (a, b, most) = match (older, self.pushed.as_slice()) {
            (Some(i), pushed) if i + 1 < pushed.len() => (pushed[i], pushed[i + 1], 1.0),
            (Some(_), [.., a, b]) => (*a, *b, 1.2),
            (_, pushed) => (pushed[0], pushed[0], 0.0),
        };
        let span = s[b].entry_at - s[a].entry_at;
        let along = if span > 0.0 {
            ((r - s[a].entry_at) / span).clamp(0.0, most)
        } else {
            1.0
        };
        (a, b, along)
    }

    fn origin(&self, (a, b, along): (usize, usize, f32)) -> [f32; 3] {
        let (from, to) = (self.snaps[a].origin(), self.snaps[b].origin());
        std::array::from_fn(|k| from[k] + (to[k] - from[k]) * along)
    }

    /// How much of the step that origin has in it.
    fn shown(&self, (a, b, along): (usize, usize, f32)) -> f32 {
        let step = |k: usize| {
            if self.snaps[k.max(self.settled)].small {
                HULL_STEP
            } else {
                0.0
            }
        };
        step(a) + (step(b) - step(a)) * along.min(1.0)
    }

    fn history(&self) -> History {
        let entries = self.pushed.iter().rev();
        History::new(entries.map(|&k| pushed(self.snaps[k].seen().entry)))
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

/// Whether the replay gives the ease the demo file's ground crouches, as the
/// hook does when it has read the demo (`crate::lookahead`).
#[derive(Clone, Copy, PartialEq)]
enum LookAhead {
    Off,
    On,
}

/// What one replay counted.
#[derive(Clone, Copy, Default)]
struct Counts {
    frames: u64,
    /// Frames whose `shown` is more than [`BAD_UNITS`] off the reference.
    bad: u64,
    /// Frames with the snapshots saying standing and the camera more than
    /// [`BAD_UNITS`] under standing height with no ground crouch coming, by
    /// [`settles_into_a_crouch`]: the sink before a duck-tap (#1900).
    sunk_for_nothing: u64,
    /// Frames with the snapshots saying standing, a ground crouch coming by
    /// [`settles_into_a_crouch`] within the look-ahead's lead, and the
    /// camera more than [`BAD_UNITS`] off POV's curve ending at its flip.
    off_povs_curve: u64,
}

impl std::ops::AddAssign for Counts {
    fn add_assign(&mut self, other: Self) {
        self.frames += other.frames;
        self.bad += other.bad;
        self.sunk_for_nothing += other.sunk_for_nothing;
        self.off_povs_curve += other.off_povs_curve;
    }
}

/// The reference's own read of a flip into the small hull at snapshot `k`,
/// which knows what comes after it and doesn't use the ease's ground test: a
/// crouch on the ground drops the origin most of the hull's 18 units at the
/// flip and stays there, where a duck in the air (after a duck-tap's pop, or
/// in a jump) barely moves it at the flip and then falls.
fn settles_into_a_crouch(s: &[Snap], k: usize) -> bool {
    let drop = s[k - 1].z - s[k].z;
    let lowest = s[k..]
        .iter()
        .take_while(|n| n.t - s[k].t <= 0.3)
        .map(|n| n.z)
        .fold(s[k].z, f32::min);
    drop >= 12.0 && lowest >= s[k].z - 15.0
}

/// The snapshots that first show the player in the small hull.
fn flips_down(s: &[Snap]) -> Vec<usize> {
    (1..s.len())
        .filter(|&k| s[k].small && !s[k - 1].small)
        .collect()
}

/// What the eased depth should be at `t` going by the reference: POV's
/// curve ending as the flip arrives when a ground crouch's flip arrives
/// within the look-ahead's lead, else 0 (standing). `flips` is
/// [`flips_down`], `late` how long after its `msg_time` a snapshot is seen.
fn reference_depth(s: &[Snap], flips: &[usize], t: f64, late: f32) -> f32 {
    let arrival = |k: usize| f64::from(s[k].t + late);
    let i = flips.partition_point(|&k| arrival(k) <= t);
    match flips.get(i) {
        Some(&k) if arrival(k) <= t + LEAD_SECONDS && settles_into_a_crouch(s, k) => {
            let into = (t - (arrival(k) - LEAD_SECONDS)) / DUCK_SECONDS;
            (smoothstep(into) * f64::from(FULL_DEPTH)) as f32
        }
        _ => 0.0,
    }
}

/// When the flip the frame at `t` would look ahead to arrives: the first
/// of `downs` (the timeline's ground crouches, by `msg_time`) after the
/// newest snapshot and within [`LOOK_AHEAD_SECONDS`] of it, as
/// `crate::lookahead` answers it.
fn upcoming_down(downs: &[f32], newest: f32, late: f32) -> Option<f64> {
    let i = downs.partition_point(|&d| d <= newest);
    downs
        .get(i)
        .filter(|&&d| d <= newest + LOOK_AHEAD_SECONDS)
        .map(|&d| f64::from(d + late))
}

/// The counts of one stream under one setting.
fn replay(s: &[Snap], setting: &Setting, seed: u64, look_ahead: LookAhead) -> Counts {
    let mut rng = Rng(seed | 1);
    let mut ease = CrouchEase::new();
    let mut engine = Engine::new(s);
    let flips = flips_down(s);
    // The timeline's ground crouches, read with the ease's own test, as
    // `lookahead::timeline` lists them.
    let downs: Vec<f32> = match look_ahead {
        LookAhead::Off => vec![],
        LookAhead::On => flips
            .iter()
            .filter(|&&k| ground_flip_at(s, k))
            .map(|&k| s[k].t)
            .collect(),
    };
    let mut counts = Counts::default();
    let mut arrived = 0usize;
    // When the newest hull flip seen arrived: the ease is still moving for a
    // moment after one, which the depth counts leave out.
    let mut last_flip = f64::NEG_INFINITY;
    let end = f64::from(s[s.len() - 1].t);
    let mut t = f64::from(s[0].t + setting.late);
    while t <= end {
        while arrived + 1 < s.len() && f64::from(s[arrived + 1].t + setting.late) <= t {
            arrived += 1;
            engine.arrive(arrived);
            if s[arrived].small != s[arrived - 1].small {
                last_flip = f64::from(s[arrived].t + setting.late);
            }
        }
        let r = (t - f64::from(setting.interp) + f64::from(setting.draws_off)) as f32;
        let drawn = engine.between(r);
        let frame = Frame {
            time: t,
            interp: f64::from(setting.interp),
            target: 3,
            drawn: engine.origin(drawn),
            newest: s[arrived].seen(),
            previous: s[arrived.saturating_sub(1)].seen(),
            history: engine.history(),
            upcoming_down: upcoming_down(&downs, s[arrived].t, setting.late),
        };
        if ease.starts_over(&frame) {
            engine.settled = arrived;
        }
        let shown = ease.eye_height(&frame) - STAND_EYE + ease.depth;
        let truth = engine.shown(drawn);
        counts.frames += 1;
        counts.bad += u64::from((shown - truth).abs() > BAD_UNITS);
        if look_ahead == LookAhead::On && !s[arrived].small && t - last_flip > 0.2 {
            let want = reference_depth(s, &flips, t, setting.late);
            if want == 0.0 {
                counts.sunk_for_nothing += u64::from(ease.depth > BAD_UNITS);
            } else {
                counts.off_povs_curve += u64::from((ease.depth - want).abs() > BAD_UNITS);
            }
        }
        let mut dt = 1.0 / setting.fps;
        if setting.hitch_chance > 0.0 && rng.unit() < setting.hitch_chance {
            dt += setting.hitch.0 + (setting.hitch.1 - setting.hitch.0) * rng.unit();
        }
        t += f64::from(dt);
    }
    counts
}

/// A demo's players with enough snapshots to replay.
fn streams_of(path: &Path) -> Vec<(String, Vec<Snap>)> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut streams = player_streams(&bytes);
    streams.retain(|(_, s)| s.len() >= 10);
    streams
}

fn replay_all(streams: &[(String, Vec<Snap>)], setting: &Setting, look_ahead: LookAhead) -> Counts {
    let mut counts = Counts::default();
    for (i, (_, s)) in streams.iter().enumerate() {
        counts += replay(s, setting, i as u64 * 31 + 7, look_ahead);
    }
    counts
}

/// The players in the tracked demos, at the settings #1792 was worst at: slow
/// frames, a short `ex_interp`, and hitches that hide snapshots.
#[test]
fn the_fixture_demos_players_keep_the_step_out_of_the_camera() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test-fixtures");
    let streams: Vec<_> = FIXTURES
        .iter()
        .flat_map(|name| streams_of(&folder.join(name)))
        .collect();
    assert!(streams.len() >= 15, "{} players", streams.len());
    for (setting, most) in [
        (setting(20.0, 0.0, 0.02, 0.1), 0),
        (setting(60.0, 0.02, 0.02, 0.1), 0),
        (setting(60.0, 0.02, 0.02, 0.05), 0),
    ] {
        let bad = replay_all(&streams, &setting, LookAhead::Off).bad;
        assert!(bad <= most, "{setting:?}: {bad} frames off");
    }
}

#[test]
#[ignore = "replays the survey's HLTV demos: DOD_ANALYSIS_DEMOS or the PRE and POST installs' dod folders"]
fn crouch_replay_over_real_hltv_demos() {
    let folders = demo_folders();
    let find = |name: &str| folders.iter().map(|f| f.join(name)).find(|p| p.is_file());
    let mut streams = vec![];
    let mut demos = 0;
    for name in DEMOS.into_iter().chain(FIXTURES) {
        let Some(path) = find(name) else {
            println!("not found: {name}");
            continue;
        };
        demos += 1;
        streams.extend(streams_of(&path));
    }
    assert!(
        demos > 0,
        "none of the survey's demos in {folders:?} (set DOD_ANALYSIS_DEMOS)"
    );
    let mut players: Vec<&str> = streams.iter().map(|(p, _)| p.as_str()).collect();
    players.sort_unstable();
    players.dedup();
    let seconds: f32 = streams.iter().map(|(_, s)| s[s.len() - 1].t - s[0].t).sum();
    println!(
        "{demos} demos, {} player-halves, {} player names, {:.1} hours",
        streams.len(),
        players.len(),
        seconds / 3600.0
    );
    println!(
        "fps\thitch chance\tlate (s)\tex_interp\tdraws off (s)\tframes\tbad frames\
         \twith look-ahead: bad frames\tsunk for nothing\toff POV's curve"
    );
    for setting in &SETTINGS {
        let off = replay_all(&streams, setting, LookAhead::Off);
        let on = replay_all(&streams, setting, LookAhead::On);
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            setting.fps,
            setting.hitch_chance,
            setting.late,
            setting.interp,
            setting.draws_off,
            off.frames,
            off.bad,
            on.bad,
            on.sunk_for_nothing,
            on.off_povs_curve
        );
    }
}

/// The demos behind [`CROUCH_MOTION_LIMIT`] (#1900): [`DEMOS`] and these 4,
/// 17 HLTV demos of 106 players.
const MOTION_SURVEY_EXTRA: [&str; 4] = [
    "wsod25_ply2_m1_h1_hltv.dem",
    "wsod25_ply2_m1_h2_hltv.dem",
    "wsod25_ply2_m2_h1_hltv.dem",
    "philan_day3_hltv-semis-dice_vs_icyhot_armory_half1.dem",
];

/// The motion before snapshot `k`'s flip, as [`is_ground_flip`] takes it out
/// of the step.
fn motion_before_flip(s: &[Snap], k: usize) -> f32 {
    let older = k.checked_sub(2).map(|o| s[o].snapshot());
    motion_before(older, s[k - 1].snapshot())
}

/// [`is_ground_flip`]'s step test without the motion limit: what the ease
/// read before #1900.
fn step_test_alone(s: &[Snap], k: usize) -> bool {
    if s[k].t - s[k - 1].t > SNAPSHOT_GAP_SECONDS {
        return false;
    }
    let expected = if s[k].small { -HULL_STEP } else { HULL_STEP };
    ((s[k].z - s[k - 1].z - motion_before_flip(s, k)) - expected).abs() <= STEP_TOLERANCE
}

/// The median gap between a demo's snapshots of one player, gaps over
/// [`SNAPSHOT_GAP_SECONDS`] left out.
fn median_snapshot_interval(streams: &[(String, Vec<Snap>)]) -> f32 {
    let mut gaps: Vec<f32> = streams
        .iter()
        .flat_map(|(_, s)| s.windows(2).map(|w| w[1].t - w[0].t))
        .filter(|&dt| dt > 0.0 && dt <= SNAPSHOT_GAP_SECONDS)
        .collect();
    if gaps.is_empty() {
        return 0.0;
    }
    gaps.sort_by(f32::total_cmp);
    gaps[gaps.len() / 2]
}

/// Whether the origin falls more than 15 below snapshot `k` within 0.3 s.
fn falls_after(s: &[Snap], k: usize) -> bool {
    s[k..]
        .iter()
        .take_while(|n| n.t - s[k].t <= 0.3)
        .any(|n| n.z < s[k].z - 15.0)
}

/// What the motion limit does to one demo's flips that the step test alone
/// reads as on the ground.
#[derive(Default)]
struct MotionSplit {
    /// Flips into the small hull: kept (with the most motion before one) and
    /// dropped by the limit (with the least and the most).
    downs: u32,
    kept: u32,
    kept_most: f32,
    dropped: u32,
    dropped_least: f32,
    dropped_most: f32,
    /// Dropped after a pop from standing (with the least and the most motion
    /// before one), and how many of those then fall more than 15 within 0.3 s.
    after_a_pop: u32,
    pop_least: f32,
    pop_most: f32,
    then_fall: u32,
    /// Dropped one snapshot after a stand-up, the hull small two back.
    after_a_stand_up: u32,
    /// Kept crouches that then fall more than 15 within 0.3 s.
    kept_then_fall: u32,
    /// Stand-ups after more motion than the limit, which keep the step test.
    stand_ups_past_the_limit: u32,
}

impl MotionSplit {
    fn empty() -> Self {
        MotionSplit {
            dropped_least: f32::MAX,
            pop_least: f32::MAX,
            ..Default::default()
        }
    }

    fn of(streams: &[(String, Vec<Snap>)]) -> Self {
        let mut m = MotionSplit::empty();
        for (_, s) in streams {
            for k in 1..s.len() {
                if s[k].small == s[k - 1].small {
                    continue;
                }
                // The copy must accept every flip the real test does, or the
                // survey stops counting what the ease reads.
                assert!(
                    !ground_flip_at(s, k) || step_test_alone(s, k),
                    "step_test_alone no longer matches is_ground_flip at {:.2}",
                    s[k].t
                );
                if !step_test_alone(s, k) {
                    continue;
                }
                let motion = motion_before_flip(s, k).abs();
                if !s[k].small {
                    m.stand_ups_past_the_limit += u32::from(motion > CROUCH_MOTION_LIMIT);
                    continue;
                }
                m.downs += 1;
                if ground_flip_at(s, k) {
                    m.kept += 1;
                    m.kept_most = m.kept_most.max(motion);
                    m.kept_then_fall += u32::from(falls_after(s, k));
                    continue;
                }
                m.dropped += 1;
                m.dropped_least = m.dropped_least.min(motion);
                m.dropped_most = m.dropped_most.max(motion);
                if k >= 2 && s[k - 2].small {
                    m.after_a_stand_up += 1;
                } else {
                    m.after_a_pop += 1;
                    m.pop_least = m.pop_least.min(motion);
                    m.pop_most = m.pop_most.max(motion);
                    m.then_fall += u32::from(falls_after(s, k));
                }
            }
        }
        m
    }

    fn add(&mut self, o: &MotionSplit) {
        self.downs += o.downs;
        self.kept += o.kept;
        self.kept_most = self.kept_most.max(o.kept_most);
        self.dropped += o.dropped;
        self.dropped_least = self.dropped_least.min(o.dropped_least);
        self.dropped_most = self.dropped_most.max(o.dropped_most);
        self.after_a_pop += o.after_a_pop;
        self.pop_least = self.pop_least.min(o.pop_least);
        self.pop_most = self.pop_most.max(o.pop_most);
        self.then_fall += o.then_fall;
        self.after_a_stand_up += o.after_a_stand_up;
        self.kept_then_fall += o.kept_then_fall;
        self.stand_ups_past_the_limit += o.stand_ups_past_the_limit;
    }

    fn print(&self, label: &str, interval: Option<f32>) {
        let interval = interval.map_or(String::new(), |i| format!("{i:.4} s"));
        println!(
            "{label}\t{interval}\t{}\t{}\t{:.2}\t{}\t{:.2}-{:.2}\t{}\t{:.2}-{:.2}\t{}\t{}\t{}\t{}",
            self.downs,
            self.kept,
            self.kept_most,
            self.dropped,
            if self.dropped == 0 {
                0.0
            } else {
                self.dropped_least
            },
            self.dropped_most,
            self.after_a_pop,
            if self.after_a_pop == 0 {
                0.0
            } else {
                self.pop_least
            },
            self.pop_most,
            self.then_fall,
            self.after_a_stand_up,
            self.kept_then_fall,
            self.stand_ups_past_the_limit
        );
    }
}

/// The survey behind [`CROUCH_MOTION_LIMIT`], re-measured: for each demo its
/// median snapshot interval (the limit is per snapshot) and how the flips
/// the step test alone reads as on the ground split by the motion before
/// them. The limit holds while the most motion kept stays well under it and
/// the least dropped well over it.
///
///     cargo test --release -p goldsrc-hooks --lib crouch_motion_split -- --ignored --nocapture
#[test]
#[ignore = "re-measures the crouch survey's HLTV demos: DOD_ANALYSIS_DEMOS or the PRE and POST installs' dod folders"]
fn crouch_motion_split_over_real_hltv_demos() {
    let folders = demo_folders();
    let mut total = MotionSplit::empty();
    let (mut demos, mut players) = (0, vec![]);
    println!(
        "demo\tsnapshot interval\tflips the step test reads as crouches\tkept\tmost motion kept\
         \tdropped\tmotion dropped\tafter a pop\tmotion before a pop\tthen fall\tafter a stand-up\tkept, then fall\
         \tstand-ups past the limit"
    );
    for name in DEMOS.iter().chain(&MOTION_SURVEY_EXTRA) {
        let Some(path) = folders.iter().map(|f| f.join(name)).find(|p| p.is_file()) else {
            println!("not found: {name}");
            continue;
        };
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let streams = player_streams(&bytes);
        demos += 1;
        players.extend(streams.iter().map(|(p, _)| p.clone()));
        let split = MotionSplit::of(&streams);
        split.print(name, Some(median_snapshot_interval(&streams)));
        total.add(&split);
    }
    assert!(
        demos > 0,
        "none of the survey's demos in {folders:?} (set DOD_ANALYSIS_DEMOS)"
    );
    players.sort_unstable();
    players.dedup();
    total.print(
        &format!("{demos} demos, {} players with a hull flip", players.len()),
        None,
    );
}
