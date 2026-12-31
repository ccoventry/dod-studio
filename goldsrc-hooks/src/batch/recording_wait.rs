//! A clip's wait for Studio's word that OBS records it (#1109): how it
//! starts, also when a hold came due with it. `poll` ends it.

use std::sync::atomic::Ordering;
use std::time::Instant;

use super::{
    Action, Batch, Cursor, Entry, Phase, RECORDING, Then, WAIT_FOR_RECORDING_LINE, act, go_to,
    notice, skip, trace,
};

/// Pauses the demo at a clip's lead-in, `clock` seconds in, until Studio says
/// OBS is recording.
pub(super) fn start_waiting(batch: &mut Batch, cursor: Cursor, then: Then, clock: f64) {
    // Studio answers this wait only once it hears the line sent below, so a
    // go-ahead left from an earlier clip doesn't count.
    RECORDING.store(false, Ordering::Relaxed);
    let _ = crate::demo_seek::set_paused(true);
    trace(&format!(
        "demo {}: waiting at clock {clock:.3} for OBS to record",
        batch.at + 1
    ));
    crate::events::send("BATCH_WAITING_FOR_RECORDING");
    batch.phase = Phase::WaitingForRecording {
        cursor,
        then,
        since: Instant::now(),
        gone_since: None,
    };
}

/// Whether the last line `cursor` passed is a clip's wait, which
/// [`Cursor::due`] stops at.
fn at_a_wait(entries: &[Entry], cursor: &Cursor) -> bool {
    cursor
        .next
        .checked_sub(1)
        .and_then(|last| entries.get(last))
        .is_some_and(|e| matches!(&e.action, Action::Run(l) if l == WAIT_FOR_RECORDING_LINE))
}

/// Goes on after a hold, with the demo player at `clock`. A long hitch can
/// make the hold's boundary and the next clip's wait due in one frame: that
/// clip waits now.
pub(super) fn go_on_from_hold(
    guard: &mut Option<Batch>,
    cursor: Cursor,
    then: Then,
    clock: Option<crate::demo_seek::Clock>,
    pipe_in_use: bool,
) {
    let Some(batch) = guard.as_mut() else { return };
    let _ = crate::demo_seek::set_paused(false);
    notice("going on");
    crate::events::send("BATCH_GOING");
    // The next demo needs nothing from this one's clock.
    if then == Then::Next {
        let next = batch.at + 1;
        go_to(guard, next);
        return;
    }
    let Some(c) = clock.filter(|c| c.active && !c.loading) else {
        skip(guard, "the demo stopped playing while held".into());
        return;
    };
    let entries = &batch.plan.demos[batch.at].entries;
    if pipe_in_use && at_a_wait(entries, &cursor) {
        start_waiting(batch, cursor, then, c.now);
        return;
    }
    let left = entries.len() - cursor.next;
    act(guard, cursor, Instant::now(), then, &c, left);
}
