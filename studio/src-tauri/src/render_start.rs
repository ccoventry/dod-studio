// studio/src-tauri/src/render_start.rs
//
// How a render batch starts (the claim, a hand-off waiting on another Start,
// that Start's commit or refusal) and how rows go back to Queued, and what
// each does to the crash-recovery file (#1690). A child module of `render_manager`,
// which owns the job list; the file's own format and writes are in
// `render_autosave.rs`.

use super::autosave::{
    autosave_path, is_stub_clip, settle_unwanted_in_autosave_to, stub_needs_scan,
    sync_idle_autosave_to, write_autosave_to, write_running_autosave_to,
};
use super::{RenderJobRuntime, RenderManager, is_terminal, requeue, settle_batch_state_to};
use lock_recover::lock_or_recover;
use native::hlcr::config::RenderConfig;
use native::log_markdown;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// How often a hand-off looks again while another Start checks FFmpeg: that
/// check reads a few files, so a hand-off waits a few passes at most.
const START_SETTLE_POLL: Duration = Duration::from_millis(16);

/// The longest a hand-off waits for another Start's FFmpeg check before it
/// gives up with a message: Render While Capturing queues its clips one after
/// another, so a wait holds up every clip behind it. The check stats a file
/// and walks PATH, which a drive that has to spin up can stretch to seconds.
pub(super) const HANDOFF_WAIT_LIMIT: Duration = Duration::from_secs(30);

/// What a Start's claim came to.
#[derive(Debug)]
pub(super) enum StartClaim {
    /// The run is claimed: start a batch with this config and row count.
    Run(RenderConfig, usize),
    /// A batch already runs and takes the clip; nothing to start.
    HandedOff,
    /// Another Start holds the run but may still be refused: a hand-off asks
    /// again once that Start is committed or refused (#1881). Today only a
    /// FFmpeg check whose blocking task panicked or was cancelled (a
    /// `JoinError`) refuses a claimed Start; a missing FFmpeg does not (it
    /// falls back, or the render fails on its own). The wait guards any
    /// refusal step a later change puts between the claim and the commit.
    /// `clears` is the Clear Queues honoured so far, read under the same
    /// lock, so a clear honoured just after it counts as one (#1881 review).
    WaitForStart { clears: usize },
}

/// Who asks for a Start: the Render tab's button, or a hand-off right after
/// its own queue: Render While Capturing's, the Clips page's (#2011) or
/// "Finish clips automatically"'s (#2023). A hand-off carries the Clear Queue,
/// batches-ended and cancel counts of the queue it just made (#2024).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StartBy {
    Plain,
    Handoff {
        clears_seen: Option<usize>,
        ends_seen: Option<usize>,
        cancels_seen: Option<usize>,
    },
}

impl StartBy {
    /// From `start_queued_render`'s arguments: a hand-off, or the button's.
    /// The counts are a hand-off's only.
    pub(super) fn from_command(
        handoff: Option<bool>,
        clears_seen: Option<usize>,
        ends_seen: Option<usize>,
        cancels_seen: Option<usize>,
    ) -> Self {
        if handoff == Some(true) {
            StartBy::Handoff {
                clears_seen,
                ends_seen,
                cancels_seen,
            }
        } else {
            StartBy::Plain
        }
    }

    fn is_handoff(self) -> bool {
        matches!(self, StartBy::Handoff { .. })
    }
}

/// A claimed run, from `claim_start_settled` (#1881 review). [`Self::commit`]
/// it once the Start can no longer be refused; dropped without a commit (an
/// error, an early return) it gives the run back, so no path can leave a
/// claimed Start behind and every later hand-off waiting on it.
pub(super) struct StartGuard<'a> {
    manager: &'a RenderManager,
    /// The recovery file, removed with the batch state when the guard
    /// honours a Clear Queue: `autosave_path()` in the app, a scratch file
    /// in a test, so a test never touches the app data folder.
    autosave: &'a Path,
    /// Sends the emptied list to the page when the guard honours a Clear
    /// Queue. A callback, not the app handle, so the tests build no app
    /// runtime (which needs the app's manifest to load).
    send_list: &'a (dyn Fn() + Send + Sync),
    armed: bool,
}

/// Proof that a claimed Start was committed: the scheduler takes one, so no
/// batch can start from a claim that was given back (#1881 review).
pub(super) struct Committed(());

impl StartGuard<'_> {
    /// The Start goes ahead and starts its scheduler. Refused when a Clear
    /// Queue was confirmed while it checked: the list is emptied now and no
    /// batch starts (no recovery file, wake lock or scheduler), as at a
    /// refusal, and the message says the list was emptied.
    pub(super) fn commit(mut self) -> Result<Committed, String> {
        self.armed = false;
        let Some(count) = self.manager.commit_start() else {
            return Ok(Committed(()));
        };
        log_markdown(&crate::messages::render::cleared_at_start_commit(count));
        self.close_emptied_batch();
        Err(crate::messages::RENDER_START_EMPTIED_BY_CLEAR.to_string())
    }

    /// After the guard emptied the list: resets the batch state and removes
    /// the recovery file (`settle_batch_state_to`), then sends the empty
    /// list to the page.
    fn close_emptied_batch(&self) {
        settle_batch_state_to(self.manager, self.autosave);
        (self.send_list)();
    }
}

impl Drop for StartGuard<'_> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if let Some(count) = self.manager.release_start() {
            log_markdown(&crate::messages::render::cleared_after_refused_start(count));
            self.close_emptied_batch();
        }
    }
}

impl RenderManager {
    /// Claims the run for a Start, in one jobs lock, and says what it runs
    /// with and how many rows it starts. A batch that already runs refuses
    /// it, unless `handoff` (from one that has just queued its takes): see [`Self::answer_handoff`]. Refused (and nothing claimed)
    /// when no config is known. A claim clears any Clear Queue mark, so none
    /// can reach the batch it starts (#1885). Writes nothing, so a Start that
    /// a later step refuses leaves no file (`write_start_autosave` is the
    /// step after); that Start gives the run back with [`Self::release_start`].
    /// The log line is written once the lock is released.
    pub(super) fn claim_start(&self, handoff: bool) -> Result<StartClaim, String> {
        let (claim, line) = self.decide_claim(handoff);
        if let Some(line) = line {
            log_markdown(line);
        }
        claim
    }

    /// [`Self::claim_start`]'s decision under the jobs lock, with the line to
    /// log for it.
    fn decide_claim(&self, handoff: bool) -> (Result<StartClaim, String>, Option<&'static str>) {
        let jobs = lock_or_recover(&self.jobs);
        if self.is_rendering.load(Ordering::SeqCst) {
            if handoff {
                return self.answer_handoff();
            }
            return (
                Err(crate::messages::RENDER_BATCH_ALREADY_IN_PROGRESS.to_string()),
                Some(crate::messages::render::START_REJECTED),
            );
        }
        let (config, starting) = match self.start_config(&jobs) {
            Ok(run) => run,
            Err(e) => return (Err(e), None),
        };
        self.is_rendering.store(true, Ordering::SeqCst);
        self.starting.store(true, Ordering::SeqCst);
        self.clearing.store(false, Ordering::SeqCst);
        (Ok(StartClaim::Run(config, starting)), None)
    }

    /// A hand-off while the run is held. With Clear Queue stopping the batch
    /// it is refused with a message the user sees, since the clip's row goes
    /// with the rest (#1881). While the Start that holds the run may still be
    /// refused it waits (`StartClaim::WaitForStart`). Otherwise the batch's
    /// scheduler picks every Queued row up on its own, so that is a success
    /// (#1868). The caller holds the jobs lock and logs the line returned.
    fn answer_handoff(&self) -> (Result<StartClaim, String>, Option<&'static str>) {
        if self.clearing.load(Ordering::SeqCst) {
            return (
                Err(crate::messages::RENDER_QUEUE_CLEARING.to_string()),
                Some(crate::messages::render::HANDOFF_REFUSED_WHILE_CLEARING),
            );
        }
        if self.starting.load(Ordering::SeqCst) {
            let clears = self.clears.load(Ordering::SeqCst);
            return (Ok(StartClaim::WaitForStart { clears }), None);
        }
        (
            Ok(StartClaim::HandedOff),
            Some(crate::messages::render::HANDED_TO_RUNNING_BATCH),
        )
    }

    /// [`Self::claim_start`], looking again every [`START_SETTLE_POLL`] while
    /// it says to wait, for at most [`HANDOFF_WAIT_LIMIT`] (then refused with
    /// a message). Logs when a wait starts and how long it took. `Some` is a
    /// claimed run, with the guard that gives it back unless committed;
    /// `None` a running batch that took the clip, or one that took it and
    /// has ended since the hand-off's queue (#2024). A list the guard empties
    /// takes the recovery file at `autosave` with it, and `send_list` sends
    /// it to the page. A hand-off's refusal goes through
    /// [`Self::cleared_since_queue`], so a Clear Queue since its queue is
    /// said in Clear Queue's words (#2011, #2023).
    pub(super) async fn claim_start_settled<'a>(
        &'a self,
        by: StartBy,
        autosave: &'a Path,
        send_list: &'a (dyn Fn() + Send + Sync),
    ) -> Result<Option<(StartGuard<'a>, RenderConfig, usize)>, String> {
        let claimed = self
            .claim_settled(by.is_handoff(), autosave, send_list)
            .await;
        match by {
            StartBy::Handoff {
                clears_seen,
                ends_seen,
                cancels_seen,
            } => match claimed {
                Err(e) if self.taken_by_ended_batch(&e, clears_seen, ends_seen, cancels_seen) => {
                    log_markdown(crate::messages::render::HANDOFF_TAKEN_BY_ENDED_BATCH);
                    Ok(None)
                }
                claimed => claimed.map_err(|e| {
                    self.cleared_since_queue(
                        e,
                        clears_seen,
                        crate::messages::render::HANDOFF_EMPTIED_BY_CLEAR,
                    )
                }),
            },
            StartBy::Plain => claimed,
        }
    }

    /// [`Self::claim_start_settled`]'s loop, before a hand-off's refusal is
    /// worded.
    async fn claim_settled<'a>(
        &'a self,
        handoff: bool,
        autosave: &'a Path,
        send_list: &'a (dyn Fn() + Send + Sync),
    ) -> Result<Option<(StartGuard<'a>, RenderConfig, usize)>, String> {
        let mut waiting: Option<(tokio::time::Instant, usize)> = None;
        loop {
            let claim = self.claim_start(handoff);
            if let Some((since, clears)) = waiting
                && !matches!(claim, Ok(StartClaim::WaitForStart { .. }))
            {
                log_markdown(&crate::messages::render::handoff_waited(
                    since.elapsed().as_millis(),
                ));
                if self.clears.load(Ordering::SeqCst) != clears {
                    return Err(self.refuse_cleared_handoff(claim, autosave, send_list));
                }
            }
            match claim? {
                StartClaim::Run(config, starting) => {
                    let guard = self.start_guard(autosave, send_list);
                    return Ok(Some((guard, config, starting)));
                }
                StartClaim::HandedOff => return Ok(None),
                StartClaim::WaitForStart { clears } => {
                    let (since, _) = *waiting.get_or_insert_with(|| {
                        log_markdown(crate::messages::render::HANDOFF_WAITS_FOR_START);
                        (tokio::time::Instant::now(), clears)
                    });
                    if since.elapsed() >= HANDOFF_WAIT_LIMIT {
                        log_markdown(&crate::messages::render::handoff_wait_gave_up(
                            since.elapsed().as_millis(),
                        ));
                        return Err(crate::messages::handoff_wait_timed_out(
                            HANDOFF_WAIT_LIMIT.as_secs(),
                        ));
                    }
                    tokio::time::sleep(START_SETTLE_POLL).await;
                }
            }
        }
    }

    /// The refusal of a Start made right after its caller's own queue (a
    /// hand-off), as the user should read
    /// it. Finding nothing queued once a Clear Queue was honoured after that
    /// queue (`clears_seen`, from its summary) means the clear took those
    /// rows: that is Clear Queue's refusal in its own words, as when the
    /// clear lands during the Start, not "scan for takes first" (#2011,
    /// #2023), and `line` goes to the activity log saying the takes are kept.
    /// Any other refusal is returned as it is, with nothing logged.
    pub(super) fn cleared_since_queue(
        &self,
        error: String,
        clears_seen: Option<usize>,
        line: &str,
    ) -> String {
        let cleared_since =
            clears_seen.is_some_and(|seen| self.clears.load(Ordering::SeqCst) != seen);
        if !cleared_since || error != crate::messages::NOTHING_QUEUED_TO_RENDER {
            return error;
        }
        log_markdown(line);
        crate::messages::RENDER_START_EMPTIED_BY_CLEAR.to_string()
    }

    /// Whether a hand-off refused with nothing queued had its clip's row
    /// taken by a batch that has ended since its queue (`ends_seen`, from the
    /// queue's summary). A batch ends only once no row is Queued, and the
    /// summary names the count only when the queue left a row of the clip
    /// Queued or Rendering, so that row went to the batch: the success a
    /// hand-off to a running batch is, not "the render didn't start" (#2024).
    /// Taken is not rendered: a render that failed says so on its own row.
    /// A Clear Queue since the queue (`clears_seen`) took the row instead,
    /// and keeps its own refusal; so does a cancel or a Queued row taken out
    /// since it (`cancels_seen`), which may have been the clip's own row.
    pub(super) fn taken_by_ended_batch(
        &self,
        error: &str,
        clears_seen: Option<usize>,
        ends_seen: Option<usize>,
        cancels_seen: Option<usize>,
    ) -> bool {
        let ended_since =
            ends_seen.is_some_and(|seen| self.batches_ended.load(Ordering::SeqCst) != seen);
        let cleared_since =
            clears_seen.is_some_and(|seen| self.clears.load(Ordering::SeqCst) != seen);
        let cancelled_since =
            cancels_seen.is_none_or(|seen| self.cancels.load(Ordering::SeqCst) != seen);
        ended_since
            && !cleared_since
            && !cancelled_since
            && error == crate::messages::NOTHING_QUEUED_TO_RENDER
    }

    /// The guard for a run this caller just claimed.
    fn start_guard<'a>(
        &'a self,
        autosave: &'a Path,
        send_list: &'a (dyn Fn() + Send + Sync),
    ) -> StartGuard<'a> {
        StartGuard {
            manager: self,
            autosave,
            send_list,
            armed: true,
        }
    }

    /// A hand-off whose wait saw a Clear Queue empty the list: its own row
    /// went with it, whatever `claim` says (a scan may have added rows
    /// since), so it is the Clear Queue refusal (#1881 review). A run it
    /// claimed is given back through the guard, which also closes a list a
    /// second Clear Queue emptied meanwhile. Logs the refusal once (a claim
    /// refused for a pending clear has logged it already) and returns it.
    pub(super) fn refuse_cleared_handoff<'a>(
        &'a self,
        claim: Result<StartClaim, String>,
        autosave: &'a Path,
        send_list: &'a (dyn Fn() + Send + Sync),
    ) -> String {
        let refusal = crate::messages::RENDER_QUEUE_CLEARING.to_string();
        match claim {
            Ok(StartClaim::Run(..)) => drop(self.start_guard(autosave, send_list)),
            Err(e) if e == refusal => return refusal,
            _ => {}
        }
        log_markdown(crate::messages::render::HANDOFF_REFUSED_WHILE_CLEARING);
        refusal
    }

    /// The claimed Start passed its last refusal (the FFmpeg check). With no
    /// Clear Queue pending it keeps the run, and a hand-off from now on is
    /// taken by its batch: returns `None`. With one pending (confirmed while
    /// it checked) the list is emptied and the run given back in the same
    /// jobs lock, so no batch starts only to be cancelled: returns how many
    /// rows went.
    pub(super) fn commit_start(&self) -> Option<usize> {
        let mut jobs = lock_or_recover(&self.jobs);
        self.starting.store(false, Ordering::SeqCst);
        if !self.clearing.load(Ordering::SeqCst) {
            return None;
        }
        self.is_rendering.store(false, Ordering::SeqCst);
        Some(self.empty_for_clear(&mut jobs))
    }

    /// A Start refused after its claim gives the run back, in one jobs lock.
    /// A Clear Queue confirmed while it was checking is honoured now, as no
    /// row renders (#1885): returns how many rows that removed, `None` when
    /// none was pending.
    pub(super) fn release_start(&self) -> Option<usize> {
        let mut jobs = lock_or_recover(&self.jobs);
        self.starting.store(false, Ordering::SeqCst);
        self.is_rendering.store(false, Ordering::SeqCst);
        if !self.clearing.load(Ordering::SeqCst) {
            return None;
        }
        Some(self.empty_for_clear(&mut jobs))
    }

    /// Writes the recovery file from the rows as they are, as the last step
    /// before the scheduler starts. A batch that Retry, Reset or a recovery
    /// brought back after an earlier batch ended has none (that batch's end
    /// removed it), and Start is where every way of rendering passes.
    /// Skipped when a Clear Queue was confirmed after the commit (during the
    /// make-room cleanup): that Clear Queue already dropped the file (#1904),
    /// and writing it now would offer the cleared batch back if Studio closed
    /// before its renders stopped. Checked under the jobs lock the mark is
    /// set under.
    pub(super) fn write_start_autosave(&self, config: &RenderConfig) {
        self.write_start_autosave_to(&autosave_path(), config);
    }

    pub(super) fn write_start_autosave_to(&self, path: &Path, config: &RenderConfig) {
        let jobs = lock_or_recover(&self.jobs);
        if self.clearing.load(Ordering::SeqCst) {
            return;
        }
        write_autosave_to(path, &self.render_session, &jobs, config);
    }

    /// Puts the rows `wanted` picks back to Queued and returns each one's
    /// status before. While a batch runs, the recovery file follows in the
    /// same jobs lock: a row it holds as Completed would otherwise come back
    /// finished after a crash, and the scheduler's end-of-batch check cannot
    /// slip in between, as it takes the same lock. A Start still checking
    /// FFmpeg is no batch yet: one that goes on writes every row itself
    /// ([`Self::write_start_autosave`]), and one refused would leave the file
    /// behind (#2273). With no batch running, a
    /// held file that has rows left to render follows too, or an Error row put
    /// back here would come back from it as Error (#1730). One with none left
    /// (a scan into a recovered batch whose takes were all rendered before) is
    /// offered to nobody and stays so until Start. A row saved without its take
    /// can't render before a scan fills it in, so Start asks for one, as after
    /// a recovery with such a row.
    ///
    /// Refused, with nothing changed, while Clear Queue stops the batch: the
    /// row would only be cancelled again and cleared with the rest, as a scan
    /// and a hand-off are refused then too (#1881 review).
    pub(super) fn requeue_rows(
        &self,
        autosave: &Path,
        wanted: impl Fn(&RenderJobRuntime) -> bool,
    ) -> Result<Vec<String>, String> {
        let mut jobs = lock_or_recover(&self.jobs);
        if self.clearing.load(Ordering::SeqCst) {
            drop(jobs);
            log_markdown(crate::messages::render::REQUEUE_REFUSED_WHILE_CLEARING);
            return Err(crate::messages::RENDER_QUEUE_CLEARING.to_string());
        }
        let mut previous = Vec::new();
        let mut scan_first = None;
        for job in jobs.iter_mut().filter(|j| wanted(j)) {
            previous.push(job.status.clone());
            requeue(job);
            if is_stub_clip(&job.clip) {
                scan_first = Some(stub_needs_scan(&job.clip.base_name));
            }
        }
        if previous.is_empty() {
            return Ok(previous);
        }
        let runs_batch =
            self.is_rendering.load(Ordering::SeqCst) && !self.starting.load(Ordering::SeqCst);
        if runs_batch {
            let config = lock_or_recover(&self.last_config).clone();
            if let Some(config) = &config {
                write_running_autosave_to(autosave, &self.render_session, &jobs, config);
            }
            return Ok(previous);
        }
        let offered = lock_or_recover(&self.render_session)
            .as_ref()
            .is_some_and(|s| s.jobs.iter().any(|rj| rj.is_left_to_render()));
        if offered {
            sync_idle_autosave_to(autosave, &self.render_session, &jobs);
        }
        if scan_first.is_some() {
            *lock_or_recover(&self.recovery_gap) = scan_first;
        }
        Ok(previous)
    }

    /// [`Self::requeue_rows`] for the rows `wanted` picks whose run ended,
    /// which is what a reset may start over. A second click can come after
    /// the scheduler started the row the first one reset: put back too, its
    /// FFmpeg would run on with nothing able to cancel it, beside a new one.
    /// A row whose render has yet to be recorded as ended is left alone too:
    /// that record would close the new render's attempt instead (#2273).
    pub(super) fn reset_ended_rows(
        &self,
        autosave: &Path,
        wanted: impl Fn(&RenderJobRuntime) -> bool,
    ) -> Result<Vec<String>, String> {
        self.requeue_rows(autosave, |j| {
            wanted(j) && is_terminal(j) && !j.render_in_progress()
        })
    }

    /// After rows were cancelled or removed: with no batch running, the file
    /// follows the list (a cancelled row's entry reads Cancelled, a removed
    /// row has none), and goes when nothing is left to render (for a batch
    /// Studio holds; with none, an earlier run's file is left as it is,
    /// #2356), so a batch the user trimmed or cancelled is not offered back
    /// at the next start. While a batch runs, the cancelled rows' entries read
    /// Cancelled and the removed rows' leave the file, so a close or crash
    /// before the batch ends does not queue them again (#1916, #1730, #2248),
    /// and the scheduler's own end removes the file.
    pub(super) fn sync_idle_autosave_to(&self, path: &Path) {
        let jobs = lock_or_recover(&self.jobs);
        self.sync_autosave_of(path, &jobs);
    }

    /// [`Self::sync_idle_autosave_to`] under the jobs lock its caller holds.
    fn sync_autosave_of(&self, path: &Path, jobs: &[RenderJobRuntime]) {
        if self.is_rendering.load(Ordering::SeqCst) {
            settle_unwanted_in_autosave_to(path, &self.render_session, jobs);
            return;
        }
        sync_idle_autosave_to(path, &self.render_session, jobs);
    }

    /// Cancels the rows `pick` picks (`cancel_row`: a Queued one becomes
    /// Cancelled, a Rendering one is asked to stop) and brings the recovery
    /// file in line in the same jobs-lock hold, the owner's call on #1916, so
    /// Studio closing between the two cannot leave a cancelled row to be
    /// offered back. The Cancel commands all come through here. Returns how
    /// many rows were cancelled, and how many of those were Queued.
    pub(super) fn cancel_rows_to(
        &self,
        path: &Path,
        pick: impl Fn(&RenderJobRuntime) -> bool,
    ) -> (usize, usize) {
        let mut jobs = lock_or_recover(&self.jobs);
        let (mut cancelled, mut queued) = (0, 0);
        for job in jobs.iter_mut().filter(|j| pick(j)) {
            if let Some(was_queued) = self.cancel_row(job) {
                cancelled += 1;
                queued += usize::from(was_queued);
            }
        }
        if cancelled > 0 {
            self.sync_autosave_of(path, &jobs);
        }
        (cancelled, queued)
    }
}
