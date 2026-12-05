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
//! moves by 0.9 of the camera's correction. It leaves the view alone while
//! the recorder (or the live view) is dead or spectating (the death view
//! freezes, it doesn't shake), when the live eye offset is more than bob and
//! stair smoothing, and on any frame where the correction would be bigger
//! than the shake itself could be.
//!
//! Measured in game on both builds (solifotw-greetz1, five blasts): the drawn
//! eye moved a p95 6 units per frame with the setting at 0 (and at 1 before
//! this), and 0.9 with it on; the roll p95 1.1 degrees against 0.

use std::ffi::{CString, c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::engine::{self, UserMsgHookFn};
use crate::names::console_name;
use crate::pov_live_bob::{NUDGE, View};
use crate::setting::Cvar;
use crate::stair_smoothing::{self, RecordedFrames, Sample, Stair};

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

/// How far the live eye offset may sit from the eye and still be bob and
/// stair smoothing: sideways bob stays within 7 units, the stair smoothing
/// within 18 down.
const LIVE_SIDEWAYS: f32 = 8.0;
const LIVE_DOWN: f32 = 20.0;

/// How fast [`learn`] forgets, per frame.
const BOB_MEMORY: f32 = 0.99;

/// The recorded and live sideways bob, summed over the frames outside a
/// shake, to scale the live bob into the recorder's: a recorder who played
/// with `cl_bob 0` gets none, one with the viewer's `cl_bob` gets the live
/// bob as it is. (sum of recorded x live, sum of live squared), as f32 bits.
static BOB_SUMS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

fn learn(sums: [f32; 2], live: &View, recorded: &View) -> [f32; 2] {
    if !alive(live) || !alive(recorded) {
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

/// The recorder's stair smoothing worked out on the rendered frames
/// (`stair_smoothing::carry`), for when the demo's recorded frames are not to
/// hand: `oldz` and its time, as f32 bits.
static STAIR: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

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
}

/// The recorded view without the shake: (vieworg, gun shift, roll), or
/// `None` to leave the frame as recorded.
fn correction(live: &View, recorded: &View, rebuild: Rebuild) -> Option<([f32; 3], [f32; 3], f32)> {
    let Rebuild {
        amplitude,
        bob_scale,
        stair,
    } = rebuild;
    if !alive(recorded) || !alive(live) {
        return None;
    }
    let mut offset = eye_offset(live);
    if offset[0].hypot(offset[1]) > LIVE_SIDEWAYS || offset[2].abs() > LIVE_DOWN {
        // Not an eye the shake shook: the live view is somewhere else.
        return None;
    }
    let side = dot(offset, live.right) * (bob_scale - 1.0);
    for (o, r) in offset.iter_mut().zip(live.right) {
        *o += r * side;
    }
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
    let roll = recorded.cl_viewangles[2] + wrap(live.viewangles[2] - live.cl_viewangles[2]);
    if !roll.is_finite() {
        return None;
    }
    Some((vieworg, fix.map(|v| v * GUN_SHARE), roll))
}

/// What the stair smoothing reads off a recorded view; `own_eye` says it is
/// the recorder's own living eye (not dead, spectating or watching a
/// teammate).
fn stair_sample(recorded: &View, own_eye: bool) -> Sample {
    Sample {
        time: recorded.time,
        body: recorded.simorg,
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
    /// First person on a teammate (`g_iUser1`): the eye is not the
    /// recorder's.
    spectating: bool,
    /// The clock carries on from the last frame (no seek, restart or other
    /// demo between).
    same_demo: bool,
    /// A shake is being taken out of this frame.
    shaking: bool,
}

/// The stair part of [`unshake`]: the rendered frames' state carried on by
/// one frame, and, on a frame whose shake is taken out, the smoothing to
/// draw and where it came from. The recorded frames are looked up by the
/// recorded view's own time and body, which are what the demo player handed
/// over.
fn stair_at(state: Stair, frame: StairFrame) -> (Stair, Option<(f32, StairSource)>) {
    let own_eye = alive(frame.view) && !frame.spectating;
    let sample = stair_sample(frame.view, own_eye);
    let (state, rendered) = stair_smoothing::carry(state, &sample, frame.same_demo, frame.shaking);
    if frame.spectating || !frame.shaking {
        return (state, None);
    }
    let recorded = frame
        .frames
        .and_then(|f| f.at(frame.view.time, frame.view.simorg));
    (state, Some(pick_stair(recorded, rendered)))
}

/// [`stair_at`] on the state kept in [`STAIR`].
fn carry_recorders_stair(frame: StairFrame) -> Option<(f32, StairSource)> {
    let [oldz, time] = STAIR
        .each_ref()
        .map(|s| f32::from_bits(s.load(Ordering::Relaxed)));
    let (state, stair) = stair_at(Stair { oldz, time }, frame);
    for (slot, value) in STAIR.iter().zip([state.oldz, state.time]) {
        slot.store(value.to_bits(), Ordering::Relaxed);
    }
    stair
}

/// Where a frame's stair smoothing came from, for the log line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StairSource {
    /// The demo's recorded frames (`stair_smoothing::RecordedFrames`).
    Recorded,
    /// Worked out on the rendered frames ([`carry_recorders_stair`]).
    Rendered,
}

/// The recorder's stair smoothing at this rendered frame: from the demo's
/// recorded frames when they have it, else as worked out on the rendered
/// frames.
fn pick_stair(recorded: Option<f32>, rendered: f32) -> (f32, StairSource) {
    match recorded {
        Some(stair) => (stair, StairSource::Recorded),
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
    // Spectating a teammate in first person (`g_iUser1`): the recorded eye is
    // theirs while `simorg` is still the recorder's body, so neither the bob
    // nor a shake can be measured from it (as `pov_live_bob::decide`).
    let spectating = crate::spectator_target::mode().is_some_and(|mode| mode != 0);
    // Asked every frame, so the demo is read before its first shake.
    let timeline = crate::lookahead::recorded(f64::from(now));
    let stair = carry_recorders_stair(StairFrame {
        view,
        frames: timeline.as_deref().map(|t| &t.recorder),
        spectating,
        same_demo,
        shaking,
    });
    if spectating {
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
    };
    take_out(live, view, gun, rebuild, source);
}

/// The shake window as of `now`, with the shake the engine dropped since the
/// last frame added, stored for the next; and whether the clock carries on
/// from the last frame (else the window starts over).
fn shake_window(now: f32) -> ([f32; 3], bool) {
    let pending = PENDING.swap(0, Ordering::Relaxed);
    let pending = if fresh(
        CALCS.load(Ordering::Relaxed),
        PENDING_AT.load(Ordering::Relaxed),
    ) {
        pending
    } else {
        0
    };
    let last = f32::from_bits(LAST_NOW.swap(now.to_bits(), Ordering::Relaxed));
    let same_demo = continues(last, now);
    let window = if same_demo {
        WINDOW
            .each_ref()
            .map(|w| f32::from_bits(w.load(Ordering::Relaxed)))
    } else {
        [0.0; 3]
    };
    let window = advance(window, now, (pending != 0).then(|| decode(pending)));
    for (slot, value) in WINDOW.iter().zip(window) {
        slot.store(value.to_bits(), Ordering::Relaxed);
    }
    (window, same_demo)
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
    let stair = rebuild.stair;
    let fixed = correction(live, view, rebuild);
    if crate::pov_live_bob::logging() {
        log_frame(
            live,
            view,
            (stair, source),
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

/// `ds_debug_log_view_bob`'s line for a frame inside a shake: the eye's
/// height over `simorg + viewheight` as recorded (shaken), as the live view
/// has it (a frame off the recorded body, #1745), the recorder's stair
/// smoothing and where it came from (`recorded` frames or `rendered` ones),
/// and the rebuilt height (`none` when the frame was left alone).
fn log_frame(
    live: &View,
    recorded: &View,
    (stair, source): (f32, StairSource),
    fixed: Option<[f32; 3]>,
) {
    let height = |org: f32| org - recorded.simorg[2] - recorded.viewheight[2] - NUDGE;
    let drawn = fixed.map_or("none".to_string(), |v| format!("{:+.2}", height(v[2])));
    let source = match source {
        StairSource::Recorded => "recorded",
        StairSource::Rendered => "rendered",
    };
    crate::pov_live_bob::log(&format!(
        "{}: shake t {:.3} body {:.2} viewheight {:.2} onground {} health {} eye recorded {:+.2} live {:+.2} stair {stair:+.2} ({source}) drawn {drawn}",
        crate::pov_live_bob::LOG_NAME,
        recorded.time,
        recorded.simorg[2],
        recorded.viewheight[2],
        recorded.onground,
        recorded.health,
        height(recorded.vieworg[2]),
        eye_offset(live)[2] - NUDGE,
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
mod tests {
    use super::*;
    use crate::pov_live_bob::NUDGE;

    fn fade(duration: u16, hold: u16, flags: i16, rgba: [u8; 4]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&duration.to_le_bytes());
        v.extend_from_slice(&hold.to_le_bytes());
        v.extend_from_slice(&flags.to_le_bytes());
        v.extend_from_slice(&rgba);
        v
    }

    #[test]
    fn the_red_flash_is_recognised() {
        assert!(is_head_hit_flash(&fade(12288, 8192, 0, [128, 0, 0, 200])));
    }

    #[test]
    fn the_black_fades_pass() {
        // The respawn clear and the end-of-map fade.
        assert!(!is_head_hit_flash(&fade(4, 0, 0, [0, 0, 0, 0])));
        assert!(!is_head_hit_flash(&fade(4096, 61440, 5, [0, 0, 0, 0])));
        // Red but with flags set: not the server's flash.
        assert!(!is_head_hit_flash(&fade(12288, 8192, 1, [128, 0, 0, 200])));
        assert!(!is_head_hit_flash(&[128, 0, 0]));
    }

    fn view(vieworg: [f32; 3], simorg: [f32; 3], roll: f32) -> View {
        View {
            vieworg,
            viewangles: [10.0, 90.0, roll],
            forward: [0.0, 1.0, 0.0],
            right: [1.0, 0.0, 0.0],
            up: [0.0, 0.0, 1.0],
            frametime: 0.01,
            time: 5.0,
            intermission: 0,
            paused: 0,
            spectator: 0,
            onground: 1,
            waterlevel: 0,
            simvel: [0.0; 3],
            simorg,
            viewheight: [0.0, 0.0, 22.0],
            idealpitch: 0.0,
            cl_viewangles: [10.0, 90.0, 0.0],
            health: 100,
            crosshairangle: [0.0; 3],
            viewsize: 120.0,
            punchangle: [0.0; 3],
            maxclients: 32,
            viewentity: 3,
            playernum: 2,
        }
    }

    /// A 16-unit shake's rebuild with this bob scale and stair smoothing.
    fn rebuild(bob_scale: f32, stair: f32) -> Rebuild {
        Rebuild {
            amplitude: 16.0,
            bob_scale,
            stair,
        }
    }

    #[test]
    fn the_stair_sample_is_the_recorded_body_and_eye() {
        let recorded = view(
            [1.0, 2.0, 300.0 - 7.0 + 22.0 + NUDGE],
            [1.0, 2.0, 300.0],
            0.0,
        );
        let sample = stair_sample(&recorded, true);
        assert_eq!(sample.body, [1.0, 2.0, 300.0]);
        assert!((sample.eye_below + 7.0).abs() < 1e-4, "{sample:?}");
        assert!(sample.onground && sample.own_eye && !sample.smoothing);
        assert_eq!(sample.time, recorded.time);
        assert!(!stair_sample(&recorded, false).own_eye);
    }

    #[test]
    fn the_rendered_frames_state_is_kept_between_frames() {
        // Outside a shake on a recorded step 14 under the body, then inside
        // one a frame later: carried on from the stored state, not from 0.
        let mut step = view(
            [0.0, 0.0, 16.0 + 22.0 - 14.0 + NUDGE],
            [0.0, 0.0, 16.0],
            0.0,
        );
        step.time = 40.0;
        assert_eq!(carry_recorders_stair(frame(&step, false, false)), None);
        let mut next = view([0.0, 0.0, 16.0 + 22.0 + NUDGE], [0.0, 0.0, 16.0], 0.0);
        next.time = 40.02;
        let (below, source) = carry_recorders_stair(frame(&next, true, true)).unwrap();
        assert!((below - (-14.0 + 0.02 * 150.0)).abs() < 1e-3, "{below}");
        assert_eq!(source, StairSource::Rendered);
    }

    /// A frame of the recorder's own view with no recorded frames to hand.
    fn frame(view: &View, same_demo: bool, shaking: bool) -> StairFrame<'_> {
        StairFrame {
            view,
            frames: None,
            spectating: false,
            same_demo,
            shaking,
        }
    }

    /// A recorded 16-unit step at client time 5.01 (the `view` fixture's
    /// clock is 5.0), level before and after, as read out of a demo.
    fn recorded_step() -> RecordedFrames {
        let mut frames = RecordedFrames::default();
        for (time, z) in [(4.99, 0.0), (5.0, 0.0), (5.01, 16.0), (5.02, 16.0)] {
            frames.push(&Sample {
                time,
                body: [0.0, 0.0, z],
                eye_below: 0.0,
                onground: true,
                own_eye: true,
                smoothing: false,
            });
        }
        frames.finish();
        frames
    }

    /// A state 10 under a body at 0, last worked out at 4.99.
    const LOW: Stair = Stair {
        oldz: -10.0,
        time: 4.99,
    };

    #[test]
    fn the_recorded_frames_are_asked_with_the_recorded_time_and_body() {
        let frames = recorded_step();
        let mut on_step = view([0.0, 0.0, 16.0 + 22.0 + NUDGE], [0.0, 0.0, 16.0], 0.0);
        on_step.time = 5.01;
        let asked = StairFrame {
            frames: Some(&frames),
            ..frame(&on_step, true, true)
        };
        let (_, stair) = stair_at(LOW, asked);
        let (stair, source) = stair.unwrap();
        assert_eq!(source, StairSource::Recorded);
        assert!((stair - (-16.0 + 0.01 * 150.0)).abs() < 1e-3, "{stair}");
        // Another time or another body is not that frame: worked out here.
        let mut later = on_step;
        later.time = 5.015;
        let (_, stair) = stair_at(
            LOW,
            StairFrame {
                view: &later,
                ..asked
            },
        );
        assert_eq!(stair.unwrap().1, StairSource::Rendered);
        let mut elsewhere = on_step;
        elsewhere.simorg = [40.0, 0.0, 16.0];
        let (_, stair) = stair_at(
            LOW,
            StairFrame {
                view: &elsewhere,
                ..asked
            },
        );
        assert_eq!(stair.unwrap().1, StairSource::Rendered);
    }

    #[test]
    fn a_dead_or_spectated_view_leaves_the_state_alone() {
        let mut dead = view([0.0, 0.0, 22.0], [0.0, 0.0, 30.0], 0.0);
        dead.health = 0;
        let (state, stair) = stair_at(LOW, frame(&dead, true, true));
        assert_eq!(state, LOW);
        assert_eq!(stair, Some((0.0, StairSource::Rendered)));
        // A teammate's eye: nothing drawn either.
        let watched = view([0.0, 0.0, 52.0 + NUDGE], [0.0, 0.0, 30.0], 0.0);
        let spectated = StairFrame {
            spectating: true,
            ..frame(&watched, true, true)
        };
        assert_eq!(stair_at(LOW, spectated), (LOW, None));
        // The recorder's own living eye on the same frame does step it.
        let (state, _) = stair_at(LOW, frame(&watched, true, true));
        assert_ne!(state, LOW);
    }

    #[test]
    fn outside_a_shake_or_after_a_seek_the_state_is_read_off_the_view() {
        // The recorded eye 6 under where it stands at 30.
        let eye = view([0.0, 0.0, 30.0 + 22.0 - 6.0 + NUDGE], [0.0, 0.0, 30.0], 0.0);
        let (state, stair) = stair_at(LOW, frame(&eye, true, false));
        assert_eq!(stair, None, "nothing to take out");
        assert!((state.oldz - 24.0).abs() < 1e-4, "{state:?}");
        // A seek inside a shake: read again, nothing carried from before.
        let (state, stair) = stair_at(LOW, frame(&eye, false, true));
        assert!((state.oldz - 24.0).abs() < 1e-4, "{state:?}");
        assert_eq!(stair, Some((0.0, StairSource::Rendered)));
    }

    #[test]
    fn in_water_the_live_height_stays() {
        // The live eye 3 above where it stands: a water offset.
        let live = view([0.0, 0.0, 22.0 + 3.0 + NUDGE], [0.0; 3], 0.0);
        let mut recorded = view([2.0, -3.0, 22.0 + 4.0 + NUDGE], [0.0; 3], 0.0);
        recorded.waterlevel = 2;
        let (vieworg, _, _) = correction(&live, &recorded, rebuild(1.0, -5.0)).unwrap();
        assert!((vieworg[2] - (25.0 + NUDGE)).abs() < 1e-4, "{vieworg:?}");
        recorded.waterlevel = 1;
        let (vieworg, _, _) = correction(&live, &recorded, rebuild(1.0, -5.0)).unwrap();
        assert!((vieworg[2] - (17.0 + NUDGE)).abs() < 1e-4, "{vieworg:?}");
    }

    #[test]
    fn the_recorded_frames_win_over_the_rendered_ones() {
        assert_eq!(pick_stair(Some(-9.0), -2.0), (-9.0, StairSource::Recorded));
        assert_eq!(pick_stair(None, -2.0), (-2.0, StairSource::Rendered));
    }

    #[test]
    fn the_blast_shake_decodes() {
        // The DoD blast: amplitude 0xffff (just under 16), 1 s.
        let (amplitude, duration) = decode(u32::from_le_bytes([0xff, 0xff, 0x00, 0x10]));
        assert!((amplitude - 16.0).abs() < 0.01 && (duration - 1.0).abs() < 1e-6);
    }

    #[test]
    fn the_window_opens_stretches_and_shuts() {
        let shut = [0.0; 3];
        assert!(!in_window(shut, 0.05), "no shake yet");
        let open = advance(shut, 10.0, Some((16.0, 1.0)));
        assert_eq!(open, [10.0, 11.0, 16.0]);
        assert!(in_window(open, 10.0) && in_window(open, 11.05));
        // The client clock stepping back just after the shake came in.
        assert!(in_window(open, 9.9));
        assert!(!in_window(open, 11.2) && !in_window(open, 9.0));
        // A second blast half way through runs the window on.
        assert_eq!(advance(open, 10.5, Some((8.0, 1.0))), [10.0, 11.5, 16.0]);
        // One after the first ended starts a new window.
        assert_eq!(advance(open, 20.0, Some((8.0, 1.0))), [20.0, 21.0, 8.0]);
        assert_eq!(advance(open, 10.5, None), open);
        assert_eq!(advance(open, 10.5, Some((0.0, 1.0))), open);
    }

    #[test]
    fn the_shaken_view_goes_back_to_the_body_with_the_live_bob() {
        // Live: the eye plus a stair-smoothing dip of 3 and the nudge; the
        // recorder's own smoothing has the same dip.
        let live = view([100.0, 200.0, 319.0 + NUDGE], [100.0, 200.0, 300.0], 0.5);
        // Recorded: a few units of interpolation away, shaken by (5, -4, 6)
        // and 2 degrees of roll.
        let recorded = view([107.0, 196.0, 331.0], [102.0, 200.0, 303.0], 2.0);
        let (vieworg, gun, roll) = correction(&live, &recorded, rebuild(1.0, -3.0)).unwrap();
        let want = [102.0, 200.0, 322.0 + NUDGE];
        for i in 0..3 {
            assert!((vieworg[i] - want[i]).abs() < 1e-4, "{vieworg:?}");
            let fix = want[i] - recorded.vieworg[i];
            assert!((gun[i] - 0.9 * fix).abs() < 1e-4, "{gun:?}");
        }
        assert!((roll - 0.5).abs() < 1e-5, "{roll}");
    }

    #[test]
    fn a_dead_or_far_off_view_is_left_alone() {
        let live = view([0.0, 0.0, 22.0], [0.0; 3], 0.0);
        let mut dead = view([5.0, 0.0, 22.0], [0.0; 3], 0.0);
        dead.health = 0;
        assert!(correction(&live, &dead, rebuild(1.0, 0.0)).is_none());
        let mut spectating = view([5.0, 0.0, 22.0], [0.0; 3], 0.0);
        spectating.spectator = 1;
        assert!(correction(&live, &spectating, rebuild(1.0, 0.0)).is_none());
        // Further off than a 16-unit shake can reach: not the shake.
        let far = view([60.0, 0.0, 22.0], [0.0; 3], 0.0);
        assert!(correction(&live, &far, rebuild(1.0, 0.0)).is_none());
        let near = view([20.0, 0.0, 22.0], [0.0; 3], 0.0);
        assert!(correction(&live, &near, rebuild(1.0, 0.0)).is_some());
    }

    #[test]
    fn the_height_is_the_recorders_stair_smoothing_not_the_live_ones() {
        // A 16-unit step up the live body took a frame before the recorded
        // one (ktps9w9-m00cat-clinic-m2-harr-allies, 5:13:35): the live eye
        // trails its body by 16 while the recorded body hasn't stepped yet.
        let live = view(
            [0.0, 0.0, 16.0 + 22.0 - 16.0 + NUDGE],
            [0.0, 0.0, 16.0],
            0.0,
        );
        let recorded = view([2.0, -3.0, 22.0 + 4.0 + NUDGE], [0.0; 3], 0.0);
        let (vieworg, _, _) = correction(&live, &recorded, rebuild(1.0, 0.0)).unwrap();
        // As the recorder saw it, shake out: on the body, not 16 under it.
        assert!((vieworg[2] - (22.0 + NUDGE)).abs() < 1e-4, "{vieworg:?}");
        // The recorded body steps next frame; the recorder's eye trails it.
        let (vieworg, _, _) = correction(&live, &recorded, rebuild(1.0, -11.5)).unwrap();
        assert!(
            (vieworg[2] - (22.0 - 11.5 + NUDGE)).abs() < 1e-4,
            "{vieworg:?}"
        );
    }

    #[test]
    fn a_live_view_away_from_the_eye_is_not_used() {
        let recorded = view([5.0, 0.0, 22.0], [0.0; 3], 0.0);
        // The live view already in the death view, 30 units off the eye.
        let off = view([-12.0, -27.0, 18.0], [0.0; 3], 0.0);
        assert!(correction(&off, &recorded, rebuild(1.0, 0.0)).is_none());
        let mut dead = view([0.0, 0.0, 22.0], [0.0; 3], 0.0);
        dead.health = -36;
        assert!(correction(&dead, &recorded, rebuild(1.0, 0.0)).is_none());
        // A stair-smoothing dip is fine.
        let dip = view([0.0, 0.0, 6.0], [0.0; 3], 0.0);
        assert!(correction(&dip, &recorded, rebuild(1.0, 0.0)).is_some());
    }

    #[test]
    fn the_live_bob_is_scaled_to_the_recorders() {
        // Live bob 1 unit along `right` (+x).
        let live = view([1.0, 0.0, 22.0], [0.0; 3], 0.0);
        let recorded = view([4.0, 3.0, 25.0], [0.0; 3], 0.0);
        let (none, _, _) = correction(&live, &recorded, rebuild(0.0, 0.0)).unwrap();
        assert!(none[0].abs() < 1e-5, "{none:?}");
        let (half, _, _) = correction(&live, &recorded, rebuild(0.5, 0.0)).unwrap();
        assert!((half[0] - 0.5).abs() < 1e-5, "{half:?}");

        // A recorder with no bob, then one with half the viewer's.
        let flat = view([0.0, 0.0, 22.0], [0.0; 3], 0.0);
        let halfway = view([0.5, 0.0, 22.0], [0.0; 3], 0.0);
        let mut sums = [0.0; 2];
        for _ in 0..200 {
            sums = learn(sums, &live, &flat);
        }
        assert!(bob_scale(sums).abs() < 1e-3);
        for _ in 0..2000 {
            sums = learn(sums, &live, &halfway);
        }
        assert!((bob_scale(sums) - 0.5).abs() < 1e-2, "{}", bob_scale(sums));
        // No live bob to compare with: none.
        assert_eq!(bob_scale([0.0; 2]), 0.0);
        // A NaN view is skipped, not summed in for good.
        let mut broken = live;
        broken.vieworg[0] = f32::NAN;
        let kept = learn(sums, &broken, &halfway);
        assert_eq!(kept, sums);
        assert_eq!(learn(sums, &live, &broken), sums);
    }

    #[test]
    fn a_jump_in_the_clock_is_another_demo() {
        assert!(continues(10.0, 10.01));
        // Paused: the clock stands still.
        assert!(continues(10.0, 10.0));
        // A restart, a seek back, a demo whose clock starts later.
        assert!(!continues(10.0, 0.5));
        assert!(continues(10.0, 10.0 - 0.01), "settling back a little");
        assert!(continues(10.0, 10.0 - 0.14), "as measured in game");
        assert!(!continues(10.0, 9.0));
        assert!(!continues(10.0, 250.0));
        assert!(!continues(10.0, f32::NAN));
    }

    #[test]
    fn a_shake_left_over_from_an_hltv_demo_is_stale() {
        // Dropped this frame, taken by the override one view later.
        assert!(fresh(101, 100));
        // Across the counter's wrap.
        assert!(fresh(2, u32::MAX));
        // Dropped where no override ran, seconds of frames ago.
        assert!(!fresh(5000, 100));
    }

    #[test]
    fn roll_wraps() {
        assert!((wrap(350.0) + 10.0).abs() < 1e-4);
        assert!((wrap(-190.0) - 170.0).abs() < 1e-4);
        assert!((wrap(3.0) - 3.0).abs() < 1e-6);
    }
}
