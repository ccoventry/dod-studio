//! Copying demos to a backup folder (#1331).
//!
//! A copy is written beside its final name (`shared/partial_copy.rs`), read
//! back from the drive (`shared/drive_read.rs`) and compared with what was read
//! from the original, and only then given its name. So a cancel, a crash, a
//! full drive or a drive pulled out leaves no half demo that could pass for a
//! backup.
//!
//! Nothing is replaced: another demo of the same name keeps it, and the copy
//! gets the next free `name (2).dem`. A file already there with the demo's
//! contents is used as it is, and of two demos with the same contents in one
//! job only the first is copied.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use hl_demo_auditor::{
    ContentHasher, ContentHashes, KeyCache, Stamp, canonical_unopened, stamp_unopened,
};
use serde::Serialize;

use super::compare::is_known_good;
use super::layout::{Layout, Root, outermost_listed};
use super::own_folder::{Drives, OwnFolders, Pair};
use super::whole_read::{
    ReadError, ReadWhole, check_cancel, hash_file, open_unwritten, read_error,
};
use super::{BackupError, check_folders, text};
use crate::log_markdown;
use crate::messages::demo_backup as messages;
use crate::shared::audit_keys;
use crate::shared::drive_read::DriveFile;
use crate::shared::movie_copy::FREE_SPACE_HEADROOM_BYTES;
use crate::shared::partial_copy::{
    CHUNK_BYTES, PARTIAL_SUFFIX, PartialCopy, file_name_of, names_for, remove_left_behind, stamp_of,
};
use crate::sys::cloud_file::CloudCheck;
use crate::sys::file_identity::is_same_file;
use crate::sys::file_in_use::{ERROR_LOCK_VIOLATION, retry_while_in_use};
use crate::sys::file_move::move_no_replace;
use crate::sys::one_folder::Folders;

/// The names tried for one copy before giving up on its folder.
const MAX_NAMES: usize = 1000;

/// The copies between two saves of the key cache, so that a Studio that ends
/// mid-job still knows most of what it copied.
const COPIES_PER_SAVE: usize = 10;

/// What a copy job is asked for: `demos` from a scan of `folders`, and the
/// backup folder they go to.
#[derive(Debug, Clone)]
pub struct CopyRequest {
    pub demos: Vec<String>,
    pub folders: Vec<String>,
    pub backup: String,
}

/// A demo with a checked copy at `to`. `made` is false when the same demo was
/// already there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CopiedDemo {
    pub from: String,
    pub to: String,
    pub made: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FailedDemo {
    pub path: String,
    pub why: String,
}

/// How a copy job ended. The copies it finished stay, however it ended.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CopyReport {
    pub copied: Vec<CopiedDemo>,
    pub failed: Vec<FailedDemo>,
    /// The copied demos that aren't what they were at an earlier read, so the
    /// copy is of a damaged or changed one.
    pub went_bad: Vec<String>,
    /// The copied demos that went bad before this job, and hold what they did
    /// before that again.
    pub repaired: Vec<String>,
    pub cancelled: bool,
    /// Why the job stopped before its last demo: the backup folder is gone.
    pub stopped: Option<String>,
    /// The copies checked from the drive itself; the others from Windows'
    /// memory, as their drive takes no other read. For the log.
    #[serde(skip)]
    pub read_from_drive: usize,
}

/// What a job does with a demo right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyStep {
    /// Comparing it with a file already in the backup folder.
    Comparing,
    Copying,
    /// Reading the copy back.
    Checking,
}

/// Where a copy job is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CopyProgress {
    pub step: CopyStep,
    /// The demo's file name, its number from 1, and how many there are.
    pub file: String,
    pub demo: usize,
    pub demos: usize,
    /// Of the demos' sizes: writing a demo is its first half, reading the copy
    /// back its second.
    pub done_bytes: u64,
    pub total_bytes: u64,
}

/// Why a demo has no copy.
#[derive(Debug)]
enum CopyError {
    /// Reading it, or the file it is compared with, failed or was cancelled.
    Read(ReadError),
    /// Not in one of the scanned folders, or not a demo.
    NotFromScan(PathBuf),
    /// The scanned folder it is in isn't there any more.
    FolderGone(PathBuf),
    /// The folder it goes to is, or is behind, a link whose target is gone.
    DeadLink(PathBuf),
    /// The folder it goes to is one of the scanned folders by another path.
    LeadsBack(PathBuf),
    /// A file there may be the demo itself, in a folder with two names.
    MayBeDemo(PathBuf),
    Write {
        path: PathBuf,
        source: io::Error,
    },
    NoRoom {
        folder: PathBuf,
        needed: u64,
        free: u64,
    },
    /// The copy doesn't read back as what was written.
    CopyDiffers(PathBuf),
    /// The copy can't be read back.
    ReadBack {
        path: PathBuf,
        source: io::Error,
    },
}

impl std::fmt::Display for CopyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::Read(e) => return e.fmt(f),
            Self::NotFromScan(path) => messages::not_from_scan(path.display()),
            Self::FolderGone(path) => messages::folder_gone(path.display()),
            Self::DeadLink(link) => messages::dead_link(link.display()),
            Self::LeadsBack(path) => messages::leads_back(path.display()),
            Self::MayBeDemo(path) => messages::may_be_the_demo(path.display()),
            Self::Write { path, source } => messages::could_not_write(path.display(), source),
            Self::NoRoom {
                folder,
                needed,
                free,
            } => messages::no_room(folder.display(), *needed, FREE_SPACE_HEADROOM_BYTES, *free),
            Self::CopyDiffers(path) => messages::copy_differs(path.display()),
            Self::ReadBack { path, source } => {
                messages::could_not_read_back(path.display(), source)
            }
        };
        f.write_str(&text)
    }
}

impl std::error::Error for CopyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read(e) => e.source(),
            Self::Write { source, .. } | Self::ReadBack { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<ReadError> for CopyError {
    fn from(e: ReadError) -> Self {
        Self::Read(e)
    }
}

/// Copies `request`'s demos to its backup folder (see the module docs), one
/// after another. A demo that fails is reported and the rest go on, unless the
/// backup folder itself is gone; `cancel` ends the job at the next chunk. Each
/// copy's key goes in `cache_file`, so the next scan knows it without opening
/// it, in the cloud or not. Every chunk goes to `progress`; throttle it at the
/// caller. Logs the start, the end and the failures.
pub fn copy_demos(
    request: &CopyRequest,
    cache_file: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&CopyProgress),
) -> Result<CopyReport, BackupError> {
    let started = Instant::now();
    let backups = std::slice::from_ref(&request.backup);
    let mut drives = Drives::new();
    let mut ask = |pair: &Pair<'_>| drives.ask(pair);
    let mut own = OwnFolders::new(&mut ask);
    let (roots, backup_roots) = check_folders(&request.folders, backups, &mut own)
        .inspect_err(|e| log_markdown(&messages::copy_not_started(e)))?;
    let bytes = request.demos.iter().map(|d| size_of(Path::new(d))).sum();
    log_markdown(&messages::copy_started(
        request.demos.len(),
        bytes,
        &request.backup,
    ));
    let free = |folder: &Path| {
        crate::sys::disk::forget_free_space();
        crate::sys::disk::get_available_bytes(folder)
    };
    let mut cache = audit_keys::load(cache_file);
    let mut cloud = CloudCheck::new();
    let mut tools = CopyTools {
        free: &free,
        in_cloud: &mut |path| cloud.is_online_only(path),
        own,
        cache: &mut cache,
        cache_file,
        cancel,
        progress,
    };
    let report = copy_demos_with(request, &roots, &backup_roots, &mut tools);
    for line in messages::copy_ended(&report, started.elapsed().as_secs_f64()) {
        log_markdown(&line);
    }
    Ok(report)
}

fn size_of(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

/// What a copy job works with.
pub(super) struct CopyTools<'a> {
    /// The free space on a folder's drive.
    pub(super) free: &'a dyn Fn(&Path) -> Option<u64>,
    /// Whether opening a file would download it.
    pub(super) in_cloud: &'a mut dyn FnMut(&Path) -> bool,
    /// Whether a file in the way of a copy is the demo.
    pub(super) own: OwnFolders<'a>,
    pub(super) cache: &'a mut KeyCache,
    pub(super) cache_file: &'a Path,
    pub(super) cancel: &'a AtomicBool,
    pub(super) progress: &'a mut dyn FnMut(&CopyProgress),
}

/// [`copy_demos`] with its tools given, and no log. `backup` is the one folder
/// the copies go to, as [`check_folders`] answers it.
pub(super) fn copy_demos_with(
    request: &CopyRequest,
    roots: &[Root],
    backup: &[Root],
    tools: &mut CopyTools<'_>,
) -> CopyReport {
    let sizes: Vec<u64> = request
        .demos
        .iter()
        .map(|d| size_of(Path::new(d)))
        .collect();
    let at = CopyProgress {
        step: CopyStep::Copying,
        file: String::new(),
        demo: 0,
        demos: request.demos.len(),
        done_bytes: 0,
        total_bytes: sizes.iter().sum(),
    };
    let mut job = CopyJob {
        backup: Path::new(&request.backup),
        backup_root: backup,
        roots,
        layout: Layout::new(&outermost_listed(&request.folders)),
        tools,
        copies: Vec::new(),
        checked_folders: Vec::new(),
        tidied: Vec::new(),
        made_folders: Vec::new(),
        finished_bytes: 0,
        read_from_drive: 0,
        at,
    };
    let mut report = job.copy_all(&request.demos, &sizes);
    report.read_from_drive = job.read_from_drive;
    job.remove_empty_folders();
    job.save_cache();
    report
}

/// A copy whose contents this job knows.
struct KnownCopy {
    hashes: ContentHashes,
    to: PathBuf,
    /// This job made it, so it is none of the demos.
    made: bool,
}

/// One copy job under way.
struct CopyJob<'a, 't> {
    backup: &'a Path,
    backup_root: &'a [Root],
    roots: &'a [Root],
    layout: Layout,
    tools: &'a mut CopyTools<'t>,
    /// The copies this job made or found.
    copies: Vec<KnownCopy>,
    /// The folders known not to lead back to the demos.
    checked_folders: Vec<PathBuf>,
    /// The folders cleared of left-behind partial copies.
    tidied: Vec<PathBuf>,
    /// The folders this job made.
    made_folders: Vec<PathBuf>,
    /// The sizes of the demos before this one.
    finished_bytes: u64,
    /// The copies checked from the drive itself, not from Windows' memory.
    read_from_drive: usize,
    at: CopyProgress,
}

/// A copy written and read back, not yet under its own name.
struct CheckedCopy {
    partial: PartialCopy,
    hashes: ContentHashes,
}

impl CopyJob<'_, '_> {
    fn copy_all(&mut self, demos: &[String], sizes: &[u64]) -> CopyReport {
        let mut report = CopyReport::default();
        for (i, (demo, size)) in demos.iter().zip(sizes).enumerate() {
            self.at.demo = i + 1;
            self.at.file = file_name_of(Path::new(demo));
            self.at.done_bytes = self.finished_bytes;
            let was_bad = self.went_bad(Path::new(demo));
            match self.copy_one(Path::new(demo)) {
                Ok(copy) => {
                    report.copied.push(copy);
                    if was_bad && is_known_good(Path::new(demo), self.tools.cache) {
                        report.repaired.push(demo.clone());
                    }
                    if self.went_bad(Path::new(demo)) {
                        report.went_bad.push(demo.clone());
                    }
                    if report.copied.len() % COPIES_PER_SAVE == 0 {
                        self.save_cache();
                    }
                }
                Err(CopyError::Read(ReadError::Cancelled)) => {
                    report.cancelled = true;
                    return report;
                }
                // A drive pulled out fails this demo and every one after it.
                Err(_) if !self.backup.is_dir() => {
                    let folder = self.backup.display();
                    report.stopped = Some(messages::backup_folder_gone(folder));
                    return report;
                }
                Err(e) => report.failed.push(FailedDemo {
                    path: demo.clone(),
                    why: self.unless_gone(e, Path::new(demo)).to_string(),
                }),
            }
            self.finished_bytes += size;
        }
        self.at.done_bytes = self.at.total_bytes;
        (self.tools.progress)(&self.at);
        report
    }

    /// Why `demo` couldn't be read, or that the folder it was listed in is gone:
    /// then it has no date to go by, as one that was written to.
    fn unless_gone(&self, e: CopyError, demo: &Path) -> CopyError {
        match (e, self.layout.folder_of(demo)) {
            (CopyError::Read(_), Some(folder)) if !folder.is_dir() => {
                CopyError::FolderGone(folder.to_path_buf())
            }
            (e, _) => e,
        }
    }

    /// So that the next scan knows the copies, also those only in the cloud by
    /// then.
    fn save_cache(&mut self) {
        audit_keys::save(self.tools.cache, self.tools.cache_file);
    }

    /// Removes the folders this job made and put no copy in. One with
    /// anything in it stays, since only an empty folder can be removed so.
    fn remove_empty_folders(&mut self) {
        // The deepest first.
        self.made_folders
            .sort_by_key(|folder| std::cmp::Reverse(folder.components().count()));
        for folder in &self.made_folders {
            let _ = fs::remove_dir(folder);
        }
    }

    /// Keeps what a demo and its copy hold as what a later read has to find,
    /// unless the demo went bad: the copy is of that then.
    fn found_good(&mut self, files: [(&Path, Stamp); 2]) {
        if !self.went_bad(files[0].0) {
            for (path, stamp) in files {
                let path = canonical_unopened(path);
                self.tools.cache.found_good(&path, stamp);
            }
        }
    }

    /// Whether this job or an earlier one found `demo` to be another than before.
    fn went_bad(&self, demo: &Path) -> bool {
        let stamp = stamp_unopened(demo);
        let entry = |stamp| {
            let cache = &self.tools.cache;
            cache.sure_entry(&canonical_unopened(demo), stamp)
        };
        stamp.and_then(entry).is_some_and(|entry| entry.went_bad)
    }

    fn copy_one(&mut self, source: &Path) -> Result<CopiedDemo, CopyError> {
        let is_demo = source
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dem"));
        let place = self
            .layout
            .place_of(source)
            .filter(|_| is_demo)
            .ok_or_else(|| CopyError::NotFromScan(source.to_path_buf()))?;
        let wanted = self.backup.join(place);
        let folder = wanted.parent().unwrap_or(self.backup).to_path_buf();
        if let Some(gone) = self.layout.folder_of(source).filter(|f| !f.is_dir()) {
            return Err(CopyError::FolderGone(gone.to_path_buf()));
        }
        self.check_folder(&folder)?;
        let (size, _) = stamp_of(source).map_err(read_error(source))?;

        // The original's hashes, once something needed them.
        let mut known: Option<ReadWhole> = None;
        if self.copies.iter().any(|copy| copy.hashes.size == size) {
            let demo = *known.insert(self.compare_hashes(source)?);
            if let Some(to) = self.copy_with(demo.hashes, source) {
                demo.remember(source, self.tools.cache);
                return Ok(copied(source, &to, false));
            }
        }

        let mut checked: Option<CheckedCopy> = None;
        for name in names_for(source).take(MAX_NAMES) {
            let to = folder.join(name);
            if let Ok(there) = fs::symlink_metadata(&to) {
                // One only in the cloud isn't opened: another name is free. A
                // hard link to the demo is the demo, not a copy of it.
                if there.is_file()
                    && there.len() == size
                    && !(self.tools.in_cloud)(&to)
                    && !is_same_file(source, &to)
                {
                    self.check_not_the_demo(source, &to)?;
                    let demo = match known {
                        Some(demo) => demo,
                        None => *known.insert(self.compare_hashes(source)?),
                    };
                    // A file that can't be read is no copy to use.
                    match self.compare_from_drive(&to) {
                        Ok(there) if there.hashes == demo.hashes => {
                            // Reading the other one can take minutes.
                            if stamp_unopened(source) != Some(demo.stamp) {
                                return Err(ReadError::Changed(source.to_path_buf()).into());
                            }
                            demo.remember(source, self.tools.cache);
                            there.remember(&to, self.tools.cache);
                            self.found_good([(source, demo.stamp), (&to, there.stamp)]);
                            self.copies.push(KnownCopy {
                                hashes: there.hashes,
                                to: to.clone(),
                                made: false,
                            });
                            return Ok(copied(source, &to, false));
                        }
                        Err(e @ ReadError::Cancelled) => return Err(e.into()),
                        _ => {}
                    }
                }
                continue;
            }
            let whole = match checked.take() {
                Some(whole) => whole,
                None => self.write_checked(source, &folder)?,
            };
            match move_no_replace(&whole.partial.path, &to) {
                Ok(()) => {
                    let CheckedCopy { partial, hashes } = whole;
                    partial.keep_date();
                    // Closed before its date is read back.
                    drop(partial);
                    self.remember_copy(&to, hashes, source);
                    self.copies.push(KnownCopy {
                        hashes,
                        to: to.clone(),
                        made: true,
                    });
                    return Ok(copied(source, &to, true));
                }
                // Made there since it was looked for: the next name.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => checked = Some(whole),
                Err(e) => {
                    return Err(CopyError::Write {
                        path: to,
                        source: e,
                    });
                }
            }
        }
        Err(CopyError::Write {
            path: folder,
            source: io::ErrorKind::AlreadyExists.into(),
        })
    }

    fn step(&mut self, step: CopyStep) {
        self.at.step = step;
        (self.tools.progress)(&self.at);
    }

    /// Writes `source`'s copy under a partial name in `folder`, making the
    /// folder when it isn't there, and reads it back.
    fn write_checked(&mut self, source: &Path, folder: &Path) -> Result<CheckedCopy, CopyError> {
        self.at.done_bytes = self.finished_bytes;
        self.step(CopyStep::Copying);
        let before = stamp_of(source).map_err(read_error(source))?;
        let (size, modified) = before;
        let stamp = stamp_unopened(source);
        let room_needed = size.saturating_add(FREE_SPACE_HEADROOM_BYTES);
        if let Some(free) = (self.tools.free)(self.backup).filter(|&free| free < room_needed) {
            return Err(CopyError::NoRoom {
                folder: self.backup.to_path_buf(),
                needed: size,
                free,
            });
        }
        let name = file_name_of(source);
        // Under the name the copy gets, not the partial one, which is gone by
        // the time this is read.
        let named = folder.join(&name);
        self.make_folder(folder)?;
        let mut input = open_unwritten(source)?;
        let path = folder.join(format!("{name}.{}{PARTIAL_SUFFIX}", std::process::id()));
        let mut partial = PartialCopy {
            file: OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&path)
                .map_err(write_error(&named))?,
            path,
            modified,
        };
        let mut hasher = ContentHasher::new(size);
        let mut chunk = vec![0; CHUNK_BYTES];
        let mut copied_bytes = 0;
        loop {
            check_cancel(self.tools.cancel)?;
            let n = input.read(&mut chunk).map_err(read_error(source))?;
            if n == 0 {
                break;
            }
            partial
                .file
                .write_all(&chunk[..n])
                .map_err(write_error(&named))?;
            hasher.update(&chunk[..n]);
            copied_bytes += n as u64;
            self.at.done_bytes = self.finished_bytes + copied_bytes / 2;
            (self.tools.progress)(&self.at);
        }
        // On the disk before it is read back and gets a demo's name.
        partial.file.sync_all().map_err(write_error(&named))?;
        check_cancel(self.tools.cancel)?;
        let changed = || ReadError::Changed(source.to_path_buf());
        let hashes = hasher.finish().map_err(|_| changed())?;
        if stamp_of(source).map_err(read_error(source))? != before {
            return Err(changed().into());
        }
        self.step(CopyStep::Checking);
        let half_done = self.finished_bytes + size / 2;
        let not_read_back = |source| CopyError::ReadBack {
            path: named.clone(),
            source,
        };
        let copy = retry_while_in_use(|| DriveFile::open(&partial.path, CHUNK_BYTES))
            .map_err(not_read_back)?;
        let is_from_drive = copy.is_past_memory();
        let copy_size = copy.len().map_err(not_read_back)?;
        let CopyTools {
            cancel, progress, ..
        } = &mut *self.tools;
        let at = &mut self.at;
        let mut on_bytes = |bytes| {
            at.done_bytes = half_done + bytes / 2;
            progress(at);
        };
        let read_back = hash_file(copy, copy_size, &partial.path, cancel, &mut on_bytes).map_err(
            |e| match e {
                ReadError::Failed { source, .. } => not_read_back(source),
                ReadError::InUse(_) => {
                    not_read_back(io::Error::from_raw_os_error(ERROR_LOCK_VIOLATION))
                }
                other => other.into(),
            },
        )?;
        if read_back != hashes {
            return Err(CopyError::CopyDiffers(named));
        }
        self.read_from_drive += usize::from(is_from_drive);
        if let Some(stamp) = stamp {
            let source = canonical_unopened(source);
            self.tools.cache.remember_contents(&source, stamp, hashes);
        }
        Ok(CheckedCopy { partial, hashes })
    }

    /// Refuses a `folder` in the backup folder that is one of the scanned
    /// folders by another path (a link back, a second share of one server): a
    /// copy there would land among the demos and pass for a backup. A backup
    /// folder inside a scanned one is fine, and so is what is in it.
    fn check_folder(&mut self, folder: &Path) -> Result<(), CopyError> {
        if self.checked_folders.iter().any(|done| done == folder) {
            return Ok(());
        }
        if let Some(there) = folder.ancestors().find(|f| f.is_dir()) {
            let there = Root::new(there);
            let among_the_demos = self.roots.iter().any(|root| {
                let in_backup = |place: &Path| {
                    let mut backups = self.backup_root.iter().filter_map(|b| root.place_of(b));
                    backups.any(|backup| place.starts_with(backup))
                };
                root.place_of(&there)
                    .is_some_and(|place| !in_backup(&place))
            });
            if among_the_demos {
                return Err(CopyError::LeadsBack(folder.to_path_buf()));
            }
        }
        self.checked_folders.push(folder.to_path_buf());
        Ok(())
    }

    /// A copy this job knows with `hashes`, `source`'s contents. One that was
    /// there already can be `source` itself, whatever demo it was found for.
    fn copy_with(&mut self, hashes: ContentHashes, source: &Path) -> Option<PathBuf> {
        let same = self.copies.iter().filter(|copy| copy.hashes == hashes);
        let same: Vec<_> = same.map(|copy| (copy.to.clone(), copy.made)).collect();
        let is_another = |(to, made): &(PathBuf, bool)| {
            *made || (!is_same_file(source, to) && self.check_not_the_demo(source, to).is_ok())
        };
        same.into_iter().find(is_another).map(|(to, _)| to)
    }

    /// Refuses `to`, a file that can have `source`'s contents, when it is or
    /// may be that demo by another path.
    fn check_not_the_demo(&mut self, source: &Path, to: &Path) -> Result<(), CopyError> {
        let Some(root) = self.layout.folder_of(source) else {
            return Ok(());
        };
        let CopyTools {
            own,
            in_cloud,
            cache,
            ..
        } = &mut *self.tools;
        match own.tell_also_own_copies((source, root), (to, self.backup), cache, *in_cloud) {
            Folders::Apart => Ok(()),
            Folders::One => Err(CopyError::LeadsBack(
                to.parent().unwrap_or(self.backup).to_path_buf(),
            )),
            Folders::CantTell => Err(CopyError::MayBeDemo(to.to_path_buf())),
        }
    }

    /// Makes `folder` and, the first time, clears it of partial copies that a
    /// Studio that ended mid-copy left there.
    fn make_folder(&mut self, folder: &Path) -> Result<(), CopyError> {
        // A link whose drive is off is there, and not this job's to remove.
        let is_new = |f: &&Path| {
            let there = fs::symlink_metadata(f);
            there.is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
        };
        let new: Vec<PathBuf> = folder
            .ancestors()
            .take_while(is_new)
            .map(Path::to_path_buf)
            .collect();
        fs::create_dir_all(folder).map_err(|e| match dead_link_at(folder) {
            Some(link) => CopyError::DeadLink(link),
            None => write_error(folder)(e),
        })?;
        self.made_folders.extend(new);
        if !self.tidied.iter().any(|done| done == folder) {
            remove_left_behind(folder);
            self.tidied.push(folder.to_path_buf());
        }
        Ok(())
    }

    /// `path`'s hashes, to compare it with another file. The bar stays where
    /// it is: how much there is to compare isn't known ahead.
    fn compare_hashes(&mut self, path: &Path) -> Result<ReadWhole, ReadError> {
        self.compare_with(path, ReadWhole::of)
    }

    /// [`Self::compare_hashes`] of a file already in the backup folder.
    fn compare_from_drive(&mut self, path: &Path) -> Result<ReadWhole, ReadError> {
        self.compare_with(path, ReadWhole::from_drive)
    }

    fn compare_with(
        &mut self,
        path: &Path,
        read: fn(&Path, &AtomicBool, &mut dyn FnMut(u64)) -> Result<ReadWhole, ReadError>,
    ) -> Result<ReadWhole, ReadError> {
        self.step(CopyStep::Comparing);
        let CopyTools {
            cancel, progress, ..
        } = &mut *self.tools;
        let at = &self.at;
        read(path, cancel, &mut |_| progress(at))
    }

    /// Keeps for the next scan that `to` was just made from `source`.
    fn remember_copy(&mut self, to: &Path, hashes: ContentHashes, source: &Path) {
        if let Some(stamp) = stamp_unopened(to) {
            let (to, demo) = (canonical_unopened(to), canonical_unopened(source));
            self.tools.cache.remember_copy_of(&to, stamp, hashes, &demo);
            if let Some(of_demo) = stamp_unopened(source) {
                self.found_good([(source, of_demo), (&to, stamp)]);
            }
        }
    }
}

/// The link that `folder` is or is behind, when what it leads to is gone.
pub(super) fn dead_link_at(folder: &Path) -> Option<PathBuf> {
    let there = folder
        .ancestors()
        .find(|f| fs::symlink_metadata(f).is_ok())?;
    let is_link = fs::symlink_metadata(there).is_ok_and(|m| m.file_type().is_symlink());
    (is_link && !there.is_dir()).then(|| there.to_path_buf())
}

fn copied(from: &Path, to: &Path, made: bool) -> CopiedDemo {
    CopiedDemo {
        from: text(from),
        to: text(to),
        made,
    }
}

fn write_error(path: &Path) -> impl Fn(io::Error) -> CopyError {
    let path = path.to_path_buf();
    move |source| CopyError::Write {
        path: path.clone(),
        source,
    }
}
