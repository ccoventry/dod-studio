//! Which demos a backup folder already holds a copy of (#1331): the Demo
//! Auditor's Backups tab. A copy counts under any name and in any folder, by
//! the duplicate check's own rule: the same size, first 64 KiB and last
//! 64 KiB, and the same whole-file hash where both are remembered.
//!
//! A file whose data is only in the cloud (OneDrive's online-only files,
//! Google Drive's streaming drive) is never opened, since that would download
//! it. It is compared by what an earlier read of it left in the [`KeyCache`],
//! as Studio's own copies do, and otherwise by its size alone, which the
//! answer says ([`Likeness::SizeOnly`]).
//!
//! The archives a demo can be backed up in are `backup.rs`'s.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use crate::keys::head_hash;
use crate::lanes::{Readers, drive_of};
use crate::{
    AuditProgress, KEY_BYTES, KeyCache, Stamp, canonical_unopened, stamp_unopened, tail_hash,
};

/// How a backup file was matched with a demo, the surest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Likeness {
    /// Every byte: both whole-file hashes are remembered, as for the copies
    /// Studio makes, or the files are short enough to be read whole.
    Whole,
    /// The same size, first 64 KiB and last 64 KiB. What is between them was
    /// not compared.
    Ends,
    /// The same size, and one of the two is only in the cloud, unread.
    SizeOnly,
}

/// A file in a backup folder that is a copy of a demo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderCopy {
    pub path: PathBuf,
    pub likeness: Likeness,
    /// The time up to which both files are known to be the same, in seconds since
    /// 1970: when all of each was last read, the earlier of the two. `None` when
    /// one wasn't, or for a short one of which that isn't known.
    pub read_whole_at: Option<u64>,
    /// Studio made it from the demo at this path, so it was another file then.
    pub made_from_it: bool,
}

/// One demo and where it is backed up: nowhere when `copies` is empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DemoStatus {
    pub path: PathBuf,
    pub size: u64,
    /// The surest match first, then by path.
    pub copies: Vec<FolderCopy>,
    /// Files that an earlier read of all of both found different from the demo,
    /// though they start and end as it does or were the same once.
    pub different: Vec<DifferentFile>,
    /// The demo isn't what it was at an earlier read, and wasn't found the same as
    /// a backup since ([`crate::KeyEntry::went_bad`]).
    pub went_bad: bool,
    /// The demo can't be read, so whether it is backed up can't be told.
    pub unreadable: bool,
}

/// See [`DemoStatus::different`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DifferentFile {
    pub path: PathBuf,
    /// When all of it was last read, in seconds since 1970, if that is known.
    pub read_at: Option<u64>,
    pub damaged: Damaged,
}

/// Which of a demo and a file isn't what it was when they were the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Damaged {
    Demo,
    File,
    Both,
    /// They never were, as far as is known: either can be.
    Either,
}

/// What [`find_folder_backups`] found, one entry per demo in their order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderBackups {
    pub demos: Vec<DemoStatus>,
    /// The files in the backup folders that may be a copy, by their size, and
    /// can't be read. One whose size can't be told either is among them.
    pub unread_backups: Vec<PathBuf>,
    /// Files opened; the rest were remembered, in the cloud, or have a size
    /// nothing on the other side has.
    pub reads: usize,
}

/// What an earlier read of all of a file left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WholeFile {
    hash: u64,
    read_at: Option<u64>,
}

/// What is known of a file's contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Contents {
    Known {
        head: u64,
        tail: u64,
        full: Option<WholeFile>,
    },
    /// Only in the cloud, and never read before.
    InCloud,
    Unreadable,
    /// No file on the other side has its size.
    NotNeeded,
}

impl Contents {
    fn whole_file(&self) -> Option<WholeFile> {
        match self {
            Self::Known { full, .. } => *full,
            _ => None,
        }
    }
}

/// One file of either side.
struct Side {
    path: PathBuf,
    canonical: PathBuf,
    stamp: Option<Stamp>,
    contents: Contents,
    /// The demo Studio made it from.
    copy_of: Option<PathBuf>,
    /// [`crate::KeyEntry::was`], and [`crate::KeyEntry::went_bad`].
    was: Option<u64>,
    went_bad: bool,
}

impl Side {
    fn size(&self) -> Option<u64> {
        self.stamp.map(|s| s.size)
    }
}

/// What a search for backups works with.
pub struct BackupSearch<'a> {
    /// Whether reading a file would download it; such a file is not opened.
    pub in_cloud: &'a mut dyn FnMut(&Path) -> bool,
    /// Whether two paths lead to one file.
    pub is_same_file: fn(&Path, &Path) -> bool,
    /// Every file's contents as an earlier read left them, added to.
    pub cache: &'a mut KeyCache,
    pub cancel: &'a AtomicBool,
    pub progress: &'a Option<Sender<AuditProgress>>,
}

impl BackupSearch<'_> {
    fn send(&self, msg: AuditProgress) {
        send(self.progress, msg);
    }
}

/// Finds each of `demos`' copies among `backups`, the demo files in the
/// backup folders. Reads the first and last 64 KiB of the files that share a
/// size across the two sides and that the cache doesn't remember, several at
/// a time, and remembers them. Sends one `Keying` with the number of files,
/// then one `Hashing` for each. `None` when cancelled.
pub fn find_folder_backups(
    demos: &[PathBuf],
    backups: &[PathBuf],
    search: &mut BackupSearch<'_>,
) -> Option<FolderBackups> {
    let readers = Readers::system();
    let mut demos = look_at(demos, &readers, search.cancel)?;
    let mut backups = look_at(backups, &readers, search.cancel)?;
    for file in demos.iter().chain(&backups) {
        search.cache.mark_seen(&file.canonical);
    }
    search.send(AuditProgress::Keying(demos.len() + backups.len()));

    let demo_sizes: HashSet<u64> = demos.iter().filter_map(Side::size).collect();
    let backup_sizes: HashSet<u64> = backups.iter().filter_map(Side::size).collect();
    note_marks(demos.iter_mut().chain(&mut backups), search.cache);
    let of_demos = Learn {
        other_sizes: &backup_sizes,
        reads_bad_anew: true,
        held_by_bad: &HashSet::new(),
    };
    let mut reads = learn_contents(&mut demos, &of_demos, &readers, search)?;
    // A start or an end that isn't what it was tells of the rest too.
    note_marks(demos.iter_mut(), search.cache);
    let bad_demos = demos.iter().filter(|demo| demo.went_bad);
    let of_backups = Learn {
        other_sizes: &demo_sizes,
        reads_bad_anew: false,
        held_by_bad: &bad_demos.filter_map(|demo| demo.was).collect(),
    };
    reads += learn_contents(&mut backups, &of_backups, &readers, search)?;
    note_marks(backups.iter_mut(), search.cache);

    let mut by_size: HashMap<u64, Vec<&Side>> = HashMap::new();
    for file in &backups {
        if let Some(size) = file.size() {
            by_size.entry(size).or_default().push(file);
        }
    }
    let unread_backups = backups
        .iter()
        .filter(|file| file.stamp.is_none() || file.contents == Contents::Unreadable)
        .map(|file| file.path.clone())
        .collect();
    remember_the_same(&demos, &by_size, search.cache);
    let crowded = sizes_of_different_demos(&demos);
    let demos = demos
        .iter()
        .map(|demo| {
            let size = demo.size().unwrap_or(0);
            let same_size = by_size.get(&size).map(Vec::as_slice).unwrap_or_default();
            let copies = copies_among(demo, same_size, crowded.contains(&size));
            let is_whole = |path: &Path| {
                let mut whole = copies.iter().filter(|c| c.likeness == Likeness::Whole);
                whole.any(|c| c.path == path)
            };
            // One so short that its ends are all of it shows its repair.
            let mut different: Vec<_> = same_size
                .iter()
                .filter(|file| !is_whole(&file.path))
                .filter_map(|file| different(demo, file))
                .collect();
            let is_good_copy = |file: &DifferentFile| file.damaged == Damaged::Demo;
            // A hard link is as bad, whatever an earlier read by its name found.
            let is_same_file = search.is_same_file;
            different.retain(|file| !is_good_copy(file) || !is_same_file(&file.path, &demo.path));
            // What its backups don't hold any more an alike demo may.
            let holds_it = |file: &&&Side| file.contents.whole_file().map(|f| f.hash) == demo.was;
            let is_as_it_was = same_size
                .iter()
                .filter(holds_it)
                .any(|file| is_whole(&file.path));
            if demo.went_bad && !is_as_it_was && !different.iter().any(is_good_copy) {
                different.extend(good_file_elsewhere(demo, search));
            }
            let has_good_copy = different.iter().any(is_good_copy);
            let is_repaired = copies.iter().any(|c| c.likeness == Likeness::Whole);
            DemoStatus {
                path: demo.path.clone(),
                size,
                went_bad: demo.went_bad && (has_good_copy || !is_repaired),
                different,
                copies,
                unreadable: demo.stamp.is_none() || demo.contents == Contents::Unreadable,
            }
        })
        .collect();
    Some(FolderBackups {
        demos,
        unread_backups,
        reads,
    })
}

fn send(progress: &Option<Sender<AuditProgress>>, msg: AuditProgress) {
    if let Some(tx) = progress {
        let _ = tx.send(msg);
    }
}

/// Each path with its canonical form and stamp, opening none of the files.
/// `None` when cancelled.
fn look_at(paths: &[PathBuf], readers: &Readers, cancel: &AtomicBool) -> Option<Vec<Side>> {
    let looked = readers.map(
        paths,
        |path| drive_of(path),
        cancel,
        |path| Side {
            path: path.clone(),
            canonical: canonical_unopened(path),
            stamp: stamp_unopened(path),
            contents: Contents::NotNeeded,
            copy_of: None,
            was: None,
            went_bad: false,
        },
    );
    // A file is missing only when the cancel came first.
    looked.into_iter().collect()
}

/// Fills in what `cache` knows of the `files` before what they hold now.
fn note_marks<'a>(files: impl Iterator<Item = &'a mut Side>, cache: &KeyCache) {
    for file in files {
        let entry = file
            .stamp
            .and_then(|stamp| cache.sure_entry(&file.canonical, stamp));
        if let Some(entry) = entry {
            (file.was, file.went_bad) = (entry.was, entry.went_bad);
        }
    }
}

/// Has `cache` know the demos and the files of which all was read, and the same
/// found, as good, whatever read them: what they hold later is held against
/// that. What a demo that went bad holds isn't known here ([`Learn`]).
fn remember_the_same(demos: &[Side], by_size: &HashMap<u64, Vec<&Side>>, cache: &mut KeyCache) {
    let hash = |side: &Side| side.contents.whole_file().map(|whole| whole.hash);
    for demo in demos {
        let same_size = demo.size().and_then(|size| by_size.get(&size));
        let is_same = |file: &&&Side| file.canonical != demo.canonical && hash(file) == hash(demo);
        let copies = same_size.into_iter().flatten().filter(is_same);
        for file in copies.filter(|_| hash(demo).is_some()) {
            for side in [demo, *file] {
                if let Some(stamp) = side.stamp {
                    cache.found_good(&side.canonical, stamp);
                }
            }
        }
    }
}

/// Which files' contents a check has to know, and what it goes by.
struct Learn<'a> {
    /// A file of no such size is no copy of any on the other side.
    other_sizes: &'a HashSet<u64>,
    /// Not what is remembered of a file that went bad: its good backup, put over
    /// it, gives it the same size and time.
    reads_bad_anew: bool,
    /// Nor of one that held one of these: put over the demo that went bad, or
    /// replaced with it, its start and end can be others by now.
    held_by_bad: &'a HashSet<u64>,
}

/// Fills in the contents of the `files` that `learn` is of; how many had to be
/// opened. `None` when cancelled.
fn learn_contents(
    files: &mut [Side],
    learn: &Learn<'_>,
    readers: &Readers,
    search: &mut BackupSearch<'_>,
) -> Option<usize> {
    let (cancel, progress) = (search.cancel, search.progress);
    let cache = &mut *search.cache;
    let hashing = |path: &Path| {
        let path = path.to_string_lossy().into_owned();
        send(progress, AuditProgress::Hashing(path));
    };
    let mut to_read = Vec::new();
    for (i, file) in files.iter_mut().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let needed = file.stamp.filter(|s| learn.other_sizes.contains(&s.size));
        let Some(stamp) = needed else {
            hashing(&file.path);
            continue;
        };
        // Another stick at this letter must not pass for the one it was.
        let remembered = cache
            .sure_entry(&file.canonical, stamp)
            .filter(|_| !(learn.reads_bad_anew && file.went_bad));
        if let Some((entry, tail)) = remembered.and_then(|e| e.tail.map(|tail| (e, tail))) {
            let full = entry.full.map(|hash| WholeFile {
                hash,
                read_at: entry.full_at,
            });
            file.contents = Contents::Known {
                head: entry.head,
                tail,
                full,
            };
            file.copy_of = entry.copy_of;
            let is_doubted = full.is_some_and(|full| learn.held_by_bad.contains(&full.hash));
            if is_doubted && !(search.in_cloud)(&file.path) {
                to_read.push((i, stamp));
            } else {
                hashing(&file.path);
            }
        } else if (search.in_cloud)(&file.path) {
            file.contents = Contents::InCloud;
            hashing(&file.path);
        } else {
            to_read.push((i, stamp));
        }
    }
    let files_read: &[Side] = files;
    let ends = readers.map(
        &to_read,
        |&(i, _)| drive_of(&files_read[i].path),
        cancel,
        |&(i, stamp)| {
            let path = &files_read[i].path;
            hashing(path);
            let head = head_hash(path, stamp.size).ok()?;
            let tail = tail_hash(path, stamp.size).ok()?;
            Some((head, tail))
        },
    );
    let mut reads = 0;
    for (&(i, stamp), ends) in to_read.iter().zip(ends) {
        // Not reached: cancelled. What was read is remembered all the same.
        let Some(ends) = ends else { continue };
        reads += 1;
        let file = &mut files[i];
        file.contents = match ends {
            Some((head, tail)) => {
                // An entry without its tail keeps its place and what else it
                // holds.
                let entry = cache.sure_entry(&file.canonical, stamp);
                if entry.is_none_or(|e| e.head != head) {
                    cache.put(&file.canonical, stamp, head);
                }
                cache.set_tail(&file.canonical, stamp, tail);
                let is_as_it_was = matches!(file.contents,
                    Contents::Known { head: was, tail: end, .. } if (was, end) == (head, tail));
                Contents::Known {
                    head,
                    tail,
                    full: file.contents.whole_file().filter(|_| is_as_it_was),
                }
            }
            None => Contents::Unreadable,
        };
    }
    (!cancel.load(Ordering::Relaxed)).then_some(reads)
}

/// The sizes that more than one different demo has: there a file in the cloud
/// of that size could be a copy of any of them.
fn sizes_of_different_demos(demos: &[Side]) -> HashSet<u64> {
    let mut first: HashMap<u64, Contents> = HashMap::new();
    let mut crowded = HashSet::new();
    for demo in demos {
        let (Some(size), contents) = (demo.size(), demo.contents) else {
            continue;
        };
        match first.get(&size) {
            None => {
                first.insert(size, contents);
            }
            Some(other) if surely_same(other, &contents) => {}
            Some(_) => {
                crowded.insert(size);
            }
        }
    }
    crowded
}

/// Whether two files of one size start and end the same, as far as both are
/// read.
fn have_the_same_ends(a: &Contents, b: &Contents) -> bool {
    let ends = |contents: &Contents| match contents {
        Contents::Known { head, tail, .. } => Some((*head, *tail)),
        _ => None,
    };
    ends(a).is_some() && ends(a) == ends(b)
}

/// Whether two files of one size with the same ends differ in between, as far
/// as all of both was read.
fn differ_inside(a: &Contents, b: &Contents) -> bool {
    let whole_files = a.whole_file().zip(b.whole_file());
    have_the_same_ends(a, b) && whole_files.is_some_and(|(a, b)| a.hash != b.hash)
}

/// `file`, of `demo`'s size, where all of it was read and it is known to be
/// another one than `demo`, and to say so of. The good copy of a demo that went
/// bad is told also where that one may be repaired by now.
fn different(demo: &Side, file: &Side) -> Option<DifferentFile> {
    let WholeFile {
        hash: held,
        read_at,
    } = file.contents.whole_file()?;
    let of_demo = demo.contents.whole_file().map(|whole| whole.hash);
    let starts_and_ends_alike = have_the_same_ends(&demo.contents, &file.contents);
    let damaged = if demo.went_bad && demo.was == Some(held) {
        Damaged::Demo
    } else if demo.went_bad && file.went_bad && demo.was == file.was {
        Damaged::Both
    } else if of_demo.is_none_or(|of_demo| of_demo == held) {
        return None;
    } else if file.was == of_demo {
        Damaged::File
    } else if starts_and_ends_alike {
        Damaged::Either
    } else {
        return None;
    };
    Some(DifferentFile {
        path: file.path.clone(),
        read_at,
        damaged,
    })
}

/// A file anywhere that holds what `demo`, which went bad, did.
fn good_file_elsewhere(demo: &Side, search: &BackupSearch<'_>) -> Option<DifferentFile> {
    let is_other = |file: &Path| file != demo.canonical && !(search.is_same_file)(file, &demo.path);
    let file = search
        .cache
        .file_holding(demo.was?, demo.size()?, is_other)?;
    Some(DifferentFile {
        path: PathBuf::from(crate::shown_path(&file)),
        read_at: stamp_unopened(&file)
            .and_then(|stamp| search.cache.entry(&file, stamp))
            .and_then(|entry| entry.full_at),
        damaged: Damaged::Demo,
    })
}

/// Whether two files of one size hold the same demo, as far as both are read.
fn surely_same(a: &Contents, b: &Contents) -> bool {
    have_the_same_ends(a, b) && !differ_inside(a, b)
}

/// The copies of `demo` among `same_size`, the backup files of its size.
/// Where different demos share that size (`crowded`), a file in the cloud
/// counts only for the demo it shares its name with: calling a demo backed up
/// that isn't is the one mistake to avoid, and an extra copy costs only room.
fn copies_among(demo: &Side, same_size: &[&Side], crowded: bool) -> Vec<FolderCopy> {
    let same_name = |file: &Side| {
        let name = |path: &Path| path.file_name().map(|n| n.to_string_lossy().to_lowercase());
        name(&demo.path) == name(&file.path)
    };
    let mut copies: Vec<FolderCopy> = same_size
        .iter()
        // A link in a scanned folder to the backup itself is no second copy.
        .filter(|file| file.canonical != demo.canonical)
        .filter_map(|file| {
            let mut read_whole_at = None;
            let likeness = match (&demo.contents, &file.contents) {
                (a, b) if surely_same(a, b) => match (a.whole_file(), b.whole_file()) {
                    (Some(demo), Some(copy)) => {
                        // The later one says nothing of the other file since.
                        read_whole_at = demo.read_at.zip(copy.read_at).map(|(a, b)| a.min(b));
                        Likeness::Whole
                    }
                    // Its start and end are all of it.
                    _ if demo.size().is_some_and(|size| size <= 2 * KEY_BYTES) => Likeness::Whole,
                    _ => Likeness::Ends,
                },
                (Contents::InCloud, Contents::InCloud | Contents::Known { .. })
                | (Contents::Known { .. }, Contents::InCloud)
                    if !crowded || same_name(file) =>
                {
                    Likeness::SizeOnly
                }
                _ => return None,
            };
            Some(FolderCopy {
                path: file.path.clone(),
                likeness,
                read_whole_at,
                made_from_it: file.copy_of.as_ref() == Some(&demo.canonical),
            })
        })
        .collect();
    copies.sort_by(|a, b| (a.likeness, &a.path).cmp(&(b.likeness, &b.path)));
    copies
}

#[cfg(test)]
#[path = "folder_backup_tests.rs"]
mod tests;
