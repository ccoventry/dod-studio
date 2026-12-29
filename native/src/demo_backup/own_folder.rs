//! Whether a file found in a backup folder is the demo itself (#1331). One
//! folder of a NAS can be in two shares, each with numbers of its own for the
//! files, so a demo found through one looks like its own backup through the
//! other. Deleting the demo would then delete its only copy.
//!
//! Drives that number their files settle that (`sys::file_identity`). Any other
//! match is asked about (`sys::two_files`). What that leaves open is told by a
//! file made in one folder and then in the other (`sys::one_folder`), once for
//! a pair of folders, since a NAS with a bin keeps each such file there.
//!
//! A copy that Studio made of this very demo was a new file
//! (`KeyCache::remember_copy_of`), so it is one also where the drives can't
//! tell. Its path or the demo's can lead elsewhere since, so the first one of
//! two folders is asked about all the same.
//!
//! Two accounts of Google Drive's can show one file that is shared between them,
//! each by a number and even a name of its own (a second file of one name gets
//! a number added). Nothing is asked there, since a file made to tell would be
//! uploaded: any match may be the demo, but for a copy that Studio made. So it
//! is between Google Drive and another program's drive, and between two drives
//! of other programs, whose lists of a folder can be old: there only "one
//! folder" is an answer.
//!
//! Not told: two folders that a program keeps the same, such as a folder of
//! this PC's that a cloud program syncs and a drive that shows that cloud, of
//! one account or of two that share it. Their files are two, but a delete in
//! one deletes in the other. Nor a server that shows such a cloud as a share,
//! nor one folder of a server listed by its share and by another program's
//! drive whose list of it is old. Nor a copy of Studio's own that a NAS has
//! since made one file with the demo, under both names, to save room: a delete
//! of one name leaves the other. Nor every one of Studio's own
//! copies where the demos' folder was since set to one that joins their disk and
//! the backup's: the first copy asked about answers for its folder.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use hl_demo_auditor::{KeyCache, canonical_unopened, stamp_unopened};

use super::layout::Root;
use crate::sys::one_folder::{Folders, KnownFolders, TRIES};
use crate::sys::streaming_drive::{DriveKind, StreamingDrives};
use crate::sys::two_files::{are_two_files, is_on_windows_share};

/// What may be one thing with two names.
#[derive(Clone, Copy, Debug)]
pub(super) enum Pair<'a> {
    /// A folder with demos and one with backups.
    Folders(&'a Path, &'a Path),
    /// A demo and a file of its name with its contents.
    Files {
        demo: &'a Path,
        copy: &'a Path,
        /// Neither is only in the cloud, where opening it could download it.
        may_open: bool,
    },
    /// A demo and a file with its contents under another name.
    Renamed { demo: &'a Path, copy: &'a Path },
}

impl<'a> Pair<'a> {
    fn folders(self) -> (&'a Path, &'a Path) {
        let folder_of = |file: &'a Path| file.parent().unwrap_or(file);
        match self {
            Self::Folders(demos, backups) => (demos, backups),
            Self::Files { demo, copy, .. } | Self::Renamed { demo, copy } => {
                (folder_of(demo), folder_of(copy))
            }
        }
    }
}

/// What the drives say of a [`Pair`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Told {
    pub(super) folders: Folders,
    pub(super) holds: Holds,
}

/// What else an answer about two files holds for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Holds {
    /// Every file of the two folder trees.
    BothTrees,
    /// A doubt goes for the files beside it too: the folder may be the demos'.
    ItsFolder,
    /// Nothing: any other match is asked about itself.
    ThisPair,
}

/// What a folder is on, as far as that says how to ask about it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    /// A disk of this PC.
    Disk,
    /// Google Drive's streaming drive, with the name of its volume: each
    /// account has one.
    GoogleDrive(String),
    /// A Windows network folder (SMB).
    Share,
    /// Another program's drive or network, which can show anything, with the
    /// name of its volume.
    Other(String),
    /// It can't be reached now.
    NoAnswer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Question {
    /// The two are two: their drives' numbers would show one file.
    Settled,
    /// This PC's disk and a share: they are one only when this PC is the
    /// server, and it shows its folders as they are.
    OfTrees,
    /// A server or a program can join disks and link folders, so a file says
    /// nothing of the one beside it.
    OfEachFile,
    /// They can show one file, by any name, and there is no way to ask.
    NoneToAsk,
    /// As [`Self::NoneToAsk`], but a file made in one folder and seen in the
    /// other says that they are one.
    OnlyIfOne,
}

fn question(demos: &Place, backups: &Place) -> Question {
    use Place::{Disk, GoogleDrive, NoAnswer, Other, Share};
    match (demos, backups) {
        (NoAnswer, _) | (_, NoAnswer) => Question::NoneToAsk,
        (GoogleDrive(one), GoogleDrive(other)) if one != other => Question::NoneToAsk,
        // Another program's drive can show that very cloud.
        (GoogleDrive(_), Other(_)) | (Other(_), GoogleDrive(_)) => Question::NoneToAsk,
        (Other(one), Other(other)) if one != other => Question::OnlyIfOne,
        (GoogleDrive(_), _) | (_, GoogleDrive(_)) | (Disk, Disk) => Question::Settled,
        (Disk, Share) | (Share, Disk) => Question::OfTrees,
        _ => Question::OfEachFile,
    }
}

/// Asks the drives about a [`Pair`].
pub(super) struct Drives {
    streaming: StreamingDrives,
    known: KnownFolders,
    /// The folders that said what they are on.
    places: HashMap<PathBuf, Place>,
}

impl Drives {
    pub(super) fn new() -> Self {
        Self {
            streaming: StreamingDrives::installed(),
            known: KnownFolders::default(),
            places: HashMap::new(),
        }
    }

    pub(super) fn ask(&mut self, pair: &Pair<'_>) -> Told {
        let (demos, backups) = pair.folders();
        let question = question(&self.place_of(demos), &self.place_of(backups));
        judge(question, pair, &mut self.known)
    }

    fn place_of(&mut self, folder: &Path) -> Place {
        if let Some(known) = self.places.get(folder) {
            return known.clone();
        }
        let kind = self.streaming.kind_of(folder);
        let place = match kind {
            Some(DriveKind::Disk) => Place::Disk,
            Some(DriveKind::GoogleDrive) => Place::GoogleDrive(volume_of(folder)),
            None if !folder.is_dir() => Place::NoAnswer,
            _ if is_on_windows_share(folder) => Place::Share,
            Some(DriveKind::OtherProgram) | None => Place::Other(volume_of(folder)),
        };
        // One that didn't answer may do so later.
        if kind.is_some() {
            self.places.insert(folder.to_path_buf(), place.clone());
        }
        place
    }
}

/// The questions [`judge`] asks.
trait Asked {
    /// Whether two paths are two files; `None` when that can't be told.
    fn are_two(&mut self, demo: &Path, copy: &Path) -> Option<bool>;
    fn compare_folders(&mut self, demos: &Path, backups: &Path) -> Folders;
}

impl Asked for KnownFolders {
    fn are_two(&mut self, demo: &Path, copy: &Path) -> Option<bool> {
        are_two_files(demo, copy, self).ok()
    }

    fn compare_folders(&mut self, demos: &Path, backups: &Path) -> Folders {
        self.compare(demos, backups)
    }
}

/// What the answers to `question` say of `pair`.
fn judge(question: Question, pair: &Pair<'_>, asked: &mut impl Asked) -> Told {
    let (demos, backups) = pair.folders();
    let told = |folders, holds| Told { folders, holds };
    // Once a file was asked about.
    let holds = match question {
        Question::OfTrees => Holds::BothTrees,
        _ => Holds::ItsFolder,
    };
    match (question, *pair) {
        (Question::Settled, _) => told(Folders::Apart, Holds::BothTrees),
        (Question::NoneToAsk, _) => told(Folders::CantTell, Holds::ThisPair),
        (Question::OnlyIfOne, Pair::Renamed { .. }) => told(Folders::CantTell, Holds::ThisPair),
        (Question::OnlyIfOne, _) => match asked.compare_folders(demos, backups) {
            Folders::One => told(Folders::One, Holds::ThisPair),
            Folders::Apart | Folders::CantTell => told(Folders::CantTell, Holds::ThisPair),
        },
        // If its folder were the demo's, the demo's own name would be there
        // too, and is asked about.
        (_, Pair::Renamed { .. }) => told(Folders::Apart, Holds::ThisPair),
        // A share of this PC's own disk has that disk's numbers, so the two
        // were told apart by those; a file that can be asked about says more.
        (
            Question::OfTrees,
            Pair::Folders(..)
            | Pair::Files {
                may_open: false, ..
            },
        ) => told(Folders::Apart, Holds::ItsFolder),
        (
            Question::OfEachFile,
            Pair::Folders(..)
            | Pair::Files {
                may_open: false, ..
            },
        ) => told(asked.compare_folders(demos, backups), Holds::ItsFolder),
        (_, Pair::Files { demo, copy, .. }) => match asked.are_two(demo, copy) {
            Some(true) => told(Folders::Apart, holds),
            Some(false) => match asked.compare_folders(demos, backups) {
                // A link to the one file, and no word on what else is there.
                Folders::Apart => told(Folders::CantTell, Holds::ItsFolder),
                Folders::One | Folders::CantTell => told(Folders::One, holds),
            },
            None => told(asked.compare_folders(demos, backups), holds),
        },
    }
}

/// The volume `folder` is on, links followed. Not every drive of another
/// program can resolve a path of its own.
fn volume_of(folder: &Path) -> String {
    let real = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    crate::sys::disk::volume_key(&real).unwrap_or_default()
}

/// What is known of the pairs of one scan or copy job.
pub(super) struct OwnFolders<'a> {
    ask: &'a mut dyn FnMut(&Pair<'_>) -> Told,
    /// Each pair of folder trees' answer and how often it was asked for: up to
    /// [`TRIES`] files, since another program can have one open for a moment.
    trees: HashMap<(PathBuf, PathBuf), (Folders, usize)>,
    /// As `trees`, for the folders of a demo and of Studio's own copy of it.
    own_copies: HashMap<(PathBuf, PathBuf), (Folders, usize)>,
    /// The files that may be the demo, and those that surely aren't.
    in_doubt: HashSet<PathBuf>,
    sure: HashSet<PathBuf>,
    /// The folders of those in doubt.
    folders_in_doubt: HashSet<PathBuf>,
    /// A demo and a copy of which the one may be the other, by [`pair_key`].
    pairs_in_doubt: HashSet<(String, String)>,
}

impl<'a> OwnFolders<'a> {
    pub(super) fn new(ask: &'a mut dyn FnMut(&Pair<'_>) -> Told) -> Self {
        Self {
            ask,
            trees: HashMap::new(),
            in_doubt: HashSet::new(),
            sure: HashSet::new(),
            folders_in_doubt: HashSet::new(),
            pairs_in_doubt: HashSet::new(),
            own_copies: HashMap::new(),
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
            let pair = Pair::Folders(&root.given, &backup.given);
            (self.ask)(&pair).folders == Folders::One
        })
    }

    fn doubt_pair(&mut self, demo: &Path, copy: &Path) {
        self.pairs_in_doubt.insert(pair_key(demo, copy));
    }

    /// Whether `demo`, found in `root`, and `copy`, found in `backup`, are one
    /// file. A copy under another name mostly can't be: what is said of the
    /// demo's own name is said of its folder ([`Self::is_in_doubt`]).
    pub(super) fn tell(
        &mut self,
        (demo, root): (&Path, &Path),
        (copy, backup): (&Path, &Path),
        in_cloud: &mut dyn FnMut(&Path) -> bool,
    ) -> Folders {
        if !is_one_name(demo, copy) {
            let told = (self.ask)(&Pair::Renamed { demo, copy }).folders;
            if told == Folders::CantTell {
                self.doubt_pair(demo, copy);
            }
            return told;
        }
        let key = where_they_part((demo, root), (copy, backup));
        if let Some(&(told, tries)) = self.trees.get(&key)
            && (told != Folders::CantTell || tries == TRIES)
        {
            return told;
        }
        let told = (self.ask)(&Pair::Files {
            demo,
            copy,
            may_open: !in_cloud(demo) && !in_cloud(copy),
        });
        if told.holds == Holds::ThisPair && told.folders == Folders::CantTell {
            self.doubt_pair(demo, copy);
        } else if told.holds == Holds::BothTrees {
            let tries = self.trees.get(&key).map_or(0, |(_, tries)| *tries);
            self.trees.insert(key, (told.folders, tries + 1));
        } else if told.folders == Folders::CantTell {
            self.in_doubt.insert(copy.to_path_buf());
            let folder = copy.parent().map(Path::to_path_buf);
            self.folders_in_doubt.extend(folder);
        } else {
            self.sure.insert(copy.to_path_buf());
        }
        told.folders
    }

    /// Whether `copy`, which Studio made from `demo`, is that demo by now. The
    /// first answer holds for all of Studio's copies in its folder: a path that
    /// leads elsewhere mostly does so for all that is in it.
    pub(super) fn is_the_demo_now(
        &mut self,
        (demo, root): (&Path, &Path),
        (copy, backup): (&Path, &Path),
        in_cloud: &mut dyn FnMut(&Path) -> bool,
    ) -> bool {
        if !is_one_name(demo, copy) {
            return false;
        }
        let trees = where_they_part((demo, root), (copy, backup));
        if let Some(&(told, _)) = self.trees.get(&trees)
            && told != Folders::CantTell
        {
            return told == Folders::One;
        }
        let folder_of = |file: &Path| file.parent().unwrap_or(file).to_path_buf();
        let folders = (folder_of(demo), folder_of(copy));
        let known = self.own_copies.get(&folders).copied();
        let (told, tries) = known.unwrap_or((Folders::CantTell, 0));
        if told != Folders::CantTell || tries == TRIES {
            return told == Folders::One;
        }
        let may_open = !in_cloud(demo) && !in_cloud(copy);
        let told = (self.ask)(&Pair::Files {
            demo,
            copy,
            may_open,
        })
        .folders;
        // One that can't be opened says little of the files beside it.
        if may_open || told == Folders::One {
            self.own_copies.insert(folders, (told, tries + 1));
        }
        told == Folders::One
    }

    /// [`Self::tell`], where a copy that `cache` says Studio made of `demo` is
    /// in doubt only when the drives say that it is the demo by now.
    pub(super) fn tell_also_own_copies(
        &mut self,
        demo: (&Path, &Path),
        copy: (&Path, &Path),
        cache: &KeyCache,
        in_cloud: &mut dyn FnMut(&Path) -> bool,
    ) -> Folders {
        if !is_made_from(copy.0, demo.0, cache) {
            return self.tell(demo, copy, in_cloud);
        }
        match self.is_the_demo_now(demo, copy, in_cloud) {
            true => Folders::One,
            false => Folders::Apart,
        }
    }

    /// Whether `copy` may be `demo`, once every demo was asked about.
    pub(super) fn is_in_doubt(&self, demo: &Path, copy: &Path) -> bool {
        let of_trees = self.trees.iter().any(|((_, backups), (told, _))| {
            *told == Folders::CantTell && copy.starts_with(backups)
        });
        let is_beside_one = copy
            .parent()
            .is_some_and(|f| self.folders_in_doubt.contains(f));
        of_trees
            || self.pairs_in_doubt.contains(&pair_key(demo, copy))
            || self.in_doubt.contains(copy)
            || (is_beside_one && !self.sure.contains(copy))
    }
}

/// The texts of two paths: a scan's rows hold them so, and a name with a broken
/// character isn't its text.
fn pair_key(demo: &Path, copy: &Path) -> (String, String) {
    let text = |path: &Path| path.to_string_lossy().into_owned();
    (text(demo), text(copy))
}

/// Whether Studio made the file at `copy` from `demo`.
fn is_made_from(copy: &Path, demo: &Path, cache: &KeyCache) -> bool {
    let remembered =
        stamp_unopened(copy).and_then(|stamp| cache.sure_entry(&canonical_unopened(copy), stamp));
    let made_from = remembered.and_then(|entry| entry.copy_of);
    made_from.is_some_and(|made_from| made_from == canonical_unopened(demo))
}

fn is_one_name(a: &Path, b: &Path) -> bool {
    let name = |path: &Path| path.file_name().map(|n| n.to_string_lossy().to_lowercase());
    name(a).is_some() && name(a) == name(b)
}

/// The folders of two files without the names both end in, inside `root` and
/// `backup`: `D:\Demos\league\a.dem` and `E:\Backup\Demos\league\a.dem` part
/// at `D:\Demos` and `E:\Backup\Demos`. Where folders are shown as they are,
/// the files' own folders are one just when these are.
pub(super) fn where_they_part(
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

    /// Answers to [`OwnFolders`], by the copy asked about.
    fn told(folders: Folders, of_trees: bool) -> Told {
        let holds = match of_trees {
            true => Holds::BothTrees,
            false => Holds::ItsFolder,
        };
        Told { folders, holds }
    }

    /// Where no drive can be asked.
    const MAY_BE_IT: Told = Told {
        folders: Folders::CantTell,
        holds: Holds::ThisPair,
    };

    /// Tells of `demos` and `copies` below `/demos` and `/usb`, and which of
    /// the copies stay in doubt.
    fn doubts(
        files: &[(&str, &str)],
        ask: &mut dyn FnMut(&Pair<'_>) -> Told,
    ) -> (Vec<Folders>, Vec<bool>) {
        let mut own = OwnFolders::new(ask);
        let mut answers = Vec::new();
        for (demo, copy) in files {
            let demo = Path::new("/demos").join(demo);
            let copy = Path::new("/usb").join(copy);
            let found = (demo.as_path(), Path::new("/demos"));
            answers.push(own.tell(found, (&copy, Path::new("/usb")), &mut |_| false));
        }
        let in_doubt = |(demo, copy): &(&str, &str)| {
            let (demos, backup) = (Path::new("/demos"), Path::new("/usb"));
            own.is_in_doubt(&demos.join(demo), &backup.join(copy))
        };
        (answers, files.iter().map(in_doubt).collect())
    }

    fn is_copy(pair: &Pair<'_>, name: &str) -> bool {
        matches!(pair, Pair::Files { copy, .. } if copy.ends_with(name))
    }

    #[test]
    fn a_tree_is_asked_about_once_and_one_that_can_not_tell_three_times() {
        let names: Vec<String> = (0..5).map(|i| format!("{i}.dem")).collect();
        for (folders, times) in [(Folders::Apart, 1), (Folders::CantTell, TRIES)] {
            let mut asked = 0;
            let files: Vec<(&str, &str)> = names.iter().map(|n| (&**n, &**n)).collect();
            let (answers, _) = doubts(&files, &mut |_| {
                asked += 1;
                told(folders, true)
            });
            assert_eq!(answers, [folders; 5]);
            assert_eq!(asked, times);
        }
    }

    /// A NAS that joins its disks in one folder: `a.dem` is on two of them,
    /// `b.dem` is one file seen both ways.
    #[test]
    fn a_real_copy_says_nothing_of_the_demo_beside_it() {
        let files = [("a.dem", "a.dem"), ("b.dem", "b.dem")];
        let (answers, _) = doubts(&files, &mut |pair| match is_copy(pair, "b.dem") {
            true => told(Folders::One, false),
            false => told(Folders::Apart, false),
        });
        assert_eq!(answers, [Folders::Apart, Folders::One]);
    }

    #[test]
    fn a_doubt_that_a_later_file_settles_marks_nothing() {
        let files = [("a.dem", "a.dem"), ("b.dem", "b.dem")];
        let (answers, in_doubt) = doubts(&files, &mut |pair| match is_copy(pair, "a.dem") {
            true => told(Folders::CantTell, true),
            false => told(Folders::Apart, true),
        });
        assert_eq!(answers, [Folders::CantTell, Folders::Apart]);
        assert_eq!(in_doubt, [false, false]);
    }

    #[test]
    fn a_doubt_holds_for_the_other_names_in_its_folder_not_for_the_sure() {
        let files = [
            ("a.dem", "x/a.dem"),
            ("b.dem", "x/b.dem"),
            ("a.dem", "x/other name.dem"),
            ("a.dem", "y/other name.dem"),
        ];
        let (_, in_doubt) = doubts(&files, &mut |pair| match is_copy(pair, "a.dem") {
            true => told(Folders::CantTell, false),
            false => told(Folders::Apart, false),
        });
        assert_eq!(in_doubt, [true, false, true, false]);
    }

    #[test]
    fn a_doubt_in_one_backup_folder_marks_no_other() {
        let files = [("x/a.dem", "one/a.dem"), ("y/b.dem", "two/b.dem")];
        let (_, in_doubt) = doubts(&files, &mut |pair| match is_copy(pair, "a.dem") {
            true => told(Folders::CantTell, true),
            false => told(Folders::Apart, true),
        });
        assert_eq!(in_doubt, [true, false]);
    }

    /// Tells of `files`, a demo and Studio's own copy of it each, whether they
    /// are one by now; and whether each question let the two be opened.
    fn own_copies(
        files: &[(&str, &str)],
        in_cloud: &mut dyn FnMut(&Path) -> bool,
        says: impl Fn(&Pair<'_>) -> Told,
    ) -> (Vec<bool>, Vec<bool>) {
        let mut asked = Vec::new();
        let mut ask = |pair: &Pair<'_>| {
            asked.push(matches!(pair, Pair::Files { may_open: true, .. }));
            says(pair)
        };
        let mut own = OwnFolders::new(&mut ask);
        let mut answers = Vec::new();
        for (demo, copy) in files {
            let demo = Path::new("/demos").join(demo);
            let copy = Path::new("/usb").join(copy);
            let found = (demo.as_path(), Path::new("/demos"));
            answers.push(own.is_the_demo_now(found, (&copy, Path::new("/usb")), in_cloud));
            assert!(!own.is_in_doubt(&demo, &copy));
        }
        (answers, asked)
    }

    #[test]
    fn studios_own_copies_in_a_folder_share_one_answer() {
        let names = [
            "a.dem", "b.dem", "c.dem", "d.dem", "x/a.dem", "x/b.dem", "x/c.dem", "x/d.dem",
        ];
        let files = names.map(|name| (name, name));
        for (folders, asks) in [
            (Folders::Apart, 2),
            (Folders::One, 2),
            // Out of reach for a moment, or for good.
            (Folders::CantTell, 2 * TRIES),
        ] {
            let (answers, asked) = own_copies(&files, &mut |_| false, |_| told(folders, false));
            assert_eq!(answers, [folders == Folders::One; 8]);
            assert_eq!(asked.len(), asks);
        }
    }

    #[test]
    fn an_answer_for_the_folder_trees_holds_for_studios_own_copies() {
        for folders in [Folders::One, Folders::Apart] {
            let mut asked = 0;
            let mut ask = |_: &Pair<'_>| {
                asked += 1;
                told(folders, true)
            };
            let mut own = OwnFolders::new(&mut ask);
            let demo = |name| (Path::new(name), Path::new("/demos"));
            let copy = |name| (Path::new(name), Path::new("/usb"));
            own.tell(demo("/demos/a.dem"), copy("/usb/a.dem"), &mut |_| false);
            let of_own = (demo("/demos/x/b.dem"), copy("/usb/x/b.dem"));
            let is_one = own.is_the_demo_now(of_own.0, of_own.1, &mut |_| false);
            assert_eq!((is_one, asked), (folders == Folders::One, 1));
        }
        // Trees that didn't tell say nothing of them.
        let mut ask = |pair: &Pair<'_>| match is_copy(pair, "a.dem") {
            true => told(Folders::CantTell, true),
            false => told(Folders::One, false),
        };
        let mut own = OwnFolders::new(&mut ask);
        let (demos, backup) = (Path::new("/demos"), Path::new("/usb"));
        let files = |name| (demos.join(name), backup.join(name));
        let (a, b) = (files("a.dem"), files("b.dem"));
        own.tell((&a.0, demos), (&a.1, backup), &mut |_| false);
        assert!(own.is_the_demo_now((&b.0, demos), (&b.1, backup), &mut |_| false));
    }

    #[test]
    fn an_answer_holds_for_its_two_folders_only() {
        let files = [
            ("a.dem", "one/a.dem"),
            ("b.dem", "two/b.dem"),
            ("x/c.dem", "one/c.dem"),
        ];
        let (answers, asked) = own_copies(&files, &mut |_| false, |pair| {
            match is_copy(pair, "one/a.dem") {
                true => told(Folders::Apart, false),
                false => told(Folders::One, false),
            }
        });
        assert_eq!((answers, asked.len()), (vec![false, true, true], 3));
    }

    #[test]
    fn studios_own_copy_under_another_name_is_not_asked_about() {
        let one = |_: &Pair<'_>| told(Folders::One, false);
        let (answers, asked) = own_copies(&[("a.dem", "a (2).dem")], &mut |_| false, one);
        assert_eq!((answers, asked), (vec![false], vec![]));
    }

    /// Between a disk and a share, only a file that may be opened tells.
    #[test]
    fn studios_own_copy_only_in_the_cloud_does_not_answer_for_its_folder() {
        for cloud in ["/demos/a.dem", "/usb/a.dem"] {
            let (answers, asked) = own_copies(
                &[("a.dem", "a.dem"), ("b.dem", "b.dem")],
                &mut |path| path == Path::new(cloud),
                |pair| match is_copy(pair, "a.dem") {
                    true => told(Folders::Apart, false),
                    false => told(Folders::One, true),
                },
            );
            assert_eq!((answers, asked), (vec![false, true], vec![false, true]));
        }
    }

    #[test]
    fn a_file_only_in_the_cloud_is_never_opened() {
        let mut asked = Vec::new();
        let mut ask = |pair: &Pair<'_>| {
            asked.push(matches!(pair, Pair::Files { may_open: true, .. }));
            told(Folders::Apart, false)
        };
        let mut own = OwnFolders::new(&mut ask);
        for cloud in ["/demos/a.dem", "/usb/a.dem", "none"] {
            let demo = (Path::new("/demos/a.dem"), Path::new("/demos"));
            let copy = (Path::new("/usb/a.dem"), Path::new("/usb"));
            own.tell(demo, copy, &mut |path| path == Path::new(cloud));
        }
        assert_eq!(asked, [false, false, true]);
    }

    /// Says `two` of any files and `folders` of any folders.
    struct Says {
        two: Option<bool>,
        folders: Folders,
        files_asked: usize,
    }

    impl Asked for Says {
        fn are_two(&mut self, _: &Path, _: &Path) -> Option<bool> {
            self.files_asked += 1;
            self.two
        }

        fn compare_folders(&mut self, _: &Path, _: &Path) -> Folders {
            self.folders
        }
    }

    #[test]
    fn what_the_drives_say_of_two_folders() {
        use Folders::{Apart, CantTell, One};
        use Holds::{BothTrees, ItsFolder, ThisPair};
        let files = |may_open| Pair::Files {
            demo: Path::new("/demos/a.dem"),
            copy: Path::new("/usb/a.dem"),
            may_open,
        };
        let judged = |question, pair, two, folders| {
            let mut says = Says {
                two,
                folders,
                files_asked: 0,
            };
            let told = judge(question, &pair, &mut says);
            (told.folders, told.holds, says.files_asked)
        };
        let of_file = |two, folders| judged(Question::OfEachFile, files(true), two, folders);
        for folders in [Apart, One, CantTell] {
            assert_eq!(of_file(Some(true), folders), (Apart, ItsFolder, 1));
            assert_eq!(of_file(None, folders), (folders, ItsFolder, 1));
            // Unopened, only the folders tell, and never for the whole tree.
            let closed = judged(Question::OfEachFile, files(false), Some(true), folders);
            assert_eq!(closed, (folders, ItsFolder, 0));
            let closed = judged(Question::OfTrees, files(false), Some(true), folders);
            assert_eq!(closed, (Apart, ItsFolder, 0));
        }
        assert_eq!(of_file(Some(false), One), (One, ItsFolder, 1));
        assert_eq!(of_file(Some(false), CantTell), (One, ItsFolder, 1));
        // One file that is linked from two folders.
        assert_eq!(of_file(Some(false), Apart), (CantTell, ItsFolder, 1));
        let of_trees = |two| judged(Question::OfTrees, files(true), two, CantTell);
        assert_eq!(of_trees(Some(true)), (Apart, BothTrees, 1));
        assert_eq!(of_trees(None), (CantTell, BothTrees, 1));
        let folders = Pair::Folders(Path::new("/demos"), Path::new("/usb"));
        let of_folders = |question| judged(question, folders, None, One);
        assert_eq!(of_folders(Question::Settled), (Apart, BothTrees, 0));
        assert_eq!(of_folders(Question::OfTrees), (Apart, ItsFolder, 0));
        assert_eq!(of_folders(Question::OfEachFile), (One, ItsFolder, 0));
        // Another name is asked about only by the drives' kinds.
        let renamed = Pair::Renamed {
            demo: Path::new("/demos/a.dem"),
            copy: Path::new("/usb/a (1).dem"),
        };
        for question in [Question::OfTrees, Question::OfEachFile] {
            assert_eq!(judged(question, renamed, None, One), (Apart, ThisPair, 0));
        }
        for pair in [files(true), files(false), renamed, folders] {
            let told = judged(Question::NoneToAsk, pair, Some(true), Apart);
            assert_eq!(told, (CantTell, ThisPair, 0));
        }
        // Of two drives of other programs only "one folder" is believed.
        let only_if_one = |pair, folders| judged(Question::OnlyIfOne, pair, Some(true), folders);
        for pair in [files(true), files(false), folders] {
            assert_eq!(only_if_one(pair, One), (One, ThisPair, 0));
            assert_eq!(only_if_one(pair, Apart), (CantTell, ThisPair, 0));
        }
        assert_eq!(only_if_one(renamed, One), (CantTell, ThisPair, 0));
    }

    /// Two accounts of Google Drive's: one shared demo can have two names.
    #[test]
    fn a_match_by_any_name_is_in_doubt_where_no_drive_can_be_asked() {
        let files = [("a.dem", "a (1).dem"), ("b.dem", "x/b.dem")];
        let (answers, in_doubt) = doubts(&files, &mut |_| MAY_BE_IT);
        assert_eq!(answers, [Folders::CantTell; 2]);
        assert_eq!(in_doubt, [true, true]);
    }

    /// Demos in a Google account and on a disk, backed up in another account.
    #[test]
    fn a_google_demo_in_doubt_leaves_the_disks_demos_sure() {
        let files = [
            ("google/a.dem", "x/a.dem"),
            ("disk/b.dem", "x/b.dem"),
            // The Google demo's match is a copy of the disk's all the same.
            ("disk/a.dem", "x/a.dem"),
            ("disk/a.dem", "x/a (1).dem"),
        ];
        let (answers, in_doubt) = doubts(&files, &mut |pair| match pair.folders().0 {
            folder if folder.ends_with("google") => MAY_BE_IT,
            _ => told(Folders::Apart, true),
        });
        assert_eq!(answers[1..], [Folders::Apart; 3]);
        assert_eq!(in_doubt, [true, false, false, false]);
    }

    #[test]
    fn studios_own_copy_is_one_where_no_drive_can_be_asked() {
        let cant_tell = |_: &Pair<'_>| MAY_BE_IT;
        let files = [("a.dem", "a.dem"), ("a.dem", "a (2).dem")];
        let (is_the_demo, _) = own_copies(&files, &mut |_| false, cant_tell);
        assert_eq!(is_the_demo, [false, false]);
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
            let pair = Pair::Files {
                demo: &files.0,
                copy: &files.1,
                may_open: true,
            };
            drives.ask(&pair).folders
        };
        let demos = dir.join("demos");
        assert_eq!(ask(&demos, &shared("demos")), Folders::One);
        assert_eq!(ask(&demos, &shared("copy")), Folders::Apart);
        assert_eq!(ask(&shared("demos"), &shared("copy")), Folders::Apart);
        assert_eq!(ask(&demos, &dir.join("copy")), Folders::Apart);
        assert_eq!(drives.place_of(&shared("demos")), Place::Share);
        for folder in ["demos", "copy"] {
            let left = std::fs::read_dir(dir.join(folder)).unwrap().count();
            assert_eq!(left, 1, "only the demo");
        }
    }

    #[test]
    fn only_drives_that_can_show_one_folder_twice_are_asked() {
        use Place::{Disk, GoogleDrive, NoAnswer, Other, Share};
        let account = |name: &str| GoogleDrive(name.to_string());
        let program = |name: &str| Other(name.to_string());
        for (demos, backups) in [
            (Disk, Disk),
            (Disk, account("one")),
            (account("one"), Share),
            (account("one"), account("one")),
        ] {
            assert_eq!(question(&demos, &backups), Question::Settled);
        }
        for (demos, backups) in [
            (account("one"), account("two")),
            (account("one"), program("pool")),
            (program("pool"), account("one")),
            (NoAnswer, Disk),
            (Share, NoAnswer),
        ] {
            assert_eq!(question(&demos, &backups), Question::NoneToAsk);
        }
        let two_programs = question(&program("dav"), &program("pool"));
        assert_eq!(two_programs, Question::OnlyIfOne);
        assert_eq!(question(&Disk, &Share), Question::OfTrees);
        assert_eq!(question(&Share, &Disk), Question::OfTrees);
        for each in [
            (Share, Share),
            (Disk, program("pool")),
            (program("pool"), Share),
            (program("pool"), program("pool")),
        ] {
            assert_eq!(question(&each.0, &each.1), Question::OfEachFile);
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_google_account_is_one_place_by_any_path() {
        let dir = crate::test_support::Scratch::new("own_folder_account");
        for folder in ["demos", "backup"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        let link = dir.join("link");
        crate::sys::junction::create(&link, &dir.join("backup")).unwrap();
        let mut drives = Drives {
            streaming: StreamingDrives::standing_in(),
            ..Drives::new()
        };
        let place = drives.place_of(&dir.join("demos"));
        assert!(matches!(&place, Place::GoogleDrive(name) if name.contains("volume{")));
        assert_eq!(drives.place_of(&dir.join("backup")), place);
        assert_eq!(drives.place_of(&link), place);
        assert_eq!(drives.place_of(&dir.join("gone")), Place::NoAnswer);
        crate::sys::junction::remove(&link).unwrap();
    }
}
