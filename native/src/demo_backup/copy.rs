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

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use hl_demo_auditor::{
    ContentHasher, ContentHashes, KeyCache, Stamp, canonical_unopened, stamp_unopened,
};
use serde::Serialize;

use super::layout::{Layout, Root, outermost_listed};
use super::own_folder::{Drives, OwnFolders, Pair};
use super::{BackupError, check_folders, text};
use crate::log_markdown;
use crate::messages::demo_backup as messages;
use crate::shared::audit_keys;
use crate::shared::drive_read::{AlignedBuffer, DriveFile};
use crate::shared::movie_copy::FREE_SPACE_HEADROOM_BYTES;
use crate::shared::partial_copy::{
    CHUNK_BYTES, PARTIAL_SUFFIX, PartialCopy, file_name_of, names_for, remove_left_behind, stamp_of,
};
use crate::sys::cloud_file::CloudCheck;
use crate::sys::file_identity::is_same_file;
use crate::sys::file_in_use::{is_in_use, retry_while_in_use};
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
    Cancelled,
    /// Not in one of the scanned folders, or not a demo.
    NotFromScan(PathBuf),
    /// The scanned folder it is in isn't there any more.
    FolderGone(PathBuf),
    /// The folder it goes to is one of the scanned folders by another path.
    LeadsBack(PathBuf),
    /// A file there may be the demo itself, in a folder with two names.
    MayBeDemo(PathBuf),
    /// Another program has it open to write: a demo being recorded.
    InUse(PathBuf),
    Read {
        path: PathBuf,
        source: io::Error,
    },
    Write {
        path: PathBuf,
        source: io::Error,
    },
    NoRoom {
        folder: PathBuf,
        needed: u64,
        free: u64,
    },
    /// The original was written to while it was copied.
    Changed(PathBuf),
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
            // Told by the report's `cancelled`, never shown.
            Self::Cancelled => "cancelled".to_string(),
            Self::NotFromScan(path) => messages::not_from_scan(path.display()),
            Self::FolderGone(path) => messages::folder_gone(path.display()),
            Self::LeadsBack(path) => messages::leads_back(path.display()),
            Self::MayBeDemo(path) => messages::may_be_the_demo(path.display()),
            Self::InUse(path) => messages::being_written(path.display()),
            Self::Read { path, source } => messages::could_not_read(path.display(), source),
            Self::Write { path, source } => messages::could_not_write(path.display(), source),
            Self::NoRoom {
                folder,
                needed,
                free,
            } => messages::no_room(folder.display(), *needed, FREE_SPACE_HEADROOM_BYTES, *free),
            Self::Changed(path) => messages::changed_while_copied(path.display()),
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
            Self::Read { source, .. }
            | Self::Write { source, .. }
            | Self::ReadBack { source, .. } => Some(source),
            _ => None,
        }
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
        made: Vec::new(),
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

/// One copy job under way.
struct CopyJob<'a, 't> {
    backup: &'a Path,
    backup_root: &'a [Root],
    roots: &'a [Root],
    layout: Layout,
    tools: &'a mut CopyTools<'t>,
    /// The copies this job made or found, by contents.
    made: Vec<(ContentHashes, PathBuf)>,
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

/// What a read of all of a file found, and the file's stamp from before it.
#[derive(Clone, Copy)]
struct ReadWhole {
    stamp: Stamp,
    hashes: ContentHashes,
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
            match self.copy_one(Path::new(demo)) {
                Ok(copy) => {
                    report.copied.push(copy);
                    if report.copied.len() % COPIES_PER_SAVE == 0 {
                        self.save_cache();
                    }
                }
                Err(CopyError::Cancelled) => {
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
                    why: e.to_string(),
                }),
            }
            self.finished_bytes += size;
        }
        self.at.done_bytes = self.at.total_bytes;
        (self.tools.progress)(&self.at);
        report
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
        if self.made.iter().any(|(hashes, _)| hashes.size == size) {
            let demo = known.insert(self.compare_hashes(source)?);
            if let Some((_, to)) = self.made.iter().find(|(made, _)| *made == demo.hashes) {
                return Ok(copied(source, to, false));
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
                                return Err(CopyError::Changed(source.to_path_buf()));
                            }
                            self.remember(source, demo);
                            self.remember(&to, there);
                            self.made.push((there.hashes, to.clone()));
                            return Ok(copied(source, &to, false));
                        }
                        Err(CopyError::Cancelled) => return Err(CopyError::Cancelled),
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
                    self.made.push((hashes, to.clone()));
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

    fn check_cancel(&self) -> Result<(), CopyError> {
        if self.tools.cancel.load(Ordering::Relaxed) {
            return Err(CopyError::Cancelled);
        }
        Ok(())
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
            self.check_cancel()?;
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
        self.check_cancel()?;
        let changed = || CopyError::Changed(source.to_path_buf());
        let hashes = hasher.finish().map_err(|_| changed())?;
        if stamp_of(source).map_err(read_error(source))? != before {
            return Err(changed());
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
        let read_back = self
            .hash_file(copy, copy_size, &partial.path, |bytes| {
                half_done + bytes / 2
            })
            .map_err(|e| match e {
                CopyError::Read { source, .. } => not_read_back(source),
                other => other,
            })?;
        if read_back != hashes {
            return Err(CopyError::CopyDiffers(named));
        }
        self.read_from_drive += usize::from(is_from_drive);
        if let Some(stamp) = stamp {
            self.remember(source, ReadWhole { stamp, hashes });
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

    /// Refuses `to`, a file of `source`'s size and name, when it is or may be
    /// that demo by another path.
    fn check_not_the_demo(&mut self, source: &Path, to: &Path) -> Result<(), CopyError> {
        let Some(root) = self.layout.folder_of(source) else {
            return Ok(());
        };
        let is_own_copy = self.is_made_from(to, source);
        let CopyTools { own, in_cloud, .. } = &mut *self.tools;
        let (demo, copy) = ((source, root), (to, self.backup));
        let told = match is_own_copy {
            true if own.is_the_demo_now(demo, copy, *in_cloud) => Folders::One,
            true => Folders::Apart,
            false => own.tell(demo, copy, *in_cloud),
        };
        match told {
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
        fs::create_dir_all(folder).map_err(write_error(folder))?;
        self.made_folders.extend(new);
        if !self.tidied.iter().any(|done| done == folder) {
            remove_left_behind(folder);
            self.tidied.push(folder.to_path_buf());
        }
        Ok(())
    }

    /// `path`'s hashes, to compare it with another file. The bar stays where
    /// it is: how much there is to compare isn't known ahead.
    fn compare_hashes(&mut self, path: &Path) -> Result<ReadWhole, CopyError> {
        let file = open_unwritten(path)?;
        let size = file.metadata().map_err(read_error(path))?.len();
        self.compare_file(file, size, path)
    }

    /// [`Self::compare_hashes`] of a file already in the backup folder, read
    /// from its drive: Windows can still hold what an earlier job wrote there.
    fn compare_from_drive(&mut self, path: &Path) -> Result<ReadWhole, CopyError> {
        // Keeps writers out while the other handle reads.
        let _unwritten = open_unwritten(path)?;
        let file = DriveFile::open(path, CHUNK_BYTES).map_err(read_error(path))?;
        let size = file.len().map_err(read_error(path))?;
        self.compare_file(file, size, path)
    }

    /// `file`, open at `path`, read whole. Refused when it changes meanwhile.
    fn compare_file(
        &mut self,
        file: impl Read,
        size: u64,
        path: &Path,
    ) -> Result<ReadWhole, CopyError> {
        self.step(CopyStep::Comparing);
        let done = self.at.done_bytes;
        let changed = || CopyError::Changed(path.to_path_buf());
        let stamp = stamp_unopened(path).ok_or_else(changed)?;
        let hashes = self.hash_file(file, size, path, |_| done)?;
        match stamp_unopened(path) == Some(stamp) {
            true => Ok(ReadWhole { stamp, hashes }),
            false => Err(changed()),
        }
    }

    /// The hashes of `file`, open at `path` and `size` bytes long, all of it
    /// read; `done_bytes` turns the bytes read so far into the job's progress.
    fn hash_file(
        &mut self,
        mut file: impl Read,
        size: u64,
        path: &Path,
        done_bytes: impl Fn(u64) -> u64,
    ) -> Result<ContentHashes, CopyError> {
        let mut hasher = ContentHasher::new(size);
        // The copy's read back takes no other buffer (`DriveFile`).
        let mut chunk = AlignedBuffer::new(CHUNK_BYTES);
        let mut read_bytes = 0;
        loop {
            self.check_cancel()?;
            let n = file.read(chunk.as_mut()).map_err(read_error(path))?;
            if n == 0 {
                break;
            }
            hasher.update(chunk.filled(n));
            read_bytes += n as u64;
            self.at.done_bytes = done_bytes(read_bytes);
            (self.tools.progress)(&self.at);
        }
        hasher.finish().map_err(read_error(path))
    }

    /// Keeps what a read of all of `path` found for the next scan, under the
    /// name the scan looks it up by.
    fn remember(&mut self, path: &Path, read: ReadWhole) {
        let path = canonical_unopened(path);
        let ReadWhole { stamp, hashes } = read;
        self.tools.cache.remember_contents(&path, stamp, hashes);
    }

    /// [`Self::remember`] for the copy of `source` just made at `to`.
    fn remember_copy(&mut self, to: &Path, hashes: ContentHashes, source: &Path) {
        if let Some(stamp) = stamp_unopened(to) {
            let (to, demo) = (canonical_unopened(to), canonical_unopened(source));
            self.tools.cache.remember_copy_of(&to, stamp, hashes, &demo);
        }
    }

    /// Whether Studio made the file at `to` as a copy of `source`.
    fn is_made_from(&self, to: &Path, source: &Path) -> bool {
        let remembered = stamp_unopened(to)
            .and_then(|stamp| self.tools.cache.sure_entry(&canonical_unopened(to), stamp));
        let demo = remembered.and_then(|entry| entry.copy_of);
        demo.is_some_and(|demo| demo == canonical_unopened(source))
    }
}

/// Opens a demo to read while nobody writes to it: one the game still records
/// has a size and a date that can stand still for as long as a copy takes, and
/// half a demo would be backed up as the whole one. Only Windows can refuse a
/// writer; it also keeps one out until the copy is made.
fn open_unwritten(path: &Path) -> Result<File, CopyError> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        const FILE_SHARE_DELETE: u32 = 4;
        options.share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE);
    }
    options.open(path).map_err(|e| {
        if is_in_use(&e) {
            CopyError::InUse(path.to_path_buf())
        } else {
            read_error(path)(e)
        }
    })
}

fn copied(from: &Path, to: &Path, made: bool) -> CopiedDemo {
    CopiedDemo {
        from: text(from),
        to: text(to),
        made,
    }
}

fn read_error(path: &Path) -> impl Fn(io::Error) -> CopyError {
    let path = path.to_path_buf();
    move |source| CopyError::Read {
        path: path.clone(),
        source,
    }
}

fn write_error(path: &Path) -> impl Fn(io::Error) -> CopyError {
    let path = path.to_path_buf();
    move |source| CopyError::Write {
        path: path.clone(),
        source,
    }
}
