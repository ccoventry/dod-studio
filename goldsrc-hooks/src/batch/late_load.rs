//! A demo that played on while it was still being read (#1993). `viewdemo`
//! plays as it reads, and from a cloud drive a demo reads for a minute or
//! more: a clip whose lines were already behind the clock once the batch
//! started its schedule ran them all in one frame and recorded nothing. The
//! demo goes back before the schedule starts instead.

use super::{Action, Entry, trace};
use crate::demo_seek::{self, Clock};

/// Seeks demo number `at`, just loaded with its clock at `clock`, back to
/// where its schedule starts when it played past a line of it. The batch
/// waits for the seek before it runs any timed line.
pub(super) fn go_back(at: usize, entries: &[Entry], clock: &Clock) {
    let from = demo_seek::recording_starts().unwrap_or(clock.start);
    let Some(to) = played_past(entries, from, clock.now) else {
        return;
    };
    trace(&match demo_seek::seek_running_between(to) {
        Ok(how) => format!(
            "demo {}: played past its first clip's lines while it loaded, going back from {:.1} to {to:.1} ({how})",
            at + 1,
            clock.now
        ),
        Err(why) => format!(
            "demo {}: played past its first clip's lines while it loaded, and the seek back to {to:.1} failed ({why}); playing on",
            at + 1
        ),
    });
}

/// Where a demo at `now` goes back to, or `None` when it played past no line
/// it had to wait for.
///
/// `from` is where the demo's recording starts. The schedule starts where the
/// demo's opening `seek` lands, or at `from` when that is later or there is no
/// such seek; lines at or before it are due as soon as it is reached. Only
/// the lines up to the first `back` count: a later pass's wait for it.
pub(super) fn played_past(entries: &[Entry], from: f64, now: f64) -> Option<f64> {
    let first_pass = || {
        entries
            .iter()
            .take_while(|e| !matches!(e.action, Action::Back(_)))
    };
    let opening = first_pass()
        .take_while(|e| e.at <= from)
        .find_map(|e| match e.action {
            Action::Seek(to) => Some(to),
            _ => None,
        });
    let landing = opening.map_or(from, |to| to.max(from));
    first_pass()
        .any(|e| e.at > landing && e.at <= now)
        .then_some(landing)
}
