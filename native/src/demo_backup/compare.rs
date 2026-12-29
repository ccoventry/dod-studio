//! Comparing demos with their backups whole (#1331). A scan matches a copy that
//! Studio didn't make by its size, start and end, and damage between those
//! wouldn't show. Here both files are read from start to end; a demo is backed
//! up for sure once one of its copies has every byte the same.
//!
//! What was read is remembered (`KeyCache`), so the next scan knows it, and an
//! unchanged file isn't read again. Nothing is written but that. A file whose
//! data is only in the cloud isn't read, since that would download it.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use hl_demo_auditor::{KeyCache, stamp_unopened};
use serde::{Deserialize, Serialize};

use super::copy::FailedDemo;
use super::layout::Root;
use super::own_folder::{Drives, OwnFolders, Pair};
use super::whole_read::{ReadError, ReadWhole};
use super::{BackupError, check_folders, root_of};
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

/// A demo and a copy of it, both read whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ComparedCopy {
    pub demo: String,
    pub copy: String,
    /// Every byte is the same.
    pub same: bool,
}

/// How a compare job ended. What it compared counts, however it ended.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CompareReport {
    pub compared: Vec<ComparedCopy>,
    /// The demos with no copy known to be the same, and a file that couldn't be
    /// compared.
    pub failed: Vec<FailedDemo>,
    pub cancelled: bool,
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

/// Why a copy can't be compared.
#[derive(Debug)]
enum CompareError {
    Read(ReadError),
    /// Reading it would download it.
    InCloud(String),
    /// Not in one of the listed folders.
    NotFromScan(String),
    /// It is the demo, by another path.
    IsTheDemo(String),
    /// It may be the demo, in a folder with two names.
    MayBeDemo(String),
}

impl std::fmt::Display for CompareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::Read(e) => return e.fmt(f),
            Self::InCloud(path) => messages::only_in_the_cloud(path),
            Self::NotFromScan(path) => messages::not_from_scan(path),
            Self::IsTheDemo(path) => messages::is_the_demo(path),
            Self::MayBeDemo(path) => messages::may_be_the_demo(path),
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
/// on; `cancel` ends the job at the next chunk. What was read goes in
/// `cache_file`. Every chunk goes to `progress`; throttle it at the caller. Logs
/// the start, the end, the copies that differ and the failures.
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
        job.tell(0);
        if job.compare_one(demo, size).is_err() {
            job.report.cancelled = true;
            break;
        }
        job.finished_bytes += size;
        if (i + 1) % DEMOS_PER_SAVE == 0 {
            job.save_cache();
        }
    }
    if !job.report.cancelled {
        job.tell(0);
    }
    job.save_cache();
    job.report
}

/// The job was cancelled.
struct Cancelled;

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
    /// Shows `bytes` of this demo's size as done.
    fn tell(&mut self, bytes: u64) {
        self.at.done_bytes = self.finished_bytes + bytes;
        (self.tools.progress)(&self.at);
    }

    fn save_cache(&mut self) {
        audit_keys::save(self.tools.cache, self.tools.cache_file);
    }

    fn compare_one(&mut self, demo: &DemoAndCopies, size: u64) -> Result<(), Cancelled> {
        let mut failure = None;
        for copy in &demo.copies {
            match self.is_same(demo, copy, size) {
                Ok(same) => {
                    self.report.compared.push(ComparedCopy {
                        demo: demo.demo.clone(),
                        copy: copy.clone(),
                        same,
                    });
                    if same {
                        return Ok(());
                    }
                }
                Err(CompareError::Read(ReadError::Cancelled)) => return Err(Cancelled),
                Err(e) => failure = Some(e.to_string()),
            }
        }
        self.report.failed.extend(failure.map(|why| FailedDemo {
            path: demo.demo.clone(),
            why,
        }));
        Ok(())
    }

    /// Whether every byte of `copy` is `demo`'s.
    fn is_same(
        &mut self,
        demo: &DemoAndCopies,
        copy: &str,
        size: u64,
    ) -> Result<bool, CompareError> {
        let (demo, copy) = (Path::new(&demo.demo), Path::new(copy));
        self.check_two_files(demo, copy)?;
        let original = self.read(demo, 0, size)?;
        let there = self.read(copy, size / 2, size)?;
        // Reading the other one can take minutes.
        if stamp_unopened(demo) != Some(original.stamp) {
            return Err(ReadError::Changed(demo.to_path_buf()).into());
        }
        Ok(original.hashes == there.hashes)
    }

    /// Refuses a `copy` that is or may be `demo` by another path, as it can be
    /// since the scan, and either when it would be downloaded.
    fn check_two_files(&mut self, demo: &Path, copy: &Path) -> Result<(), CompareError> {
        let (roots, backups) = self.folders;
        let text = |path: &Path| path.display().to_string();
        let demo_root =
            root_of(demo, roots).ok_or_else(|| CompareError::NotFromScan(text(demo)))?;
        let backup = root_of(copy, backups).ok_or_else(|| CompareError::NotFromScan(text(copy)))?;
        let CompareTools { own, in_cloud, .. } = &mut *self.tools;
        for path in [demo, copy] {
            if in_cloud(path) {
                return Err(CompareError::InCloud(text(path)));
            }
        }
        if is_same_file(demo, copy) {
            return Err(CompareError::IsTheDemo(text(copy)));
        }
        match own.tell((demo, demo_root), (copy, backup), *in_cloud) {
            Folders::Apart => Ok(()),
            Folders::One => Err(CompareError::IsTheDemo(text(copy))),
            Folders::CantTell => Err(CompareError::MayBeDemo(text(copy))),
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
            at.done_bytes = finished + (before + bytes / 2).min(size);
            progress(at);
        };
        let read = ReadWhole::from_drive(path, cancel, &mut on_bytes)?;
        read.remember(path, cache);
        Ok(read)
    }
}
