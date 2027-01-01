// studio/src-tauri/src/render_remove.rs
//
// Taking rows out of the render list: the Remove commands' own rows, Delete
// Take's, which come back when their take stays, and the counting every
// removal shares. A child module of `render_manager`, which owns the job list.

use super::{RenderJobRuntime, RenderManager, emit_jobs_snapshot, settle_batch_state};
use lock_recover::lock_or_recover;
use native::hlcr::config::RenderConfig;
use native::hlcr::take_cleanup::folder_key;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use tauri::AppHandle;

/// Delete Take's rows, kept while their takes are being deleted.
pub(crate) struct TakenRows {
    /// Each row in list order, with the id of the row before it that stayed.
    rows: Vec<(Option<String>, RenderJobRuntime)>,
    /// The Clear Queues honoured by then: one since would have taken them too.
    clears: usize,
    /// What Start needs of the batch they are from, which goes with the last
    /// row of the list (`settle_batch_state`).
    last_config: Option<RenderConfig>,
    recovery_gap: Option<String>,
}

/// The statuses of each take's rows, by its `folder_key`. Worked out once a
/// row, under the lock the whole list waits on: thousands of takes can be
/// deleted at once.
fn statuses_by_take(jobs: &[RenderJobRuntime]) -> HashMap<String, Vec<&str>> {
    let mut by_take: HashMap<String, Vec<&str>> = HashMap::new();
    for job in jobs {
        let key = folder_key(&job.clip.take_folder);
        by_take.entry(key).or_default().push(job.settled_status());
    }
    by_take
}

impl RenderManager {
    /// [`RenderManager::take_statuses`] of many takes, in their order.
    pub(crate) fn statuses_of_takes(&self, take_folders: &[String]) -> Vec<Vec<String>> {
        let jobs = lock_or_recover(&self.jobs);
        let by_take = statuses_by_take(&jobs);
        let of = |folder: &String| by_take.get(&folder_key(folder)).into_iter().flatten();
        take_folders
            .iter()
            .map(|folder| of(folder).map(|status| status.to_string()).collect())
            .collect()
    }

    /// Takes these takes' rows out of the list before their folders go to the
    /// Recycle Bin (#644), checking under the same lock that none is rendering,
    /// so a Reset can't start one in between. A queued row goes with the rest:
    /// the scheduler starts jobs under this lock too, so a job removed here
    /// never starts, which is how Delete Take pulls a take from the queue.
    /// Returns the rows, for [`Self::put_back_take_rows`].
    pub(crate) fn remove_take_rows(
        &self,
        app: &AppHandle,
        take_folders: &[String],
    ) -> Result<TakenRows, String> {
        let taken = self.take_rows_of(take_folders)?;
        settle_batch_state(self);
        emit_jobs_snapshot(app, &self.jobs);
        Ok(taken)
    }

    pub(super) fn take_rows_of(&self, take_folders: &[String]) -> Result<TakenRows, String> {
        let mut jobs = lock_or_recover(&self.jobs);
        let going: HashSet<String> = take_folders.iter().map(|f| folder_key(f)).collect();
        let by_take = statuses_by_take(&jobs);
        for folder in take_folders {
            let statuses = by_take
                .get(&folder_key(folder))
                .map_or(&[][..], Vec::as_slice);
            if let Some(refusal) = crate::take_delete_manager::refusal(folder, statuses) {
                return Err(refusal);
            }
        }
        let going = |j: &RenderJobRuntime| going.contains(&folder_key(&j.clip.take_folder));
        let mut rows = Vec::new();
        let mut stays_before = None;
        for job in jobs.iter() {
            if going(job) {
                rows.push((stays_before.clone(), job.clone()));
            } else {
                stays_before = Some(job.id.clone());
            }
        }
        self.remove_rows(&mut jobs, going);
        Ok(TakenRows {
            rows,
            clears: self.clears.load(Ordering::SeqCst),
            last_config: lock_or_recover(&self.last_config).clone(),
            recovery_gap: lock_or_recover(&self.recovery_gap).clone(),
        })
    }

    /// Lists the takes in `stayed` again, which could not be deleted, and
    /// returns the ones that got their rows back ([`Self::put_back`]).
    pub(crate) fn put_back_take_rows(
        &self,
        app: &AppHandle,
        taken: TakenRows,
        stayed: &[String],
    ) -> Vec<String> {
        let back = self.put_back(taken, stayed);
        emit_jobs_snapshot(app, &self.jobs);
        back
    }

    /// Puts the rows of `stayed` back where they were. A row that was queued
    /// comes back Cancelled: the user took its render off the queue with the
    /// delete, and a running batch would start it at once. The recovery file
    /// lost these rows with the delete; its next full write lists them as they
    /// are then. No row comes back once Clear Queue emptied the list, or is
    /// about to, nor one of a take that is listed again.
    pub(super) fn put_back(&self, taken: TakenRows, stayed: &[String]) -> Vec<String> {
        let mut jobs = lock_or_recover(&self.jobs);
        if self.clearing.load(Ordering::SeqCst)
            || self.clears.load(Ordering::SeqCst) != taken.clears
        {
            return Vec::new();
        }
        let listed: HashSet<String> = jobs
            .iter()
            .map(|j| folder_key(&j.clip.take_folder))
            .collect();
        let back: Vec<String> = stayed
            .iter()
            .filter(|folder| !listed.contains(&folder_key(folder)))
            .cloned()
            .collect();
        if back.is_empty() {
            return back;
        }
        let mut last_config = lock_or_recover(&self.last_config);
        if jobs.is_empty() && last_config.is_none() {
            *last_config = taken.last_config;
            *lock_or_recover(&self.recovery_gap) = taken.recovery_gap;
        }
        drop(last_config);
        let back_keys: HashSet<String> = back.iter().map(|f| folder_key(f)).collect();
        // Where a row goes whose neighbour left meanwhile. The last row goes in
        // first, so rows that stood together keep their order.
        let end = jobs.len();
        for (before, mut row) in taken.rows.into_iter().rev() {
            if !back_keys.contains(&folder_key(&row.clip.take_folder)) {
                continue;
            }
            if row.status == "Queued" {
                row.status = "Cancelled".to_string();
            }
            let at = before.map_or(Some(0), |id| {
                jobs.iter().position(|j| j.id == id).map(|i| i + 1)
            });
            jobs.insert(at.unwrap_or(end), row);
        }
        back
    }

    /// Takes the row `job_id` out of the list: refused for one there is none
    /// of, and for one whose render runs or has its end still to record.
    pub(super) fn remove_ended_row(&self, job_id: &str) -> Result<(), String> {
        let mut jobs = lock_or_recover(&self.jobs);
        let Some(job) = jobs.iter().find(|j| j.id == job_id) else {
            return Err(crate::messages::no_such_job(job_id));
        };
        if job.render_in_progress() {
            return Err(crate::messages::job_still_rendering(job_id));
        }
        self.remove_rows(&mut jobs, |j| j.id == job_id);
        Ok(())
    }

    /// [`Self::remove_ended_row`] for several rows: one it refuses stays and
    /// the rest go. Returns how many went.
    pub(super) fn remove_ended_rows(&self, job_ids: &[String]) -> usize {
        let mut jobs = lock_or_recover(&self.jobs);
        self.remove_rows(&mut jobs, |j| {
            !j.render_in_progress() && job_ids.contains(&j.id)
        })
    }

    /// The list's half of [`RenderManager::remove_idle_take_rows`].
    pub(super) fn drop_idle_take_rows(&self, take_folder: &str) -> Result<(), String> {
        let key = folder_key(take_folder);
        let mut jobs = lock_or_recover(&self.jobs);
        let statuses: Vec<&str> = jobs
            .iter()
            .filter(|j| j.is_of_take(&key))
            .map(RenderJobRuntime::settled_status)
            .collect();
        if let Some(refusal) = crate::take_cleanup_manager::busy_refusal(take_folder, &statuses) {
            return Err(refusal);
        }
        jobs.retain(|j| !j.is_of_take(&key));
        Ok(())
    }

    /// Takes the rows `remove` picks out of the list, under the jobs lock
    /// its caller holds, counting each Queued one in `cancels` as a cancel
    /// is counted (#2024). Returns how many went.
    pub(super) fn remove_rows(
        &self,
        jobs: &mut Vec<RenderJobRuntime>,
        remove: impl Fn(&RenderJobRuntime) -> bool,
    ) -> usize {
        let before = jobs.len();
        let queued = jobs
            .iter()
            .filter(|j| j.status == "Queued" && remove(j))
            .count();
        self.cancels.fetch_add(queued, Ordering::SeqCst);
        jobs.retain(|j| !remove(j));
        before - jobs.len()
    }
}
