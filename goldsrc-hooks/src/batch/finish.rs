//! How a batch ends: its last echo and its `end` commands.

use super::{Action, Batch, Plan, fast_forward, notice, run};
use crate::plural::counted;

/// Whether a timed line echoes the `BATCH_COMPLETE` marker.
pub(super) fn says_batch_complete(line: &str) -> bool {
    line.starts_with("echo") && crate::batch_end::is_batch_complete(&line.replace('"', " "))
}

/// The plan's `BATCH_COMPLETE` echo, a timed line of its last demo. A Watch
/// in Game's plan has none.
fn complete_line(plan: &Plan) -> Option<&str> {
    plan.demos
        .iter()
        .flat_map(|d| &d.entries)
        .find_map(|e| match &e.action {
            Action::Run(line) if says_batch_complete(line) => Some(line.as_str()),
            _ => None,
        })
}

/// Ends a held or waiting batch whose Studio has gone: unpauses the demo and
/// lets the game quit as after any batch Studio stopped watching.
pub(super) fn end_without_studio(guard: &mut Option<Batch>, why: &str) {
    let _ = crate::demo_seek::set_paused(false);
    notice(why);
    finish(guard);
}

/// Ends the batch. One that ends without its last demo's lines (skipped, or
/// Studio gone) still echoes the plan's `BATCH_COMPLETE`: Studio ends on it,
/// a clip cut short is summed up on it (`clip_log`), and the game quits on
/// it when Studio has gone (`batch_end`).
pub(super) fn finish(guard: &mut Option<Batch>) {
    let Some(mut batch) = guard.take() else {
        return;
    };
    notice(&format!(
        "done: {} in {:.0} s{}{}",
        counted(batch.plan.demos.len(), "demo", "demos"),
        batch.started.elapsed().as_secs_f64(),
        if batch.skipped.is_empty() {
            String::new()
        } else {
            format!(", {} skipped", batch.skipped.len())
        },
        // Where the last demo is as the `end` lines run: a Watch in Game
        // pauses here (#2113).
        crate::demo_seek::clock()
            .filter(|c| c.active)
            .map(|c| format!(", clock {:.3}", c.now))
            .unwrap_or_default()
    ));
    fast_forward::undo(&mut batch);
    if !batch.said_complete
        && let Some(line) = complete_line(&batch.plan)
    {
        run(line);
    }
    for line in &batch.plan.end {
        run(line);
    }
}
