//! Whether something in the game is being captured, for whatever the hook
//! would put on the screen: a notice (`notice.rs`, #1602) or a centre print
//! (`demo_damage::tell`, `old_protocol`) must never be in a clip.
//!
//! ## What counts
//!
//! - **a capture batch**, the hook's own (`batch.rs`, Watch in Game
//!   included) or a patched demo chain's (`clip_log`), from its start to its
//!   end and not only while a clip records: in OBS mode Studio starts and
//!   stops the recorder, before a clip's first frame and after its last;
//! - **HLAE recording**, whoever started it: the batch, a key or a typed
//!   command (`hlae_recording`);
//! - **`host_framerate` set**, as it is for a recording at a fixed rate, by
//!   HLAE or by hand (a fast-forward sets it too).
//!
//! Then the screen stays clear a little longer ([`Capture::quiet`]). It is
//! never clear ([`unseen`]) while a capture could go unseen: HLAE's recording
//! commands aren't all wrapped, or `echo` isn't, whose markers are all that
//! tells of a patched chain OBS records.
//!
//! Every frame of a recording comes after its start command has run, and the
//! commands run before the frame is drawn, so [`clear`] is already false when
//! the first recorded frame's HUD is drawn.
//!
//! A recorder of the user's own, started by its own hotkey (OBS, the NVIDIA
//! app), can't be seen from the game.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// What is being captured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Capture {
    /// A capture batch, whose recorder may be OBS.
    Batch,
    /// HLAE records.
    Recording,
    /// `host_framerate` is set.
    FixedRate,
}

impl Capture {
    /// How long after it the screen stays clear.
    fn quiet(self) -> Duration {
        match self {
            // OBS stops once Studio has read the last clip's stop marker and
            // asked it to, over a socket: normally well under a second.
            Capture::Batch => Duration::from_secs(10),
            // HLAE stops within its own command. This is for a bind that
            // stops one take and starts the next.
            Capture::Recording | Capture::FixedRate => Duration::from_secs(1),
        }
    }

    /// Why nothing shows meanwhile, for `ds_debug_status`.
    fn why(self) -> &'static str {
        match self {
            Capture::Batch => "a capture batch runs",
            Capture::Recording => "HLAE records",
            Capture::FixedRate => "host_framerate is set",
        }
    }
}

/// When the quiet after the last capture ends, in ms since [`start`].
static QUIET_UNTIL_MS: AtomicU64 = AtomicU64::new(0);

fn start() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

fn now_ms() -> u64 {
    start().elapsed().as_millis() as u64
}

fn current() -> Option<Capture> {
    if crate::batch::running() || crate::clip_log::patched_batch_running() {
        return Some(Capture::Batch);
    }
    if crate::hlae_recording::on() {
        return Some(Capture::Recording);
    }
    framerate_set().then_some(Capture::FixedRate)
}

fn framerate_set() -> bool {
    crate::engine::engfuncs().is_some_and(|engfuncs| {
        // Safety: the engine's accessor, on its thread.
        let rate = unsafe { (engfuncs.pfn_get_cvar_float)(c"host_framerate".as_ptr()) };
        rate != 0.0
    })
}

/// Whether a capture went on in the last frame. Only the engine's thread
/// uses it.
static GOING_ON: AtomicBool = AtomicBool::new(false);

/// Notes a capture that is going on, and takes down a centre print that is
/// up as one begins. Every frame, on the engine's thread, before its HUD.
pub fn poll() {
    let capture = current();
    let went_on = GOING_ON.swap(capture.is_some(), Ordering::Relaxed);
    if begins(went_on, capture) {
        crate::demo_damage::tell::take_down();
    }
    if let Some(capture) = capture {
        let until = now_ms() + capture.quiet().as_millis() as u64;
        // A clip's recording ends inside its batch: the longer quiet holds.
        QUIET_UNTIL_MS.fetch_max(until, Ordering::Relaxed);
    }
}

/// Whether `capture` has just begun.
fn begins(went_on: bool, capture: Option<Capture>) -> bool {
    !went_on && capture.is_some()
}

/// Whether the hook may put something on the screen: nothing is being
/// captured, nor was a moment ago. On the engine's thread.
pub(crate) fn clear() -> bool {
    is_clear(
        current(),
        unseen(crate::hlae_recording::seen(), crate::events::markers_seen()).is_none(),
        now_ms(),
        QUIET_UNTIL_MS.load(Ordering::Relaxed),
    )
}

/// [`clear`] for a capture going on, whether every capture would be seen
/// (`all_seen`), and the quiet's end.
fn is_clear(capture: Option<Capture>, all_seen: bool, now_ms: u64, quiet_until_ms: u64) -> bool {
    capture.is_none() && all_seen && now_ms >= quiet_until_ms
}

/// Why nothing can be put on the screen in this game at all: a kind of
/// capture the hook would not see.
fn unseen(recordings: bool, markers: bool) -> Option<&'static str> {
    if !recordings {
        return Some("HLAE's recording commands weren't found, so a recording could go unseen");
    }
    (!markers).then_some("the game's echo isn't watched, so a capture batch could go unseen")
}

/// Why nothing can be put on the screen now, for `ds_debug_status`: `None`
/// when it can.
pub(crate) fn why_not() -> Option<&'static str> {
    unseen(crate::hlae_recording::seen(), crate::events::markers_seen())
        .or_else(|| current().map(Capture::why))
        .or_else(|| (!clear()).then_some("a capture has only just ended"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Capture; 3] = [Capture::Batch, Capture::Recording, Capture::FixedRate];

    #[test]
    fn the_screen_is_never_clear_while_something_is_captured() {
        for capture in ALL {
            for (seen, until) in [(true, 0), (true, 500), (false, 0)] {
                assert!(!is_clear(Some(capture), seen, 1000, until), "{capture:?}");
            }
        }
        assert!(is_clear(None, true, 1000, 0));
    }

    /// A recording that can't be seen is one that a notice could end up in.
    #[test]
    fn the_screen_is_never_clear_when_a_recording_could_go_unseen() {
        assert!(!is_clear(None, false, 1000, 0));
        assert!(unseen(false, true).unwrap().contains("HLAE"));
        // OBS records a patched chain with nothing but its markers to tell.
        assert!(unseen(true, false).unwrap().contains("echo"));
        assert_eq!(unseen(true, true), None);
        let own = include_str!("capturing.rs")
            .split("mod tests")
            .next()
            .unwrap();
        let asks = "unseen(crate::hlae_recording::seen(), crate::events::markers_seen())";
        assert_eq!(own.matches(asks).count(), 2, "clear and why_not");
    }

    /// Whatever kind it is, OBS's too, which no command of HLAE's starts.
    #[test]
    fn a_centre_print_comes_down_as_a_capture_begins() {
        for capture in ALL {
            assert!(begins(false, Some(capture)));
            assert!(!begins(true, Some(capture)), "once");
        }
        assert!(!begins(false, None) && !begins(true, None));
        let own = include_str!("capturing.rs")
            .split("mod tests")
            .next()
            .unwrap();
        let (_, poll) = own.split_once("pub fn poll() {").unwrap();
        assert!(poll.contains("crate::demo_damage::tell::take_down();"));
    }

    /// OBS may still record for a moment after a batch's last clip.
    #[test]
    fn the_screen_stays_clear_for_a_while_after_a_capture() {
        let ended = 5000;
        for capture in ALL {
            let until = ended + capture.quiet().as_millis() as u64;
            assert!(!is_clear(None, true, ended, until));
            assert!(!is_clear(None, true, until - 1, until));
            assert!(is_clear(None, true, until, until));
        }
        assert!(Capture::Batch.quiet() > Capture::Recording.quiet());
    }

    /// Each way a clip is recorded is asked about, and polled every frame.
    #[test]
    fn every_kind_of_capture_is_asked_about() {
        let source = include_str!("capturing.rs");
        let own = source.split("mod tests").next().unwrap();
        for ask in [
            "crate::batch::running()",
            "crate::clip_log::patched_batch_running()",
            "crate::hlae_recording::on()",
            "framerate_set()",
        ] {
            assert!(own.contains(ask), "{ask}");
        }
        let poll = include_str!("commands/poll.rs");
        let recording = poll.find("crate::hlae_recording::poll();").unwrap();
        assert!(recording < poll.find("crate::capturing::poll();").unwrap());
    }
}
