//! Whether two folders are one, reached by two ways: a file is made in one and
//! looked for in the other. It settles what a server's own answers leave open:
//! one folder shown as two, each with file numbers and holds of its own.
//!
//! The file is empty, hidden, and gone as soon as it has been looked for. Its
//! name was never asked about before, so no answer remembered by Windows can
//! stand in for the server's.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folders {
    One,
    Apart,
    /// No file can be made in one of them, or looked for in the other.
    CantTell,
}

/// What a file made in `a` and one made in `b` say. Both ways: a NAS that
/// joins its disks in one folder can put a new file on another disk than the
/// one the second folder shows.
pub fn compare(a: &Path, b: &Path) -> Folders {
    let seen = [shows_in(a, b), shows_in(b, a)];
    if seen.iter().any(|seen| matches!(seen, Ok(true))) {
        Folders::One
    } else if seen.iter().all(Result::is_ok) {
        Folders::Apart
    } else {
        Folders::CantTell
    }
}

/// Whether a file made in `folder` is there in `other` too.
fn shows_in(folder: &Path, other: &Path) -> io::Result<bool> {
    let mark = Mark::make(folder)?;
    match fs::symlink_metadata(other.join(&mark.name)) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// A file that is there as long as this is held.
struct Mark {
    name: String,
    path: PathBuf,
    file: Option<File>,
}

impl Mark {
    fn make(folder: &Path) -> io::Result<Self> {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let name = format!(
            "dodstudio-{}-{}-{}.tmp",
            std::process::id(),
            MADE.fetch_add(1, Ordering::Relaxed),
            now.unwrap_or_default().as_nanos()
        );
        let path = folder.join(&name);
        let mut options = OpenOptions::new();
        // Never a file that is there already.
        options.write(true).create_new(true);
        #[cfg(windows)]
        gone_when_closed(&mut options);
        let file = Some(options.open(&path)?);
        Ok(Self { name, path, file })
    }
}

impl Drop for Mark {
    fn drop(&mut self) {
        // Windows takes it away as it closes, also when Studio ends here.
        drop(self.file.take());
        if cfg!(not(windows)) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(windows)]
fn gone_when_closed(options: &mut OpenOptions) {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
    /// `TEMPORARY`: sync programs leave such a file alone.
    const HIDDEN_AND_TEMPORARY: u32 = 0x0000_0102;
    options
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .attributes(HIDDEN_AND_TEMPORARY);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    #[test]
    fn a_folder_by_two_ways_is_one_and_nothing_stays_in_it() {
        let dir = Scratch::new("one_folder");
        let (a, b) = (dir.join("a"), dir.join("b"));
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        let round_about = b.join("..").join("a");
        assert_eq!(compare(&a, &round_about), Folders::One);
        assert_eq!(compare(&a, &b), Folders::Apart);
        assert_eq!(compare(&a, &dir.join("gone")), Folders::CantTell);
        for folder in [&a, &b] {
            assert_eq!(fs::read_dir(folder).unwrap().count(), 0);
        }
    }
}
