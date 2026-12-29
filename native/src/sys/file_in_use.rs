//! A remove refused because another program has the file open, and trying it
//! again for a moment (#2013): a virus scan or a thumbnail reader opens a new
//! video briefly, and a take delete should wait that out rather than fail.

use std::time::Duration;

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
    let is_refused = |e: &std::io::Error| {
        is_in_use(e) || (cfg!(windows) && e.kind() == std::io::ErrorKind::PermissionDenied)
    };
    retry_while(is_refused, replace)
}

fn retry_while<T>(
    is_passing: impl Fn(&std::io::Error) -> bool,
    mut remove: impl FnMut() -> std::io::Result<T>,
) -> std::io::Result<T> {
    let mut tries = 1;
    loop {
        match remove() {
            Err(e) if is_passing(&e) && tries < IN_USE_TRIES => {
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
            Err(std::io::ErrorKind::PermissionDenied.into())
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
