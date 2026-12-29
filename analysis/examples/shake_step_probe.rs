//! What the recorded view does on a stair step or a duck tap, and whether
//! one falls inside a grenade's screen shake (#1745).
//!
//! `ds_view_hide_screen_shake` rebuilds the recorded eye while a shake runs
//! (`goldsrc-hooks/src/screen_effects.rs`), with the recorder's stair
//! smoothing worked out again on the recorded body
//! (`goldsrc-hooks/src/stair_smoothing.rs`, built into this probe as it is,
//! so the probe checks the hook's own code). This prints, per frame, the
//! numbers that rebuild reads from the recorded `ref_params_s`: the server
//! clock (`svc_time`, the viewdemo bar), the frame's own time, the client
//! time, `simorg`, `viewheight` z, `vieworg` z, the eye offset `vieworg -
//! simorg - viewheight - 1/32` (horizontal size and up), `onground`, the
//! duck key, whether a `ScreenShake` (1 s) is running, the recorder's
//! spectator mode as the server sent it and whether the packets hold the
//! recorder's own entity.
//!
//!     cargo run --release -p analysis --example shake_step_probe -- <demo> <from s> <to s>
//!
//! `from` and `to` are on the viewdemo bar's clock, in seconds.
//!
//! With `--survey` instead of the times it counts, for the whole demo, the
//! frames inside a shake where the recorder stepped (`simorg` z moved 4-20
//! units on the ground in one frame) or changed duck height (`viewheight` z
//! moved), the largest per-frame jump of `viewheight` z, and the frames with
//! the engine's view smoothing flag on.
//!
//! With `--model` it runs the client's stair smoothing on every recorded
//! frame and prints how far it lands from the recorded eye outside shakes,
//! and how many frames `RecordedFrames::at` (the hook's lookup) can't find.
//! `SHOW=1` also prints each frame it misses by more than a unit.
//!
//! With `--hook` it plays the demo as the hook sees it: rendered frames at
//! `--fps 30,60,120,300` (the default), each handed the later recorded
//! frame's time and `onground` with the body and eye blended between the two
//! recorded frames, inside each shake window (the shake's own length and the
//! 0.1 s tail). On those frames it compares three ways of getting the
//! recorder's stair smoothing against the client's own on the recorded
//! frames, blended the same way: `old`, the rendered frames alone with the
//! state read outside shakes and run on through deaths (the hook before
//! #1745's review); `rendered`, `stair_smoothing::carry` (the hook's fallback
//! until the demo is read); and `recorded`, `RecordedFrames::at` with that
//! fallback (what the hook draws). It counts the misses of more than 4 units
//! (a run of rendered frames counts once) and the respawns inside a window
//! each one misses. `ALWAYS=1` counts the whole demo as one shake, for its
//! respawns and steps where few fall inside a real one. `--playdemo` hands
//! the frames over as `playdemo` does: the newest frame's time and `onground`
//! with the body and eye blended 0.02 s behind the clock, each view stamped
//! with the clock of the render that read it (measured, see
//! `stair_smoothing.rs`); it also counts how often the source of the smoothing
//! changes inside a shake, and how many renders the lookup placed by the body
//! alone (#1765).
//!
//! `at most .. units off` is where the recorded body or eye moves, so the
//! lookup can know the place. Counted apart are the renders where both stand
//! while the client's code, run on the recorded frames, still climbs, most
//! often because the recorder's client ended the step sooner: nothing in the
//! recording tells one moment of that climb from another. The lookup goes by
//! the time then, and only an answer inside that climb is counted apart. A
//! shaken eye that has stopped climbing can also pass one point twice, and
//! under `--playdemo` the lookup may take the wrong pass; that one mostly
//! stays in `at most`. The events count every render. `goes back` is the most the drawn
//! eye drops from one render to the next beyond what the smoothing and the
//! body do. `SHOW=1` prints every render more than 0.05 units off, with its
//! time on the viewdemo bar.
//!
//! With `--log <hook log>` it reads the `shake` lines `ds_debug_log_view_bob
//! 1` wrote while the demo played, and says for each render where on the
//! recorded path its body was: how many recorded frames from the one whose
//! time it carries, how far off the line there, across and up, and how far the
//! smoothing it drew is from what the lookup gives (which shows an old hook,
//! an unread demo or the wrong player, but not a wrong lookup: both use the
//! same one). Where the body moves its place is known without the lookup: for
//! those renders it also counts the ones off the client's smoothing there, and
//! says how long the body is behind its frame. Add `--playdemo` for a demo
//! played that way (#1765): that is then less than 20 ms plus one rendered
//! frame (36.7 ms at 60 a second, 28.3 at 120). Renders drawn from the
//! recorded frames (`recorded`, or `body` when the eye was on no line there)
//! and from the fallback (`rendered`) are summed up apart. `SHOW=1` prints
//! every render.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]
use dem::open_demo_from_bytes;
use dem::types::{EngineMessage, FrameData, MessageData, NetMessage};

#[path = "../../goldsrc-hooks/src/stair_smoothing.rs"]
#[allow(
    dead_code,
    reason = "the hook's own file: the probe calls only what it compares"
)]
mod stair_smoothing;

use stair_smoothing::{Carried, Player, RecordedFrames, Render, Sample, Stair, carry, read, step};

const NUDGE: f32 = 1.0 / 32.0;
/// How long past a shake's own end the hook keeps correcting the view
/// (`screen_effects::MARGIN`).
const MARGIN: f32 = 0.1;
/// A miss bigger than this, in units, is counted.
const MISS: f32 = 4.0;
/// A render further off than this, in units, is looked at for whether the
/// recording tells its place.
const OFF: f32 = 0.05;
/// A recorded body and eye that move less than this between two frames, in
/// units, stand: it is the furthest off a line the lookup still accepts.
const STANDS: f32 = 0.05;
/// How many recorded lines up to the named frame the lookup reads under
/// `playdemo`.
const PLAYDEMO_LINES: usize = 30;
/// How long after a respawn a miss counts as the respawn's, in seconds.
const RESPAWN_SPAN: f32 = 0.15;

struct Row {
    svc: f32,
    /// The frame's own time: the clock the demo player plays the file on.
    time: f32,
    sim: [f32; 3],
    vh_z: f32,
    /// Where the eye is (`vieworg`).
    org: [f32; 3],
    eye_h: f32,
    eye_up: f32,
    onground: i32,
    duck: bool,
    health: i32,
    spectator: i32,
    shake: bool,
    /// The client time (`ref_params_s.time`).
    rtime: f32,
    smoothing: i32,
    intermission: i32,
    /// The first network frame of a directory entry.
    entry_start: bool,
    /// The recorder's spectator mode as the server last sent it
    /// (`svc_clientdata`'s `iuser1`), 0 for none.
    mode: i32,
    /// Whether the last packet held the recorder's own entity, whose state
    /// the client takes `g_iUser1` from.
    own_entity: bool,
}

impl Row {
    fn sample(&self) -> Sample {
        Sample {
            time: self.rtime,
            body: self.sim,
            eye: self.org,
            eye_below: self.eye_up,
            onground: self.onground != 0,
            own_eye: self.health > 0 && self.spectator == 0 && self.intermission == 0,
            smoothing: self.smoothing != 0,
        }
    }
}

/// What the file says about the recorder's camera, message by message.
#[derive(Default)]
struct Camera {
    mode: i32,
    /// The recorder's entity index, from `svc_serverinfo`.
    recorder: u16,
    own_entity: bool,
}

impl Camera {
    fn read(&mut self, message: &EngineMessage) {
        match message {
            EngineMessage::SvcServerInfo(info) => {
                self.recorder = u16::from(info.player_index) + 1;
            }
            EngineMessage::SvcClientData(data) => {
                // Delta keys come off the wire with their C string's NUL.
                let sent = data
                    .client_data
                    .iter()
                    .find(|(key, _)| key.trim_end_matches('\0') == "iuser1")
                    .and_then(|(_, value)| value.get(..4)?.try_into().ok());
                if let Some(mode) = sent {
                    self.mode = i32::from_le_bytes(mode);
                }
            }
            EngineMessage::SvcPacketEntities(packet) => {
                self.own_entity = packet
                    .entity_states
                    .iter()
                    .any(|e| e.entity_index == self.recorder);
            }
            EngineMessage::SvcDeltaPacketEntities(packet) => {
                // An entity a delta packet leaves out is as it was.
                for e in &packet.entity_states {
                    if e.entity_index == self.recorder {
                        self.own_entity = !e.remove_entity;
                    }
                }
            }
            _ => {}
        }
    }
}

/// The frames, and each `ScreenShake`'s window on the client clock.
fn rows(path: &str) -> (Vec<Row>, Vec<(f32, f32)>) {
    let bytes = std::fs::read(path).expect("read demo");
    let demo = open_demo_from_bytes(&bytes).expect("parse demo");
    let mut out = Vec::new();
    let mut windows: Vec<(f32, f32)> = Vec::new();
    let mut svc = 0.0f32;
    let mut shake_until = f32::MIN;
    let mut camera = Camera::default();
    for entry in &demo.directory.entries {
        let mut entry_start = true;
        for frame in &entry.frames {
            let FrameData::NetworkMessage(bt) = &frame.frame_data else {
                continue;
            };
            let p = &bt.1.info.refparams;
            if let MessageData::Parsed(msgs) = &bt.1.messages {
                for m in msgs {
                    match m {
                        NetMessage::EngineMessage(em) => {
                            if let EngineMessage::SvcTime(st) = &**em {
                                svc = st.time;
                            }
                            camera.read(em);
                        }
                        NetMessage::UserMessage(um) => {
                            let name = String::from_utf8_lossy(&um.name);
                            if name.trim_end_matches('\0').ends_with("ScreenShake")
                                && um.data.len() >= 4
                            {
                                let d =
                                    u16::from_le_bytes([um.data[2], um.data[3]]) as f32 / 4096.0;
                                shake_until = shake_until.max(frame.time + d);
                                // As `screen_effects::advance`: a shake during
                                // another stretches it.
                                match windows.last_mut() {
                                    Some(w) if p.time >= w.0 && p.time <= w.1 => {
                                        w.1 = w.1.max(p.time + d);
                                    }
                                    _ => windows.push((p.time, p.time + d)),
                                }
                            }
                        }
                    }
                }
            }
            let info = &bt.1.info;
            let eye: Vec<f32> = (0..3)
                .map(|i| p.view_origin[i] - p.sim_org[i] - p.view_height[i] - NUDGE)
                .collect();
            out.push(Row {
                svc,
                time: frame.time,
                sim: [p.sim_org[0], p.sim_org[1], p.sim_org[2]],
                vh_z: p.view_height[2],
                org: [0, 1, 2].map(|i| p.view_origin[i]),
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
                entry_start,
                mode: camera.mode,
                own_entity: camera.own_entity,
            });
            entry_start = false;
        }
    }
    (out, windows)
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
        let dz = (b.sim[2] - a.sim[2]).abs();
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
        "{path}: steps {} ({} in a shake), viewheight changes {} ({} in a shake), biggest viewheight jump {:.2}, \
         frames with the engine's view smoothing on {smoothed}",
        steps.0, steps.1, ducks.0, ducks.1, max_vh_jump
    );
}

/// The client's own smoothing on every recorded frame: the reference the
/// hook's ways are measured against. Its state stands still on a frame that
/// is not the recorder's own living eye, as the client's does.
fn client_offsets(rows: &[Row]) -> Vec<f32> {
    let mut state: Option<Stair> = None;
    rows.iter()
        .map(|r| {
            if r.entry_start {
                state = None;
            }
            let sample = r.sample();
            if !sample.own_eye {
                return 0.0;
            }
            let (next, below) = match state {
                None => {
                    let s = read(&sample);
                    (s, s.oldz - sample.body[2])
                }
                Some(s) => step(s, &sample),
            };
            state = Some(next);
            below
        })
        .collect()
}

/// The hook's table of the recorded frames.
fn recorded_frames(rows: &[Row]) -> RecordedFrames {
    let mut frames = RecordedFrames::default();
    for r in rows {
        if r.entry_start {
            frames.new_segment();
        }
        frames.push(&r.sample());
    }
    frames.finish();
    frames
}

/// How well the smoothing worked out on every recorded frame matches the
/// recorded eye height outside shakes, on the recorder's own living eye.
fn model(path: &str, rows: &[Row]) {
    let each = client_offsets(rows);
    let frames = recorded_frames(rows);
    let mut errors = Vec::new();
    let mut unmatched = 0;
    let mut moving = 0;
    for (r, up) in rows.iter().zip(&each) {
        // Not a death or spectator camera, which sit far off the body with
        // `health` still above 0.
        if !r.sample().own_eye || r.eye_h > 8.0 || r.shake {
            continue;
        }
        if frames
            .at(r.rtime, r.sim, r.org, Player::Viewdemo)
            .is_none_or(|got| got.stair != *up)
        {
            unmatched += 1;
        }
        if r.eye_up.abs() > 0.01 || up.abs() > 0.01 {
            moving += 1;
            errors.push((up - r.eye_up).abs());
            if (up - r.eye_up).abs() > 1.0 && std::env::var_os("SHOW").is_some() {
                println!(
                    "  {:.3} sim {:.2} vh {:.2} eye_up {:+.2} model {:+.2} ground {} smooth {} eye_h {:.2}",
                    r.svc, r.sim[2], r.vh_z, r.eye_up, up, r.onground, r.smoothing, r.eye_h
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
        "{path}: {moving} frames with a stair offset; model error median {:.3} p95 {:.3} p99 {:.3} max {:.3}, \
         over 1 unit {}, over {MISS} units {}; frames the lookup gave another answer or none {unmatched}",
        at(50),
        at(95),
        at(99),
        at(100),
        errors.iter().filter(|e| **e > 1.0).count(),
        errors.iter().filter(|e| **e > MISS).count(),
    );
}

/// The misses of one way of getting the smoothing: runs of rendered frames
/// off by more than [`MISS`], frames off, respawns missed, the largest error.
#[derive(Default, Clone, Copy)]
struct Misses {
    events: usize,
    frames: usize,
    respawns: usize,
    /// The largest error where the recording tells the place, in units.
    worst: f32,
    /// Renders more than [`OFF`] off where it can't ([`stands`]), and the
    /// largest error of those.
    untold: usize,
    worst_untold: f32,
    /// The most the drawn eye drops from one render to the next beyond what
    /// the smoothing and the body do.
    back: f32,
    in_run: bool,
    respawn_counted: bool,
}

impl Misses {
    fn add(&mut self, error: f32, untold: bool, after_respawn: bool, respawn_start: bool) {
        if respawn_start {
            self.respawn_counted = false;
        }
        if untold {
            self.untold += 1;
            self.worst_untold = self.worst_untold.max(error);
        } else {
            self.worst = self.worst.max(error);
        }
        let miss = !(error <= MISS);
        if miss {
            self.frames += 1;
            if !self.in_run {
                self.events += 1;
            }
            if after_respawn && !self.respawn_counted {
                self.respawns += 1;
                self.respawn_counted = true;
            }
        }
        self.in_run = miss;
    }

    fn sum(&mut self, other: Misses) {
        self.events += other.events;
        self.frames += other.frames;
        self.respawns += other.respawns;
        self.worst = self.worst.max(other.worst);
        self.untold += other.untold;
        self.worst_untold = self.worst_untold.max(other.worst_untold);
        self.back = self.back.max(other.back);
    }
}

/// What [`hook`] found in one demo at one frame rate.
#[derive(Default)]
struct HookRun {
    /// Rendered frames inside shake windows, on the recorder's own eye.
    frames: usize,
    respawns: usize,
    /// Rendered frames `RecordedFrames::at` found nothing for.
    unmatched: usize,
    /// Rendered frames it placed by the body alone.
    by_body: usize,
    /// `old`, `rendered`, `recorded`.
    misses: [Misses; 3],
    /// Times two renders in a row took the smoothing from different sources.
    switches: usize,
}

/// `playdemo` draws this far behind its clock, in seconds.
const PLAYDEMO_TRAILS_BY: f32 = 0.02;

/// The two frames a render at `clock` is blended between and how far along,
/// with `newest` the last frame read by then and `read_at` the clock of the
/// render that read each frame: `playdemo` stamps a view with that, not with
/// the frame's own time. With no view read long enough ago it draws the
/// newest one.
fn blended(
    rows: &[Row],
    newest: usize,
    clock: f32,
    player: Player,
    read_at: &[f32],
) -> (usize, usize, f32) {
    let (times, b, at): (&dyn Fn(usize) -> f32, usize, f32) = match player {
        Player::Viewdemo => (&|i| rows[i].time, newest, clock),
        Player::Playdemo => {
            let at = clock - PLAYDEMO_TRAILS_BY;
            let mut b = newest;
            while b > 1 && read_at[b - 1] > at && read_at[b - 1] <= read_at[b] {
                b -= 1;
            }
            if read_at[b - 1] > at {
                return (newest - 1, newest, 1.0);
            }
            (&|i| read_at[i], b, at)
        }
    };
    let a = b - 1;
    let span = times(b) - times(a);
    let f = if span > 0.0 {
        ((at - times(a)) / span).clamp(0.0, 1.0)
    } else {
        1.0
    };
    (a, b, f)
}

/// Whether the recording can't tell the moment of a render at `body` and
/// `eye` that names frame `at`, and `drawn` is one it may be: on the lines the
/// lookup reads there, the recorded body and eye stand while the client's
/// smoothing (`each`) moves past `drawn`.
fn stands(
    rows: &[Row],
    each: &[f32],
    at: usize,
    (body, eye): ([f32; 3], [f32; 3]),
    drawn: f32,
    player: Player,
) -> bool {
    let apart = |a: [f32; 3], b: [f32; 3]| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>();
    let near = |sim, org, r: &Row| (apart(sim, r.sim) + apart(org, r.org)).sqrt() < STANDS;
    let lines = match player {
        Player::Viewdemo => 1,
        Player::Playdemo => PLAYDEMO_LINES,
    };
    let (low, high) = (at.saturating_sub(lines)..at)
        .filter(|&p| {
            let (a, b) = (&rows[p], &rows[p + 1]);
            near(a.sim, a.org, b) && near(body, eye, b)
        })
        .flat_map(|p| [each[p], each[p + 1]])
        .fold((f32::MAX, f32::MIN), |(low, high), z| {
            (low.min(z), high.max(z))
        });
    high - low > OFF && (low - OFF..=high + OFF).contains(&drawn)
}

/// The hook's view of one demo at `fps` rendered frames a second.
fn hook(rows: &[Row], windows: &[(f32, f32)], fps: f32, player: Player) -> HookRun {
    let each = client_offsets(rows);
    let frames = recorded_frames(rows);
    let always = std::env::var_os("ALWAYS").is_some();
    let shaking = |t: f32| always || windows.iter().any(|w| t >= w.0 && t <= w.1 + MARGIN);
    let mut old = Stair {
        oldz: 0.0,
        time: 0.0,
    };
    let mut fallback = Carried::new(old);
    let mut run = HookRun::default();
    let mut respawn_at = f32::MIN;
    let mut last_respawn = usize::MAX;
    let mut last_found: Option<bool> = None;
    // The last render's body height, truth and what each way drew.
    let mut last_drawn: Option<(f32, f32, [f32; 3])> = None;
    let show = std::env::var_os("SHOW").is_some();
    let mut read_at = vec![f32::MIN; rows.len()];
    let mut read_up_to = 0;
    let Some(first) = rows.first() else {
        return run;
    };
    let mut t = first.time;
    let mut b = 1;
    while b < rows.len() {
        // The file's clock starts over at a directory entry: the renders go on
        // from there.
        while b < rows.len() && rows[b].time < t {
            if rows[b].time < rows[b - 1].time {
                t = rows[b].time;
            }
            b += 1;
        }
        if b >= rows.len() {
            break;
        }
        // The frame whose time and flags are handed over: the later of the
        // two under `viewdemo`, the newest read under `playdemo`.
        let named = match player {
            Player::Viewdemo => b,
            Player::Playdemo => b - 1,
        };
        let clock = t;
        for i in read_up_to..=named {
            read_at[i] = clock;
        }
        read_up_to = read_up_to.max(named + 1);
        t += 1.0 / fps;
        if named == 0 {
            continue;
        }
        let (from, to, f) = blended(rows, named, clock, player, &read_at);
        let (ra, rb, rn) = (&rows[from], &rows[to], &rows[named]);
        // A seek or another map: the demo player doesn't blend across it.
        if !(0.0..0.5).contains(&(rb.time - ra.time)) {
            continue;
        }
        let lerp = |x: f32, y: f32| x + (y - x) * f;
        let body = [0, 1, 2].map(|i| lerp(ra.sim[i], rb.sim[i]));
        let sample = Sample {
            time: rn.rtime,
            body,
            eye: [0, 1, 2].map(|i| lerp(ra.org[i], rb.org[i])),
            eye_below: lerp(ra.eye_up, rb.eye_up),
            onground: rn.onground != 0,
            own_eye: rn.sample().own_eye,
            smoothing: false,
        };
        let in_shake = shaking(rn.rtime);
        // The hook before the review: read outside, step inside, dead frames
        // included.
        let old_drawn = if in_shake {
            let (state, below) = step(old, &sample);
            old = state;
            below
        } else {
            old = read(&sample);
            0.0
        };
        let (state, fallback_drawn) = carry(
            fallback,
            &sample,
            Render {
                player,
                same_demo: true,
                shaking: in_shake,
            },
        );
        fallback = state;
        if !in_shake || !sample.own_eye {
            last_found = None;
            last_drawn = None;
            continue;
        }
        let found = frames.at(rn.rtime, body, sample.eye, player);
        run.by_body += usize::from(found.is_some_and(|f| !f.by_eye));
        let looked_up = found.map(|f| f.stair);
        run.unmatched += usize::from(looked_up.is_none());
        run.switches += usize::from(last_found.is_some_and(|l| l != looked_up.is_some()));
        last_found = Some(looked_up.is_some());
        let drawn = looked_up.unwrap_or(fallback_drawn);
        let truth = lerp(each[from], each[to]);
        // The first living recorded frame after a death or spectating.
        let respawn_start = !ra.sample().own_eye && last_respawn != to;
        if respawn_start {
            last_respawn = to;
            run.respawns += 1;
            respawn_at = rn.rtime;
        }
        let after_respawn = (0.0..RESPAWN_SPAN).contains(&(rn.rtime - respawn_at));
        run.frames += 1;
        let each_way = [old_drawn, fallback_drawn, drawn];
        for (way, (m, got)) in run.misses.iter_mut().zip(each_way).enumerate() {
            let error = (got - truth).abs();
            let untold = error > OFF && stands(rows, &each, named, (body, sample.eye), got, player);
            m.add(error, untold, after_respawn, respawn_start);
            if let Some((was_z, was_truth, was)) = last_drawn {
                let body_fell = was_z - body[2];
                let allowed = (body_fell + was_truth - truth).max(body_fell).max(0.0);
                m.back = m.back.max(body_fell + was[way] - got - allowed);
            }
            if show && way == 2 && error > OFF {
                let in_tail = !windows.iter().any(|w| rn.rtime >= w.0 && rn.rtime <= w.1);
                println!(
                    "    {:.3} client {:.6} drawn {got:+.2} smoothing {truth:+.2} recorded eye {:+.2}{}{}",
                    rn.svc,
                    rn.rtime,
                    sample.eye_below,
                    if untold { ", stands" } else { ", MOVES" },
                    if in_tail {
                        ", no shake running"
                    } else {
                        ", in a shake"
                    },
                );
            }
        }
        last_drawn = Some((body[2], truth, each_way));
    }
    run
}

fn hook_survey(paths: &[&String], fps_list: &[f32], player: Player) {
    let demos: Vec<(&String, Vec<Row>, Vec<(f32, f32)>)> = paths
        .iter()
        .map(|p| {
            let (rows, windows) = rows(p);
            (*p, rows, windows)
        })
        .collect();
    for &fps in fps_list {
        let mut total = HookRun::default();
        let mut demos_hit = [0; 3];
        for (path, rows, windows) in &demos {
            let run = hook(rows, windows, fps, player);
            total.frames += run.frames;
            total.respawns += run.respawns;
            total.unmatched += run.unmatched;
            total.by_body += run.by_body;
            total.switches += run.switches;
            for i in 0..3 {
                total.misses[i].sum(run.misses[i]);
                demos_hit[i] += usize::from(run.misses[i].events > 0);
            }
            if std::env::var_os("SHOW").is_some() {
                let m = &run.misses[2];
                println!(
                    "  {path} @{fps}: recorded at most {:.2} units off, goes back {:.2}; {} renders where the recording stands, at most {:.2}",
                    m.worst, m.back, m.untold, m.worst_untold
                );
                println!(
                    "  {path} @{fps}: {} frames, {} respawns, lookups missed {}; events old {} rendered {} recorded {}",
                    run.frames,
                    run.respawns,
                    run.unmatched,
                    run.misses[0].events,
                    run.misses[1].events,
                    run.misses[2].events
                );
            }
        }
        println!(
            "{fps} fps, {} demos: {} rendered frames in shake windows, {} respawns in them, lookups missed {}, by the body alone {}, source switches {}",
            demos.len(),
            total.frames,
            total.respawns,
            total.unmatched,
            total.by_body,
            total.switches
        );
        for (name, (m, hit)) in ["old", "rendered", "recorded"]
            .iter()
            .zip(total.misses.iter().zip(demos_hit))
        {
            println!(
                "  {name:<9} misses over {MISS} units: {} events in {hit} demos ({} frames), respawns missed {}, at most {:.2} units off, goes back {:.2}; {} renders where the recording stands, at most {:.2}",
                m.events, m.frames, m.respawns, m.worst, m.back, m.untold, m.worst_untold
            );
        }
    }
}

/// One `shake` line of the hook's log.
struct Logged {
    time: f32,
    body: [f32; 3],
    /// The recorded eye; not a number in a log from before it was written.
    eye: [f32; 3],
    drawn: f32,
    source: String,
}

/// The number (or word) after `key` in a log line.
fn after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split_once(key)?.1.split_whitespace().next()
}

fn logged(line: &str) -> Option<Logged> {
    let three = |key: &str| {
        let mut numbers = line.split_once(key)?.1.split_whitespace();
        let mut next = || numbers.next()?.parse::<f32>().ok();
        Some([next()?, next()?, next()?])
    };
    let body = three(" body ")?;
    Some(Logged {
        time: after(line, "shake t ")?.parse().ok()?,
        body,
        eye: three(" seen ").unwrap_or([f32::NAN; 3]),
        drawn: after(line, " stair ")?.parse().ok()?,
        source: line.split_once('(')?.1.split_once(')')?.0.to_string(),
    })
}

/// The log rounds the time to 6 decimals; two recorded frames are at least
/// a few milliseconds apart.
const SAME_TIME: f32 = 1e-4;
/// How many recorded frames either way a render's body is looked for.
const REACH: usize = 24;
/// A drawn smoothing further than this from the recorder's, in units, is
/// counted in a log: the log's own rounding is far below it.
const LOG_MISS: f32 = 0.5;
/// A body that moves less than this between two recorded frames, in units,
/// doesn't tell where on the path it is.
const MOVES: f32 = 1.0;

/// A place on the recorded path.
struct Place {
    /// Recorded frames from the one the render's time names, along the path.
    frames: f32,
    /// How far the body is off the path there, across and up.
    across: f32,
    up: f32,
    /// How far the body moves there from one recorded frame to the next.
    moves: f32,
    /// The recorded frame before it, and how far on to the next it is.
    after: (usize, f32),
}

impl Place {
    /// A value of the two recorded frames around it, blended at it.
    fn blend(&self, of: impl Fn(usize) -> f32) -> f32 {
        let (a, f) = self.after;
        of(a) + (of(a + 1) - of(a)) * f
    }
}

/// The place on the line from frame `a` to the next nearest to `body`.
fn place_on(rows: &[Row], a: usize, at: usize, body: [f32; 3]) -> Place {
    let (from, to) = (rows[a].sim, rows[a + 1].sim);
    let along = [0, 1, 2].map(|i| to[i] - from[i]);
    let length: f32 = along.iter().map(|v| v * v).sum();
    let f = if length > 1e-6 {
        let dot: f32 = (0..3).map(|i| (body[i] - from[i]) * along[i]).sum();
        (dot / length).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let off = [0, 1, 2].map(|i| body[i] - (from[i] + along[i] * f));
    Place {
        frames: a as f32 + f - at as f32,
        across: off[0].hypot(off[1]),
        up: off[2],
        moves: length.sqrt(),
        after: (a, f),
    }
}

/// The nearest place on the recorded path within [`REACH`] frames of `at`.
fn nearest(rows: &[Row], at: usize, body: [f32; 3]) -> Option<Place> {
    let from = at.saturating_sub(REACH);
    let to = (at + REACH).min(rows.len() - 1);
    // To 0.01 unit, so places a standing body can't tell apart go to the one
    // nearest the render's own frame.
    let off = |p: &Place| (p.across.hypot(p.up) * 100.0).round();
    (from..to)
        .map(|a| place_on(rows, a, at, body))
        .min_by(|x, y| {
            off(x)
                .total_cmp(&off(y))
                .then(x.frames.abs().total_cmp(&y.frames.abs()))
        })
}

/// What [`log_places`] says of one render.
struct Placed {
    place: Place,
    /// How far the drawn smoothing is from the recorder's there, by the
    /// lookup itself; `None` when the lookup finds no place.
    error: Option<f32>,
    /// Where the body moves: how far the drawn smoothing is from the client's
    /// at that place, and how long the body is behind its own frame, in ms of
    /// the demo's clock.
    moving: Option<(f32, f32)>,
}

fn log_places(demo: &str, log: &str, player: Player) {
    let rows = rows(demo).0;
    let frames = recorded_frames(&rows);
    let each = client_offsets(&rows);
    let text = String::from_utf8_lossy(&std::fs::read(log).expect("read log")).into_owned();
    let mut groups: std::collections::BTreeMap<String, Vec<Placed>> =
        std::collections::BTreeMap::new();
    let mut unknown = 0;
    for render in text.lines().filter_map(logged) {
        // The frames with this time; where the clock started over, the one
        // whose body is nearest.
        let distance =
            |r: &Row| -> f32 { (0..3).map(|i| (r.sim[i] - render.body[i]).powi(2)).sum() };
        let Some(at) = (0..rows.len())
            .filter(|i| (rows[*i].rtime - render.time).abs() <= SAME_TIME)
            .min_by(|a, b| distance(&rows[*a]).total_cmp(&distance(&rows[*b])))
        else {
            unknown += 1;
            continue;
        };
        let Some(place) = nearest(&rows, at, render.body) else {
            unknown += 1;
            continue;
        };
        let stair = frames
            .at(rows[at].rtime, render.body, render.eye, player)
            .map(|found| found.stair);
        let moving = (place.moves >= MOVES).then(|| {
            let behind = rows[at].time - place.blend(|i| rows[i].time);
            let error = (render.drawn - place.blend(|i| each[i])).abs();
            (error, behind * 1000.0)
        });
        if std::env::var_os("SHOW").is_some() {
            println!(
                "{:.6} {:<8} drawn {:+.2}, the lookup's {} | {:+.2} frames from its own{}, off the path {:.2} across {:+.2} up",
                render.time,
                render.source,
                render.drawn,
                stair.map_or("none".to_string(), |s| format!("{s:+.2}")),
                place.frames,
                moving.map_or(String::new(), |(error, ms)| {
                    format!(" ({ms:.1} ms behind, {error:.2} off the client's there)")
                }),
                place.across,
                place.up,
            );
        }
        let error = stair.map(|s| (render.drawn - s).abs());
        groups.entry(render.source).or_default().push(Placed {
            place,
            error,
            moving,
        });
    }
    println!("{unknown} renders carry a time no recorded frame has");
    for (source, places) in &groups {
        let spread = |of: &dyn Fn(&Placed) -> f32| {
            let mut values: Vec<f32> = places.iter().map(of).collect();
            values.sort_by(f32::total_cmp);
            (values[values.len() / 2], values[values.len() * 95 / 100])
        };
        let (frames, frames95) = spread(&|p| p.place.frames.abs());
        let (off, off95) = spread(&|p| p.place.across.hypot(p.place.up));
        let lost = places.iter().filter(|p| p.error.is_none()).count();
        let wrong = places
            .iter()
            .filter(|p| p.error.is_some_and(|e| e > LOG_MISS))
            .count();
        println!(
            "{source}: {} renders; {frames:.2} frames from their own (p95 {frames95:.2}), off the path {off:.2} \
             (p95 {off95:.2}); {lost} the lookup can't place, {wrong} drawn more than {LOG_MISS} units off the lookup's",
            places.len()
        );
        let mut behind: Vec<f32> = places
            .iter()
            .filter_map(|p| p.moving)
            .map(|m| m.1)
            .collect();
        if behind.is_empty() {
            continue;
        }
        behind.sort_by(f32::total_cmp);
        let at = |percent: usize| behind[(behind.len() - 1) * percent / 100];
        let off_there = places
            .iter()
            .filter(|p| p.moving.is_some_and(|m| m.0 > LOG_MISS))
            .count();
        println!(
            "  {} with the body moving: {:.1} ms behind their frame (p5 {:.1}, p95 {:.1}), {off_there} drawn more than {LOG_MISS} units off the client's there",
            behind.len(),
            at(50),
            at(5),
            at(95)
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let fps_at = args.iter().position(|a| a == "--fps");
    let paths: Vec<&String> = args
        .iter()
        .enumerate()
        .filter(|(i, a)| !a.starts_with("--") && fps_at.is_none_or(|f| *i != f + 1))
        .map(|(_, a)| a)
        .collect();
    let player = if args.iter().any(|a| a == "--playdemo") {
        Player::Playdemo
    } else {
        Player::Viewdemo
    };
    if let [demo, log] = paths.as_slice()
        && args.iter().any(|a| a == "--log")
    {
        log_places(demo, log, player);
        return;
    }
    if args.iter().any(|a| a == "--hook") {
        let fps: Vec<f32> = fps_at
            .and_then(|i| args.get(i + 1))
            .map_or(vec![30.0, 60.0, 120.0, 300.0], |list| {
                list.split(',').map(|f| f.parse().expect("fps")).collect()
            });
        hook_survey(&paths, &fps, player);
        return;
    }
    if args.iter().any(|a| a == "--model") {
        for path in &paths {
            model(path, &rows(path).0);
        }
        return;
    }
    if args.iter().any(|a| a == "--survey") {
        for path in &paths {
            survey(path, &rows(path).0);
        }
        return;
    }
    let path = &args[0];
    let from: f32 = args[1].parse().expect("from");
    let to: f32 = args[2].parse().expect("to");
    println!(
        "svc\ttime\tclient\tsim_x\tsim_y\tsim_z\tvh_z\torg_z\teye_h\teye_up\tground\tduck\thp\tshake\tmode\town_entity"
    );
    for r in rows(path).0.iter().filter(|r| r.svc >= from && r.svc <= to) {
        println!(
            "{:.3}\t{:.3}\t{:.6}\t{:.3}\t{:.3}\t{:.3}\t{:.2}\t{:.2}\t{:.2}\t{:+.2}\t{}\t{}\t{}\t{}\t{}\t{}",
            r.svc,
            r.time,
            r.rtime,
            r.sim[0],
            r.sim[1],
            r.sim[2],
            r.vh_z,
            r.org[2],
            r.eye_h,
            r.eye_up,
            r.onground,
            u8::from(r.duck),
            r.health,
            u8::from(r.shake),
            r.mode,
            u8::from(r.own_entity)
        );
    }
}
