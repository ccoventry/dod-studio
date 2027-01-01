// studio/src-tauri/src/render_remove.rs
//
// Taking rows out of the render list: the Remove commands' own rows, those of
// a take that is deleted, and the counting every removal shares. A child module of `render_manager`, which
// owns the job list.

use super::{RenderJobRuntime, RenderManager};
use lock_recover::lock_or_recover;
use native::hlcr::take_cleanup::folder_key;
use std::sync::atomic::Ordering;

impl RenderManager {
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

    /// The list's half of [`RenderManager::remove_take_rows`].
    pub(super) fn drop_take_rows(&self, take_folders: &[String]) -> Result<(), String> {
        let mut jobs = lock_or_recover(&self.jobs);
        let keys: Vec<String> = take_folders.iter().map(|f| folder_key(f)).collect();
        for (folder, key) in take_folders.iter().zip(&keys) {
            let statuses: Vec<&str> = jobs
                .iter()
                .filter(|j| j.is_of_take(key))
                .map(RenderJobRuntime::settled_status)
                .collect();
            if let Some(refusal) = crate::take_delete_manager::refusal(folder, &statuses) {
                return Err(refusal);
            }
        }
        self.remove_rows(&mut jobs, |j| keys.iter().any(|key| j.is_of_take(key)));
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
