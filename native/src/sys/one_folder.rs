//! Whether two folders are one, reached by two ways: a file is made in one, and
//! then one of the same name in the other. If that name is taken already, the
//! folders are one. It settles what a server's own answers leave open: one
//! folder shown as two, each with file numbers and holds of its own.
//!
//! The second file is made, not just looked for: Windows answers a look from
//! its memory of the folder's listing for some seconds, never a file to make.
//! Both files are empty, hidden and gone at once.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folders {
    One,
    Apart,
    /// No file can be made in one of them.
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
    match Mark::named(other, &mark.name) {
        Ok(_second) => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(true),
        Err(e) => Err(e),
    }
}

/// How often a pair that can't be told apart is asked about: a folder can be
/// out of reach for a moment.
pub const TRIES: usize = 3;

/// Pairs of folders asked about already, and how often: a list of copies has a
/// few, and a NAS with a bin of its own keeps every file made there.
#[derive(Default)]
pub struct KnownFolders(HashMap<(PathBuf, PathBuf), (Folders, usize)>);

impl KnownFolders {
    /// [`compare`], once for each pair of folders it can tell of and [`TRIES`]
    /// times for any other.
    pub fn compare(&mut self, a: &Path, b: &Path) -> Folders {
        self.compare_by(a, b, compare)
    }

    fn compare_by(&mut self, a: &Path, b: &Path, ask: impl Fn(&Path, &Path) -> Folders) -> Folders {
        let pair = (a.to_path_buf(), b.to_path_buf());
        let (known, tries) = self.0.get(&pair).copied().unwrap_or((Folders::CantTell, 0));
        if known != Folders::CantTell || tries == TRIES {
            return known;
        }
        let answer = ask(a, b);
        self.0.insert(pair, (answer, tries + 1));
        answer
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
        Self::named(folder, &name)
    }

    /// Refused when `folder` has the name already.
    fn named(folder: &Path, name: &str) -> io::Result<Self> {
        let path = folder.join(name);
        let mut options = OpenOptions::new();
        // Never a file that is there already.
        options.write(true).create_new(true);
        #[cfg(windows)]
        gone_when_closed(&mut options);
        let file = Some(options.open(&path)?);
        Ok(Self {
            name: name.to_string(),
            path,
            file,
        })
    }
}

impl Drop for Mark {
    fn drop(&mut self) {
        // Windows takes it away as it closes, also when Studio ends here. Not
        // every drive does, and there the name is still only this file's.
        drop(self.file.take());
        let _ = fs::remove_file(&self.path);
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
        // Not "it isn't there": a share that dropped out answers so too.
        assert!(shows_in(&a, &dir.join("gone")).is_err());
        for folder in [&a, &b] {
            assert_eq!(fs::read_dir(folder).unwrap().count(), 0);
        }
    }

    #[test]
    fn a_pair_of_folders_is_asked_about_once() {
        let asked = std::cell::Cell::new(0);
        let mut known = KnownFolders::default();
        let (a, b) = (Path::new("a"), Path::new("b"));
        let mut ask = |answer| {
            known.compare_by(a, b, |_, _| {
                asked.set(asked.get() + 1);
                answer
            })
        };
        // A folder out of reach for a moment is asked about again.
        assert_eq!(ask(Folders::CantTell), Folders::CantTell);
        assert_eq!(ask(Folders::Apart), Folders::Apart);
        assert_eq!(ask(Folders::One), Folders::Apart);
        assert_eq!(asked.get(), 2);
    }

    /// Each question leaves two files in the bin of a NAS that has one.
    #[test]
    fn folders_that_can_not_tell_are_compared_three_times_at_most() {
        let asked = std::cell::Cell::new(0);
        let mut known = KnownFolders::default();
        for _ in 0..10 {
            let answer = known.compare_by(Path::new("a"), Path::new("b"), |_, _| {
                asked.set(asked.get() + 1);
                Folders::CantTell
            });
            assert_eq!(answer, Folders::CantTell);
        }
        assert_eq!(asked.get(), TRIES);
    }
}
