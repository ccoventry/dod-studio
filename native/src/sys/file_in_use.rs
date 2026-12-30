//! A remove refused because another program has the file open, and trying it
//! again for a moment (#2013): a virus scan or a thumbnail reader opens a new
//! video briefly, and a take delete should wait that out rather than fail.
//! A file replaced by a rename (`rename_over`) waits the same way.

use std::path::Path;
use std::time::Duration;

/// Windows' "access is denied".
const ERROR_ACCESS_DENIED: i32 = 5;
/// Windows' "the process cannot access the file because it is being used by
/// another process".
pub const ERROR_SHARING_VIOLATION: i32 = 32;
/// Windows' "another process has locked a portion of the file".
pub const ERROR_LOCK_VIOLATION: i32 = 33;
/// Windows' "the directory is not empty": a folder whose last file another
/// program still holds with delete sharing is left "delete pending" on a drive
/// that can't remove an open file's name at once (exFAT, FAT), so the folder
/// can't go until that program lets go (#2017 review).
pub const ERROR_DIR_NOT_EMPTY: i32 = 145;

/// How many times a remove refused because a file is in use is tried, and the
/// pause between tries: about 2 s in all, enough for a virus scan or a
/// thumbnail reader that opened a new file for a moment, and short enough that
/// a file a player keeps open fails a capture's room-making soon.
pub const IN_USE_TRIES: u32 = 8;
pub const IN_USE_PAUSE: Duration = Duration::from_millis(250);

/// Whether `error` is Windows refusing a remove because another program has a
/// file open: a sharing or lock violation, or a folder left not empty by a
/// file still pending delete. Never on other systems, where an open file
/// doesn't stop a delete (and 32 is another error).
pub fn is_in_use(error: &std::io::Error) -> bool {
    cfg!(windows)
        && matches!(
            error.raw_os_error(),
            Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION | ERROR_DIR_NOT_EMPTY)
        )
}

/// Runs `remove` again, up to [`IN_USE_TRIES`] times [`IN_USE_PAUSE`] apart,
/// while it fails with [`is_in_use`]. Blocking. `remove` must pick up where it
/// stopped (`remove_dir_all` does); its last result is returned.
pub fn retry_while_in_use<T>(remove: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    retry_while(is_in_use, remove)
}

/// [`retry_while_in_use`] for a rename over a file that is there: Windows says
/// "access is denied" when another program has that one open.
pub fn retry_replace_in_use<T>(replace: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    retry_while(is_replace_refused, replace)
}

/// Opens `path` the way deleting it would, and lets it go again: an error is
/// why it can't be deleted now ([`is_in_use`] when another program holds it).
/// A link is opened itself, never what it points to; a path already gone is
/// no error. Elsewhere than on Windows an open file doesn't stop a delete.
pub fn open_to_delete(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const DELETE: u32 = 0x0001_0000;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        // What opening a folder takes.
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let opened = std::fs::OpenOptions::new()
            .access_mode(DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(path);
        match opened {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    #[cfg(not(windows))]
    let _ = path;
    Ok(())
}

/// Renames `from` over `to`, tried again like [`retry_while_in_use`] while
/// another program has either of them open. Windows mostly answers that with
/// [`ERROR_ACCESS_DENIED`], so that counts too here; a read-only `to` answers
/// the same, so check for one first or it is waited on for nothing. Blocking.
pub fn rename_over(from: &Path, to: &Path) -> std::io::Result<()> {
    retry_while(is_replace_refused, || std::fs::rename(from, to))
}

fn is_replace_refused(e: &std::io::Error) -> bool {
    is_in_use(e) || (cfg!(windows) && e.raw_os_error() == Some(ERROR_ACCESS_DENIED))
}

fn retry_while<T>(
    refused_for_now: impl Fn(&std::io::Error) -> bool,
    mut op: impl FnMut() -> std::io::Result<T>,
) -> std::io::Result<T> {
    let mut tries = 1;
    loop {
        match op() {
            Err(e) if refused_for_now(&e) && tries < IN_USE_TRIES => {
                tries += 1;
                std::thread::sleep(IN_USE_PAUSE);
            }
            done => return done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tries_for(code: i32) -> u32 {
        let mut tries = 0;
        let result: std::io::Result<()> = retry_while_in_use(|| {
            tries += 1;
            Err(std::io::Error::from_raw_os_error(code))
        });
        assert!(result.is_err());
        tries
    }

    #[test]
    fn a_remove_gives_up_on_a_file_still_held_after_its_tries() {
        let expected = if cfg!(windows) { IN_USE_TRIES } else { 1 };
        assert_eq!(tries_for(ERROR_SHARING_VIOLATION), expected);
    }

    /// #2017 review: on exFAT a folder whose last file is still held with
    /// delete sharing can't go yet; that is waited out too.
    #[test]
    fn a_folder_left_not_empty_by_a_held_file_is_tried_again() {
        let expected = if cfg!(windows) { IN_USE_TRIES } else { 1 };
        assert_eq!(tries_for(ERROR_DIR_NOT_EMPTY), expected);
        assert_eq!(tries_for(ERROR_LOCK_VIOLATION), expected);
    }

    #[test]
    fn a_remove_refused_for_another_reason_is_not_tried_again() {
        // Access denied: a read-only file gives it too, so it is not waited on.
        assert_eq!(tries_for(5), 1);
        let mut tries = 0;
        let result: std::io::Result<()> = retry_while_in_use(|| {
            tries += 1;
            Err(std::io::Error::from(std::io::ErrorKind::NotFound))
        });
        assert!(result.is_err());
        assert_eq!(tries, 1);
    }

    #[test]
    fn a_replace_that_is_denied_is_tried_again() {
        let mut tries = 0;
        let result: std::io::Result<()> = retry_replace_in_use(|| {
            tries += 1;
            Err(std::io::Error::from_raw_os_error(ERROR_ACCESS_DENIED))
        });
        assert!(result.is_err());
        assert_eq!(tries, if cfg!(windows) { IN_USE_TRIES } else { 1 });
    }

    /// What Windows itself answers, held as a reader that shares no delete does.
    #[cfg(windows)]
    #[test]
    fn a_file_another_program_reads_is_replaced_once_it_lets_go() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        let dir = crate::test_support::Scratch::new("replace_in_use");
        let (new, old) = (dir.join("new"), dir.join("old"));
        std::fs::write(&new, b"new").unwrap();
        std::fs::write(&old, b"old").unwrap();
        let mut reader = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&old)
            .ok();
        let mut tries = 0;
        let replaced = retry_replace_in_use(|| {
            tries += 1;
            if tries == 3 {
                reader = None;
            }
            std::fs::rename(&new, &old)
        });
        assert!(replaced.is_ok(), "{replaced:?}");
        assert_eq!(tries, 3);
        assert_eq!(std::fs::read(&old).unwrap(), b"new");
    }

    #[test]
    fn a_remove_that_works_on_a_later_try_succeeds() {
        let mut tries = 0;
        let result = retry_while_in_use(|| {
            tries += 1;
            if tries < 3 && cfg!(windows) {
                Err(std::io::Error::from_raw_os_error(ERROR_SHARING_VIOLATION))
            } else {
                Ok(tries)
            }
        });
        assert!(result.is_ok());
    }
}
