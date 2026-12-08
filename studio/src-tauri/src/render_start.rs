// studio/src-tauri/src/render_start.rs
//
// How a render batch starts (the claim, a hand-off waiting on another Start,
// that Start's commit or refusal) and how rows go back to Queued, and what
// each does to the crash-recovery file (#1690). A child module of `render_manager`,
// which owns the job list; the file's own format and writes are in
// `render_autosave.rs`.

use super::autosave::{autosave_path, sync_idle_autosave_to, write_autosave_to};
use super::{RenderJobRuntime, RenderManager, emit_jobs_snapshot, requeue, settle_batch_state};
use lock_recover::lock_or_recover;
use native::hlcr::config::RenderConfig;
use native::log_markdown;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::AppHandle;

/// How often a hand-off looks again while another Start checks FFmpeg: that
/// check reads a few files, so a hand-off waits a few passes at most.
const START_SETTLE_POLL: Duration = Duration::from_millis(16);

/// A Start refused after its claim (its FFmpeg check) gives the run back
/// ([`RenderManager::release_start`]); when that honours a Clear Queue
/// confirmed meanwhile, logs it, settles the recovery file and sends the
/// emptied list.
pub(super) fn refuse_claimed_start(app: &AppHandle, state: &RenderManager) {
    let Some(count) = state.release_start() else {
        return;
    };
    log_markdown(&crate::messages::render::cleared_after_refused_start(count));
    settle_batch_state(state);
    emit_jobs_snapshot(app, &state.jobs);
}

/// What a Start's claim came to.
#[derive(Debug)]
pub(super) enum StartClaim {
    /// The run is claimed: start a batch with this config and row count.
    Run(RenderConfig, usize),
    /// A batch already runs and takes the clip; nothing to start.
    HandedOff,
    /// Another Start holds the run but may still be refused (its FFmpeg
    /// check): a hand-off asks again once that Start is committed or refused
    /// (#1881).
    WaitForStart,
}

impl RenderManager {
    /// Claims the run for a Start, in one jobs lock, and says what it runs
    /// with and how many rows it starts. A batch that already runs refuses
    /// it, unless `handoff` (Render While Capturing's, which has just queued
    /// a clip): see [`Self::answer_handoff`]. Refused (and nothing claimed)
    /// when no config is known. A claim clears any Clear Queue mark, so none
    /// can reach the batch it starts (#1885). Writes nothing, so a Start that
    /// a later step refuses leaves no file (`write_start_autosave` is the
    /// step after); that Start gives the run back with [`Self::release_start`].
    pub(super) fn claim_start(&self, handoff: bool) -> Result<StartClaim, String> {
        let jobs = lock_or_recover(&self.jobs);
        if self.is_rendering.load(Ordering::SeqCst) {
            if handoff {
                return self.answer_handoff();
            }
            log_markdown(crate::messages::render::START_REJECTED);
            return Err(crate::messages::RENDER_BATCH_ALREADY_IN_PROGRESS.to_string());
        }
        let (config, starting) = self.start_config(&jobs)?;
        self.is_rendering.store(true, Ordering::SeqCst);
        self.starting.store(true, Ordering::SeqCst);
        self.clearing.store(false, Ordering::SeqCst);
        Ok(StartClaim::Run(config, starting))
    }

    /// A hand-off while the run is held. With Clear Queue stopping the batch
    /// it is refused with a message the user sees, since the clip's row goes
    /// with the rest (#1881). While the Start that holds the run may still be
    /// refused it waits (#1881: a hand-off then left its row Queued with no
    /// batch to render it). Otherwise the batch's scheduler picks every
    /// Queued row up on its own, so that is a success (#1868). Logs the
    /// refusal or the hand-off; the caller holds the jobs lock.
    fn answer_handoff(&self) -> Result<StartClaim, String> {
        if self.clearing.load(Ordering::SeqCst) {
            log_markdown(crate::messages::render::HANDOFF_REFUSED_WHILE_CLEARING);
            return Err(crate::messages::RENDER_QUEUE_CLEARING.to_string());
        }
        if self.starting.load(Ordering::SeqCst) {
            return Ok(StartClaim::WaitForStart);
        }
        log_markdown(crate::messages::render::HANDED_TO_RUNNING_BATCH);
        Ok(StartClaim::HandedOff)
    }

    /// [`Self::claim_start`], looking again every [`START_SETTLE_POLL`] while
    /// it says to wait, and logging that once. `Some` is a claimed run;
    /// `None` a running batch that took the clip.
    pub(super) async fn claim_start_settled(
        &self,
        handoff: bool,
    ) -> Result<Option<(RenderConfig, usize)>, String> {
        let mut said_waiting = false;
        loop {
            match self.claim_start(handoff)? {
                StartClaim::Run(config, starting) => return Ok(Some((config, starting))),
                StartClaim::HandedOff => return Ok(None),
                StartClaim::WaitForStart => {
                    if !said_waiting {
                        log_markdown(crate::messages::render::HANDOFF_WAITS_FOR_START);
                        said_waiting = true;
                    }
                    tokio::time::sleep(START_SETTLE_POLL).await;
                }
            }
        }
    }

    /// The claimed Start passed its last refusal (the FFmpeg check) and will
    /// start its scheduler: a hand-off from now on is taken by that batch.
    pub(super) fn commit_start(&self) {
        self.starting.store(false, Ordering::SeqCst);
    }

    /// A Start refused after its claim gives the run back, in one jobs lock.
    /// A Clear Queue confirmed while it was checking is honoured now, as no
    /// row renders (#1885): returns how many rows that removed, `None` when
    /// none was pending.
    pub(super) fn release_start(&self) -> Option<usize> {
        let mut jobs = lock_or_recover(&self.jobs);
        self.starting.store(false, Ordering::SeqCst);
        self.is_rendering.store(false, Ordering::SeqCst);
        if !self.clearing.swap(false, Ordering::SeqCst) {
            return None;
        }
        let count = jobs.len();
        jobs.clear();
        Some(count)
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
