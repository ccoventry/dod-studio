//! Whether a file found in a backup folder is the demo itself (#1331). One
//! folder of a NAS can be in two shares, each with numbers of its own for the
//! files, so a demo found through one looks like its own backup through the
//! other. Deleting the demo would then delete its only copy.
//!
//! Drives that number their files settle that (`sys::file_identity`). For the
//! others one demo is asked about for a whole pair of folder trees
//! (`sys::two_files`). Only what that leaves open is told by a file made in one
//! folder and then in the other (`sys::one_folder`), since a NAS with a bin
//! keeps each such file there.
//!
//! Not told: a drive another program makes of a Google Drive that is also on
//! this PC as Google's own, since no file is made in a cloud for this.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::layout::Root;
use crate::sys::one_folder::{Folders, KnownFolders};
use crate::sys::streaming_drive::{DriveKind, StreamingDrives};
use crate::sys::two_files::are_two_files;

/// The files asked about for one pair of folders before it stays open: another
/// program can have one of them open for a moment.
const TRIES: usize = 3;

/// A folder with demos and one with backups, that may be one.
pub(super) struct Pair<'a> {
    pub(super) demos: &'a Path,
    pub(super) backups: &'a Path,
    /// A demo below the first and the file below the second that is that demo
    /// if the two are one; `None` when none is known, or one of them is only in
    /// the cloud and must not be opened.
    pub(super) files: Option<(&'a Path, &'a Path)>,
}

/// Asks the drives about a [`Pair`].
pub(super) struct Drives {
    streaming: StreamingDrives,
    known: KnownFolders,
}

impl Drives {
    pub(super) fn new() -> Self {
        Self {
            streaming: StreamingDrives::installed(),
            known: KnownFolders::default(),
        }
    }

    pub(super) fn ask(&mut self, pair: &Pair<'_>) -> Folders {
        let kinds = [pair.demos, pair.backups].map(|folder| self.streaming.kind_of(folder));
        if !may_hide_one_folder(kinds) {
            return Folders::Apart;
        }
        let Some((demo, copy)) = pair.files else {
            // A share of this PC's own disk has that disk's numbers.
            return match kinds.contains(&Some(DriveKind::Disk)) {
                true => Folders::Apart,
                false => self.known.compare(pair.demos, pair.backups),
            };
        };
        match are_two_files(demo, copy, &mut self.known) {
            Ok(true) => Folders::Apart,
            Ok(false) => match self.known.compare(pair.demos, pair.backups) {
                // A link to the one file, and no word on what else is there.
                Folders::Apart => Folders::CantTell,
                Folders::One | Folders::CantTell => Folders::One,
            },
            Err(_) => self.known.compare(pair.demos, pair.backups),
        }
    }
}

/// Whether folders on these two drives can be one without their numbers
/// showing it.
fn may_hide_one_folder(kinds: [Option<DriveKind>; 2]) -> bool {
    let is = |kind| move |k: &Option<DriveKind>| *k == Some(kind);
    !kinds.iter().any(is(DriveKind::GoogleDrive)) && !kinds.iter().all(is(DriveKind::Disk))
}

/// What is known of the pairs of one scan or copy job.
pub(super) struct OwnFolders<'a> {
    ask: &'a mut dyn FnMut(&Pair<'_>) -> Folders,
    /// Each pair's answer and how often it was asked for.
    told: HashMap<(PathBuf, PathBuf), (Folders, usize)>,
}

impl<'a> OwnFolders<'a> {
    pub(super) fn new(ask: &'a mut dyn FnMut(&Pair<'_>) -> Folders) -> Self {
        Self {
            ask,
            told: HashMap::new(),
        }
    }

    /// The first two of `roots` and `backups` that are one folder.
    pub(super) fn one_of_both<'r>(
        &mut self,
        roots: &'r [Root],
        backups: &'r [Root],
    ) -> Option<(&'r Root, &'r Root)> {
        let mut pairs = roots
            .iter()
            .flat_map(|root| backups.iter().map(move |backup| (root, backup)));
        pairs.find(|(root, backup)| {
            let pair = Pair {
                demos: &root.given,
                backups: &backup.given,
                files: None,
            };
            (self.ask)(&pair) == Folders::One
        })
    }

    /// Whether `demo`, found in `root`, and `copy`, found in `backup`, are one
    /// name in one folder, and the two folders that says it of. A copy under
    /// another name can't be: if its folder were the demo's, the demo's own
    /// name would be there too.
    pub(super) fn tell(
        &mut self,
        (demo, root): (&Path, &Path),
        (copy, backup): (&Path, &Path),
        in_cloud: &mut dyn FnMut(&Path) -> bool,
    ) -> (Folders, PathBuf, PathBuf) {
        let (demos, backups) = where_they_part((demo, root), (copy, backup));
        if !is_one_name(demo, copy) {
            return (Folders::Apart, demos, backups);
        }
        let key = (demos.clone(), backups.clone());
        let (told, tries) = self
            .told
            .get(&key)
            .copied()
            .unwrap_or((Folders::CantTell, 0));
        if told != Folders::CantTell || tries == TRIES {
            return (told, demos, backups);
        }
        let may_open = !in_cloud(demo) && !in_cloud(copy);
        let told = (self.ask)(&Pair {
            demos: &demos,
            backups: &backups,
            files: may_open.then_some((demo, copy)),
        });
        self.told.insert(key, (told, tries + 1));
        (told, demos, backups)
    }
}

fn is_one_name(a: &Path, b: &Path) -> bool {
    let name = |path: &Path| path.file_name().map(|n| n.to_string_lossy().to_lowercase());
    name(a).is_some() && name(a) == name(b)
}

/// The folders of two files without the names both end in, inside `root` and
/// `backup`: `D:\Demos\league\a.dem` and `E:\Backup\Demos\league\a.dem` part
/// at `D:\Demos` and `E:\Backup\Demos`. The folders of the files are one just
/// when these are, so one question answers for a whole tree.
fn where_they_part(
    (demo, root): (&Path, &Path),
    (copy, backup): (&Path, &Path),
) -> (PathBuf, PathBuf) {
    let folder_of = |path: &Path| path.parent().unwrap_or(path).to_path_buf();
    let (mut a, mut b) = (folder_of(demo), folder_of(copy));
    while a != root && b != backup && is_one_name(&a, &b) {
        (a, b) = (folder_of(&a), folder_of(&b));
    }
    (a, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_trees_part_above_the_names_they_share() {
        let part = |demo: &str, copy: &str| {
            let (a, b) = where_they_part(
                (Path::new(demo), Path::new("/demos")),
                (Path::new(copy), Path::new("/usb/backup")),
            );
            (a, b)
        };
        let paths = |a: &str, b: &str| (PathBuf::from(a), PathBuf::from(b));
        assert_eq!(
            part("/demos/league/a.dem", "/usb/backup/demos/League/a.dem"),
            paths("/demos", "/usb/backup/demos")
        );
        assert_eq!(
            part("/demos/league/a.dem", "/usb/backup/old/a.dem"),
            paths("/demos/league", "/usb/backup/old")
        );
        // Never above the listed folders.
        assert_eq!(
            part("/demos/a.dem", "/usb/backup/a.dem"),
            paths("/demos", "/usb/backup")
        );
    }

    #[test]
    fn a_tree_is_asked_about_once_and_one_that_can_not_tell_three_times() {
        let mut asked = 0;
        let mut ask = |pair: &Pair<'_>| {
            asked += 1;
            match pair.backups.ends_with("shut") {
                true => Folders::CantTell,
                false => Folders::Apart,
            }
        };
        let mut own = OwnFolders::new(&mut ask);
        let mut tell = |copy: &str| {
            let name = Path::new(copy).file_name().unwrap();
            let demo = Path::new("/demos").join(name);
            let demo = (demo.as_path(), Path::new("/demos"));
            let copy = (Path::new(copy), Path::new("/usb"));
            own.tell(demo, copy, &mut |_| false).0
        };
        for i in 0..5 {
            assert_eq!(tell(&format!("/usb/x/{i}.dem")), Folders::Apart);
            assert_eq!(tell(&format!("/usb/shut/{i}.dem")), Folders::CantTell);
        }
        assert_eq!(asked, 1 + TRIES);
    }

    /// Through this PC's own share, which stands in for a NAS.
    #[cfg(windows)]
    #[test]
    fn a_folder_and_its_share_are_one_and_a_copy_of_it_is_not() {
        let dir = crate::test_support::Scratch::new("own_folder_share");
        for folder in ["demos", "copy"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
            std::fs::write(dir.join(folder).join("a.dem"), b"HLDEMO").unwrap();
        }
        let shared = |folder: &str| {
            let real = std::fs::canonicalize(dir.join(folder)).unwrap();
            let text = real.to_string_lossy().replace(r"\\?\", "");
            let (letter, rest) = text.split_once(':').unwrap();
            PathBuf::from(format!(r"\\localhost\{letter}${rest}"))
        };
        if !shared("demos").is_dir() {
            assert!(std::env::var_os("CI").is_none(), "no share in CI");
            eprintln!("skipped: this user can't open the PC's own share");
            return;
        }
        let mut drives = Drives::new();
        let mut ask = |demos: &Path, backups: &Path| {
            let files = (demos.join("a.dem"), backups.join("a.dem"));
            drives.ask(&Pair {
                demos,
                backups,
                files: Some((&files.0, &files.1)),
            })
        };
        let demos = dir.join("demos");
        assert_eq!(ask(&demos, &shared("demos")), Folders::One);
        assert_eq!(ask(&demos, &shared("copy")), Folders::Apart);
        assert_eq!(ask(&shared("demos"), &shared("copy")), Folders::Apart);
        assert_eq!(ask(&demos, &dir.join("copy")), Folders::Apart);
        for folder in ["demos", "copy"] {
            let left = std::fs::read_dir(dir.join(folder)).unwrap().count();
            assert_eq!(left, 1, "only the demo");
        }
    }

    #[test]
    fn only_drives_that_number_their_files_need_no_question() {
        use DriveKind::{Disk, GoogleDrive, OtherProgram};
        let hides = |a, b| may_hide_one_folder([a, b]);
        assert!(!hides(Some(Disk), Some(Disk)));
        assert!(!hides(Some(Disk), Some(GoogleDrive)));
        assert!(!hides(Some(OtherProgram), Some(GoogleDrive)));
        // A share is no disk of this PC, and no answer is no promise.
        assert!(hides(Some(OtherProgram), Some(OtherProgram)));
        assert!(hides(Some(Disk), Some(OtherProgram)));
        assert!(hides(Some(Disk), None));
    }
}
