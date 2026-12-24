//! Sends files and folders to the Recycle Bin, so a wrong click can be undone
//! from Explorer (Delete Take #644, the Demo Auditor's Duplicates #844).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

/// Paths handed to the shell in one call. One call per path costs a shell
/// operation each, which for a thousand duplicate demos adds up to minutes.
const BATCH: usize = 50;

/// What became of one path handed to [`recycle_until`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recycled {
    /// It went, or was already gone.
    Gone,
    /// It didn't, and why.
    Failed(String),
    /// Cancelled before its batch: it is where it was.
    NotReached,
}

/// Sends `paths` to the Recycle Bin, in batches, and returns one entry per
/// path: `None` when it went (or was already gone), else why it didn't.
/// `on_progress` gets how many paths have been handled so far after each
/// batch, on the caller's thread.
pub fn recycle(paths: Vec<PathBuf>, on_progress: impl FnMut(usize)) -> Vec<Option<String>> {
    recycle_until(paths, &AtomicBool::new(false), on_progress)
        .into_iter()
        .map(|sent| match sent {
            Recycled::Failed(why) => Some(why),
            Recycled::Gone | Recycled::NotReached => None,
        })
        .collect()
}

/// [`recycle`] that stops before the next batch once `cancel` is set.
///
/// On a fresh thread: `trash` initialises COM apartment-threaded on whatever
/// thread calls it and panics if that thread already chose the other model,
/// which a reused worker thread may have. A panic aborts a release build.
pub fn recycle_until(
    paths: Vec<PathBuf>,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(usize),
) -> Vec<Recycled> {
    let total = paths.len();
    let (tx, rx) = mpsc::channel();
    std::thread::scope(|scope| {
        let worker = scope.spawn(move || {
            let mut outcome = vec![Recycled::NotReached; paths.len()];
            for (batch_idx, batch) in paths.chunks(BATCH).enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let start = batch_idx * BATCH;
                outcome[start..start + batch.len()].fill(Recycled::Gone);
                // A failed batch may have moved some of its paths before it
                // stopped: go one by one, and count a path already gone as done.
                if trash::delete_all(batch).is_err() {
                    for (i, path) in batch.iter().enumerate() {
                        if path.symlink_metadata().is_ok()
                            && let Err(e) = trash::delete(path)
                        {
                            outcome[start + i] = Recycled::Failed(e.to_string());
                        }
                    }
                }
                let _ = tx.send(start + batch.len());
            }
            outcome
        });
        for done in rx {
            on_progress(done);
        }
        worker.join().unwrap_or_else(|_| {
            let why = "the Recycle Bin call stopped unexpectedly".to_string();
            vec![Recycled::Failed(why); total]
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_already_gone_counts_as_done_and_progress_reaches_the_end() {
        let gone = std::env::temp_dir().join(format!("recycle_gone_{}.dem", std::process::id()));
        let mut seen = vec![];
        let outcome = recycle(vec![gone.clone(), gone], |done| seen.push(done));
        assert_eq!(outcome, [None, None]);
        assert_eq!(seen, [2]);
    }

    #[test]
    fn a_cancel_leaves_the_batches_after_it() {
        let dir = crate::test_support::Scratch::new("recycle_stop");
        let gone = dir.join("gone.dem");
        let cancel = AtomicBool::new(true);
        let outcome = recycle_until(vec![gone.clone()], &cancel, |_| {});
        assert_eq!(outcome, [Recycled::NotReached]);
        cancel.store(false, Ordering::Relaxed);
        assert_eq!(recycle_until(vec![gone], &cancel, |_| {}), [Recycled::Gone]);
    }

    #[test]
    fn nothing_to_recycle_reports_nothing() {
        let mut seen = vec![];
        assert!(recycle(vec![], |done| seen.push(done)).is_empty());
        assert!(seen.is_empty());
    }
}
