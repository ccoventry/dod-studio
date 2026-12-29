//! Whether a batch has stalled: when its markers came, how long it may go
//! without one, and what is said when it goes longer. The poll loop
//! (`watch.rs`) feeds it each of the batch's markers and ends the batch.

use super::markers::is_skipped_demo;
use crate::messages;
use crate::obs::{Marker, MarkerKind};
use crate::patch::runtime_batch::ClipLengths;
use crate::utils::duration_text::duration_text;
use std::time::{Duration, Instant};

/// Longest a batch may go without a console marker before it is called
/// stalled, where that is checked ([`stalled`]).
///
/// Every other guard in the capture loop keys off hl.exe being gone or a file
/// appearing, so none of them notices the engine being alive and well but no
/// longer playing the demo: `disconnect` typed into the console, a demo that
/// failed to load or ended early, a frozen engine. In a patched batch that
/// leaves every clip after it uncaptured, and in OBS mode it records until
/// the disk fills.
///
/// The floor has to clear the longest *legitimate* silence between clips. In
/// a patched demo that is one breadcrumb interval of real-time playback; a
/// batch the hook runs has no breadcrumbs, and its longest is a demo's load,
/// which the hook gives up on after three minutes. While a clip records, the
/// hook's batch is silent for the whole clip, and a game that writes frames
/// runs slower than real time, so what the clip may take comes on top
/// (`MarkerClock::clip`). A breadcrumb interval is not a fixed
/// number of seconds — demo ticks are frames, so their wall-clock spacing
/// depends on the fps the demo was recorded at. And an unfocused game stops
/// fast-forwarding altogether (GoldSrc throttles without focus), so
/// alt-tabbing stretches gaps that are normally seconds into minutes. Five
/// minutes clears them all.
///
/// Tripping this kills the game and loses the batch, so it is deliberately
/// biased towards waiting too long over firing on a slow one.
const MARKER_STALL_FLOOR: Duration = Duration::from_secs(300);

/// How long a batch outside OBS mode may go without a single marker, from
/// when it was sent to the game, before it is called never started (#1214):
/// an old hook DLL, or a demo the game can't open, leaves the game at its
/// menu with nothing to show. It has to clear the three minutes the hook
/// gives a load itself.
///
/// The first marker (`DEMO_START`) comes once the first demo has loaded.
/// Measured over 46 batches in the hook DLL's and Studio's logs, 8 days of
/// October 2026, launch to first demo loaded: median 32 s, 90th percentile
/// 38 s, slowest 94 s (a demo that took 85 s to load). Four minutes is
/// 2.5 times the slowest, for a slower drive or a bigger demo.
pub(super) const FIRST_MARKER_DEADLINE: Duration = Duration::from_secs(240);

/// How long to wait for the next marker, given the longest gap this batch has
/// already shown.
///
/// The adaptive term covers a demo whose breadcrumbs really are further apart
/// than the floor allows: a batch that has already demonstrated a four-minute
/// gap is not stalled at five.
fn marker_stall_deadline(longest_gap: Duration) -> Duration {
    std::cmp::max(MARKER_STALL_FLOOR, longest_gap * 3)
}

/// When markers arrived, for the stall check.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(super) struct MarkerClock {
    /// Stays `None` until the first marker; for a batch the hook runs outside
    /// OBS mode the stall check only asks whether one has come (#1214).
    pub(super) last_marker_at: Option<Instant>,
    pub(super) longest_gap: Duration,
    /// How long the clip that records now is planned to, played in real time;
    /// zero between clips, and for one whose length isn't known.
    clip: Duration,
}

impl MarkerClock {
    /// A marker arrived at `now`. A gap that spans a hold (#861) is
    /// waiting, not the pace of the batch, so it doesn't widen the stall
    /// deadline, and neither does the silence the clip that records planned.
    pub(super) fn on_marker(&mut self, now: Instant, holding: bool) {
        if let Some(previous) = self.last_marker_at
            && !holding
        {
            let gap = (now - previous).saturating_sub(self.clip);
            self.longest_gap = self.longest_gap.max(gap);
        }
        self.last_marker_at = Some(now);
    }

    /// A hold ended at `now`. A hold sends no markers for as long as it
    /// lasts: the stall check counts from the `go`, not from the last
    /// marker before the hold. Before the first marker there is nothing to
    /// count: a `go` is Studio's word, not a sign that the demo started.
    pub(super) fn on_go(&mut self, now: Instant) {
        if self.last_marker_at.is_some() {
            self.last_marker_at = Some(now);
        }
    }

    /// Whether `marker` starts or ends a clip's recording, for the silence it
    /// is allowed; `lengths` are the batch's own (`WatchInputs`). An echo inside the
    /// clip (a Scheduled Command's, a breadcrumb) changes nothing. A demo the
    /// hook skips ends its clip too: it stopped, and no `STOP_RECORD` came.
    pub(super) fn on_clip(&mut self, marker: &Marker, lengths: &ClipLengths) {
        match marker.kind {
            MarkerKind::StartRecord => {
                self.clip = marker
                    .tick
                    .and_then(|tick| lengths.get(&tick).copied())
                    .unwrap_or_default();
            }
            MarkerKind::Breadcrumb => {}
            MarkerKind::Other if !is_skipped_demo(&marker.label) => {}
            _ => self.clip = Duration::ZERO,
        }
    }
}

/// A batch that stopped advancing while hl.exe still runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Stall {
    pub(super) since: Instant,
    /// No marker ever arrived: the demo most likely never loaded.
    pub(super) never_started: bool,
}

/// Which silences of a batch are a stall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StallCheck {
    /// OBS mode: any, for a stall fills the drive.
    Obs,
    /// A patched batch in another mode: any too. A patched demo that stops
    /// never reaches the frame that starts the next one, so the game sits at
    /// its menu with the rest uncaptured until someone presses Cancel.
    Patched,
    /// A batch the hook runs in another mode: only a start that never came.
    /// The hook goes on to the next demo by itself.
    StartOnly,
}

impl StallCheck {
    pub(super) fn of(obs_mode: bool, hook_runs_batch: bool) -> Self {
        match (obs_mode, hook_runs_batch) {
            (true, _) => StallCheck::Obs,
            (false, false) => StallCheck::Patched,
            (false, true) => StallCheck::StartOnly,
        }
    }
}

/// Whether the batch has stalled: the game is alive and the batch is not
/// advancing. A batch held for renders (#861) sends no markers on purpose.
///
/// It counts from the last marker, and lets a clip that records take what it
/// may first. Before any marker it counts from `start` (when the batch began
/// in the game): a demo that never started playing, against
/// [`FIRST_MARKER_DEADLINE`] outside OBS mode (#1214).
pub(super) fn stalled(
    check: StallCheck,
    holding: bool,
    clock: &MarkerClock,
    start: Option<Instant>,
    hl_alive: bool,
) -> Option<Stall> {
    if holding || !hl_alive {
        return None;
    }
    let mid_batch = marker_stall_deadline(clock.longest_gap) + clock.clip;
    let (since, deadline) = match (check, clock.last_marker_at) {
        (StallCheck::Obs, None) => (start?, mid_batch),
        (_, None) => (start?, FIRST_MARKER_DEADLINE),
        (StallCheck::StartOnly, Some(_)) => return None,
        (_, Some(last)) => (last, mid_batch),
    };
    (since.elapsed() > deadline).then_some(Stall {
        since,
        never_started: clock.last_marker_at.is_none(),
    })
}

/// The stall's log line and the reason the batch fails with.
pub(super) fn stall_texts(stalled_for: Duration, never_started: bool) -> (String, &'static str) {
    (
        messages::stall_log_line(duration_text(stalled_for.as_secs_f64()), never_started),
        messages::stall_reason(never_started),
    )
}

#[cfg(test)]
#[path = "stall_tests.rs"]
mod tests;
