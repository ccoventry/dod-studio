//! Whether a demo is still the file Studio checked against the engine's
//! entity limit, and nobody is writing it (#1962).
//!
//! "Under the limit" holds only for the file that was read. One replaced
//! meanwhile, or whose writer isn't done, is another file by the time the
//! game opens it, and one over the limit closes the game. So the question is
//! asked after every read a verdict or a kept count rests on
//! (`trimmed_copies`, `damaged_playable`, `entity_counts`), and once more just
//! before the game is told to play the originals ([`CheckedDemos`]): a review
//! checks all its demos first, which can take minutes.

use std::path::{Path, PathBuf};

use crate::messages::trimmed_copies as messages;
use crate::patch::entity_counts::FileId;

/// Why a demo can't be taken for the file that was checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotSettled {
    /// It is another file than before the check, or gone.
    Changed,
    /// Another program has it open for writing.
    BeingWritten,
}

impl std::fmt::Display for NotSettled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Changed => messages::CHANGED_WHILE_CHECKED,
            Self::BeingWritten => messages::BEING_WRITTEN,
        })
    }
}

/// `Ok` when `demo` is still the file `id` names and no program has it open
/// for writing. The identity alone can't say the second: a writer that pauses
/// leaves it the same, and Windows may not move the modified time until the
/// writer closes the file. A demo without an identity (`None`: its drive gives
/// no modified time) has nothing to compare, so only its writers are looked
/// for.
pub fn check_settled(demo: &Path, id: Option<&FileId>) -> Result<(), NotSettled> {
    // Held over the comparison, so no writer can start in between.
    let no_writers = open_denying_writers(demo);
    if matches!(&no_writers, Err(e) if is_sharing_violation(e)) {
        return Err(NotSettled::BeingWritten);
    }
    if FileId::of(demo).as_ref() == id {
        Ok(())
    } else {
        Err(NotSettled::Changed)
    }
}

/// Opens `demo` so that nobody else may have it open for writing. Readers (the
/// game too) and a rename are let be.
#[cfg(windows)]
fn open_denying_writers(demo: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_DELETE: u32 = 0x4;
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .open(demo)
}

#[cfg(not(windows))]
fn open_denying_writers(demo: &Path) -> std::io::Result<std::fs::File> {
    std::fs::File::open(demo)
}

fn is_sharing_violation(e: &std::io::Error) -> bool {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    cfg!(windows) && e.raw_os_error() == Some(ERROR_SHARING_VIOLATION)
}

/// The demos a review, preview or batch plays as they are, each with its
/// identity from before its check.
#[derive(Debug, Default)]
pub struct CheckedDemos(Vec<(PathBuf, Option<FileId>)>);

impl CheckedDemos {
    /// Notes that `demo`, which was `id` before its check, plays as it is.
    pub fn add(&mut self, demo: &Path, id: Option<FileId>) {
        self.0.push((demo.to_path_buf(), id));
    }

    /// `Ok` when every demo is still the file that was checked
    /// ([`check_settled`]); `Err` is the first that isn't. Reads 64 KB of
    /// each.
    pub fn check_settled(&self) -> Result<(), (&Path, NotSettled)> {
        self.0.iter().try_for_each(|(demo, id)| {
            check_settled(demo, id.as_ref()).map_err(|why| (demo.as_path(), why))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    fn demo_in(dir: &Scratch, name: &str) -> PathBuf {
        let demo = dir.join(name);
        std::fs::write(&demo, b"HLDEMO\0\0 some bytes").unwrap();
        demo
    }

    #[test]
    fn a_demo_replaced_or_gone_is_not_the_one_checked() {
        let dir = Scratch::new("settled_changed");
        let demo = demo_in(&dir, "a.dem");
        let id = FileId::of(&demo);
        assert_eq!(check_settled(&demo, id.as_ref()), Ok(()));
        std::fs::write(&demo, b"HLDEMO\0\0 a longer demo").unwrap();
        assert_eq!(
            check_settled(&demo, id.as_ref()),
            Err(NotSettled::Changed),
            "replaced"
        );
        std::fs::remove_file(&demo).unwrap();
        assert_eq!(
            check_settled(&demo, id.as_ref()),
            Err(NotSettled::Changed),
            "gone"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_demo_open_for_writing_is_not_settled_until_its_writer_closes_it() {
        let dir = Scratch::new("settled_writer");
        let demo = demo_in(&dir, "a.dem");
        let id = FileId::of(&demo);
        let writer = std::fs::File::options().append(true).open(&demo).unwrap();
        assert_eq!(
            check_settled(&demo, id.as_ref()),
            Err(NotSettled::BeingWritten)
        );
        drop(writer);
        assert_eq!(check_settled(&demo, id.as_ref()), Ok(()));
    }

    /// A second review of the demo the game is playing: the game opens it
    /// with the C runtime's `fopen(.., "rb")`, which shares it for reading
    /// and writing.
    #[cfg(windows)]
    #[test]
    fn a_demo_the_game_is_playing_is_settled() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ_WRITE: u32 = 0x1 | 0x2;
        let dir = Scratch::new("settled_playing");
        let demo = demo_in(&dir, "a.dem");
        let id = FileId::of(&demo);
        let _playing = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ_WRITE)
            .open(&demo)
            .unwrap();
        assert_eq!(check_settled(&demo, id.as_ref()), Ok(()));
    }

    #[test]
    fn the_first_checked_demo_that_changed_is_named() {
        let dir = Scratch::new("settled_list");
        let mut checked = CheckedDemos::default();
        for name in ["a.dem", "b.dem", "c.dem"] {
            let demo = demo_in(&dir, name);
            checked.add(&demo, FileId::of(&demo));
        }
        assert_eq!(checked.check_settled(), Ok(()));
        let replaced = dir.join("b.dem");
        std::fs::write(&replaced, b"HLDEMO\0\0 a longer demo").unwrap();
        assert_eq!(
            checked.check_settled(),
            Err((replaced.as_path(), NotSettled::Changed))
        );
    }
}
