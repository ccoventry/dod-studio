//! Sends files and folders to the Recycle Bin, so a wrong click can be undone
//! from Explorer (Delete Take #644, the Demo Auditor's Duplicates #844).

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use super::file_presence::{FilePresence, FolderLook};

/// Paths handed to the shell in one call. One call per path costs a shell
/// operation each, which for a thousand duplicate demos adds up to minutes.
const BATCH: usize = 50;

/// Sends `paths` to the Recycle Bin, in batches, and returns one entry per
/// path: `None` when it went (or was already gone), else why it didn't. One
/// whose drive isn't connected any more didn't: it is still on it.
/// `on_progress` gets how many paths have been handled so far after each
/// batch, on the caller's thread.
///
/// On a fresh thread: `trash` initialises COM apartment-threaded on whatever
/// thread calls it and panics if that thread already chose the other model,
/// which a reused worker thread may have. A panic aborts a release build.
pub fn recycle(paths: Vec<PathBuf>, mut on_progress: impl FnMut(usize)) -> Vec<Option<String>> {
    let total = paths.len();
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let mut outcome = vec![None; paths.len()];
        for (batch_idx, batch) in paths.chunks(BATCH).enumerate() {
            // A failed batch may have moved some of its paths before it
            // stopped: go one by one, and count a path already gone as done.
            if trash::delete_all(batch).is_err() {
                let mut presence = FilePresence::new();
                for (i, path) in batch.iter().enumerate() {
                    outcome[batch_idx * BATCH + i] = recycle_one(path, &mut presence);
                }
            }
            let _ = tx.send(batch_idx * BATCH + batch.len());
        }
        outcome
    });
    for done in rx {
        on_progress(done);
    }
    worker.join().unwrap_or_else(|_| {
        vec![Some("the Recycle Bin call stopped unexpectedly".to_string()); total]
    })
}

/// [`recycle`] for one path, on the thread that calls Windows.
fn recycle_one(path: &Path, presence: &mut FilePresence) -> Option<String> {
    if path.symlink_metadata().is_ok() {
        return trash::delete(path).err().map(|e| e.to_string());
    }
    (presence.look_at_folder(path) != FolderLook::Gone)
        .then(|| crate::messages::take_delete::OUT_OF_REACH.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    #[test]
    fn a_path_already_gone_counts_as_done_and_progress_reaches_the_end() {
        let gone = std::env::temp_dir().join(format!("recycle_gone_{}.dem", std::process::id()));
        let mut seen = vec![];
        let outcome = recycle(vec![gone.clone(), gone], |done| seen.push(done));
        assert_eq!(outcome, [None, None]);
        assert_eq!(seen, [2]);
    }

    /// A stick pulled out as its takes go: they are all still on it.
    #[test]
    fn a_path_on_a_drive_that_went_is_not_in_the_bin() {
        let dir = Scratch::new("recycle_drive_went");
        let (drive, captures) = (dir.join("drive"), dir.join("captures"));
        std::fs::create_dir_all(drive.join("session/block")).unwrap();
        std::fs::write(drive.join("a.dem"), b"demo").unwrap();
        crate::sys::file_presence::link_folder(&captures, &drive);
        std::fs::rename(&drive, dir.join("unplugged")).unwrap();
        let there_before = vec![captures.join("session/block"), captures.join("a.dem")];
        let outcome = recycle(there_before, |_| {});
        assert!(outcome.iter().all(Option::is_some), "{outcome:?}");
    }

    #[test]
    fn nothing_to_recycle_reports_nothing() {
        let mut seen = vec![];
        assert!(recycle(vec![], |done| seen.push(done)).is_empty());
        assert!(seen.is_empty());
    }
}
