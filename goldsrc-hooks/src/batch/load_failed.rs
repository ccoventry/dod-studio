//! Why a batch gives up on a demo that does not load, and whether its load
//! has to be stopped first.

use crate::fast_load::Pace;
use crate::review_load::LoadNow;

/// Why a demo is skipped once its load is out of time, and what helps (#1993).
pub(super) const LOAD_TIMEOUT_SKIP: &str = "the demo did not load in three minutes, so its load was stopped (a demo on a cloud drive loads slowly in the game; copy it to a local disk)";
/// [`LOAD_TIMEOUT_SKIP`] while `ds_demo_fast_load` is 0, the likely cause.
/// The batch still stops and skips: unlike a review, nobody is watching,
/// and a longer wait would run into Studio's own watchdogs, which end the
/// whole batch (`FIRST_MARKER_DEADLINE` for the first demo, OBS mode's
/// stall check for any, in `native::capture_engine::watch`).
pub(super) const LOAD_TIMEOUT_SKIP_FAST_LOAD_OFF: &str = "the demo did not load in three minutes, so its load was stopped (ds_demo_fast_load is 0, which loads at the engine's own pace; set it to 1 to load fast)";
/// [`LOAD_TIMEOUT_SKIP`] when fast loading did not fit this game's build.
pub(super) const LOAD_TIMEOUT_SKIP_NOT_PATCHED: &str = "the demo did not load in three minutes, so its load was stopped (fast loading isn't available on this game build, so demos load at the engine's own pace)";

/// Why a demo is skipped whose load ended by itself: not a slow one, so no
/// time is waited out and no local copy helps.
const LOAD_STOPPED_SKIP: &str =
    "the demo stopped while it was loading (the game's console says why; its map may be missing)";

/// Why a demo whose load is at `now` is skipped, and whether its load is
/// stopped first; `None` while it still loads or once it is read.
pub(super) fn why_skipped(
    now: LoadNow,
    player_read: bool,
    pace: Pace,
) -> Option<(&'static str, bool)> {
    match now {
        LoadNow::Waiting | LoadNow::Read => None,
        LoadNow::Stopped => Some((LOAD_STOPPED_SKIP, false)),
        LoadNow::TimedOut => Some(timed_out(true, player_read, pace)),
        LoadNow::NeverStarted => Some(timed_out(false, player_read, pace)),
    }
}

/// A demo out of time to load: why it is skipped, and whether its load is
/// stopped first. One never seen loading has no load to stop: `viewdemo`
/// didn't open it, or the hook can't read the demo player (`player_read`).
/// A stopped load names the engine's own load pace as the cause when the
/// load ran at it (`pace`).
pub(super) fn timed_out(seen_loading: bool, player_read: bool, pace: Pace) -> (&'static str, bool) {
    if seen_loading {
        let why = match pace {
            Pace::Fast => LOAD_TIMEOUT_SKIP,
            Pace::SettingOff => LOAD_TIMEOUT_SKIP_FAST_LOAD_OFF,
            Pace::NotPatched => LOAD_TIMEOUT_SKIP_NOT_PATCHED,
        };
        (why, true)
    } else {
        (crate::review_load::never_started(player_read), false)
    }
}
