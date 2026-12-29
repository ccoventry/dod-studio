//! Comparing demos with their backups in full (#1331). A scan matches a copy that
//! Studio didn't make by its size, start and end, and damage between those
//! wouldn't show. Here both files are read from start to end; a demo is backed
//! up for sure once one of its copies has every byte the same.
//!
//! What was read is remembered (`KeyCache`), so the next scan knows it, and an
//! unchanged file isn't read again. No demo is written to, on either side. A
//! file whose data is only in the cloud isn't read, since that would download
//! it.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use hl_demo_auditor::{ContentHashes, KeyCache, canonical_unopened, stamp_unopened};
use serde::{Deserialize, Serialize};

use super::copy::FailedDemo;
use super::layout::Root;
use super::own_folder::{Drives, OwnFolders, Pair};
use super::whole_read::{ReadError, ReadWhole, check_cancel};
use super::{BackupError, check_folders, root_of, text};
use crate::log_markdown;
use crate::messages::demo_backup as messages;
use crate::shared::audit_keys;
use crate::shared::partial_copy::file_name_of;
use crate::sys::cloud_file::CloudCheck;
use crate::sys::file_identity::is_same_file;
use crate::sys::one_folder::Folders;

/// The demos between two saves of the key cache: each can take minutes, and a
/// Studio that ends mid-job still knows them.
const DEMOS_PER_SAVE: usize = 5;

/// A demo and the files a scan matched it with, the ones to try first first.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DemoAndCopies {
    pub demo: String,
    pub copies: Vec<String>,
}

/// What a compare job is asked for: `demos` from a scan of `folders` with
/// `backups`.
#[derive(Debug, Clone)]
pub struct CompareRequest {
    pub demos: Vec<DemoAndCopies>,
    pub folders: Vec<String>,
    pub backups: Vec<String>,
}

/// What a compare found of a copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Found {
    /// Every byte is the demo's.
    Same,
    Different,
    /// It can't be read to its end, or is gone.
    Unreadable,
    /// It is the demo itself, by another path.
    TheDemo,
    /// It may be the demo itself: the drives don't tell.
    MayBeDemo,
}

/// What became of one copy of a demo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ComparedCopy {
    pub demo: String,
    pub copy: String,
    pub found: Found,
    /// When all of the copy was read, in seconds since 1970, if that is known.
    pub read_whole_at: Option<u64>,
    /// What to say of a copy that isn't the same.
    pub why: Option<String>,
}

/// How a compare job ended. What it compared counts, however it ended.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CompareReport {
    pub compared: Vec<ComparedCopy>,
    /// The demos with no copy known to be the same, and one of which nothing was
    /// learned: in use, only in the cloud, its folder gone.
    pub failed: Vec<FailedDemo>,
    /// The demos with no copy known to be the same that are only in the cloud:
    /// backing one up downloads it first.
    pub in_cloud: Vec<String>,
    pub cancelled: bool,
    /// Why the job stopped before its last demo: no backup folder is there now.
    pub stopped: Option<String>,
    /// The files read only from what Windows held of them. For the log.
    #[serde(skip)]
    pub from_memory: usize,
}

/// Where a compare job is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CompareProgress {
    /// The demo's file name, its number from 1, and how many there are.
    pub file: String,
    pub demo: usize,
    pub demos: usize,
    /// Of the demos' sizes: reading a demo is its first half, reading its copy
    /// the second.
    pub done_bytes: u64,
    pub total_bytes: u64,
}

/// Why nothing was learned of a copy.
#[derive(Debug)]
enum CompareError {
    Read(ReadError),
    /// Reading it would download it.
    InCloud(String),
    /// Not in one of the listed folders.
    NotFromScan(String),
    /// The listed folder it is in isn't there any more.
    FolderGone(String),
}

impl std::fmt::Display for CompareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::Read(e) => return e.fmt(f),
            Self::InCloud(path) => messages::only_in_the_cloud(path),
            Self::NotFromScan(path) => messages::not_from_scan(path),
            Self::FolderGone(folder) => messages::folder_gone(folder),
        };
        f.write_str(&text)
    }
}

impl std::error::Error for CompareError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read(e) => std::error::Error::source(e),
            _ => None,
        }
    }
}

impl From<ReadError> for CompareError {
    fn from(e: ReadError) -> Self {
        Self::Read(e)
    }
}

/// Compares each of `request`'s demos with its copies until one is the same
/// (see the module docs). A file that can't be read is reported and the rest go
/// on, unless no backup folder is there any more; `cancel` ends the job at the
/// next chunk. What was read goes in `cache_file`. Every chunk goes to
/// `progress`; throttle it at the caller. Logs the start, the end, the copies
/// that aren't the same and the failures.
pub fn compare_demos(
    request: &CompareRequest,
    cache_file: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&CompareProgress),
) -> Result<CompareReport, BackupError> {
    let started = Instant::now();
    let mut drives = Drives::new();
    let mut ask = |pair: &Pair<'_>| drives.ask(pair);
    let mut own = OwnFolders::new(&mut ask);
    let (roots, backups) = check_folders(&request.folders, &request.backups, &mut own)
        .inspect_err(|e| log_markdown(&messages::compare_not_started(e)))?;
    log_markdown(&messages::compare_started(request.demos.len()));
    let mut cache = audit_keys::load(cache_file);
    let mut cloud = CloudCheck::new();
    let mut tools = CompareTools {
        in_cloud: &mut |path| cloud.is_online_only(path),
        own,
        cache: &mut cache,
        cache_file,
        cancel,
        progress,
    };
    let report = compare_demos_with(&request.demos, (&roots, &backups), &mut tools);
    for line in messages::compare_ended(&report, started.elapsed().as_secs_f64()) {
        log_markdown(&line);
    }
    Ok(report)
}

/// What a compare job works with.
pub(super) struct CompareTools<'a> {
    /// Whether opening a file would download it.
    pub(super) in_cloud: &'a mut dyn FnMut(&Path) -> bool,
    /// Whether a copy is the demo itself.
    pub(super) own: OwnFolders<'a>,
    pub(super) cache: &'a mut KeyCache,
    pub(super) cache_file: &'a Path,
    pub(super) cancel: &'a AtomicBool,
    pub(super) progress: &'a mut dyn FnMut(&CompareProgress),
}

/// [`compare_demos`] with its tools given, and no log.
pub(super) fn compare_demos_with(
    demos: &[DemoAndCopies],
    folders: (&[Root], &[Root]),
    tools: &mut CompareTools<'_>,
) -> CompareReport {
    let size_of = |path: &str| stamp_unopened(Path::new(path)).map_or(0, |stamp| stamp.size);
    let sizes: Vec<u64> = demos.iter().map(|d| size_of(&d.demo)).collect();
    let mut job = CompareJob {
        folders,
        tools,
        report: CompareReport::default(),
        at: CompareProgress {
            demos: demos.len(),
            total_bytes: sizes.iter().sum(),
            ..CompareProgress::default()
        },
        finished_bytes: 0,
    };
    for (i, (demo, size)) in demos.iter().zip(sizes).enumerate() {
        job.at.demo = i + 1;
        job.at.file = file_name_of(Path::new(&demo.demo));
        job.at.done_bytes = job.finished_bytes;
        (job.tools.progress)(&job.at);
        match job.compare_one(demo, size) {
            Ok(()) => {}
            Err(Ended::Cancelled) => {
                job.report.cancelled = true;
                break;
            }
            Err(Ended::NoBackupFolder) => {
                let gone: Vec<String> = folders.1.iter().map(|b| text(&b.given)).collect();
                job.report.stopped = Some(messages::backup_folder_gone(gone.join(", ")));
                break;
            }
        }
        job.finished_bytes += size;
        if (i + 1) % DEMOS_PER_SAVE == 0 {
            job.save_cache();
        }
    }
    if !job.report.cancelled && job.report.stopped.is_none() {
        job.at.done_bytes = job.at.total_bytes;
        (job.tools.progress)(&job.at);
    }
    job.save_cache();
    job.report
}

/// Why a job ends before its last demo.
enum Ended {
    Cancelled,
    /// A drive pulled out would fail every demo after this one.
    NoBackupFolder,
}

/// What was learned of a copy that isn't the same, with what to say of it.
type NotTheSame = (Found, String);

/// One compare job under way.
struct CompareJob<'a, 't> {
    /// The folders with demos and the backup folders.
    folders: (&'a [Root], &'a [Root]),
    tools: &'a mut CompareTools<'t>,
    report: CompareReport,
    at: CompareProgress,
    /// The sizes of the demos before this one.
    finished_bytes: u64,
}

impl CompareJob<'_, '_> {
    fn save_cache(&mut self) {
        audit_keys::save(self.tools.cache, self.tools.cache_file);
    }

    fn compare_one(&mut self, demo: &DemoAndCopies, size: u64) -> Result<(), Ended> {
        let mut failure = None;
        for copy in &demo.copies {
            check_cancel(self.tools.cancel).map_err(|_| Ended::Cancelled)?;
            let (found, why) = match self.compare_copy(Path::new(&demo.demo), copy, size) {
                Ok(Ok(())) => (Found::Same, None),
                Ok(Err((found, why))) => (found, Some(why)),
                Err(CompareError::Read(ReadError::Cancelled)) => return Err(Ended::Cancelled),
                Err(CompareError::FolderGone(_))
                    if !self.folders.1.iter().any(|b| b.given.is_dir()) =>
                {
                    return Err(Ended::NoBackupFolder);
                }
                Err(e) => {
                    failure = Some(e.to_string());
                    continue;
                }
            };
            self.report.compared.push(ComparedCopy {
                demo: demo.demo.clone(),
                copy: copy.clone(),
                found,
                read_whole_at: self.read_whole_at(Path::new(copy)),
                why,
            });
            if found == Found::Same {
                return Ok(());
            }
        }
        self.report.failed.extend(failure.map(|why| FailedDemo {
            path: demo.demo.clone(),
            why,
        }));
        if (self.tools.in_cloud)(Path::new(&demo.demo)) {
            self.report.in_cloud.push(demo.demo.clone());
        }
        Ok(())
    }

    fn read_whole_at(&self, copy: &Path) -> Option<u64> {
        let stamp = stamp_unopened(copy)?;
        let entry = self
            .tools
            .cache
            .sure_entry(&canonical_unopened(copy), stamp)?;
        entry.full_at
    }

    /// Compares every byte of `copy` with `demo`'s.
    fn compare_copy(
        &mut self,
        demo: &Path,
        copy: &str,
        size: u64,
    ) -> Result<Result<(), NotTheSame>, CompareError> {
        let copy = Path::new(copy);
        let (roots, backups) = self.folders;
        let demo_root = listed_folder_of(demo, roots)?;
        let backup = listed_folder_of(copy, backups)?;
        // Before minutes go into the demo for a copy that is gone.
        if let Err(e) = std::fs::symlink_metadata(copy) {
            return Ok(Err(unreadable(copy, e)));
        }
        self.check_not_in_cloud(demo)?;
        self.check_not_in_cloud(copy)?;
        if let Some(is_demo) = self.ask_if_the_demo((demo, demo_root), (copy, backup)) {
            return Ok(Err(is_demo));
        }
        let original = self
            .read(demo, 0, size)
            .map_err(|e| gone_or(e, demo_root))?;
        let there = match self.read(copy, size / 2, size) {
            Err(ReadError::Failed { source, .. }) if backup.is_dir() => {
                return Ok(Err(unreadable(copy, source)));
            }
            read => read.map_err(|e| gone_or(e, backup))?,
        };
        // Reading the other one can take minutes.
        if stamp_unopened(demo) != Some(original.stamp) {
            let changed = ReadError::Changed(demo.to_path_buf());
            return Err(gone_or(changed, demo_root));
        }
        let (demo, copy_of_it) = (original.hashes, there.hashes);
        if demo == copy_of_it {
            return Ok(Ok(()));
        }
        // What the scan matched them by.
        let ends = |h: ContentHashes| (h.size, h.head, h.tail);
        let why = match ends(demo) == ends(copy_of_it) {
            true => messages::differs_in_the_middle(copy.display()),
            false => messages::differs_since_the_check(copy.display()),
        };
        Ok(Err((Found::Different, why)))
    }

    /// Refuses a file whose data is only in the cloud, unless an earlier read of
    /// all of it is remembered.
    fn check_not_in_cloud(&mut self, path: &Path) -> Result<(), CompareError> {
        let is_known = ReadWhole::remembered(path, self.tools.cache).is_some();
        match !is_known && (self.tools.in_cloud)(path) {
            true => Err(CompareError::InCloud(text(path))),
            false => Ok(()),
        }
    }

    /// Whether `copy` is or may be `demo` by another path, as it can be since
    /// the scan: compared with itself a demo is always the same.
    fn ask_if_the_demo(
        &mut self,
        demo: (&Path, &Path),
        copy: (&Path, &Path),
    ) -> Option<NotTheSame> {
        let CompareTools {
            own,
            in_cloud,
            cache,
            ..
        } = &mut *self.tools;
        let told = match is_same_file(demo.0, copy.0) {
            true => Folders::One,
            false => own.tell_also_own_copies(demo, copy, cache, *in_cloud),
        };
        let copy = copy.0.display();
        match told {
            Folders::Apart => None,
            Folders::One => Some((Found::TheDemo, messages::is_the_demo(copy))),
            Folders::CantTell => Some((Found::MayBeDemo, messages::may_be_the_demo(copy))),
        }
    }

    /// `path`'s contents, as an earlier read of all of it left them, else read
    /// now and remembered. `before` of this demo's `size` is done by then.
    fn read(&mut self, path: &Path, before: u64, size: u64) -> Result<ReadWhole, ReadError> {
        let CompareTools {
            cache,
            cancel,
            progress,
            ..
        } = &mut *self.tools;
        if let Some(known) = ReadWhole::remembered(path, cache) {
            return Ok(known);
        }
        let finished = self.finished_bytes;
        let at = &mut self.at;
        let mut on_bytes = |bytes: u64| {
            // A second copy starts where the first one did.
            let done = finished + (before + bytes / 2).min(size);
            at.done_bytes = at.done_bytes.max(done);
            progress(at);
        };
        let read = ReadWhole::from_drive(path, cancel, &mut on_bytes)?;
        self.report.from_memory += usize::from(read.from_memory);
        read.remember(path, cache);
        Ok(read)
    }
}

/// Why a read of a file in the listed `folder` failed: a drive pulled out also
/// leaves a file with no date to go by, as one that was written to.
fn gone_or(e: ReadError, folder: &Path) -> CompareError {
    match e {
        ReadError::Failed { .. } | ReadError::Changed(_) if !folder.is_dir() => {
            CompareError::FolderGone(text(folder))
        }
        e => e.into(),
    }
}

fn unreadable(copy: &Path, why: std::io::Error) -> NotTheSame {
    let why = messages::could_not_read(copy.display(), why);
    (Found::Unreadable, why)
}

/// The one of `folders` that `path` was found in. [`check_folders`] left out
/// those that weren't there, so a path in none can be in one that is gone.
///
/// [`check_folders`]: super::check_folders
fn listed_folder_of<'r>(path: &Path, folders: &'r [Root]) -> Result<&'r Path, CompareError> {
    let its_folder = path.parent().unwrap_or(path);
    match root_of(path, folders) {
        Some(folder) if folder.is_dir() => Ok(folder),
        Some(folder) => Err(CompareError::FolderGone(text(folder))),
        None if !its_folder.is_dir() => Err(CompareError::FolderGone(text(its_folder))),
        None => Err(CompareError::NotFromScan(text(path))),
    }
}
