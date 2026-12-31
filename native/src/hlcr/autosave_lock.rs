//! Whose batch is in the render recovery file. Every open Studio keeps its
//! batch in the same `.render_autosave.json`, so without this a second
//! window offers to recover the batch the first one is still rendering,
//! and each writes over, or removes, the other's.
//!
//! The Studio whose batch is in the file holds an OS file lock on a `.lock`
//! file beside it, from its first write (or its Recover) until it removes
//! the file. Windows drops the lock when the process ends, so a batch left by
//! a Studio that closed or crashed is free to recover at the next start.
//! Until someone recovers or discards that batch, no other batch replaces it:
//! a file with clips left to render, not written by this process, is neither
//! overwritten nor removed. A lock file that can't be made or locked leaves
//! the recovery file working as if only one Studio were open.

use super::autosave::RenderSessionData;
use lock_recover::lock_or_recover;
use std::collections::BTreeMap;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What this process knows of each recovery file's lock (the app has one,
/// tests one each).
static KNOWN: Mutex<BTreeMap<PathBuf, Known>> = Mutex::new(BTreeMap::new());

enum Known {
    /// This process's: the lock is held through the open file, or, with
    /// `None`, couldn't be made.
    Ours { _lock: Option<File> },
    /// The last [`claim`] was refused.
    Refused,
}

/// [`claim`]'s answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// The recovery file is this process's to write.
    Ours,
    /// Another Studio's batch is in it: one it is working on, or one it left
    /// unfinished. `first`: the first refusal since this process last had or
    /// removed the file, the one worth a log line.
    Refused { first: bool },
}

/// How often, and how far apart, a first refusal is asked again: another
/// Studio's look ([`held_elsewhere`]) holds the lock for an instant.
const RETRIES: u32 = 4;
const RETRY_GAP: Duration = Duration::from_millis(10);

/// How far apart [`wait_while_held_elsewhere`] looks.
const LOOK_GAP: Duration = Duration::from_millis(100);

/// The lock file of the recovery file at `autosave`.
pub fn lock_path(autosave: &Path) -> PathBuf {
    autosave.with_extension("lock")
}

/// Takes the recovery file for this process's own batch, or keeps it: held
/// until [`remove`] or the process's end.
pub fn claim(autosave: &Path) -> Claim {
    let mut known = lock_or_recover(&KNOWN);
    let first = match known.get(autosave) {
        Some(Known::Ours { .. }) => return Claim::Ours,
        Some(Known::Refused) => false,
        None => true,
    };
    let lock = lock_after_a_look(autosave, if first { RETRIES } else { 0 }, || {
        std::thread::sleep(RETRY_GAP)
    });
    let (now, answer) = match lock {
        Some(lock) if !has_clips_left(autosave) => (Known::Ours { _lock: lock }, Claim::Ours),
        _ => (Known::Refused, Claim::Refused { first }),
    };
    known.insert(autosave.to_path_buf(), now);
    answer
}

/// Takes the recovery file with whatever batch is in it, for the user's
/// Recover or Discard. `false` when another open Studio has it.
pub fn take(autosave: &Path) -> bool {
    let mut known = lock_or_recover(&KNOWN);
    if matches!(known.get(autosave), Some(Known::Ours { .. })) {
        return true;
    }
    let lock = lock_after_a_look(autosave, RETRIES, || std::thread::sleep(RETRY_GAP));
    let Some(lock) = lock else {
        return false;
    };
    known.insert(autosave.to_path_buf(), Known::Ours { _lock: lock });
    true
}

/// Lets go of the recovery file without removing it.
pub fn release(autosave: &Path) {
    lock_or_recover(&KNOWN).remove(autosave);
}

/// Removes the recovery file and lets go of it: this process has no batch
/// any more. Another Studio's batch, worked on or left unfinished, stays. A
/// file already gone is not an error; one that can't be removed (another
/// program has it open) stays this process's, for its next batch to replace.
pub fn remove(autosave: &Path) -> std::io::Result<()> {
    let mut known = lock_or_recover(&KNOWN);
    let ours = known.remove(autosave);
    // Held past the removal.
    let lock = match ours {
        Some(Known::Ours { _lock: lock }) => lock,
        _ => match try_lock(autosave) {
            Some(lock) if !has_clips_left(autosave) => lock,
            _ => return Ok(()),
        },
    };
    match std::fs::remove_file(autosave) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            known.insert(autosave.to_path_buf(), Known::Ours { _lock: lock });
            Err(e)
        }
        _ => Ok(()),
    }
}

/// Whether another open Studio's batch is in the recovery file. Takes
/// nothing, and two looks at once don't see each other.
pub fn held_elsewhere(autosave: &Path) -> bool {
    let known = lock_or_recover(&KNOWN);
    if matches!(known.get(autosave), Some(Known::Ours { .. })) {
        return false;
    }
    let Some(file) = open_lock_file(autosave) else {
        return false;
    };
    matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock))
}

/// Waits up to `most` for another Studio to let go of the recovery file: one
/// that is closing keeps it for a moment after its window is gone.
pub fn wait_while_held_elsewhere(autosave: &Path, most: Duration) {
    let start = Instant::now();
    while held_elsewhere(autosave) && start.elapsed() < most {
        std::thread::sleep(LOOK_GAP);
    }
}

/// Whether the file holds a batch with clips left to render. One that can't
/// be read or parsed has nothing to recover.
fn has_clips_left(autosave: &Path) -> bool {
    std::fs::read_to_string(autosave)
        .ok()
        .and_then(|json| serde_json::from_str::<RenderSessionData>(&json).ok())
        .is_some_and(|session| session.jobs.iter().any(|job| job.is_left_to_render()))
}

/// The lock, asked for once more after each of up to `retries` calls of
/// `wait`. See [`try_lock`] for the answer.
fn lock_after_a_look(
    autosave: &Path,
    retries: u32,
    mut wait: impl FnMut(),
) -> Option<Option<File>> {
    let mut lock = try_lock(autosave);
    for _ in 0..retries {
        if lock.is_some() {
            break;
        }
        wait();
        lock = try_lock(autosave);
    }
    lock
}

/// `None` while another Studio holds the lock, `Some(None)` when there is no
/// lock to hold: the file can't be made or locked (a folder that can't be
/// written to, a drive without locks).
fn try_lock(autosave: &Path) -> Option<Option<File>> {
    let Some(file) = open_lock_file(autosave) else {
        return Some(None);
    };
    match file.try_lock() {
        Ok(()) => Some(Some(file)),
        Err(TryLockError::WouldBlock) => None,
        Err(TryLockError::Error(_)) => Some(None),
    }
}

fn open_lock_file(autosave: &Path) -> Option<File> {
    File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(lock_path(autosave))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hlcr::autosave::{RenderJob, RenderJobStatus};
    use crate::test_support::Scratch;

    /// Another Studio with its batch in the file: locks are per open file,
    /// so one taken here past `KNOWN` stands for one.
    fn another_studio(autosave: &Path) -> File {
        try_lock(autosave).flatten().expect("the lock is free")
    }

    fn scratch(tag: &str) -> (Scratch, PathBuf) {
        let dir = Scratch::new(tag);
        let autosave = dir.join(".render_autosave.json");
        (dir, autosave)
    }

    fn write_batch(autosave: &Path, status: RenderJobStatus) {
        let session = RenderSessionData {
            source_folder: String::new(),
            fps: 300,
            target_codec: "prores".to_string(),
            target_custom_codec_args: String::new(),
            jobs: vec![RenderJob {
                take_folder: "x".to_string(),
                output_path: String::new(),
                status,
                ended: None,
                name: "x".to_string(),
                codec: None,
                custom_codec_args: None,
                fps: None,
                take_fps: None,
                clip: None,
            }],
        };
        std::fs::write(autosave, serde_json::to_string(&session).unwrap()).unwrap();
    }

    #[test]
    fn a_batch_is_one_studios_until_it_lets_go_or_ends() {
        let (_dir, autosave) = scratch("autosave_lock_one");
        assert!(!held_elsewhere(&autosave), "nobody has it");
        let other = another_studio(&autosave);
        assert!(held_elsewhere(&autosave));
        assert!(!take(&autosave));
        assert_eq!(claim(&autosave), Claim::Refused { first: true });
        assert_eq!(claim(&autosave), Claim::Refused { first: false });
        drop(other);
        assert!(!held_elsewhere(&autosave));
        assert_eq!(claim(&autosave), Claim::Ours, "that Studio is gone");
        assert_eq!(claim(&autosave), Claim::Ours, "kept by asking again");
        assert!(try_lock(&autosave).is_none(), "locked");
        assert!(!held_elsewhere(&autosave), "this process's own");
        release(&autosave);
        drop(another_studio(&autosave));
    }

    /// A Studio that crashed or closed mid-batch let go of the lock, but its
    /// batch waits in the file for a Recover or a Discard.
    #[test]
    fn an_unfinished_batch_waits_for_an_answer() {
        let (_dir, autosave) = scratch("autosave_lock_left");
        write_batch(&autosave, RenderJobStatus::Pending);
        assert_eq!(claim(&autosave), Claim::Refused { first: true });
        remove(&autosave).unwrap();
        assert!(autosave.exists(), "not this process's to remove");
        drop(another_studio(&autosave));
        assert!(take(&autosave), "the user's answer");
        assert_eq!(claim(&autosave), Claim::Ours);
        remove(&autosave).unwrap();
        assert!(!autosave.exists());
        drop(another_studio(&autosave));
        remove(&autosave).expect("already gone");
    }

    #[test]
    fn a_batch_with_nothing_left_is_replaced_or_removed() {
        let (_dir, autosave) = scratch("autosave_lock_done");
        write_batch(&autosave, RenderJobStatus::Completed);
        assert_eq!(claim(&autosave), Claim::Ours);
        release(&autosave);
        let other = another_studio(&autosave);
        remove(&autosave).unwrap();
        assert!(autosave.exists(), "another open Studio's");
        drop(other);
        remove(&autosave).unwrap();
        assert!(!autosave.exists());
    }

    /// A folder where the file belongs stands for a file another program
    /// keeps open: it can't be removed as one.
    #[test]
    fn a_file_that_cant_be_removed_stays_this_processs() {
        let (_dir, autosave) = scratch("autosave_lock_stuck");
        std::fs::create_dir(&autosave).unwrap();
        assert_eq!(claim(&autosave), Claim::Ours);
        remove(&autosave).unwrap_err();
        assert!(try_lock(&autosave).is_none(), "still held");
        assert_eq!(claim(&autosave), Claim::Ours);
        std::fs::remove_dir(&autosave).unwrap();
        remove(&autosave).unwrap();
        drop(another_studio(&autosave));
    }

    /// Looking is not taking: it leaves the file free, and two windows that
    /// look at once don't take each other for one with a batch.
    #[test]
    fn a_look_takes_nothing_and_sees_no_other_look() {
        let (_dir, autosave) = scratch("autosave_lock_look");
        assert!(!held_elsewhere(&autosave));
        drop(another_studio(&autosave));
        let look = open_lock_file(&autosave).unwrap();
        look.try_lock_shared().unwrap();
        assert!(!held_elsewhere(&autosave));
    }

    /// Another Studio's look, in the instant this one's batch starts, does
    /// not cost the batch its recovery file.
    #[test]
    fn a_claim_outlasts_another_studios_look() {
        let (_dir, autosave) = scratch("autosave_lock_instant");
        let look = open_lock_file(&autosave).unwrap();
        look.try_lock_shared().unwrap();
        let mut look = Some(look);
        assert!(lock_after_a_look(&autosave, 0, || ()).is_none());
        let lock = lock_after_a_look(&autosave, 1, || look = None);
        assert!(lock.flatten().is_some());
    }

    #[test]
    fn a_wait_ends_when_its_time_is_up_or_the_file_is_free() {
        let (_dir, autosave) = scratch("autosave_lock_wait");
        let _other = another_studio(&autosave);
        wait_while_held_elsewhere(&autosave, Duration::ZERO);
        assert!(held_elsewhere(&autosave));
        drop(_other);
        wait_while_held_elsewhere(&autosave, Duration::from_secs(600));
    }

    #[test]
    fn a_lock_that_cant_be_made_leaves_the_file_usable() {
        let dir = Scratch::new("autosave_lock_none");
        let autosave = dir.join("no such folder").join(".render_autosave.json");
        assert!(!held_elsewhere(&autosave));
        assert_eq!(claim(&autosave), Claim::Ours);
        release(&autosave);
        assert!(take(&autosave));
        release(&autosave);
    }
}
