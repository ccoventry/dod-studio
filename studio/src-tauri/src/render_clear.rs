// studio/src-tauri/src/render_clear.rs
//
// Clear Queue (#70) with a render batch that may be running: whether the list
// goes now or once the batch has stopped, the scheduler's pass while it
// stops, and what it stops besides (a pass starting rows, a Start's make-room
// cleanup). A child module of `render_manager`, which owns the job list.
//
// `clearing` is set and cleared only under the jobs lock, the lock the
// batch's end check (`end_batch_if_idle`), a Start's claim, commit and
// refusal (`render_start.rs`) take too. So a Clear Queue confirmed in the
// instant a batch ends either finds the batch gone and clears the list now,
// or lands first and that end empties the list; it never leaves the flag
// behind for the next batch (#1885).

use super::{RenderJobRuntime, RenderManager, SchedulerHandles};
use lock_recover::lock_or_recover;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// What Clear Queue did.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum ClearOutcome {
    /// No batch held the run: this many rows were removed now.
    Cleared(usize),
    /// A batch holds the run (rendering, or a Start still checking FFmpeg):
    /// its renders are cancelled and the list goes once they have stopped,
    /// at the batch's end or that Start's commit or refusal.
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
        self.clears.fetch_add(1, Ordering::SeqCst);
        ClearOutcome::Cleared(count)
    }

    /// Honours a pending Clear Queue at a claimed Start's commit or refusal:
    /// empties `jobs` (the list, which the caller holds locked), drops the
    /// mark and counts the clear in `clears`, for a hand-off that waited on
    /// that Start. Returns how many rows went.
    pub(super) fn empty_for_clear(&self, jobs: &mut Vec<RenderJobRuntime>) -> usize {
        self.clearing.store(false, Ordering::SeqCst);
        self.clears.fetch_add(1, Ordering::SeqCst);
        let count = jobs.len();
        jobs.clear();
        count
    }

    /// Whether a Start's make-room cleanup (#644) runs: the setting makes
    /// room (`setting_makes_room`), the batch has export folders, and no
    /// Clear Queue already stops the batch, whose renders will never start.
    pub(super) fn makes_room_for_start(
        &self,
        setting_makes_room: bool,
        export_directories: &[PathBuf],
    ) -> bool {
        setting_makes_room
            && !export_directories.is_empty()
            && !self.clearing.load(Ordering::SeqCst)
    }

    /// The make-room cleanup's stop flag: Clear Queue's own mark, so a Clear
    /// Queue confirmed while the cleanup runs stops it between takes.
    pub(super) fn make_room_stop(&self) -> Arc<AtomicBool> {
        self.clearing.clone()
    }
}

impl SchedulerHandles {
    /// The scheduler's pass while Clear Queue stops the batch: every
    /// Rendering row's FFmpeg is told to stop and every Queued row becomes
    /// Cancelled. Does nothing when no Clear Queue is pending.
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

    /// Whether the scheduler's pass may start rows: room under the cap
    /// (`active` of `max_concurrent` FFmpegs busy), Studio not closing
    /// (`exiting`), and no Clear Queue stopping the batch, which may have
    /// begun since the cancel pass. The caller holds the jobs lock.
    pub(super) fn may_start_rows(
        &self,
        active: usize,
        max_concurrent: usize,
        exiting: bool,
    ) -> bool {
        active < max_concurrent && !exiting && !self.clearing.load(Ordering::SeqCst)
    }
}
