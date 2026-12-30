//! Which demos a backup folder already holds a copy of (#1331): the Demo
//! Auditor's Backups tab. A copy counts under any name and in any folder, by
//! the duplicate check's own rule: the same size, first 64 KiB and last
//! 64 KiB, and the same whole-file hash where both are remembered.
//!
//! A file whose data is only in the cloud (OneDrive's online-only files,
//! Google Drive's streaming drive) is never opened, since that would download
//! it. It is compared by what an earlier read of it left in the [`KeyCache`],
//! as Studio's own copies do, and otherwise by its size alone, which the
//! answer says ([`Likeness::SizeOnly`]). Google Drive tells the checksum it
//! keeps of a file without a download, and that settles it against a file whose
//! own is remembered. Two files in the cloud it only rules out: neither was read,
//! and two accounts can show one file.
//!
//! The archives a demo can be backed up in are `backup.rs`'s.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use crate::keys::head_hash;
use crate::lanes::{Readers, drive_of};
use crate::{
    AuditProgress, KEY_BYTES, KeyCache, Md5, Stamp, canonical_unopened, stamp_unopened, tail_hash,
};

/// How a backup file was matched with a demo, the surest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Likeness {
    /// Every byte: both whole-file hashes are remembered, as for the copies
    /// Studio makes, or one is and the cloud drive tells the other, or the files
    /// are short enough to be read whole.
    Whole,
    /// The same size, first 64 KiB and last 64 KiB. What is between them was
    /// not compared.
    Ends,
    /// The same size, and one of the two is only in the cloud, unread; or both
    /// are, not both read whole, and may be one file.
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
    /// The cloud drive told the checksum of one of the two: a whole match was
    /// made by it, and one by size can be, once all of the other file is read.
    pub by_checksum: bool,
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
    pub damaged: Damaged,
}

/// Which of a demo and a file isn't what it was when they were the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Damaged {
    Demo,
    File,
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
    pub checksums: Checksums,
}

/// How many files that are only in the cloud, and may match one on the other
/// side, had a checksum to tell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Checksums {
    pub told: usize,
    pub not_told: usize,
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

/// How a file's MD5 is known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum KnownMd5 {
    #[default]
    Not,
    /// Its cloud drive told it.
    Told(Md5),
    /// All of it was read, now or for an earlier scan.
    Read(Md5),
}

impl KnownMd5 {
    fn md5(self) -> Option<Md5> {
        match self {
            Self::Not => None,
            Self::Told(md5) | Self::Read(md5) => Some(md5),
        }
    }
}

/// Which side a file is on. For a demo it is enough to know what it holds; its
/// backup must have been read from its drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Demo,
    Backup,
}

/// One file of either side.
struct Side {
    path: PathBuf,
    canonical: PathBuf,
    stamp: Option<Stamp>,
    contents: Contents,
    md5: KnownMd5,
    /// The hash of all of it by any read, an analysis too: another one than the
    /// demo's rules a copy out, where the same one proves nothing yet.
    whole_hash: Option<u64>,
    /// Its data is only in the cloud; false when that wasn't asked.
    in_cloud: bool,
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
    /// The checksum its cloud drive keeps of such a file, if it tells one.
    /// Downloads nothing.
    pub checksum: &'a mut dyn FnMut(&Path) -> Option<Md5>,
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
        role: Role::Demo,
        held_by_bad: &HashSet::new(),
    };
    let mut reads = learn_contents(&mut demos, &of_demos, &readers, search)?;
    // A start or an end that isn't what it was tells of the rest too.
    note_marks(demos.iter_mut(), search.cache);
    let bad_demos = demos.iter().filter(|demo| demo.went_bad);
    let of_backups = Learn {
        other_sizes: &demo_sizes,
        role: Role::Backup,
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
    let was_asked = |f: &&Side| f.in_cloud && f.contents.whole_file().is_none();
    let asked = demos.iter().chain(&backups).filter(was_asked);
    let (told, not_told): (Vec<_>, Vec<_>) = asked.partition(|f| f.md5 != KnownMd5::Not);
    let checksums = Checksums {
        told: told.len(),
        not_told: not_told.len(),
    };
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
            let different: Vec<_> = same_size
                .iter()
                .filter(|file| !is_whole(&file.path))
                .filter_map(|file| different(demo, file))
                .collect();
            let has_good_copy = different.iter().any(|d| d.damaged == Damaged::Demo);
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
        checksums,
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
            md5: KnownMd5::Not,
            whole_hash: None,
            in_cloud: false,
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
    let is_same = |demo: &Side, file: &Side| {
        let by_reading = hash(demo).is_some() && hash(file) == hash(demo);
        by_reading || proven_by_checksum(demo, file) == Some(true)
    };
    // One that went bad in the cloud can be there with its own damaged copy.
    for demo in demos.iter().filter(|demo| !demo.went_bad) {
        let same_size = demo.size().and_then(|size| by_size.get(&size));
        let files = same_size.into_iter().flatten();
        let others = files.filter(|file| file.canonical != demo.canonical);
        for file in others.filter(|file| is_same(demo, file)) {
            for side in [demo, *file] {
                let Some(stamp) = side.stamp else { continue };
                if matches!(side.md5, KnownMd5::Told(_)) {
                    let full = hash(demo).or(hash(file));
                    cache.told_good(&side.canonical, stamp, full);
                } else {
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
    /// Not what is remembered of a demo that went bad: its good backup, put over
    /// it, gives it the same size and time.
    role: Role,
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
            .filter(|_| !(learn.role == Role::Demo && file.went_bad));
        file.in_cloud = (search.in_cloud)(&file.path);
        let is_read_whole = remembered.as_ref().is_some_and(|e| e.full.is_some());
        file.whole_hash = remembered.as_ref().and_then(|e| e.full_of_demo());
        // Two accounts of a cloud drive can show one file, so what an analysis
        // read through one of them is no proof against the other.
        let counts_analysed = learn.role == Role::Demo && !file.in_cloud;
        let known_md5 = remembered.as_ref().and_then(|e| match counts_analysed {
            true => e.md5_of_demo(),
            false => e.md5,
        });
        let md5 = match file.in_cloud {
            true if !is_read_whole => (search.checksum)(&file.path)
                // The stamp can be minutes old.
                .filter(|_| stamp_unopened(&file.path) == Some(stamp))
                .filter(|&md5| cache.is_told_of_it_now(&file.canonical, stamp, md5))
                .map(KnownMd5::Told),
            _ => known_md5.map(KnownMd5::Read),
        };
        file.md5 = md5.unwrap_or_default();
        if let Some((entry, tail)) = remembered.and_then(|e| e.tail.map(|tail| (e, tail))) {
            let full = match counts_analysed {
                true => entry.full_of_demo(),
                false => entry.full,
            };
            let full = full.map(|hash| WholeFile {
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
            if is_doubted && !file.in_cloud {
                to_read.push((i, stamp));
            } else {
                hashing(&file.path);
            }
        } else if file.in_cloud {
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
        // It goes with the rest of what was read before.
        if file.contents.whole_file().is_none() {
            (file.md5, file.whole_hash) = (KnownMd5::Not, None);
        }
    }
    (!cancel.load(Ordering::Relaxed)).then_some(reads)
}

/// The sizes that more than one different demo has: there a file in the cloud
/// of that size could be a copy of any of them.
fn sizes_of_different_demos(demos: &[Side]) -> HashSet<u64> {
    let mut first: HashMap<u64, &Side> = HashMap::new();
    let mut crowded = HashSet::new();
    for demo in demos {
        let Some(size) = demo.size() else { continue };
        match first.get(&size) {
            None => {
                first.insert(size, demo);
            }
            Some(other) if same_checksum(other, demo) == Some(true) => {}
            Some(other) if surely_same(&other.contents, &demo.contents) => {}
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
    let held = file.contents.whole_file()?.hash;
    let of_demo = demo.contents.whole_file().map(|whole| whole.hash);
    let starts_and_ends_alike = have_the_same_ends(&demo.contents, &file.contents);
    let damaged = if demo.went_bad && demo.was == Some(held) {
        Damaged::Demo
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
        damaged,
    })
}

/// Whether two files hold the same bytes, by the checksum a cloud drive told of
/// one of them. `None` when it told none, or the other one's isn't known.
fn same_checksum(a: &Side, b: &Side) -> Option<bool> {
    let is_told = |side: &Side| matches!(side.md5, KnownMd5::Told(_));
    let (one, other) = a.md5.md5().zip(b.md5.md5())?;
    (is_told(a) || is_told(b)).then_some(one == other)
}

/// [`same_checksum`] where all of one of the two was read. Of two that are only
/// told of it is no proof: the drives of two Google accounts can show one file,
/// which has one checksum.
fn proven_by_checksum(a: &Side, b: &Side) -> Option<bool> {
    let is_read = |side: &Side| matches!(side.md5, KnownMd5::Read(_));
    same_checksum(a, b).filter(|_| is_read(a) || is_read(b))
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
            let found = |likeness, read_whole_at, by_checksum| FolderCopy {
                path: file.path.clone(),
                likeness,
                read_whole_at,
                made_from_it: file.copy_of.as_ref() == Some(&demo.canonical),
                by_checksum,
            };
            let whole_hashes = demo.whole_hash.zip(file.whole_hash);
            if whole_hashes.is_some_and(|(demo, file)| demo != file) {
                return None;
            }
            let same_checksum = same_checksum(demo, file);
            match (demo.md5, file.md5) {
                _ if same_checksum == Some(false) => return None,
                // No proof (`proven_by_checksum`), nor are the same ends.
                (KnownMd5::Told(_), KnownMd5::Told(_)) => {
                    return Some(found(Likeness::SizeOnly, None, false));
                }
                _ if same_checksum == Some(true) => {
                    return Some(found(Likeness::Whole, None, true));
                }
                _ => {}
            }
            let in_cloud = demo.in_cloud && file.in_cloud;
            let are_whole = [demo, file].map(|f| f.contents.whole_file().is_some());
            match (&demo.contents, &file.contents) {
                // As above: the same ends may be those of one file.
                (a, b) if in_cloud && are_whole != [true, true] && surely_same(a, b) => {
                    Some(found(Likeness::SizeOnly, None, false))
                }
                (a, b) if surely_same(a, b) => match (a.whole_file(), b.whole_file()) {
                    (Some(_), Some(copy)) => Some(found(Likeness::Whole, copy.read_at, false)),
                    // Its start and end are all of it.
                    _ if demo.size().is_some_and(|size| size <= 2 * KEY_BYTES) => {
                        Some(found(Likeness::Whole, None, false))
                    }
                    _ => Some(found(Likeness::Ends, None, false)),
                },
                (Contents::InCloud, Contents::InCloud | Contents::Known { .. })
                | (Contents::Known { .. }, Contents::InCloud)
                    if !crowded || same_name(file) =>
                {
                    let can_be_read = !demo.in_cloud || !file.in_cloud;
                    let is_told = [demo, file]
                        .iter()
                        .any(|side| matches!(side.md5, KnownMd5::Told(_)));
                    Some(found(Likeness::SizeOnly, None, can_be_read && is_told))
                }
                _ => None,
            }
        })
        .collect();
    copies.sort_by(|a, b| (a.likeness, &a.path).cmp(&(b.likeness, &b.path)));
    copies
}

#[cfg(test)]
#[path = "folder_backup_tests.rs"]
mod tests;
