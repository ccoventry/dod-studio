//! One convert, Undo, Forget or recovery at a time, across every Studio on
//! this PC (#1553). Two Studios share one record folder: without this, the
//! second one's start-up recovery would take the first one's demo in the
//! middle of its two renames for a step cut short (and remove its part file),
//! and each would save its own snapshot of a record over the other's.
//!
//! The lock is an OS file lock on `convert.lock` in the record folder, held
//! for the whole job. Windows drops it when the handle closes, so a Studio
//! that crashed never leaves it held. Locks are per handle, so a second job
//! in the same Studio is refused too.

use std::path::Path;

/// The lock file's name in the record folder.
pub const LOCK_FILE: &str = "convert.lock";

/// Held while a job works on the records and the demos they name; dropped,
/// the lock is free.
#[derive(Debug)]
pub struct RecordLock {
    _file: std::fs::File,
}

/// Why the lock was not taken.
#[derive(Debug)]
pub enum LockError {
    /// Another job holds it: another Studio's, or one in this Studio.
    Held,
    /// The lock file can't be made or locked.
    Io(std::io::Error),
}

impl std::fmt::Display for LockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::messages::protocol47 as m;
        match self {
            Self::Held => f.write_str(m::LOCK_HELD),
            Self::Io(e) => f.write_str(&m::lock_failed(e)),
        }
    }
}

/// Takes the lock on `record_dir`, without waiting.
///
/// # Errors
/// [`LockError::Held`] while another job holds it.
pub fn try_hold(record_dir: &Path) -> Result<RecordLock, LockError> {
    std::fs::create_dir_all(record_dir).map_err(LockError::Io)?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(record_dir.join(LOCK_FILE))
        .map_err(|e| match e.raw_os_error() {
            // Windows' sharing violation: another handle has it open with
            // no sharing (never ours, but the same answer).
            Some(32) => LockError::Held,
            _ => LockError::Io(e),
        })?;
    match file.try_lock() {
        Ok(()) => Ok(RecordLock { _file: file }),
        Err(std::fs::TryLockError::WouldBlock) => Err(LockError::Held),
        Err(std::fs::TryLockError::Error(e)) => Err(LockError::Io(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    /// A second holder (another Studio, or another job in this one) is
    /// refused while the first holds it, and gets it once that ends.
    #[test]
    fn one_holder_at_a_time() {
        let dir = Scratch::new("p47_lock");
        let records = dir.join("records");
        let first = try_hold(&records).unwrap();
        assert!(matches!(try_hold(&records), Err(LockError::Held)));
        drop(first);
        assert!(try_hold(&records).is_ok());
    }
}
