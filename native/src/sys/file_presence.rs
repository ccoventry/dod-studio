//! Which files are there, asking each drive only once when it is gone.
//!
//! A project's demos can be on a cloud drive whose app isn't running, a USB
//! stick that was pulled out or a network share that went away. A share that
//! doesn't answer takes Windows many seconds per file, so a folder of demos on
//! it would take minutes to call missing: the drive is asked first, and every
//! file on one that isn't there is missing with no look of its own (#1964).

use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Answers "is it there" for many paths, remembering which drives answered.
/// Made for one pass over a list: a drive can come back, so it isn't kept.
#[derive(Default)]
pub struct FilePresence {
    drives: HashMap<PathBuf, bool>,
}

impl FilePresence {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `path` is a file that's there. Opens nothing, so a cloud
    /// file is not downloaded by it.
    pub fn is_file(&mut self, path: &Path) -> bool {
        self.drive_answers(path) && path.is_file()
    }

    /// Whether the drive (or network share) `path` is on is there.
    pub fn drive_answers(&mut self, path: &Path) -> bool {
        let Some(root) = path.ancestors().last().filter(|r| r.has_root()) else {
            return true;
        };
        if let Some(&answers) = self.drives.get(root) {
            return answers;
        }
        let answers = is_there(std::fs::metadata(root).map_err(|e| e.kind()));
        self.drives.insert(root.to_path_buf(), answers);
        answers
    }
}

/// Whether a drive is there, from what asking for its top folder answered. One
/// whose top folder is closed to this user still has its subfolders.
fn is_there<T>(top_folder: Result<T, ErrorKind>) -> bool {
    matches!(top_folder, Ok(_) | Err(ErrorKind::PermissionDenied))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    #[test]
    fn a_file_is_there_and_a_folder_or_a_gone_file_is_not() {
        let dir = Scratch::new("presence_files");
        let here = dir.path().join("here.dem");
        std::fs::write(&here, b"demo").unwrap();
        let mut presence = FilePresence::new();
        assert!(presence.is_file(&here));
        assert!(!presence.is_file(dir.path()));
        assert!(!presence.is_file(&dir.path().join("gone.dem")));
        assert_eq!(presence.drives.len(), 1, "one drive, asked once");
    }

    #[test]
    fn a_drive_that_did_not_answer_is_not_asked_again_for_its_other_files() {
        let dir = Scratch::new("presence_gone_drive");
        let here = dir.path().join("here.dem");
        std::fs::write(&here, b"demo").unwrap();
        let root = here.ancestors().last().unwrap().to_path_buf();
        let mut presence = FilePresence::new();
        presence.drives.insert(root, false);
        assert!(!presence.is_file(&here), "answered for the whole drive");
    }

    #[test]
    fn a_drive_whose_top_folder_is_closed_is_there_and_one_that_fails_is_not() {
        assert!(is_there(Ok(())));
        assert!(is_there::<()>(Err(ErrorKind::PermissionDenied)));
        assert!(!is_there::<()>(Err(ErrorKind::NotFound)));
        // A card reader with no card in it.
        const ERROR_NOT_READY: i32 = 21;
        let not_ready = std::io::Error::from_raw_os_error(ERROR_NOT_READY).kind();
        assert!(!is_there::<()>(Err(not_ready)));
        assert!(!is_there::<()>(Err(ErrorKind::TimedOut)));
    }

    #[cfg(windows)]
    #[test]
    fn a_drive_letter_with_nothing_on_it_does_not_answer() {
        let Some(free) = ('A'..='Z')
            .rev()
            .map(|c| format!("{c}:/"))
            .find(|root| !Path::new(root).exists())
        else {
            return;
        };
        let mut presence = FilePresence::new();
        assert!(!presence.drive_answers(&Path::new(&free).join("demos/a.dem")));
        assert_eq!(presence.drives.len(), 1);
    }
}
