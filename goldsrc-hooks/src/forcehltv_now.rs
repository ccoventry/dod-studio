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
//! by another name. So the switch here reloads, with the engine's own
//! `viewdemo`, and seeks back with `ds_demo_seek_to` (a seek typed with its
//! `viewdemo` waits for the demo to load, #928). The demo is paused through
//! the load, so it holds its first frame rather than playing from its start
//! (with sound) for the 10-25 s the load takes, and plays on once back, or
//! stays paused if it was ([`switch_line`]).
//!
//! ## When it acts
//!
//! The DLL wraps `dem_forcehltv` through the engine's command list
//! ([`crate::cmd_list`]) once `DemoPlayer.dll` has registered it ([`poll`]
//! looks about once a second, and every `viewdemo` looks again). After the
//! engine's handler has stored the value, it switches only when a
//! `viewdemo` demo is playing and the value differs from the one that demo
//! was loaded with ([`forces_hltv`], read straight after each `viewdemo`).
//! Not while a review or a capture batch runs (their
//! demo must not move under them; the value waits for their next
//! `viewdemo`, as stock), and not for an HLTV demo loaded with `0`, which
//! plays as HLTV already.
//!
//! The reload goes out on the next frame, not from the handler: on a line
//! like `dem_forcehltv 1; viewdemo other`, the `viewdemo` runs first and
//! [`demo_loaded`] drops the switch, rather than the old demo being loaded
//! over the new one.
//!
//! On by default: typed during a demo, `dem_forcehltv` otherwise looks as if
//! it did nothing. `ds_demo_forcehltv_now 0` gives back the stock wait.

// Only the 32-bit build wraps anything; a host build compiles the decisions
// for the tests.
#![cfg_attr(not(target_arch = "x86"), allow(dead_code))]

use std::sync::atomic::{AtomicU8, AtomicU32, AtomicUsize, Ordering};

use lock_recover::lock_or_recover;

use crate::cmd_list::{self, call_real, wrap};
use crate::commands::console_print;
use crate::names::console_name;
use crate::setting::Setting;

pub const NAME: &str = console_name!("demo_forcehltv_now");

/// On by default; see the module doc.
pub static SETTING: Setting = Setting::new(NAME, true);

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

/// A switch noticed in the handler, waiting for the next frame.
static WAITING: std::sync::Mutex<Option<Switch>> = std::sync::Mutex::new(None);

/// One switch: load the demo again with `to`, and go back to `at`.
#[derive(Debug, Clone, PartialEq)]
struct Switch {
    to: bool,
    /// The world clock to go back to.
    at: f64,
    /// The recording player's entity, for the in-eye camera going to HLTV.
    recorder: Option<i32>,
    /// Paused when typed: paused again once back.
    paused: bool,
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
    now: f64,
    paused: bool,
    /// The local player's entity: the recorder in a POV demo.
    local: Option<i32>,
    /// A seek still waiting for the demo to load (an earlier switch's).
    waiting_target: Option<f64>,
}

#[derive(Debug, PartialEq)]
enum Decision {
    Nothing,
    Say(String),
    Switch(Switch),
}

fn decide(s: &Seen) -> Decision {
    let Some(wanted) = s.wanted else {
        return Decision::Nothing;
    };
    if !s.setting_on || !s.active || s.loaded_with == Some(wanted) {
        return Decision::Nothing;
    }
    let value = u8::from(wanted);
    if s.review || s.batch {
        let what = if s.review {
            "a review is running"
        } else {
            "a capture batch is running"
        };
        return Decision::Say(format!(
            "dem_forcehltv {value} applies to the next viewdemo ({what})"
        ));
    }
    if s.loaded_with == Some(false) && s.spectate_only {
        return Decision::Say(format!(
            "dem_forcehltv {value}: this is an HLTV demo, which plays as HLTV either way"
        ));
    }
    Decision::Switch(Switch {
        to: wanted,
        at: s.waiting_target.unwrap_or(s.now),
        // Only a POV demo playing as POV has its recorder as the local player.
        recorder: if wanted && !s.spectate_only {
            s.local.filter(|i| *i > 0)
        } else {
            None
        },
        paused: s.paused,
    })
}

/// The console text that makes the switch: the `viewdemo` line, a pause, so
/// the demo holds its first frame while it loads instead of playing from
/// its start, then a seek back that waits for the load, with the camera and
/// the pause or play after it. The player plays on by itself once the load
/// ends (seen on PRE), so a demo paused when the user typed is paused again.
fn switch_line(viewdemo: &str, switch: &Switch) -> String {
    let mut then = Vec::new();
    if let Some(recorder) = switch.recorder {
        then.push("spec_mode 4".to_string());
        then.push(format!(
            "{} {recorder}",
            crate::spectator_follow::TARGET_NAME
        ));
    }
    then.push(format!("dem_pause {}", u8::from(switch.paused)));
    format!(
        "{}dem_pause 1\n{} {:.3} \"{}\"\n",
        viewdemo,
        crate::demo_seek::SEEK_TO_NAME,
        switch.at.max(0.0),
        then.join("; ")
    )
}

/// What the console says as the switch starts.
fn switch_note(switch: &Switch) -> String {
    let how = if switch.to { "as HLTV" } else { "as POV" };
    let camera = match switch.recorder {
        Some(n) => format!(", in-eye on the recording player ({n})"),
        None => String::new(),
    };
    format!(
        "dem_forcehltv {}: loading the demo again {how} and going back to {}{camera} ({NAME} 0 waits for the next viewdemo instead)",
        u8::from(switch.to),
        crate::demo_seek::clock_text(switch.at)
    )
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

/// Called by the `viewdemo` wrapper once the engine's handler has run:
/// notes what this demo was loaded with and drops a switch of the last one.
pub fn demo_loaded() {
    try_wrap();
    lock_or_recover(&WAITING).take();
    LOADED_WITH.store(forces_hltv().map_or(UNKNOWN, u8::from), Ordering::Relaxed);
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
    let seen = see();
    match decide(&seen) {
        Decision::Nothing => {}
        Decision::Say(line) => {
            console_print(&format!("{line}\n"));
            unsafe { crate::debug::report(&format!("forcehltv_now: {line}")) };
        }
        Decision::Switch(switch) => *lock_or_recover(&WAITING) = Some(switch),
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
        loaded_with: match LOADED_WITH.load(Ordering::Relaxed) {
            UNKNOWN => None,
            v => Some(v != 0),
        },
        wanted: forces_hltv(),
        spectate_only: engfuncs.is_some_and(|e| unsafe { (e.is_spectate_only)() } != 0),
        now: clock.map_or(0.0, |c| c.now),
        paused: clock.is_some_and(|c| c.paused),
        local: local_player(),
        waiting_target: crate::demo_seek::waiting_seek_target(),
    }
}

/// The local player's entity index, or `None` with no level up.
fn local_player() -> Option<i32> {
    let engfuncs = crate::engine::engfuncs()?;
    // Safety: the engine's own accessor, on the engine thread; the result is
    // the local player's `cl_entity_t`, or null with no level loaded.
    let local = unsafe { (engfuncs.get_local_player)() } as *const crate::engine::ClEntityS;
    (!local.is_null()).then(|| unsafe { (*local).index })
}

/// Each frame: wraps the command once it exists, and makes a switch the
/// handler noticed last frame.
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
    let Some(switch) = WAITING.try_lock().ok().and_then(|mut w| w.take()) else {
        return;
    };
    let line = match crate::demo_reload::viewdemo_again() {
        Some(viewdemo) => switch_line(&viewdemo, &switch),
        None => {
            let why = format!(
                "dem_forcehltv {} applies to the next viewdemo (the demo playing was not started with a viewdemo DoD Studio can repeat)",
                u8::from(switch.to)
            );
            console_print(&format!("{why}\n"));
            unsafe { crate::debug::report(&format!("forcehltv_now: {why}")) };
            return;
        }
    };
    let note = switch_note(&switch);
    console_print(&format!("{note}\n"));
    unsafe { crate::debug::report(&format!("forcehltv_now: {note}; {}", line.trim_end())) };
    let sent = std::ffi::CString::new(line).is_ok_and(|l| crate::engine::client_cmd(&l));
    if !sent {
        console_print("dem_forcehltv: the engine's function table is not available\n");
    }
}

#[cfg(test)]
#[path = "forcehltv_now_tests.rs"]
mod tests;
