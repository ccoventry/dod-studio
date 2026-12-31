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
use native::log_markdown;
use std::path::{Path, PathBuf};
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
    /// batch, empties the list; with one, marks it to be cleared and
    /// cancels its rows here rather than in the scheduler's next pass, which a
    /// Start still getting ready doesn't have yet (#2273). Either way
    /// the recovery file at `autosave` goes in that lock (see
    /// [`Self::drop_recovery_file`]); a removal that fails is logged once the
    /// lock is released. Sends no event: the command sends the list, and for
    /// `Cleared` resets the batch state.
    pub(super) fn clear_or_defer(&self, autosave: &Path) -> ClearOutcome {
        let mut jobs = lock_or_recover(&self.jobs);
        let outcome = if self.is_rendering.load(Ordering::SeqCst) {
            self.clearing.store(true, Ordering::SeqCst);
            cancel_rows_to_clear(&mut jobs);
            ClearOutcome::Deferred
        } else {
            let count = jobs.len();
            jobs.clear();
            self.clears.fetch_add(1, Ordering::SeqCst);
            ClearOutcome::Cleared(count)
        };
        let removed = self.drop_recovery_file(autosave);
        drop(jobs);
        if let Err(e) = removed {
            log_markdown(&crate::messages::render::clear_queue_recovery_file_kept(
                autosave, &e,
            ));
        }
        outcome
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

    /// Clear Queue's recovery file and its session go at once, in the
    /// caller's jobs lock, not after it or at a batch's end, so closing
    /// Studio (or a crash) before the renders have stopped, or before the
    /// command finishes, never offers back the rows the user cleared (#1904).
    /// Every row is cleared, a Rendering one too, so nothing is worth
    /// offering. With the session gone, a render finishing meanwhile has no
    /// entry to mark (`mark_finished_in_autosave_to`) nor a codec change one
    /// to rewrite (`set_job_codec`, which takes no cancelled row either); the
    /// Start's own write skips while clearing (`write_start_autosave_to`), and
    /// a scan, a hand-off, Retry and Reset are refused then, so nothing writes
    /// the file back. Every writer of the file takes the jobs lock. A file
    /// that was already gone is not an error; any other failure (the file held
    /// open by another program) is returned for the caller to log.
    pub(super) fn drop_recovery_file(&self, autosave: &Path) -> std::io::Result<()> {
        *lock_or_recover(&self.render_session) = None;
        match std::fs::remove_file(autosave) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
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

/// Tells every Rendering row's FFmpeg to stop and makes every Queued row
/// Cancelled, for a Clear Queue that waits on the batch. Returns whether a row
/// became Cancelled.
fn cancel_rows_to_clear(jobs: &mut [RenderJobRuntime]) -> bool {
    let mut cancelled_any = false;
    for job in jobs {
        if job.status == "Rendering" || job.status == "Queued" {
            job.cancel_flag.store(true, Ordering::Relaxed);
            if job.status == "Queued" {
                job.status = "Cancelled".to_string();
                cancelled_any = true;
            }
        }
    }
    cancelled_any
}

impl SchedulerHandles {
    /// The scheduler's pass while Clear Queue stops the batch, a safety net:
    /// `clear_or_defer` has cancelled the rows already, and this cancels any it
    /// missed, so the batch can't wait on one. Does nothing when no Clear
    /// Queue is pending. Returns whether a row became Cancelled, so the pass
    /// sends the page the list then: a render slow to stop sends no update of
    /// its own until it has stopped (#2317).
    #[must_use = "the page is sent the list only when a row changed"]
    pub(super) fn cancel_rows_if_clearing(&self) -> bool {
        let mut jobs = lock_or_recover(&self.jobs);
        if !self.clearing.load(Ordering::SeqCst) {
            return false;
        }
        cancel_rows_to_clear(&mut jobs)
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
