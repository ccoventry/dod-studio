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
    /// When all of the backup file was last read, in seconds since 1970. `None`
    /// when it wasn't, or for a short one of which that isn't known.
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
    /// A compare with its backup found the demo damaged, and all of it wasn't
    /// read since ([`KeyCache::demo_went_bad`]).
    pub went_bad: bool,
    /// The demo can't be read, so whether it is backed up can't be told.
    pub unreadable: bool,
}

/// See [`DemoStatus::different`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DifferentFile {
    pub path: PathBuf,
    /// It was the same as the demo at an earlier read, so it is the damaged one.
    /// Else either of the two can be.
    pub went_bad: bool,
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
    /// [`crate::KeyEntry::was`].
    was: Option<u64>,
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
    let mut reads = 0;
    for (files, other_sizes) in [(&mut demos, &backup_sizes), (&mut backups, &demo_sizes)] {
        reads += learn_contents(files, other_sizes, &readers, search)?;
    }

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
    let crowded = sizes_of_different_demos(&demos);
    let demos = demos
        .iter()
        .map(|demo| {
            let size = demo.size().unwrap_or(0);
            let same_size = by_size.get(&size).map(Vec::as_slice).unwrap_or_default();
            let copies = copies_among(demo, same_size, crowded.contains(&size));
            DemoStatus {
                path: demo.path.clone(),
                size,
                different: same_size
                    .iter()
                    .filter_map(|file| different(demo, file))
                    .collect(),
                // One so short that its ends are all of it shows its repair.
                went_bad: demo.went_bad && copies.iter().all(|c| c.likeness != Likeness::Whole),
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
            went_bad: false,
        },
    );
    // A file is missing only when the cancel came first.
    looked.into_iter().collect()
}

/// Fills in the contents of the `files` whose size is in `other_sizes`; how
/// many had to be opened. `None` when cancelled.
fn learn_contents(
    files: &mut [Side],
    other_sizes: &HashSet<u64>,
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
        let needed = file.stamp.filter(|s| other_sizes.contains(&s.size));
        let Some(stamp) = needed else {
            hashing(&file.path);
            continue;
        };
        // Another stick at this letter must not pass for the one it was.
        let remembered = cache.sure_entry(&file.canonical, stamp);
        file.went_bad = remembered.as_ref().is_some_and(|e| e.went_bad);
        // Its good backup, put over it, gives it the same size and time.
        let remembered = remembered.filter(|e| !e.went_bad);
        if let Some((entry, tail)) = remembered.and_then(|e| e.tail.map(|tail| (e, tail))) {
            file.contents = Contents::Known {
                head: entry.head,
                tail,
                full: entry.full.map(|hash| WholeFile {
                    hash,
                    read_at: entry.full_at,
                    was: entry.was,
                }),
            };
            file.copy_of = entry.copy_of;
            hashing(&file.path);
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
                Contents::Known {
                    head,
                    tail,
                    full: None,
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

/// `file`, of `demo`'s size, where it is known to be another one than `demo`
/// and to say so of.
fn different(demo: &Side, file: &Side) -> Option<DifferentFile> {
    let (of_demo, of_file) = demo.contents.whole_file().zip(file.contents.whole_file())?;
    let went_bad = of_file.was == Some(of_demo.hash);
    let is_told = went_bad || have_the_same_ends(&demo.contents, &file.contents);
    (of_demo.hash != of_file.hash && is_told).then(|| DifferentFile {
        path: file.path.clone(),
        went_bad,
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
                    (Some(_), Some(copy)) => {
                        read_whole_at = copy.read_at;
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
