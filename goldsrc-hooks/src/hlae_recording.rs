//! Whether HLAE is recording a movie: between its `mirv_recordmovie_start`
//! and `mirv_recordmovie_stop`, from a capture batch or typed.
//!
//! Both commands are wrapped through the engine's command list
//! ([`crate::cmd_list`]). `clip_log` knows about a batch's clips only, and
//! counts OBS mode's as recording too.
//!
//! A start HLAE itself refuses (a folder it can't make) still counts until
//! the next stop: the wrapper sees the command, not what became of it.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::cmd_list::{self, call_real, wrap};

static ON: AtomicBool = AtomicBool::new(false);

/// HLAE's own handlers, called by the wrappers.
static REAL_START: AtomicUsize = AtomicUsize::new(0);
static REAL_STOP: AtomicUsize = AtomicUsize::new(0);

/// Frames until the next look for the commands, and the looks left. HLAE
/// registers them some time after the client starts; without HLAE they never
/// come, so the looking ends after a few minutes.
static NEXT_LOOK: AtomicU32 = AtomicU32::new(0);
static LOOKS_LEFT: AtomicU32 = AtomicU32::new(LOOKS);
const LOOK_EVERY: u32 = 30;
const LOOKS: u32 = 600;

/// Whether HLAE is recording now.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Wraps the commands once they exist. Every frame, on the engine's thread.
pub fn poll() {
    if LOOKS_LEFT.load(Ordering::Relaxed) == 0 {
        return;
    }
    let wait = NEXT_LOOK.load(Ordering::Relaxed);
    if wait > 0 {
        NEXT_LOOK.store(wait - 1, Ordering::Relaxed);
        return;
    }
    NEXT_LOOK.store(LOOK_EVERY, Ordering::Relaxed);
    let line = if wrap_found() {
        LOOKS_LEFT.store(0, Ordering::Relaxed);
        "hlae_recording: wrapped mirv_recordmovie_start and mirv_recordmovie_stop"
    } else if LOOKS_LEFT.fetch_sub(1, Ordering::Relaxed) == 1 {
        "hlae_recording: no mirv_recordmovie commands (not started through HLAE?): no recording is seen"
    } else {
        return;
    };
    unsafe { crate::debug::report(line) };
}

fn wrap_found() -> bool {
    let (mut start, mut stop) = (false, false);
    cmd_list::for_each(|name, entry| {
        if name.eq_ignore_ascii_case(b"mirv_recordmovie_start") {
            start |= wrap(entry, &REAL_START, started);
        } else if name.eq_ignore_ascii_case(b"mirv_recordmovie_stop") {
            stop |= wrap(entry, &REAL_STOP, stopped);
        }
    });
    start && stop
}

unsafe extern "C" fn started() {
    // Before HLAE's own: the first recorded frame counts.
    if !ON.swap(true, Ordering::Relaxed) {
        crate::pov_map_keys::hlae_recording_started();
    }
    unsafe { call_real(&REAL_START) };
}

unsafe extern "C" fn stopped() {
    unsafe { call_real(&REAL_STOP) };
    ON.store(false, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_lasts_from_its_start_to_its_stop() {
        assert!(!on());
        unsafe { started() };
        assert!(on());
        // A second start, which HLAE refuses, changes nothing.
        unsafe { started() };
        assert!(on());
        unsafe { stopped() };
        assert!(!on());
        // A batch stops once more than it starts.
        unsafe { stopped() };
        assert!(!on());
    }
}
