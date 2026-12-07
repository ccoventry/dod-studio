// studio/src-tauri/src/render_start.rs
//
// How a render batch starts and how rows go back to Queued, and what each
// does to the crash-recovery file (#1690). A child module of `render_manager`,
// which owns the job list; the file's own format and writes are in
// `render_autosave.rs`.

use super::autosave::{autosave_path, sync_idle_autosave_to, write_autosave_to};
use super::{RenderJobRuntime, RenderManager, requeue};
use lock_recover::lock_or_recover;
use native::hlcr::config::RenderConfig;
use native::log_markdown;
use std::path::Path;
use std::sync::atomic::Ordering;

/// What a Start's claim came to.
pub(super) enum StartClaim {
    /// The run is claimed: start a batch with this config and row count.
    Run(RenderConfig, usize),
    /// A batch already runs and takes the clip; nothing to start.
    HandedOff,
}

impl RenderManager {
    /// Claims the run for a Start, in one step, and says what it runs with
    /// and how many rows it starts. A batch that already runs refuses it,
    /// unless `handoff` (Render While Capturing's, which has just queued a
    /// clip) and the batch is not being cancelled: the batch's scheduler picks
    /// every Queued row up on its own, so that is `HandedOff`, a success
    /// (#1868). Logs one line either way a running batch answers: the
    /// hand-off or the rejection. Refused (and nothing claimed) when no
    /// config is known; writes nothing, so a Start that a later step refuses
    /// leaves no file (`write_start_autosave` is the step after).
    pub(super) fn claim_start(&self, handoff: bool) -> Result<StartClaim, String> {
        if self.is_rendering.swap(true, Ordering::SeqCst) {
            if handoff && !self.global_cancel.load(Ordering::SeqCst) {
                log_markdown(crate::messages::render::HANDED_TO_RUNNING_BATCH);
                return Ok(StartClaim::HandedOff);
            }
            log_markdown(crate::messages::render::START_REJECTED);
            return Err(crate::messages::RENDER_BATCH_ALREADY_IN_PROGRESS.to_string());
        }
        self.start_config()
            .map(|(config, starting)| StartClaim::Run(config, starting))
            .inspect_err(|_| {
                self.is_rendering.store(false, Ordering::SeqCst);
            })
    }

    /// Writes the recovery file from the rows as they are, as the last step
    /// before the scheduler starts. A batch that Retry, Reset or a recovery
    /// brought back after an earlier batch ended has none (that batch's end
    /// removed it), and Start is where every way of rendering passes.
    pub(super) fn write_start_autosave(&self, config: &RenderConfig) {
        self.write_start_autosave_to(&autosave_path(), config);
    }

    pub(super) fn write_start_autosave_to(&self, path: &Path, config: &RenderConfig) {
        write_autosave_to(
            path,
            &self.render_session,
            &lock_or_recover(&self.jobs),
            config,
        );
    }

    /// Puts the rows `wanted` picks back to Queued and returns each one's
    /// status before. While a batch runs, the recovery file follows in the
    /// same jobs lock: a row it holds as Completed would otherwise come back
    /// finished after a crash, and the scheduler's end-of-batch check cannot
    /// slip in between, as it takes the same lock.
    pub(super) fn requeue_rows(
        &self,
        autosave: &Path,
        wanted: impl Fn(&RenderJobRuntime) -> bool,
    ) -> Vec<String> {
        let mut jobs = lock_or_recover(&self.jobs);
        let mut previous = Vec::new();
        for job in jobs.iter_mut().filter(|j| wanted(j)) {
            previous.push(job.status.clone());
            requeue(job);
        }
        if previous.is_empty() {
            return previous;
        }
        let config = lock_or_recover(&self.last_config).clone();
        if self.is_rendering.load(Ordering::SeqCst)
            && let Some(config) = &config
        {
            write_autosave_to(autosave, &self.render_session, &jobs, config);
        }
        previous
    }

    /// After rows were cancelled or removed with no batch running: the file
    /// keeps only what is still to render, and goes when nothing is, so a
    /// batch the user trimmed or cancelled is not offered back at the next
    /// start. While a batch runs the scheduler's own end does this.
    pub(super) fn sync_idle_autosave(&self) {
        self.sync_idle_autosave_to(&autosave_path());
    }

    pub(super) fn sync_idle_autosave_to(&self, path: &Path) {
        let jobs = lock_or_recover(&self.jobs);
        if self.is_rendering.load(Ordering::SeqCst) {
            return;
        }
        let config = lock_or_recover(&self.last_config).clone();
        sync_idle_autosave_to(path, &self.render_session, &jobs, config.as_ref());
    }
}
