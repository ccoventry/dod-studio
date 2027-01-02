// batch_owner.rs
// Which Studio has a capture batch in hand.
//
// A second Studio window can be started while the first one runs a batch. The
// batch's manifest reads "planned" all that time, which is also how a batch
// Studio stopped watching looks (`batch_catch_up`), so the second window's
// start-up check wrote the first one's batch off as finished. The Studio that
// has a batch in hand therefore holds a lock on a file beside its manifest,
// which Windows lets go of however that Studio ends.

use native::log_markdown;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a file is left alone by [`sweep`]: [`claim`] makes a lock first and
/// locks it after, so one nobody holds may be about to be locked, and a temp
/// file may be about to get its name.
const JUST_MADE: Duration = Duration::from_secs(60);

/// A batch this Studio has in hand, until dropped.
pub(crate) struct BatchOwner {
    /// Open and locked. `None` when the file couldn't be locked: the batch
    /// goes on, as before there was one.
    lock: Option<(File, PathBuf)>,
}

/// Takes the batch `session_id`, whose manifest is in `dir`, in hand: `None`
/// while another Studio has it.
pub(crate) fn claim(dir: &Path, session_id: &str) -> Option<BatchOwner> {
    let path = crate::manifest_file::path_in(dir, session_id).with_extension("lock");
    let opened = std::fs::create_dir_all(dir).and_then(|()| {
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
    });
    let locked = opened.and_then(|file| match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    });
    match locked {
        Ok(Some(file)) => Some(BatchOwner {
            lock: Some((file, path)),
        }),
        Ok(None) => None,
        Err(e) => {
            log_markdown(&crate::messages::batch::batch_not_locked(path.display(), e));
            Some(BatchOwner { lock: None })
        }
    }
}

/// Removes the lock files in `dir` nobody holds: a Studio that crashed leaves
/// its own, and a batch that is never caught up on (a Test Capture, a
/// manifest since deleted) would keep it for good. So does a power cut in the
/// middle of a write with its temp file (`native::utils::file_replace`).
pub(crate) fn sweep(dir: &Path) {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    for path in entries.map(|e| e.path()).filter(|p| !just_made(p)) {
        match path.extension().and_then(|x| x.to_str()) {
            // Dropped at once, which removes the file.
            Some("lock") => drop(path.file_stem().and_then(|id| claim(dir, id.to_str()?))),
            // One that stays is tried again at the next start.
            Some("tmp") => drop(std::fs::remove_file(&path)),
            _ => {}
        }
    }
}

fn just_made(file: &Path) -> bool {
    let modified = file.metadata().and_then(|m| m.modified());
    modified.is_ok_and(|at| at.elapsed().is_ok_and(|age| age < JUST_MADE))
}

impl Drop for BatchOwner {
    fn drop(&mut self) {
        // Removed before the lock goes, so it isn't another Studio's by then.
        if let Some((_file, path)) = &self.lock {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    #[test]
    fn a_batch_is_in_one_hand_at_a_time() {
        let dir = Scratch::new("batch_owner");
        let first = claim(&dir, "session_a").expect("nobody has it");
        assert!(claim(&dir, "session_a").is_none());
        assert!(claim(&dir, "session_b").is_some());
        drop(first);
        assert!(claim(&dir, "session_a").is_some());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_sweep_removes_only_the_locks_and_temp_files_nobody_uses() {
        let dir = Scratch::new("batch_owner_sweep");
        let _held = claim(&dir, "session_a").expect("nobody has it");
        std::fs::write(dir.path().join("session_b.json"), b"{}").unwrap();
        // What a crash left, and what another window has just made.
        let old = std::time::SystemTime::now() - 2 * JUST_MADE;
        for name in ["session_b.lock", "session_b.json.42-0.tmp"] {
            let left_behind = File::create(dir.path().join(name)).unwrap();
            left_behind.set_modified(old).unwrap();
        }
        std::fs::write(dir.path().join("session_c.json.43-0.tmp"), b"{").unwrap();
        std::fs::write(dir.path().join("session_c.lock"), b"").unwrap();
        sweep(&dir);
        let mut left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "session_a.lock",
                "session_b.json",
                "session_c.json.43-0.tmp",
                "session_c.lock"
            ]
        );
        assert!(claim(&dir, "session_a").is_none(), "still held");
    }

    /// A Studio that crashed leaves the file, with nobody's lock on it.
    #[test]
    fn a_lock_file_left_behind_holds_nothing() {
        let dir = Scratch::new("batch_owner_left");
        std::fs::write(dir.path().join("session_a.lock"), b"").unwrap();
        assert!(claim(&dir, "session_a").is_some());
    }
}
