//! The Cancel of a download a click starts (Get WADs, a map download,
//! #1616; the HD page's tool download and build, #1712). Each download
//! carries a job id the frontend makes
//! (`download_progress.js` `downloadJobId`), and a Cancel stores that id
//! rather than setting a flag the download clears when it starts: a Cancel
//! that reaches the backend before the download does still counts, and one
//! that comes after it ended matches no later job.

use std::sync::atomic::{AtomicU64, Ordering};

/// The last job a Cancel was pressed on, for one kind of download.
pub(crate) struct CancelledJob(AtomicU64);

impl CancelledJob {
    /// No job cancelled yet; the frontend never makes job 0.
    pub(crate) const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    pub(crate) fn cancel(&self, job: u64) {
        self.0.store(job, Ordering::SeqCst);
    }

    pub(crate) fn is_cancelled(&self, job: u64) -> bool {
        job != 0 && self.0.load(Ordering::SeqCst) == job
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancel_stored_before_the_job_starts_still_cancels_it() {
        let cancelled = CancelledJob::new();
        cancelled.cancel(7);
        assert!(cancelled.is_cancelled(7));
    }

    #[test]
    fn a_cancel_never_reaches_the_next_job_or_an_unset_one() {
        let cancelled = CancelledJob::new();
        assert!(!cancelled.is_cancelled(0));
        assert!(!cancelled.is_cancelled(7));
        cancelled.cancel(7);
        assert!(!cancelled.is_cancelled(8));
        cancelled.cancel(8);
        assert!(!cancelled.is_cancelled(7));
    }
}
