//! A demo that runs out, or stops, with timed lines still waiting. Studio
//! keeps a clip near the end of a demo inside it by a few of the file's
//! frames, which in a POV demo is some 10 ms, and places lines by the demo's
//! average frame rate, no later than its end (`viewdemo_clock.rs`). So the last
//! clip's stop and hand-over can be due as the demo ends, or a second or two
//! after in the batch file of an older Studio, which didn't stop at the end.

use std::time::{Duration, Instant};

use super::finish::says_batch_complete;
use super::{Action, Batch, Cursor, Entry, fast_forward, go_to, run, skip, trace};
use crate::demo_seek::Clock;
use crate::plural::plural;

/// The lines a clip starts and stops recording on, and the one that ends the
/// fast-forward to it (the helper cfg's aliases, `builder/helper_cfg.rs`).
pub(super) const RECORD_START_LINE: &str = "sys_record_start";
pub(super) const RECORD_STOP_LINE: &str = "sys_record_stop";
pub(super) const NORMAL_SPEED_LINE: &str = "sys_normal_speed";

/// How close to its end a demo counts as over, in seconds: a few game
/// frames, as the demo player may not be asked again before it stops.
const END_MARGIN: f64 = 0.05;

/// Whether the demo at `clock` has run out.
pub(super) fn reached(clock: &Clock) -> bool {
    clock.now >= clock.end - END_MARGIN
}

fn runs(entry: &Entry, line: &str) -> bool {
    matches!(&entry.action, Action::Run(l) if l == line)
}

/// Whether `entry` leads to a clip or starts one.
fn leads_to_a_clip(entry: &Entry) -> bool {
    matches!(entry.action, Action::Seek(_))
        || runs(entry, NORMAL_SPEED_LINE)
        || runs(entry, RECORD_START_LINE)
}

/// Whether `entry` ends a clip: its recording's stop, or in a plan that
/// records nothing (Watch in Game) the demo's `next`.
fn ends_a_clip(entry: &Entry, records: bool) -> bool {
    if records {
        runs(entry, RECORD_STOP_LINE)
    } else {
        entry.action == Action::Next
    }
}

/// Up to when lines are due with the demo at `clock` and `entries[next..]`
/// waiting: its clock, or once it has run out, all that is left of its pass
/// when no clip is still to come in it, as those lines run now or never. The
/// clip under way is then whole, however late its stop is due: it was planned
/// from this demo, which holds no more. Should the demo be shorter than that,
/// Studio marks a clip with a kill left out (`clip_verdict`).
pub(super) fn due_until(entries: &[Entry], next: usize, clock: &Clock) -> f64 {
    let clip_to_come = entries[next..]
        .iter()
        .take_while(|e| !matches!(e.action, Action::Back(_)))
        .any(leads_to_a_clip);
    if reached(clock) && !clip_to_come {
        f64::INFINITY
    } else {
        clock.now
    }
}

/// When a demo at `clock` reaches its end at normal speed, the speed a clip's
/// end plays at.
pub(super) fn runs_out_at(clock: &Clock) -> Option<Instant> {
    let left = Duration::try_from_secs_f64((clock.end - END_MARGIN - clock.now).max(0.0)).ok()?;
    Instant::now().checked_add(left)
}

/// Whether a demo that is gone with `entries[next..]` waiting has lost no
/// clip: they were all stopped, or it had `run_out` with only the last one's
/// end to come.
fn lost_no_clip(entries: &[Entry], next: usize, run_out: bool) -> bool {
    let records = entries.iter().any(|e| runs(e, RECORD_START_LINE));
    !entries[next..]
        .iter()
        .any(|e| leads_to_a_clip(e) || (!run_out && ends_a_clip(e, records)))
}

/// The demo player holds no demo any more. One that has lost no clip runs
/// its last lines and the batch goes on, with no word of a skip: it stopped
/// after its last clip, or ran out with only that one's end to come, between
/// two looks at it. Any other is skipped.
pub(super) fn gone(guard: &mut Option<Batch>, mut cursor: Cursor) {
    let Some(batch) = guard.as_mut() else { return };
    let entries = &batch.plan.demos[batch.at].entries;
    let run_out = batch.runs_out_at.is_some_and(|at| Instant::now() >= at);
    if !lost_no_clip(entries, cursor.next, run_out) {
        skip(guard, "the demo stopped playing".into());
        return;
    }
    let left = entries.len() - cursor.next;
    trace(&format!(
        "demo {}: gone {}, running its last {left} timed {}",
        batch.at + 1,
        if run_out {
            "at its end"
        } else {
            "after its last clip"
        },
        plural(left, "line", "lines")
    ));
    for line in cursor.due(entries, f64::INFINITY).0 {
        batch.said_complete |= says_batch_complete(&line);
        batch.fast_forwarding = fast_forward::after(&line, batch.fast_forwarding);
        run(&line);
    }
    let next = batch.at + 1;
    go_to(guard, next);
}
