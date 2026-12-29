//! A demo whose recorded frames aren't read yet (#1772). With
//! `ds_view_hide_screen_shake` on, the camera inside a shake comes from the
//! demo's recorded frames, read on a thread of their own once the demo loads
//! (`crate::lookahead`); until then it is worked out on the rendered frames,
//! which can differ by a few units. A clip right after the load could be
//! drawn one way in one capture and the other way in the next, so passes
//! laid over each other didn't line up there. The batch waits for the read
//! before it runs any timed line.

use std::time::{Duration, Instant};

use super::trace;

/// The longest a batch waits for the read: it takes about a second, and a
/// demo on a slow drive plays on without it rather than hold the batch.
const READ_WAIT_MAX: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wait {
    /// Still being read.
    Reading,
    /// Read, or it can't be, or nothing needs it.
    Over,
    /// Not read in [`READ_WAIT_MAX`]: play on.
    TimedOut,
}

fn decide(needed: bool, reading: bool, waited: Duration) -> Wait {
    if !needed || !reading {
        Wait::Over
    } else if waited >= READ_WAIT_MAX {
        Wait::TimedOut
    } else {
        Wait::Reading
    }
}

/// Whether demo number `at`, loaded and its init commands sent at `since`,
/// still waits for its recorded frames. Asked from the frame after, so a
/// setting an init command turned on counts; starts the read if nothing has.
/// Only a POV demo has the frames.
pub(super) fn waiting(at: usize, since: Instant) -> bool {
    let needed = crate::screen_effects::shake_on() && !spectate_only();
    let waited = since.elapsed();
    let wait = decide(needed, needed && crate::lookahead::reading(), waited);
    match wait {
        Wait::Reading => return true,
        Wait::Over if needed => trace(&format!(
            "demo {}: waited {:.2} s for its recorded frames ({})",
            at + 1,
            waited.as_secs_f64(),
            crate::screen_effects::SHAKE_NAME
        )),
        Wait::Over => {}
        Wait::TimedOut => trace(&format!(
            "demo {}: its recorded frames aren't read after {} s; playing on without them",
            at + 1,
            READ_WAIT_MAX.as_secs()
        )),
    }
    false
}

/// Whether an HLTV demo plays: a spectator's view with no player of its own.
fn spectate_only() -> bool {
    // Safety: the engine's own function, callable from its thread at any time.
    crate::engine::engfuncs().is_some_and(|engfuncs| unsafe { (engfuncs.is_spectate_only)() } != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_batch_waits_for_the_read_and_not_for_ever() {
        let soon = Duration::from_millis(300);
        assert_eq!(decide(true, true, soon), Wait::Reading);
        // Read, or the read failed: either way there is an answer.
        assert_eq!(decide(true, false, soon), Wait::Over);
        assert_eq!(decide(true, true, READ_WAIT_MAX), Wait::TimedOut);
    }

    #[test]
    fn a_batch_without_the_setting_never_waits() {
        assert_eq!(decide(false, true, Duration::ZERO), Wait::Over);
    }
}
