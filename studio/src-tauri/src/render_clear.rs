// studio/src-tauri/src/render_clear.rs
//
// Clear Queue (#70) with a render batch that may be running: whether the list
// goes now or once the batch has stopped, and the scheduler's pass while it
// stops. A child module of `render_manager`, which owns the job list.
//
// `clearing` is set and cleared only under the jobs lock, the lock the
// batch's end check (`end_batch_if_idle`), a Start's claim and its refusal
// (`render_start.rs`) take too. So a Clear Queue confirmed in the instant a
// batch ends either finds the batch gone and clears the list now, or lands
// first and that end empties the list; it never leaves the flag behind for
// the next batch (#1885).

use super::{RenderManager, SchedulerHandles};
use lock_recover::lock_or_recover;
use std::sync::atomic::Ordering;

/// What Clear Queue did.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum ClearOutcome {
    /// No batch held the run: this many rows were removed now.
    Cleared(usize),
    /// A batch holds the run (rendering, or a Start still checking FFmpeg):
    /// its renders are cancelled and the list goes once they have stopped,
    /// at the batch's end or when that Start is refused.
    Deferred,
}

impl RenderManager {
    /// Clear Queue's decision and its first step, in one jobs lock: with no
    /// batch, empties the list; with one, marks it to be cleared. Writes no
    /// file and sends no event; the command does both for `Cleared`.
    pub(super) fn clear_or_defer(&self) -> ClearOutcome {
        let mut jobs = lock_or_recover(&self.jobs);
        if self.is_rendering.load(Ordering::SeqCst) {
            self.clearing.store(true, Ordering::SeqCst);
            return ClearOutcome::Deferred;
        }
        let count = jobs.len();
        jobs.clear();
        ClearOutcome::Cleared(count)
    }
}

impl SchedulerHandles {
    /// The scheduler's pass while Clear Queue stops the batch: every
    /// Rendering row's FFmpeg is told to stop and every Queued row becomes
    /// Cancelled, a row reset since the last pass included. Does nothing
    /// when no Clear Queue is pending.
    pub(super) fn cancel_rows_if_clearing(&self) {
        let mut jobs = lock_or_recover(&self.jobs);
        if !self.clearing.load(Ordering::SeqCst) {
            return;
        }
        for job in jobs.iter_mut() {
            if job.status == "Rendering" || job.status == "Queued" {
                job.cancel_flag.store(true, Ordering::Relaxed);
                if job.status == "Queued" {
                    job.status = "Cancelled".to_string();
                }
            }
        }
    }
}
