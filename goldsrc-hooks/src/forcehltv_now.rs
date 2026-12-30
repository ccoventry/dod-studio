//! `ds_demo_forcehltv_now`: `dem_forcehltv 1` (or `0`) typed while a
//! `viewdemo` demo plays takes effect there and then, instead of at the next
//! `viewdemo`. The demo is loaded again the other way and put back at the
//! same time on the clock; going to `1`, the camera goes in-eye on the
//! recording player, so the view carries on from his.
//!
//! ## Why stock waits for the next load
//!
//! `dem_forcehltv` is a command of `DemoPlayer.dll`. Its handler (pre-
//! Anniversary `DemoPlayer.dll+0x31e0`, 25th Anniversary `+0x24c0`, the
//! `dem_forcehltv` case of `ExecuteCommand`) calls `ForceHLTV(atoi == 1)`,
//! vftable slot 43 (`+0x3b10` / `+0x2c20`), which only stores the byte at
//! `this+0x39e`. Nothing reads that byte while a demo plays. It is read in
//! two places, both when a demo starts:
//!
//! - `LoadGame` (slot 41, `+0x4750` / `+0x3470`) hands it to the HLTV
//!   server's `LoadDemo(world, file, forceHLTV, ...)` (`Core.dll`, the
//!   server's vftable `+0x40`), which builds the whole HLTV world from the
//!   file with or without the recorder's own demo frames.
//! - `NewGame` (`+0x4500` / `+0x3510`): when the world is HLTV or the byte is
//!   set, it adds a 2-byte message 51 (`svc_director`) to the world's
//!   sign-on data, which the client gets once, when it connects.
//!
//! Everything the client knows about being HLTV comes from that connect: the
//! server info's player slot (`maxclients - 1` under forcehltv, the
//! recorder's own otherwise), `svc_hltv`, the sign-on data, an empty
//! `svc_clientdata` in place of the recorded view. Flipping the byte, or the
//! server's own copy, mid-demo changes none of that, and changing it would
//! mean sending the client a new server info, which is a reconnect: a reload
//! by another name. So the switch reloads, with the engine's own `viewdemo`.
//!
//! ## The switch, frame by frame ([`Stage`])
//!
//! 1. The handler decides ([`decide`]) and notes the switch. The reload goes
//!    out on the next frame, not from the handler: on `dem_forcehltv 1;
//!    viewdemo other` the `viewdemo` runs first and drops the switch, rather
//!    than the old demo being loaded over the new one. [`poll`] runs before
//!    the commands Studio sends over the pipe for the same reason, and on
//!    `dem_forcehltv 1; wait; viewdemo other`, where the other `viewdemo`
//!    runs first and the switch's own is still queued behind it, that one
//!    is dropped ([`swallows`]). The
//!    demo's time, pause and speed are read then, once a seek typed on the
//!    same line has landed, so `dem_forcehltv 1; ds_demo_seek_to 5:00` comes
//!    back at 5:00.
//! 2. Once its `viewdemo` has run, the switch pauses the demo.
//!    `ReadDemoMessage` (slot 45) un-pauses it and sets the speed to 1 when
//!    it starts to play (PRE `+0x4139`/`+0x4141`, POST `+0x36d6`..`+0x36e6`),
//!    part-way through the load, so the switch pauses it again on every
//!    frame it finds it playing until the load ends: the demo holds a frame
//!    instead of playing from its start, with sound, for the 10-25 s of the
//!    load. Then, still paused, it seeks back with `ds_demo_seek_to`'s seek,
//!    which lands while paused and starts at the recording's first frame
//!    rather than stepping through the gap before it. A seek typed during the
//!    load moves where it lands ([`retarget`]) instead of being refused, and
//!    its follow-up command runs once back.
//! 3. Once landed, going to HLTV, it clears a "dead" the demo's sign-on left
//!    on the recorder (`forcehltv_camera`), puts the camera in-eye on him
//!    and watches `g_iUser1`/`g_iUser2` (`spectator_target`) until they have
//!    held for [`CAMERA_STABLE`] frames, sending the line again whenever they
//!    are lost ([`camera_step`]). In 3 of 6 early test runs one `spec_mode 4`
//!    did not hold: the player in the viewer's slot put `g_iUser1` back to 0
//!    with every packet, which `forcehltv_camera` now stops. Then it gives
//!    the demo back its pause and speed: from typing to there, the demo
//!    stands still.
//!
//! A review or a capture batch taking the demo, or the demo closing, stops
//! a switch at whatever stage it is ([`stop_reason`]).
//!
//! ## When it acts
//!
//! The DLL wraps `dem_forcehltv` through the engine's command list
//! ([`crate::cmd_list`]) once `DemoPlayer.dll` has registered it ([`poll`]
//! looks about once a second, and every `viewdemo` looks again). After the
//! engine's handler has stored the value, it switches only when a
//! `viewdemo` demo is playing and the value differs from the one that demo
//! was loaded with ([`forces_hltv`], read straight after each `viewdemo`).
//! Not while a review or a capture batch runs (their demo must not move
//! under them; the value waits for their next `viewdemo`, as stock), and not
//! for an HLTV demo, which plays as HLTV either way.
//!
//! Off by default: a reload takes 10 s or more, and someone typing
//! `dem_forcehltv 1` only to set up the next `viewdemo` would get one they
//! never wanted. `ds_demo_forcehltv_now 1` turns the switch on.

use std::sync::atomic::{AtomicU8, AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use lock_recover::lock_or_recover;

use crate::cmd_list::{self, call_real, wrap};
use crate::commands::console_notice;
use crate::names::console_name;
use crate::setting::Setting;

pub const NAME: &str = console_name!("demo_forcehltv_now");

/// Off by default; see the module doc.
pub static SETTING: Setting = Setting::new(NAME, false);

/// `DemoPlayer::m_ForceHLTV`, the byte `ForceHLTV` stores and `LoadGame`
/// reads, the same in both builds; `tools/verify_demo_seek_offsets.py`
/// checks it against each `DemoPlayer.dll`.
const FIELD_FORCE_HLTV: usize = 0x39e;

/// The engine's `dem_forcehltv` handler (or the wrapper below ours).
static REAL: AtomicUsize = AtomicUsize::new(0);

/// What the demo playing now was loaded with: [`UNKNOWN`] until a
/// `viewdemo` has been seen.
static LOADED_WITH: AtomicU8 = AtomicU8::new(UNKNOWN);
const UNKNOWN: u8 = 2;

/// Frames until the next look for the command, while it isn't wrapped.
static NEXT_LOOK: AtomicU32 = AtomicU32::new(0);
const LOOK_EVERY: u32 = 60;

/// The switch under way, if any.
static STAGE: std::sync::Mutex<Option<Stage>> = std::sync::Mutex::new(None);

/// How long a seek typed on the handler's line may hold the reload back.
const SEEK_FIRST_WAIT: Duration = Duration::from_secs(10);
/// How long the reload's `viewdemo` may take to run once sent.
const SENT_WAIT: Duration = Duration::from_secs(5);
/// How long the load and the seek back may take.
const LOAD_WAIT: Duration = Duration::from_secs(180);
/// Frames between two tries at the in-eye camera, how many tries, and how
/// many frames in a row it must hold to count.
const CAMERA_EVERY: u32 = 15;
const CAMERA_TRIES: u32 = 8;
const CAMERA_STABLE: u32 = 60;
/// How far from the switch's time a landing may be and still be its own.
const LANDED_SLACK: f64 = 3.0;
/// Where the demo was when the switch was asked for, and how to come back.
#[derive(Debug, Clone, PartialEq)]
struct Back {
    /// The world clock to go back to.
    at: f64,
    paused: bool,
    speed: f32,
    /// The recording player's entity, for the in-eye camera going to HLTV.
    recorder: Option<i32>,
    /// A seek typed during the load's follow-up command, run once back.
    then: Option<String>,
}

/// One switch under way.
#[derive(Debug, Clone, PartialEq)]
struct Plan {
    to: bool,
    /// The `viewdemo` name, to know its own load from another.
    name: String,
    back: Back,
}

#[derive(Debug, Clone, PartialEq)]
enum Stage {
    /// Noticed by the handler, to go out on the next frame. `carry` is an
    /// earlier switch's way back, when this one came while it was under way.
    Noticed {
        to: bool,
        recorder: Option<i32>,
        carry: Option<Back>,
        since: Instant,
    },
    /// The reload's `viewdemo` is sent and has not run yet.
    Sent { plan: Plan, since: Instant },
    /// The demo loads, held paused.
    Loading {
        plan: Plan,
        since: Instant,
        repaused: u32,
    },
    /// The seek back steps, still paused.
    Seeking { plan: Plan, repaused: u32 },
    /// Landed: the camera, then the pause and speed.
    Settling {
        plan: Plan,
        frames: u32,
        camera: Camera,
        repaused: u32,
    },
}

/// The in-eye camera's settling: tries made, the frame of the last, and how
/// many frames in a row it has held.
#[derive(Debug, Clone, Default, PartialEq)]
struct Camera {
    tries: u32,
    last_try: u32,
    held: u32,
}

/// What the camera does on one settling frame.
#[derive(Debug, PartialEq)]
enum CameraStep {
    /// Wait a frame.
    Wait,
    /// Send the line again.
    Try,
    /// It has held long enough, or the tries are used up.
    Done,
}

/// One settling frame of the camera, `on_him` whether it is in-eye on the
/// recorder now. A `spec_mode 4` sent right after the landing was undone a
/// frame or two later before `forcehltv_camera` (PRE: `g_iUser1` back to 0
/// eight times in a row), so it counts only once it has held
/// [`CAMERA_STABLE`] frames in a row, and is sent again when lost.
fn camera_step(c: &mut Camera, frame: u32, on_him: bool) -> CameraStep {
    if on_him {
        c.held += 1;
        return if c.held >= CAMERA_STABLE {
            CameraStep::Done
        } else {
            CameraStep::Wait
        };
    }
    c.held = 0;
    if c.tries >= CAMERA_TRIES {
        return CameraStep::Done;
    }
    if c.tries == 0 || frame >= c.last_try + CAMERA_EVERY {
        c.tries += 1;
        c.last_try = frame;
        return CameraStep::Try;
    }
    CameraStep::Wait
}

impl Stage {
    /// The way back an earlier switch still holds, for one that replaces it.
    fn carry(&self) -> Option<Back> {
        match self {
            Stage::Noticed { carry, .. } => carry.clone(),
            Stage::Sent { plan, .. }
            | Stage::Loading { plan, .. }
            | Stage::Seeking { plan, .. }
            | Stage::Settling { plan, .. } => Some(plan.back.clone()),
        }
    }
}

/// What the handler saw once the engine had stored the value.
#[derive(Debug, Clone, Default)]
struct Seen {
    setting_on: bool,
    review: bool,
    batch: bool,
    /// A `viewdemo` demo is in the player.
    active: bool,
    /// The value it was loaded with, if known.
    loaded_with: Option<bool>,
    /// The value `dem_forcehltv` holds now.
    wanted: Option<bool>,
    /// `IsSpectateOnly()`: the demo plays as HLTV.
    spectate_only: bool,
    /// The local player's entity: the recorder in a POV demo.
    local: Option<i32>,
}

#[derive(Debug, PartialEq)]
enum Decision {
    Nothing,
    /// What the value does here, with nothing wrong.
    Say(String),
    /// Why it can't be done now.
    Problem(String),
    Switch {
        to: bool,
        recorder: Option<i32>,
    },
}

fn decide(s: &Seen) -> Decision {
    let Some(wanted) = s.wanted else {
        return Decision::Nothing;
    };
    if !s.setting_on || !s.active {
        return Decision::Nothing;
    }
    // A demo started before the `viewdemo` wrap was in (from the launch
    // line) has no noted value: one playing as POV was loaded with 0.
    let loaded_with = s.loaded_with.or((!s.spectate_only).then_some(false));
    if loaded_with == Some(wanted) || (loaded_with.is_none() && s.spectate_only && wanted) {
        return Decision::Nothing;
    }
    let value = u8::from(wanted);
    if s.review || s.batch {
        return Decision::Problem(busy_note(value, s.review));
    }
    if loaded_with == Some(false) && s.spectate_only {
        return Decision::Say(format!(
            "dem_forcehltv {value}: this is an HLTV demo, which plays as HLTV either way"
        ));
    }
    Decision::Switch {
        to: wanted,
        // Only a POV demo playing as POV has its recorder as the local player.
        recorder: if wanted && !s.spectate_only {
            s.local.filter(|i| *i > 0)
        } else {
            None
        },
    }
}

fn busy_note(value: u8, review: bool) -> String {
    let what = if review {
        "a review is running"
    } else {
        "a capture batch is running"
    };
    format!("dem_forcehltv {value} applies to the next viewdemo ({what})")
}

/// The way back for a switch: an earlier switch's, when one was under way
/// (its demo is held paused at its start, so the clock now says nothing),
/// else the clock's. Going to HLTV, the recorder is the one the handler saw,
/// or the earlier switch's.
fn way_back(
    to: bool,
    recorder: Option<i32>,
    carry: Option<Back>,
    now: f64,
    paused: bool,
    speed: f32,
) -> Back {
    let recorder = if to {
        recorder.or(carry.as_ref().and_then(|c| c.recorder))
    } else {
        None
    };
    match carry {
        Some(c) => Back { recorder, ..c },
        None => Back {
            at: now,
            paused,
            speed,
            recorder,
            then: None,
        },
    }
}

/// The line that puts the camera in-eye on `recorder`: the target first, so
/// `spec_mode 4` has a player to go in-eye on, and again after it.
fn camera_line(recorder: i32) -> String {
    let target = crate::spectator_follow::TARGET_NAME;
    format!("{target} {recorder}; spec_mode 4; {target} {recorder}\n")
}

/// What the console says as the switch starts.
fn switch_note(plan: &Plan) -> String {
    let how = if plan.to { "as HLTV" } else { "as POV" };
    let camera = match plan.back.recorder {
        Some(n) => format!(", in-eye on the recording player ({n})"),
        None => String::new(),
    };
    format!(
        "dem_forcehltv {}: loading the demo again {how} and going back to {}{camera} ({NAME} 0 waits for the next viewdemo instead)",
        u8::from(plan.to),
        crate::demo_seek::clock_text(plan.back.at)
    )
}

/// A switch that didn't happen, or not as asked: [`say`], and on the Problems
/// tab (#1602).
fn say_problem(line: &str) {
    say(line);
    let demo = crate::demo_reload::current_demo();
    crate::notice::tell(crate::notice::Said::of_demo(demo.as_deref(), line));
}

/// Every line here is the hook's own, about the `dem_forcehltv` it took
/// over: a notice.
fn say(line: &str) {
    console_notice(&format!("{line}\n"));
    unsafe { crate::debug::report(&format!("forcehltv_now: {line}")) };
}

/// Wraps `dem_forcehltv`, once `DemoPlayer.dll` has registered it.
fn try_wrap() -> bool {
    if REAL.load(Ordering::Relaxed) != 0 {
        return true;
    }
    cmd_list::for_each(|name, entry| {
        if name.eq_ignore_ascii_case(b"dem_forcehltv") && wrap(entry, &REAL, wrapped) {
            unsafe {
                crate::debug::report(&format!(
                    "forcehltv_now: wrapped dem_forcehltv (handler {:#x})",
                    REAL.load(Ordering::Relaxed)
                ))
            };
        }
    });
    REAL.load(Ordering::Relaxed) != 0
}

/// Called by the `viewdemo` wrapper once the engine's handler has loaded
/// `name`: notes what it was loaded with, and moves the switch on when this
/// is its own reload, or drops it when it is another load.
pub fn demo_loaded(name: &str) {
    try_wrap();
    LOADED_WITH.store(forces_hltv().map_or(UNKNOWN, u8::from), Ordering::Relaxed);
    let mut stage = lock_or_recover(&STAGE);
    match stage.take() {
        Some(Stage::Sent { plan, .. }) if plan.name == name => {
            hold_pause();
            *stage = Some(Stage::Loading {
                plan,
                since: Instant::now(),
                repaused: 0,
            });
        }
        Some(other) => {
            drop(stage);
            // Its own `viewdemo` is still queued behind this one's: it would
            // load the old demo over the one just asked for.
            if let Stage::Sent { plan, .. } = &other {
                *lock_or_recover(&STALE) = Some((plan.name.clone(), Instant::now()));
            }
            dropped(&other, "another demo was loaded");
        }
        None => {}
    }
}

/// A switch's own `viewdemo` that another demo's load overtook, and when.
static STALE: std::sync::Mutex<Option<(String, Instant)>> = std::sync::Mutex::new(None);

/// Called by the `viewdemo` wrapper before the engine's handler: whether
/// this is a switch's own reload that another load overtook (`dem_forcehltv
/// 1; wait; viewdemo other`), which must not load the old demo over it.
pub fn swallows(name: &str) -> bool {
    let mut stale = lock_or_recover(&STALE);
    let Some((old, at)) = stale.take() else {
        return false;
    };
    if at.elapsed() > SENT_WAIT {
        return false;
    }
    if old != name {
        // Another `viewdemo` in between: the switch's own may still follow.
        *stale = Some((old, at));
        return false;
    }
    drop(stale);
    say(&format!(
        "dem_forcehltv: dropped the switch's own viewdemo of {name} (another demo was loaded first)"
    ));
    true
}

/// A seek typed while a switch's demo loads (`ds_demo_seek_to`'s start):
/// it becomes where the switch lands, from the switch's time when relative,
/// its follow-up command runs once back, and the line that says so. `None`
/// with no switch loading.
pub fn retarget(seconds: f64, relative: bool, then: Option<String>) -> Option<String> {
    let mut stage = lock_or_recover(&STAGE);
    let (Stage::Sent { plan, .. } | Stage::Loading { plan, .. }) = stage.as_mut()? else {
        return None;
    };
    plan.back.at = moved_target(plan.back.at, seconds, relative);
    plan.back.then = then;
    Some(format!(
        "will seek to {} once the demo has loaded (the dem_forcehltv switch goes there instead)",
        crate::demo_seek::clock_text(plan.back.at)
    ))
}

fn moved_target(at: f64, seconds: f64, relative: bool) -> f64 {
    if relative { at + seconds } else { seconds }
}

/// Called by the `playdemo` and `timedemo` wrappers: a switch under way is
/// for a demo that is no longer playing.
pub fn other_demo_command() {
    LOADED_WITH.store(UNKNOWN, Ordering::Relaxed);
    let taken = lock_or_recover(&STAGE).take();
    if let Some(stage) = taken {
        dropped(&stage, "another demo was loaded");
    }
}

/// Says a switch was given up, unless it never went out: news, since the
/// player loaded another demo.
fn dropped(stage: &Stage, why: &str) {
    if !matches!(stage, Stage::Noticed { .. }) {
        say(&format!("dem_forcehltv: stopped the switch ({why})"));
    }
}

/// What the demo playing now was loaded with: `Some(true)` when its
/// `viewdemo` ran with `dem_forcehltv 1`; `None` until a `viewdemo` has been
/// seen, and after a `playdemo` (which `dem_forcehltv` never touches).
pub fn loaded_forced() -> Option<bool> {
    loaded_from(LOADED_WITH.load(Ordering::Relaxed))
}

/// What a stored `LOADED_WITH` value says.
fn loaded_from(stored: u8) -> Option<bool> {
    match stored {
        UNKNOWN => None,
        v => Some(v != 0),
    }
}

/// What `dem_forcehltv` holds now: the value the next `viewdemo` loads with,
/// so straight after one, what its demo was loaded with. `None` with no demo
/// player (or one of a build `demo_seek` was not checked against).
fn forces_hltv() -> Option<bool> {
    let player = crate::demo_seek::player_object()?;
    // Safety: a byte of the static player object `demo_seek` found, at the
    // offset the verify script checks on both builds.
    Some(unsafe { *(player as *const u8).add(FIELD_FORCE_HLTV) } != 0)
}

unsafe extern "C" fn wrapped() {
    unsafe { call_real(&REAL) };
    // A bare `dem_forcehltv` only prints its usage.
    if cmd_list::args().is_empty() {
        return;
    }
    let seen = see();
    match decide(&seen) {
        Decision::Nothing => {
            // Typed back before the reload went out: nothing to switch.
            let mut stage = lock_or_recover(&STAGE);
            if matches!(*stage, Some(Stage::Noticed { .. })) {
                *stage = None;
            }
        }
        Decision::Say(line) => say(&line),
        Decision::Problem(line) => say_problem(&line),
        Decision::Switch { to, recorder } => {
            let mut stage = lock_or_recover(&STAGE);
            let carry = stage.as_ref().and_then(Stage::carry);
            *stage = Some(Stage::Noticed {
                to,
                recorder,
                carry,
                since: Instant::now(),
            });
        }
    }
}

fn see() -> Seen {
    let clock = crate::demo_seek::clock();
    let engfuncs = crate::engine::engfuncs();
    Seen {
        setting_on: SETTING.on(),
        review: crate::review_lock::locked(),
        batch: crate::batch::running(),
        active: clock.is_some_and(|c| c.active),
        loaded_with: loaded_forced(),
        wanted: forces_hltv(),
        spectate_only: engfuncs.is_some_and(|e| unsafe { (e.is_spectate_only)() } != 0),
        local: local_player(),
    }
}

/// The local player's entity index, or `None` with no level up.
fn local_player() -> Option<i32> {
    crate::engine::local_player().map(|e| e.index)
}

/// Pauses the demo if it plays. True when it had to.
fn hold_pause() -> bool {
    let playing = crate::demo_seek::clock().is_some_and(|c| c.active && !c.paused);
    if playing {
        let _ = crate::demo_seek::set_paused(true);
    }
    playing
}

/// Each frame, before the pipe's commands: wraps the command once it exists,
/// and moves a switch on by one stage.
pub fn poll() {
    if REAL.load(Ordering::Relaxed) == 0 {
        if NEXT_LOOK.load(Ordering::Relaxed) == 0 {
            NEXT_LOOK.store(LOOK_EVERY, Ordering::Relaxed);
            try_wrap();
        } else {
            NEXT_LOOK.fetch_sub(1, Ordering::Relaxed);
        }
        return;
    }
    let Ok(mut guard) = STAGE.try_lock() else {
        return;
    };
    let Some(stage) = guard.take() else {
        return;
    };
    *guard = step(stage);
}

/// One frame of a switch: the stage it is at next, or `None` once done.
fn step(stage: Stage) -> Option<Stage> {
    if let Some(why) = stop_reason(&stage) {
        say_problem(&why);
        return None;
    }
    match stage {
        Stage::Noticed {
            to,
            recorder,
            carry,
            since,
        } => send(to, recorder, carry, since),
        Stage::Sent { plan, since } => {
            if since.elapsed() > SENT_WAIT {
                say_problem(&format!(
                    "dem_forcehltv {}: stopped the switch (its viewdemo never ran)",
                    u8::from(plan.to)
                ));
                return None;
            }
            Some(Stage::Sent { plan, since })
        }
        Stage::Loading {
            plan,
            since,
            mut repaused,
        } => {
            let clock = crate::demo_seek::clock().filter(|c| c.active)?;
            if since.elapsed() > LOAD_WAIT {
                say_problem("dem_forcehltv: stopped the switch (the demo never finished loading)");
                return None;
            }
            repaused += u32::from(hold_pause());
            if clock.loading {
                return Some(Stage::Loading {
                    plan,
                    since,
                    repaused,
                });
            }
            // A seek lands while paused, from the recording's first frame
            // when the clock sits in the gap before it (`demo_seek`).
            let seek = crate::demo_seek::seek_to_seconds(plan.back.at);
            unsafe {
                crate::debug::report(&format!(
                    "forcehltv_now: loaded; seeking back from {:.2}: {seek:?}",
                    clock.now
                ))
            };
            if let Err(why) = seek {
                say_problem(&format!("dem_forcehltv: the seek back failed: {why}"));
            }
            Some(Stage::Seeking { plan, repaused })
        }
        Stage::Seeking { plan, repaused } => {
            hold_pause();
            if crate::demo_seek::seeking() {
                return Some(Stage::Seeking { plan, repaused });
            }
            Some(Stage::Settling {
                plan,
                frames: 0,
                camera: Camera::default(),
                repaused,
            })
        }
        Stage::Settling {
            plan,
            frames,
            camera,
            repaused,
        } => settle(plan, frames + 1, camera, repaused),
    }
}

/// Why a switch under way stops now: a review or a capture batch has taken
/// the demo (its next `viewdemo` takes the value, as stock), or, once its
/// own `viewdemo` has run, the demo has closed. `None` to go on.
fn stop_reason(stage: &Stage) -> Option<String> {
    let to = match stage {
        // `send` checks for itself, once a seek on its line has landed.
        Stage::Noticed { .. } => return None,
        Stage::Sent { plan, .. }
        | Stage::Loading { plan, .. }
        | Stage::Seeking { plan, .. }
        | Stage::Settling { plan, .. } => plan.to,
    };
    let review = crate::review_lock::locked();
    if review || crate::batch::running() {
        return Some(busy_note(u8::from(to), review));
    }
    let active = crate::demo_seek::clock().is_some_and(|c| c.active);
    (!matches!(stage, Stage::Sent { .. }) && !active)
        .then(|| "dem_forcehltv: stopped the switch (the demo closed)".to_string())
}

/// Sends the reload, once a seek typed on the handler's line has landed.
fn send(to: bool, recorder: Option<i32>, carry: Option<Back>, since: Instant) -> Option<Stage> {
    let value = u8::from(to);
    if crate::review_lock::locked() || crate::batch::running() {
        say_problem(&busy_note(value, crate::review_lock::locked()));
        return None;
    }
    if crate::demo_seek::seeking() && since.elapsed() < SEEK_FIRST_WAIT {
        return Some(Stage::Noticed {
            to,
            recorder,
            carry,
            since,
        });
    }
    let clock = crate::demo_seek::clock().filter(|c| c.active)?;
    let Some(viewdemo) = crate::demo_reload::viewdemo_again() else {
        say_problem(&format!(
            "dem_forcehltv {value} applies to the next viewdemo (the demo playing was not started with a viewdemo DoD Studio can repeat)"
        ));
        return None;
    };
    let name = crate::demo_reload::current_demo()?;
    let back = way_back(
        to,
        recorder,
        carry,
        clock.now,
        clock.paused,
        clock.time_scale,
    );
    let plan = Plan { to, name, back };
    say(&switch_note(&plan));
    let sent = std::ffi::CString::new(viewdemo).is_ok_and(|l| crate::engine::client_cmd(&l));
    if !sent {
        say_problem("dem_forcehltv: the engine's function table is not available");
        return None;
    }
    Some(Stage::Sent {
        plan,
        since: Instant::now(),
    })
}

/// One frame after the landing, still paused: the camera until it has held
/// in-eye on the recorder (or the tries are used up), then the pause and
/// speed, and done.
fn settle(mut plan: Plan, frames: u32, mut camera: Camera, repaused: u32) -> Option<Stage> {
    hold_pause();
    // The recorder in the slot forcehltv gives the viewer (`maxclients -
    // 1`, 6 of 36 `solifotw-*` demos): the HLTV world has no entity of his,
    // and in-eye on him is a black screen, so the camera stays as it is.
    if plan.back.recorder.is_some() && plan.back.recorder == local_player() {
        say_problem(&format!(
            "dem_forcehltv 1: the recording player ({}) holds the slot dem_forcehltv gives the viewer, so this demo has no view of him as HLTV; the camera stays where it is",
            plan.back.recorder.unwrap_or_default()
        ));
        plan.back.recorder = None;
    }
    // The demo's sign-on can leave a living player marked dead, and DoD's
    // own dead-target switch would move the camera off him four seconds on
    // (`forcehltv_camera`).
    if frames == 1
        && let Some(recorder) = plan.back.recorder
        && crate::forcehltv_camera::clear_stale_death(recorder)
    {
        unsafe {
            crate::debug::report(&format!(
                "forcehltv_now: the recorder ({recorder}) was marked dead while his health says alive; marked alive"
            ))
        };
    }
    if let Some(recorder) = plan.back.recorder {
        let on_him = crate::spectator_target::in_eye_target() == Some(recorder);
        match camera_step(&mut camera, frames, on_him) {
            CameraStep::Done => {}
            step => {
                if step == CameraStep::Try {
                    let line = camera_line(recorder);
                    unsafe {
                        crate::debug::report(&format!(
                            "forcehltv_now: camera try {}: g_iUser1 {:?}, in-eye on {:?}; {}",
                            camera.tries,
                            crate::spectator_target::mode(),
                            crate::spectator_target::in_eye_target(),
                            line.trim_end()
                        ))
                    };
                    if let Ok(line) = std::ffi::CString::new(line) {
                        crate::engine::client_cmd(&line);
                    }
                }
                return Some(Stage::Settling {
                    plan,
                    frames,
                    camera,
                    repaused,
                });
            }
        }
    }
    finish(&plan, camera.tries, repaused);
    None
}

/// Gives the demo back its pause and speed and says how the switch ended.
fn finish(plan: &Plan, tries: u32, repaused: u32) {
    let back = &plan.back;
    if back.speed != 1.0 {
        let _ = crate::demo_seek::set_time_scale(back.speed);
    }
    let _ = crate::demo_seek::set_paused(back.paused);
    let now = crate::demo_seek::clock().map_or(f64::NAN, |c| c.now);
    let landed = (now - back.at).abs() <= LANDED_SLACK;
    let camera = match back.recorder {
        Some(r) => match crate::spectator_target::in_eye_target() {
            Some(t) if t == r => format!(
                ", in-eye on player {r} (g_iUser1 4, g_iUser2 {r}, held {CAMERA_STABLE} frames, {tries} tries)"
            ),
            _ => format!(
                ", but the camera is not in-eye on player {r} (g_iUser1 {:?})",
                crate::spectator_target::mode()
            ),
        },
        None => String::new(),
    };
    let say_it = if landed { say } else { say_problem };
    say_it(&format!(
        "dem_forcehltv {}: {} {}{camera}; {}, speed {}; held the pause {repaused} time(s) through the load",
        u8::from(plan.to),
        if landed {
            "back at"
        } else {
            "did not get back to"
        },
        crate::demo_seek::clock_text(if landed { now } else { back.at }),
        if back.paused { "paused" } else { "playing" },
        back.speed
    ));
    // A seek typed during the load came with a command to run once there.
    if let Some(then) = &back.then
        && let Ok(line) = std::ffi::CString::new(format!("{then}\n"))
    {
        crate::engine::client_cmd(&line);
    }
}

#[cfg(test)]
#[path = "forcehltv_now_tests.rs"]
mod tests;
