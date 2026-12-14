//! How a review waits for the demo it loads: when the load counts as read,
//! stopped by itself, or out of time, and what the review says about a slow
//! one (#1994). `review.rs` acts on it; `batch.rs` stops its own slow loads
//! with the same [`STOP_LOAD_LINE`].

use std::time::Duration;

/// How long a demo may take to load before the review stops the load and
/// ends (#1994). Loads from a local disk take 6-27 s, so this only catches a
/// load that hangs or crawls (a demo on a cloud drive, #1993).
pub(crate) const LOAD_TIMEOUT: Duration = Duration::from_secs(180);
/// How long a load runs before the box and the Review tab say it is slow
/// (#1994), well before [`LOAD_TIMEOUT`] stops it.
pub(crate) const SLOW_LOAD: Duration = Duration::from_secs(60);
/// What the box shows under the header once a load passes [`SLOW_LOAD`]:
/// one line, within the box's 60 characters.
pub(crate) const SLOW_LOAD_STATUS: &str = "Loading slowly: is the demo on a cloud drive?";
/// The `REVIEW_END` reason for a review ended by [`LOAD_TIMEOUT`], followed
/// by the demo's path. Must match `native::review_queue::LOAD_TIMEOUT_REASON`
/// and `studio/src/review_mode.js`'s.
pub(crate) const LOAD_TIMEOUT_REASON: &str = "load_timeout";
/// The idle Review tab's line after [`LOAD_TIMEOUT`] ended a review: one
/// line within the tab's 85 characters.
pub(crate) const LOAD_TIMEOUT_TAB: &str =
    "Review stopped: the demo took over 3 minutes to load. Copy it to a local disk.";
/// The Review tab's line about a load past [`SLOW_LOAD`].
pub(crate) const SLOW_LOAD_DETAIL: &str =
    "loading the demo slowly: is it on a cloud drive? A local copy loads fast.";
/// Frames after `viewdemo` before the demo player's state counts: until the
/// command runs, the player still holds the previous demo.
pub(crate) const SETTLE_FRAMES: u32 = 30;
/// Frames after which a demo that was never seen loading counts as loaded:
/// a small one can be read between two looks.
const UNSEEN_LOAD_FRAMES: u32 = 300;
/// The line that stops a `viewdemo` load still reading (#1994): the demo
/// player closes the demo and the game goes back to its menu. A load left
/// running reads on with nothing waiting for it, choppy, until its end.
pub(crate) const STOP_LOAD_LINE: &str = "disconnect\n";

/// Where a load the review waits for is, `frames` after it began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoadNow {
    Waiting,
    /// Read to its end: the highlight can play.
    Read,
    /// Seen loading, and now neither loading nor holding a demo: the load
    /// stopped (a map that failed to load, a `disconnect`).
    Stopped,
    /// Not read after [`LOAD_TIMEOUT`], however far it got: the review stops
    /// it and ends (#1994).
    TimedOut,
}

/// [`LoadNow`] from the demo player's `clock`, `waited` after the load began,
/// after [`SETTLE_FRAMES`]: before that the player may still show the
/// previous demo.
pub(crate) fn load_now(
    frames: u32,
    seen_loading: bool,
    waited: Duration,
    clock: Option<&crate::demo_seek::Clock>,
) -> LoadNow {
    let now = if frames < SETTLE_FRAMES {
        LoadNow::Waiting
    } else {
        match clock {
            Some(c) if c.loading => LoadNow::Waiting,
            Some(c) if c.active && (seen_loading || frames >= UNSEEN_LOAD_FRAMES) => LoadNow::Read,
            Some(c) if c.active => LoadNow::Waiting,
            _ if seen_loading => LoadNow::Stopped,
            _ => LoadNow::Waiting,
        }
    };
    // A load that has ended, read or stopped, is that; only one still going
    // runs out of time.
    if now == LoadNow::Waiting && waited > LOAD_TIMEOUT {
        LoadNow::TimedOut
    } else {
        now
    }
}

#[cfg(test)]
#[path = "review_load_tests.rs"]
mod tests;
