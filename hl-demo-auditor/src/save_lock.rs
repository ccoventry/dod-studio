//! One save of a file at a time, across every Studio on this PC (#1331): two of
//! them that each read it, add their own and write it whole would lose what the
//! other one added in between.
//!
//! The lock is the system's, on a file beside the saved one, so a Studio that
//! crashed never leaves it held.

use std::fs::{File, TryLockError};
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::messages;

/// A save takes well under a second.
const WAIT: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(20);

/// Holds the lock of `file` until it is dropped. `None` where the drive has no
/// locks. An error when another save doesn't end.
pub fn hold(file: &Path) -> io::Result<Option<File>> {
    hold_within(file, WAIT)
}

fn hold_within(file: &Path, wait: Duration) -> io::Result<Option<File>> {
    let mut name = file.file_name().unwrap_or_default().to_os_string();
    name.push(".lock");
    let lock = File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(file.with_file_name(name))?;
    let started = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(Some(lock)),
            Err(TryLockError::Error(_)) => return Ok(None),
            Err(TryLockError::WouldBlock) if started.elapsed() >= wait => {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    messages::SAVING_ELSEWHERE,
                ));
            }
            Err(TryLockError::WouldBlock) => std::thread::sleep(PAUSE),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    #[test]
    fn one_holds_it_at_a_time() {
        let dir = Scratch::new("save_lock");
        let file = dir.join("a.json");
        let held = hold(&file).unwrap();
        assert!(held.is_some());
        let refused = hold_within(&file, PAUSE).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::WouldBlock);
        drop(held);
        assert!(hold_within(&file, PAUSE).unwrap().is_some());
        assert!(!file.exists());
    }
}
