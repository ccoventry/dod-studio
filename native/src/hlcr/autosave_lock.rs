//! Whose batch is in the render recovery file. Every open Studio keeps its
//! batch in the same `.render_autosave.json`, so without this a second
//! window offers to recover the batch the first one is still rendering,
//! and each writes over, or removes, the other's.
//!
//! The Studio whose batch is in the file holds an OS file lock on a `.lock`
//! file beside it, from its first write until it removes the file. Windows
//! drops the lock when the process ends, so a batch left by a Studio that
//! closed or crashed is free to recover at the next start. A lock file that
//! can't be made or locked leaves the recovery file working as if there were
//! only one Studio.

use lock_recover::lock_or_recover;
use std::collections::BTreeMap;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// What this process knows of each recovery file's lock (the app has one,
/// tests one each).
static KNOWN: Mutex<BTreeMap<PathBuf, Known>> = Mutex::new(BTreeMap::new());

enum Known {
    /// This process's: the lock is held through the open file, or, with
    /// `None`, couldn't be made.
    Ours { _lock: Option<File> },
    /// Another Studio held it when this one last asked.
    Elsewhere,
}

/// [`claim`]'s answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// The recovery file is this process's to write, read or remove.
    Ours,
    /// Another open Studio's batch is in it. `first`: this is the first
    /// refusal since the last [`release`], the one worth a log line.
    Elsewhere { first: bool },
}

/// How often, and how far apart, a first refusal is asked again:
/// [`held_elsewhere`] in another Studio holds the lock for an instant.
const RETRIES: u32 = 4;
const RETRY_GAP: Duration = Duration::from_millis(10);

/// The lock file of the recovery file at `autosave`.
pub fn lock_path(autosave: &Path) -> PathBuf {
    autosave.with_extension("lock")
}

/// Takes the recovery file for this process, or keeps it: held until
/// [`release`] or the process's end.
pub fn claim(autosave: &Path) -> Claim {
    let mut known = lock_or_recover(&KNOWN);
    let first = match known.get(autosave) {
        Some(Known::Ours { .. }) => return Claim::Ours,
        Some(Known::Elsewhere) => false,
        None => true,
    };
    let mut lock = try_lock(autosave);
    for _ in 0..if first { RETRIES } else { 0 } {
        if !matches!(lock, Lock::Elsewhere) {
            break;
        }
        std::thread::sleep(RETRY_GAP);
        lock = try_lock(autosave);
    }
    let (now, answer) = match lock {
        Lock::Taken(file) => (Known::Ours { _lock: Some(file) }, Claim::Ours),
        Lock::Unavailable => (Known::Ours { _lock: None }, Claim::Ours),
        Lock::Elsewhere => (Known::Elsewhere, Claim::Elsewhere { first }),
    };
    known.insert(autosave.to_path_buf(), now);
    answer
}

/// Lets go of the recovery file: this process has no batch in it any more.
pub fn release(autosave: &Path) {
    lock_or_recover(&KNOWN).remove(autosave);
}

/// Whether another open Studio's batch is in the recovery file. Takes
/// nothing.
pub fn held_elsewhere(autosave: &Path) -> bool {
    let known = lock_or_recover(&KNOWN);
    !matches!(known.get(autosave), Some(Known::Ours { .. }))
        && matches!(try_lock(autosave), Lock::Elsewhere)
}

enum Lock {
    Taken(File),
    Elsewhere,
    /// The lock file can't be made or locked (a folder that can't be written
    /// to, a drive without locks).
    Unavailable,
}

fn try_lock(autosave: &Path) -> Lock {
    let Ok(file) = File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(lock_path(autosave))
    else {
        return Lock::Unavailable;
    };
    match file.try_lock() {
        Ok(()) => Lock::Taken(file),
        Err(TryLockError::WouldBlock) => Lock::Elsewhere,
        Err(TryLockError::Error(_)) => Lock::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    /// Another Studio with its batch in the file: locks are per open file,
    /// so one taken here past `KNOWN` stands for one.
    fn another_studio(autosave: &Path) -> File {
        match try_lock(autosave) {
            Lock::Taken(file) => file,
            _ => panic!("the lock is free"),
        }
    }

    #[test]
    fn a_batch_is_one_studios_until_it_lets_go_or_ends() {
        let dir = Scratch::new("autosave_lock_one");
        let autosave = dir.join(".render_autosave.json");
        assert!(!held_elsewhere(&autosave), "nobody has it");
        let other = another_studio(&autosave);
        assert!(held_elsewhere(&autosave));
        assert_eq!(claim(&autosave), Claim::Elsewhere { first: true });
        assert_eq!(claim(&autosave), Claim::Elsewhere { first: false });
        drop(other);
        assert!(!held_elsewhere(&autosave));
        assert_eq!(claim(&autosave), Claim::Ours, "that Studio is gone");
        assert_eq!(claim(&autosave), Claim::Ours, "kept by asking again");
        assert!(matches!(try_lock(&autosave), Lock::Elsewhere), "locked");
        assert!(!held_elsewhere(&autosave), "this process's own");
        release(&autosave);
        drop(another_studio(&autosave));
    }

    /// Looking is not taking: a second window's look leaves the file free.
    #[test]
    fn a_look_leaves_the_file_free() {
        let dir = Scratch::new("autosave_lock_look");
        let autosave = dir.join(".render_autosave.json");
        assert!(!held_elsewhere(&autosave));
        drop(another_studio(&autosave));
    }

    /// Another Studio's look, in the instant this one's batch starts, does
    /// not cost the batch its recovery file.
    #[test]
    fn a_claim_outlasts_another_studios_look() {
        let dir = Scratch::new("autosave_lock_instant");
        let autosave = dir.join(".render_autosave.json");
        let look = another_studio(&autosave);
        let looking = std::thread::spawn(move || {
            std::thread::sleep(RETRY_GAP / 2);
            drop(look);
        });
        assert_eq!(claim(&autosave), Claim::Ours);
        looking.join().unwrap();
        release(&autosave);
    }

    #[test]
    fn a_lock_that_cant_be_made_leaves_the_file_usable() {
        let dir = Scratch::new("autosave_lock_none");
        let autosave = dir.join("no such folder").join(".render_autosave.json");
        assert!(!held_elsewhere(&autosave));
        assert_eq!(claim(&autosave), Claim::Ours);
        release(&autosave);
    }
}
