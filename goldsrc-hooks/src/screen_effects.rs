//! `ds_view_hide_headshot_red_screen` and `ds_view_hide_screen_shake`: keep two
//! server effects out of a POV demo's picture (#606).
//!
//! ## What they are
//!
//! Both are user messages the server sent to the recording player, so they are
//! in the demo and replay with it (43 POV demos scanned, see #606):
//!
//! - **The red head-hit flash:** a `ScreenFade` of colour (128,0,0) at alpha
//!   200, flags 0, 3 s fade with a 2 s hold. It comes with every hit on the
//!   head hitbox, fatal or not, grenades included. The only other fades in
//!   the demos are black: the clear at respawn (alpha 0) and a rare end-of-map
//!   one, which this leaves alone.
//! - **The blast shake:** a `ScreenShake`, always amplitude 16 (0xffff in 4.12 fixed point), 1 s, from
//!   grenades going off near the player (no WSOD25 map has an `env_shake`).
//!
//! ## How
//!
//! `client.dll` registers neither message: `hw.dll` hooks both itself in
//! `ClientDLL_Init` (`V_ScreenFade` pre-Anniversary `hw.dll+0xc2580`, 25th
//! Anniversary `+0x232160`; `V_ScreenShake` `+0xc24e0` / `+0x2322c0`). The
//! engine's own handler is found at the registration site (`push handler;
//! push "ScreenFade"; call HookUserMsg`), and ours is hooked in front of it
//! the way `deathmsg.rs` does for `DeathMsg`: `pfnHookUserMsg` prepends, the
//! dispatcher stops at the first match, and re-hooking every frame survives a
//! reconnect. Everything that isn't dropped goes to the engine's handler
//! untouched. `tools/verify_screen_effects_offsets.py` checks the lookup on
//! both builds.
//!
//! ## The shake is also in the recorded view (#910)
//!
//! Dropping the message stops the live shake, but a POV demo doesn't draw
//! the live view: the demo view override puts the recorded `ref_params_s`
//! over it (`pov_live_bob.rs`), and the recorder's own client had already
//! shaken that one. Measured over 36 POV demos from 24 players (the
//! `solifotw-*` set, `analysis/examples/screen_shake_probe.rs`): inside a
//! shake the recorded eye sits a median 2 units (p95 13, up to 30) off
//! `simorg + viewheight`, jumping every frame on all three axes, with the
//! roll jumping by up to 6 degrees; outside one the forward/up offset and the
//! roll are 0 on most frames. The recorded gun moves with it (by about 0.9
//! of the camera's shake).
//!
//! So while a dropped shake runs, [`unshake`] (called from the override's
//! redirected call) rebuilds the recorded view's eye from the recorded body:
//! `vieworg = recorded simorg + viewheight + bob + stair smoothing`. The
//! stair smoothing is the recorder's, worked out again on the recorded body
//! (`stair_smoothing.rs`, #1745), since the live `V_CalcRefdef`'s runs on the
//! live body, which steps, ducks and leaves the ground on other frames than
//! the recorded one. The bob is the sideways part of
//! what the live `V_CalcRefdef` put on top of its own eye, which never saw
//! the shake, scaled to the recorder's, learnt from the frames outside shakes
//! (recorded over live bob), so a recorder who played without bob gets none
//! for that second either. The roll gets the same treatment, and the gun
//! moves by 0.9 of the camera's correction.
//!
//! First person on a teammate is taken out the same way (#2456). The recorder
//! feels a blast near the player they watch, and the recorded view then holds
//! that player's body, health and view height with the eye on that body, so
//! the rebuild is the same ([`Eye`], `stair_smoothing`'s header). A recorder
//! put there by their own death reads as alive again at once, seconds before
//! they respawn.
//!
//! It leaves the view alone while the recorded one is dead (the death view
//! freezes, it doesn't shake) or another spectator camera, when the live eye
//! offset is more than bob and stair smoothing (first person on a teammate is
//! rebuilt without a bob then), and on any frame where the correction would
//! be bigger than the shake itself could be.
//!
//! Measured in game on both builds (solifotw-greetz1, five blasts): the drawn
//! eye moved a p95 6 units per frame with the setting at 0 (and at 1 before
//! this), and 0.9 with it on; the roll p95 1.1 degrees against 0.

use std::cell::Cell;
use std::ffi::{CString, c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::engine::{self, UserMsgHookFn};
use crate::names::console_name;
use crate::pov_live_bob::{NUDGE, View};
use crate::setting::Cvar;
use crate::stair_smoothing::{self, Carried, Found, Player, RecordedFrames, Render, Sample, Stair};

pub const FLASH_NAME: &str = console_name!("view_hide_headshot_red_screen");
pub const SHAKE_NAME: &str = console_name!("view_hide_screen_shake");

pub static FLASH: Cvar = Cvar::new();
pub static SHAKE: Cvar = Cvar::new();

/// The engine's handlers; 0 before a look, 1 when one couldn't be found.
static FADE_HANDLER: AtomicUsize = AtomicUsize::new(0);
static SHAKE_HANDLER: AtomicUsize = AtomicUsize::new(0);
/// Set once either cvar has been on: from then on our handlers stay in front
/// (forwarding everything while the cvars are 0).
static WANTED: AtomicBool = AtomicBool::new(false);

pub fn shake_on() -> bool {
    SHAKE.on()
}

/// The first 4 bytes (amplitude, duration) of the last `ScreenShake` dropped
/// and not yet seen by [`unshake`]; 0 for none.
static PENDING: AtomicU32 = AtomicU32::new(0);
/// [`CALCS`] when [`PENDING`] came in.
static PENDING_AT: AtomicU32 = AtomicU32::new(0);
/// How many times the live `V_CalcRefdef` has run, in any demo or live play.
static CALCS: AtomicU32 = AtomicU32::new(0);
/// How many `V_CalcRefdef` runs a dropped shake may wait for [`unshake`].
/// The message comes in before the frame's view is worked out, so a POV demo
/// takes it one run later; a shake dropped in an HLTV demo or live play,
/// where the override never runs, is stale by the next POV demo and must not
/// open a window there. Room for a few views per frame (HLAE's streams).
const PENDING_RUNS: u32 = 16;
/// The shake being taken out of the recorded view: start and end on the
/// client clock, and its amplitude, as f32 bits.
static WINDOW: [AtomicU32; 3] = [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)];

/// How long past a shake's own end to keep correcting the view.
const MARGIN: f32 = 0.1;
/// Room on top of the shake's own reach for what else the eye offset holds
/// (bob, stair smoothing).
const SLACK: f32 = 8.0;
/// The `waterlevel` from which `V_CalcRefdef` adds its water offset to the
/// eye (`client.dll+0x4f545`).
const IN_WATER: i32 = 2;
/// How much of the camera's shake `V_CalcRefdef` gives the gun.
const GUN_SHARE: f32 = 0.9;

/// (amplitude, duration in seconds) from a `ScreenShake`'s first 4 bytes:
/// two unsigned 4.12 fixed-point numbers.
fn decode(head: u32) -> (f32, f32) {
    let amplitude = (head & 0xffff) as f32 / 4096.0;
    let duration = (head >> 16) as f32 / 4096.0;
    (amplitude, duration)
}

/// The window after a frame at `now`, with a shake that just came in, if any.
/// A shake during another one stretches it; a clock that went back before
/// the window's start (a seek) leaves it shut.
fn advance(window: [f32; 3], now: f32, new: Option<(f32, f32)>) -> [f32; 3] {
    let [start, end, amplitude] = window;
    match new {
        Some((amp, duration)) if amp > 0.0 && duration > 0.0 => {
            if now >= start && now <= end {
                [start, end.max(now + duration), amplitude.max(amp)]
            } else {
                [now, now + duration, amp]
            }
        }
        _ => window,
    }
}

/// Called by `engine/client_exports.rs` after every live `V_CalcRefdef`.
pub fn after_calc_refdef() {
    CALCS.fetch_add(1, Ordering::Relaxed);
}

/// Whether a shake dropped at run `at` is still this frame's at run `calcs`.
fn fresh(calcs: u32, at: u32) -> bool {
    calcs.wrapping_sub(at) <= PENDING_RUNS
}

fn in_window(window: [f32; 3], now: f32) -> bool {
    // The clock may step back a little right after the shake came in.
    window[2] > 0.0 && now >= window[0] - MAX_BACK && now <= window[1] + MARGIN
}

fn wrap(degrees: f32) -> f32 {
    (degrees + 180.0).rem_euclid(360.0) - 180.0
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Where `V_CalcRefdef` put the eye: `vieworg - simorg - viewheight`.
fn eye_offset(view: &View) -> [f32; 3] {
    [0, 1, 2].map(|i| view.vieworg[i] - view.simorg[i] - view.viewheight[i])
}

fn alive(view: &View) -> bool {
    view.health > 0 && view.spectator == 0 && view.intermission == 0
}

/// Whose eye the recorded view is, by the spectator mode (`g_iUser1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Eye {
    /// The recorder's own.
    Own,
    /// A teammate's, watched in first person: the recorded body is theirs.
    Watched,
    /// A camera on no one's eye (behind a player, free, the map).
    Camera,
}

impl Eye {
    fn of(mode: Option<i32>) -> Self {
        match mode {
            None | Some(0) => Self::Own,
            Some(crate::spectator_target::OBS_IN_EYE) => Self::Watched,
            Some(_) => Self::Camera,
        }
    }
}

/// How far the live eye offset may sit from the eye and still be bob and
/// stair smoothing: sideways bob stays within 7 units, the stair smoothing
/// within 18 down.
const LIVE_SIDEWAYS: f32 = 8.0;
const LIVE_DOWN: f32 = 20.0;

/// Whether the live view is a living eye on its body: not a spectator's
/// camera somewhere else. Written so a NaN fails it too.
fn on_the_body(live: &View) -> bool {
    let offset = eye_offset(live);
    alive(live) && offset[0].hypot(offset[1]) <= LIVE_SIDEWAYS && offset[2].abs() <= LIVE_DOWN
}

/// How fast [`learn`] forgets, per frame.
const BOB_MEMORY: f32 = 0.99;

/// The recorded and live sideways bob, summed over the frames outside a
/// shake, to scale the live bob into the recorder's: a recorder who played
/// with `cl_bob 0` gets none, one with the viewer's `cl_bob` gets the live
/// bob as it is. (sum of recorded x live, sum of live squared), as f32 bits.
static BOB_SUMS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

fn learn(sums: [f32; 2], live: &View, recorded: &View) -> [f32; 2] {
    if !on_the_body(live) || !alive(recorded) {
        return sums;
    }
    let live_side = dot(eye_offset(live), live.right);
    let recorded_side = dot(eye_offset(recorded), recorded.right);
    // Written so a NaN fails it too: one would stay in the sums for good.
    if !(live_side.abs() <= LIVE_SIDEWAYS && recorded_side.abs() <= LIVE_SIDEWAYS) {
        return sums;
    }
    [
        sums[0] * BOB_MEMORY + recorded_side * live_side,
        sums[1] * BOB_MEMORY + live_side * live_side,
    ]
}

thread_local! {
    /// The recorder's stair smoothing worked out on the rendered frames
    /// (`stair_smoothing::carry`), for when the demo's recorded frames are
    /// not to hand. The engine draws on one thread.
    static STAIR: Cell<Carried> = const {
        Cell::new(Carried::new(Stair { oldz: 0.0, time: 0.0 }))
    };
}

/// The client clock at the last [`unshake`], as f32 bits.
static LAST_NOW: AtomicU32 = AtomicU32::new(0);
/// The most the clock moves between two frames of one demo played on; at
/// `dem_speed 4` and 25 fps a frame is 0.16 s.
const MAX_STEP: f32 = 1.0;
/// Room for a clock that settles back between frames: in a POV demo the
/// client clock steps back by up to 0.14 s every second or so, in normal
/// play as well as fast-forward (PRE, solifotw-greetz1).
const MAX_BACK: f32 = 0.5;

/// Whether the clock at `now` carries on from `last` in the same demo. A
/// clock that went back or jumped is another demo, a restart or a seek: the
/// window and the learnt bob (maybe another recorder's) start over.
fn continues(last: f32, now: f32) -> bool {
    (-MAX_BACK..=MAX_STEP).contains(&(now - last))
}

/// The recorder's bob over the live one, from [`learn`]'s sums.
fn bob_scale(sums: [f32; 2]) -> f32 {
    if sums[1] > 1e-3 {
        (sums[0] / sums[1]).clamp(0.0, 3.0)
    } else {
        0.0
    }
}

/// What [`correction`] rebuilds the recorded eye with besides the two views.
#[derive(Clone, Copy, Debug)]
struct Rebuild {
    /// The shake's amplitude: how far the shaken eye can be off.
    amplitude: f32,
    /// The recorder's sideways bob over the live one ([`bob_scale`]).
    bob_scale: f32,
    /// The recorder's stair smoothing on this frame: the eye's height under
    /// the body, 0 or below (`stair_smoothing`).
    stair: f32,
    /// Whose eye it is: a watched player's needs no live eye.
    eye: Eye,
}

/// What the live view gives the rebuilt eye: its offset from the body and its
/// roll. `None` when the live view is somewhere else, so not an eye the shake
/// shook.
fn live_eye(live: &View, bob_scale: f32) -> Option<([f32; 3], f32)> {
    if !on_the_body(live) {
        return None;
    }
    let mut offset = eye_offset(live);
    let side = dot(offset, live.right) * (bob_scale - 1.0);
    for (o, r) in offset.iter_mut().zip(live.right) {
        *o += r * side;
    }
    Some((offset, wrap(live.viewangles[2] - live.cl_viewangles[2])))
}

/// The recorded view without the shake: (vieworg, gun shift, roll), or
/// `None` to leave the frame as recorded.
fn correction(live: &View, recorded: &View, rebuild: Rebuild) -> Option<([f32; 3], [f32; 3], f32)> {
    let Rebuild {
        amplitude,
        bob_scale,
        stair,
        eye,
    } = rebuild;
    if !alive(recorded) || eye == Eye::Camera {
        return None;
    }
    let (mut offset, live_roll) = match (live_eye(live, bob_scale), eye) {
        (Some(found), _) => found,
        // The live client may put a spectator's view elsewhere: the watched
        // player's eye without a bob is still far nearer than a shaken one.
        (None, Eye::Watched) => ([NUDGE; 3], 0.0),
        (None, _) => return None,
    };
    // Only the live bob is taken across: the height is the recorder's own
    // stair smoothing, the live one's being a frame off (#1745). In water
    // the live height stays, for the water offset the client adds there
    // (`stair_smoothing`'s header).
    if recorded.waterlevel < IN_WATER {
        offset[2] = NUDGE + stair;
    }
    let vieworg = [0, 1, 2].map(|i| recorded.simorg[i] + recorded.viewheight[i] + offset[i]);
    let fix = [0, 1, 2].map(|i| vieworg[i] - recorded.vieworg[i]);
    let size = dot(fix, fix).sqrt();
    if !size.is_finite() || size > amplitude * 3f32.sqrt() + SLACK {
        return None;
    }
    let roll = recorded.cl_viewangles[2] + live_roll;
    if !roll.is_finite() {
        return None;
    }
    Some((vieworg, fix.map(|v| v * GUN_SHARE), roll))
}

/// What the stair smoothing reads off a recorded view; `own_eye` says it is
/// a living eye on the recorded body: the recorder's own or a watched
/// teammate's.
fn stair_sample(recorded: &View, own_eye: bool) -> Sample {
    Sample {
        time: recorded.time,
        body: recorded.simorg,
        eye: recorded.vieworg,
        eye_below: recorded.vieworg[2] - recorded.simorg[2] - recorded.viewheight[2] - NUDGE,
        onground: recorded.onground != 0,
        own_eye,
        // Past the end of `View`; the recorded frames read it from the file.
        smoothing: false,
    }
}

/// What a rendered frame works its stair smoothing out from.
#[derive(Clone, Copy)]
struct StairFrame<'a> {
    /// The recorded view the demo view override put in place.
    view: &'a View,
    /// The demo's recorded frames, once read.
    frames: Option<&'a RecordedFrames>,
    /// The demo player that handed the view over.
    player: Player,
    /// Whose eye the view is.
    eye: Eye,
    /// The clock carries on from the last frame (no seek, restart or other
    /// demo between).
    same_demo: bool,
    /// A shake is being taken out of this frame.
    shaking: bool,
}

/// The stair part of [`unshake`]: the rendered frames' state carried on by
/// one frame, and, on a frame whose shake is taken out, the smoothing to
/// draw and where it came from. The recorded frames are looked up by the
/// recorded view's own time, body and eye, which are what the demo player
/// handed over.
fn stair_at(state: Carried, frame: StairFrame) -> (Carried, Option<(f32, StairSource)>) {
    let own_eye = alive(frame.view) && frame.eye != Eye::Camera;
    let sample = stair_sample(frame.view, own_eye);
    let render = Render {
        player: frame.player,
        same_demo: frame.same_demo,
        shaking: frame.shaking,
    };
    let (state, rendered) = stair_smoothing::carry(state, &sample, render);
    if frame.eye == Eye::Camera || !frame.shaking {
        return (state, None);
    }
    let recorded = frame
        .frames
        .and_then(|f| f.at(sample.time, sample.body, sample.eye, frame.player));
    (state, Some(pick_stair(recorded, rendered)))
}

/// [`stair_at`] on the state kept in [`STAIR`].
fn carry_recorders_stair(frame: StairFrame) -> Option<(f32, StairSource)> {
    let (state, stair) = stair_at(STAIR.get(), frame);
    STAIR.set(state);
    stair
}

/// Where a frame's stair smoothing came from, for the log line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StairSource {
    /// The demo's recorded frames (`stair_smoothing::RecordedFrames`), at the
    /// place of the body and the eye.
    Recorded,
    /// The same, at the place of the body alone: the eye was on no line there.
    Body,
    /// Worked out on the rendered frames ([`carry_recorders_stair`]).
    Rendered,
}

/// The recorder's stair smoothing at this rendered frame: from the demo's
/// recorded frames when they have it, else as worked out on the rendered
/// frames.
fn pick_stair(recorded: Option<Found>, rendered: f32) -> (f32, StairSource) {
    match recorded {
        Some(found) if found.by_eye => (found.stair, StairSource::Recorded),
        Some(found) => (found.stair, StairSource::Body),
        None => (rendered, StairSource::Rendered),
    }
}

/// Takes a dropped shake out of the recorded view the demo view override
/// just put in place (`pov_live_bob::after_override`). `live` is the view as
/// the live `V_CalcRefdef` left it, before the override.
pub(crate) fn unshake(live: &View, view: &mut View, gun: &mut [f32; 3]) {
    if !SHAKE.on() {
        return;
    }
    let now = live.time;
    let (window, same_demo) = shake_window(now);
    let sums = bob_sums(same_demo);
    let shaking = in_window(window, now);
    let mode = crate::spectator_target::mode();
    let eye = Eye::of(mode);
    // Asked every frame, so the demo is read before its first shake.
    let timeline = crate::lookahead::recorded(f64::from(now));
    let stair = carry_recorders_stair(StairFrame {
        view,
        frames: timeline.as_deref().map(|t| &t.recorder),
        player: demo_player(),
        eye,
        same_demo,
        shaking,
    });
    // No eye on a body: neither the bob nor a shake can be measured from it.
    if eye == Eye::Camera {
        if shaking && crate::pov_live_bob::logging() {
            log_left_alone(live, view, mode);
        }
        return;
    }
    let Some((stair, source)) = stair else {
        // No shake: the bob is learnt.
        for (slot, value) in BOB_SUMS.iter().zip(learn(sums, live, view)) {
            slot.store(value.to_bits(), Ordering::Relaxed);
        }
        return;
    };
    let rebuild = Rebuild {
        amplitude: window[2],
        bob_scale: bob_scale(sums),
        stair,
        eye,
    };
    take_out(live, view, gun, rebuild, source);
}

/// Which demo player plays: `DemoPlayer.dll`'s has a demo only under
/// `viewdemo`.
fn demo_player() -> Player {
    if crate::demo_seek::clock().is_some_and(|clock| clock.active) {
        Player::Viewdemo
    } else {
        Player::Playdemo
    }
}

/// The shake window as of `now`, with the shake the engine dropped since the
/// last frame added, stored for the next; and whether the clock carries on
/// from the last frame (else the window starts over).
fn shake_window(now: f32) -> ([f32; 3], bool) {
    let message = PENDING.swap(0, Ordering::Relaxed);
    let calcs = CALCS.load(Ordering::Relaxed);
    let at = PENDING_AT.load(Ordering::Relaxed);
    let pending = if fresh(calcs, at) { message } else { 0 };
    let last = f32::from_bits(LAST_NOW.swap(now.to_bits(), Ordering::Relaxed));
    let same_demo = continues(last, now);
    let before = WINDOW
        .each_ref()
        .map(|w| f32::from_bits(w.load(Ordering::Relaxed)));
    let window = if same_demo { before } else { [0.0; 3] };
    let window = advance(window, now, (pending != 0).then(|| decode(pending)));
    for (slot, value) in WINDOW.iter().zip(window) {
        slot.store(value.to_bits(), Ordering::Relaxed);
    }
    if crate::pov_live_bob::logging() {
        let waited = (message != 0).then(|| calcs.wrapping_sub(at));
        for note in window_notes(waited, (before, window), (last, now)) {
            crate::pov_live_bob::log(&format!("{}: {note}", crate::pov_live_bob::LOG_NAME));
        }
    }
    (window, same_demo)
}

/// What happened to the shake window on a frame, for the log: a shake
/// message that waited `waited` views opened it or came too late, and a
/// clock that jumped shut it. `windows` and `clock` are (before, now).
fn window_notes(
    waited: Option<u32>,
    windows: ([f32; 3], [f32; 3]),
    clock: (f32, f32),
) -> Vec<String> {
    let (before, window) = windows;
    let (last, now) = clock;
    let mut notes = Vec::new();
    if !continues(last, now) && in_window(before, last) {
        notes.push(format!(
            "shake window shut: the clock went from {last:.3} to {now:.3}"
        ));
    }
    match waited {
        Some(views) if views <= PENDING_RUNS => notes.push(format!(
            "shake window {:.3} to {:.3} at {now:.3}, the message waited {views} views",
            window[0], window[1]
        )),
        Some(views) => notes.push(format!(
            "shake message dropped at {now:.3}: it waited {views} views"
        )),
        None => {}
    }
    notes
}

/// The learnt bob sums ([`learn`]), cleared when the clock did not carry on.
fn bob_sums(same_demo: bool) -> [f32; 2] {
    if same_demo {
        BOB_SUMS
            .each_ref()
            .map(|s| f32::from_bits(s.load(Ordering::Relaxed)))
    } else {
        for slot in &BOB_SUMS {
            slot.store(0, Ordering::Relaxed);
        }
        [0.0; 2]
    }
}

/// Puts the rebuilt eye (and the gun's share of the move) in place of the
/// shaken one, and logs the frame for `ds_debug_log_view_bob`.
fn take_out(
    live: &View,
    view: &mut View,
    gun: &mut [f32; 3],
    rebuild: Rebuild,
    source: StairSource,
) {
    let fixed = correction(live, view, rebuild);
    if crate::pov_live_bob::logging() {
        log_frame(
            live,
            view,
            (rebuild, source),
            fixed.map(|(vieworg, _, _)| vieworg),
        );
    }
    if let Some((vieworg, gun_shift, roll)) = fixed {
        view.vieworg = vieworg;
        view.viewangles[2] = roll;
        for i in 0..3 {
            gun[i] += gun_shift[i];
        }
    }
}

/// `ds_debug_log_view_bob`'s line for a frame inside a shake that is left
/// alone because the camera is on no one's eye: `g_iUser1`, and what the
/// recorded and the live view say about whose eye it is.
fn log_left_alone(live: &View, recorded: &View, mode: Option<i32>) {
    let side = eye_offset(recorded);
    crate::pov_live_bob::log(&format!(
        "{}: shake t {:.6} clock {:.6} left alone (g_iUser1 {}) health {} live {} spectator {} live {} eye from body {:.1} across {:+.1} up",
        crate::pov_live_bob::LOG_NAME,
        recorded.time,
        live.time,
        mode.unwrap_or(-1),
        recorded.health,
        live.health,
        recorded.spectator,
        live.spectator,
        side[0].hypot(side[1]),
        side[2] - NUDGE,
    ));
}

/// `ds_debug_log_view_bob`'s line for a frame inside a shake: the recorded
/// time, body and eye (`seen`), exact enough to find the frame in the demo
/// file (`analysis/examples/shake_step_probe.rs --log`), the eye's height over
/// `simorg + viewheight` as recorded (shaken), as the live view has it (a
/// frame off the recorded body, #1745), the recorder's stair smoothing and
/// where it came from (`recorded` frames, the same by the `body` alone, or
/// `rendered` ones), and the rebuilt height (`none` when the frame was left
/// alone). `eye` is whose it is, and `across` how far the live eye is from the
/// live body sideways.
fn log_frame(
    live: &View,
    recorded: &View,
    (rebuild, source): (Rebuild, StairSource),
    fixed: Option<[f32; 3]>,
) {
    let Rebuild { stair, eye, .. } = rebuild;
    let across = eye_offset(live);
    let height = |org: f32| org - recorded.simorg[2] - recorded.viewheight[2] - NUDGE;
    let drawn = fixed.map_or("none".to_string(), |v| format!("{:+.2}", height(v[2])));
    let source = match source {
        StairSource::Recorded => "recorded",
        StairSource::Body => "body",
        StairSource::Rendered => "rendered",
    };
    crate::pov_live_bob::log(&format!(
        "{}: shake t {:.6} clock {:.6} body {:.3} {:.3} {:.3} seen {:.3} {:.3} {:.3} eye {eye:?} viewheight {:.2} onground {} health {} live {} eye recorded {:+.2} live {:+.2} across {:.1} stair {stair:+.2} ({source}) drawn {drawn}",
        crate::pov_live_bob::LOG_NAME,
        recorded.time,
        live.time,
        recorded.simorg[0],
        recorded.simorg[1],
        recorded.simorg[2],
        recorded.vieworg[0],
        recorded.vieworg[1],
        recorded.vieworg[2],
        recorded.viewheight[2],
        recorded.onground,
        recorded.health,
        live.health,
        height(recorded.vieworg[2]),
        across[2] - NUDGE,
        across[0].hypot(across[1]),
    ));
}

/// Whether a `ScreenFade` payload is the head-hit flash: (128,0,0) with flags
/// 0, the only red fade a DoD server sends.
fn is_head_hit_flash(payload: &[u8]) -> bool {
    // u16 duration, u16 hold time, i16 flags, u8 r, g, b, a.
    payload.len() >= 10 && payload[4..6] == [0, 0] && payload[6..9] == [128, 0, 0]
}

/// The handler `hw.dll` registers for `message` (with its trailing NUL), from
/// the `push handler; push "<message>"; call` at its registration.
fn engine_handler(message: &[u8]) -> Option<usize> {
    let base = engine::engine_module_base()?;
    // Safety: a module handle the loader gave us, mapped up to its image size.
    let image = unsafe {
        let size = crate::pe::image_size(base as *mut u8)?;
        std::slice::from_raw_parts(base as *const u8, size)
    };
    // The string itself: `message` right after a NUL, so "XScreenFade" can't
    // match.
    let at = image
        .windows(message.len() + 1)
        .position(|w| w[0] == 0 && &w[1..] == message)?
        + 1;
    let string = (base + at) as u32;
    let s = string.to_le_bytes();
    let pattern = format!(
        "68 ?? ?? ?? ?? 68 {:02X} {:02X} {:02X} {:02X} E8",
        s[0], s[1], s[2], s[3]
    );
    // Safety: as above.
    let push = unsafe { crate::scan::find_unique(base, &pattern) }.ok()?;
    let handler = unsafe { std::ptr::read_unaligned((push + 1) as *const u32) } as usize;
    (base..base + image.len())
        .contains(&handler)
        .then_some(handler)
}

fn handler(slot: &AtomicUsize, message: &[u8]) -> Option<UserMsgHookFn> {
    let found = match slot.load(Ordering::Acquire) {
        0 => {
            let found = engine_handler(message).unwrap_or(1);
            slot.store(found, Ordering::Release);
            if found == 1 {
                let name = String::from_utf8_lossy(&message[..message.len() - 1]);
                unsafe {
                    crate::debug::report(&format!(
                        "screen_effects: hw.dll's {name} handler wasn't found, so it can't be filtered"
                    ))
                };
            }
            found
        }
        found => found,
    };
    // Safety: the engine's own pfnUserMsgHook for this message.
    (found != 1).then(|| unsafe { std::mem::transmute::<usize, UserMsgHookFn>(found) })
}

unsafe extern "C" fn hooked_fade(name: *const c_char, size: i32, buf: *mut c_void) -> i32 {
    if FLASH.on() && size >= 10 && !buf.is_null() {
        // Safety: the engine hands over `size` bytes of payload.
        let payload = unsafe { std::slice::from_raw_parts(buf as *const u8, size as usize) };
        if is_head_hit_flash(payload) {
            // 1 is what the dispatcher treats as handled.
            return 1;
        }
    }
    match handler(&FADE_HANDLER, b"ScreenFade\0") {
        Some(original) => unsafe { original(name, size, buf) },
        None => 1,
    }
}

unsafe extern "C" fn hooked_shake(name: *const c_char, size: i32, buf: *mut c_void) -> i32 {
    if SHAKE.on() {
        if size >= 4 && !buf.is_null() {
            // Safety: the engine hands over `size` bytes of payload.
            let head = unsafe { std::ptr::read_unaligned(buf as *const [u8; 4]) };
            PENDING_AT.store(CALCS.load(Ordering::Relaxed), Ordering::Relaxed);
            PENDING.store(u32::from_le_bytes(head), Ordering::Relaxed);
            if crate::pov_live_bob::logging() {
                let (amplitude, duration) = decode(u32::from_le_bytes(head));
                crate::pov_live_bob::log(&format!(
                    "{}: shake message, amplitude {amplitude:.1} for {duration:.2} s",
                    crate::pov_live_bob::LOG_NAME
                ));
            }
        }
        return 1;
    }
    match handler(&SHAKE_HANDLER, b"ScreenShake\0") {
        Some(original) => unsafe { original(name, size, buf) },
        None => 1,
    }
}

/// Every frame: hooks both messages once either setting has been on.
pub fn poll() {
    if !WANTED.load(Ordering::Relaxed) {
        if !FLASH.on() && !SHAKE.on() {
            return;
        }
        WANTED.store(true, Ordering::Relaxed);
    }
    let Some(engfuncs) = engine::engfuncs() else {
        return;
    };
    // Found before hooking, while the engine's own record is still the one
    // the registration site names.
    if handler(&FADE_HANDLER, b"ScreenFade\0").is_none()
        || handler(&SHAKE_HANDLER, b"ScreenShake\0").is_none()
    {
        return;
    }
    for (message, ours) in [
        ("ScreenFade", hooked_fade as UserMsgHookFn),
        ("ScreenShake", hooked_shake as UserMsgHookFn),
    ] {
        if let Ok(name) = CString::new(message) {
            // Safety: the engine's own hook function; it returns early when
            // the first record for the name already has this handler.
            unsafe { (engfuncs.pfn_hook_user_msg)(name.as_ptr(), ours) };
        }
    }
}

#[cfg(test)]
#[path = "screen_effects_tests.rs"]
mod tests;
