//! Copies on this PC of demos that are on Google Drive's streaming drive
//! (#1993). The game reads a demo in many small pieces, and each one goes
//! through Google Drive's own program there, "Available offline" or not: an
//! 84 MB demo took 7 minutes to load, against seconds from a local disk. So
//! Studio offers to copy such demos to a folder on this PC and points the
//! project's rows at the copies (`studio/src/local_copies.js`).
//!
//! The copies are the user's own files, in a folder they picked: never
//! replaced, pruned or deleted here, and the originals are only read. A copy
//! is written beside its final name and moved there once it is whole, so a
//! cancel, a full drive or a crash never leaves half a demo under a demo's
//! name. An identical file already in the folder is used as it is; another
//! demo of the same name is left alone and the copy gets the next free
//! `name (2).dem`.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use serde::Serialize;

use crate::log_markdown;
use crate::messages::local_copies as messages;
use crate::moved_demos::{FileMatch, KnownDemo};
use crate::shared::movie_copy::FREE_SPACE_HEADROOM_BYTES;
use crate::sys::cloud_file::CloudCheck;
use crate::sys::file_move::move_no_replace;

/// Bytes read and written at a time; the cancel flag is checked between them.
const CHUNK_BYTES: usize = 1024 * 1024;

/// How a copy being written ends its name, after the demo's own name and the
/// id of the process writing it.
const PARTIAL_SUFFIX: &str = ".dodstudio-part";

/// A partial copy untouched for this long is nobody's any more: Studio ended
/// while it was writing it.
const PARTIAL_LEFT_BEHIND: Duration = Duration::from_secs(60 * 60);

/// A demo on Google Drive's streaming drive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DriveDemo {
    pub path: String,
    pub bytes: u64,
}

/// Which of `paths` are on Google Drive's streaming drive, in their order.
/// Opens their folders and no demo, so nothing is downloaded. One that isn't
/// there is left out. Logs each such drive with what said it is one.
pub fn demos_on_google_drive(paths: &[String]) -> Vec<DriveDemo> {
    let mut check = CloudCheck::new();
    let demos = demos_where(paths, |path| check.is_on_streaming_drive(path));
    check.log_slow_drives_met();
    demos
}

fn demos_where(paths: &[String], mut on_drive: impl FnMut(&Path) -> bool) -> Vec<DriveDemo> {
    paths
        .iter()
        .filter_map(|path| {
            let meta = fs::metadata(path).ok().filter(|m| m.is_file())?;
            on_drive(Path::new(path)).then(|| DriveDemo {
                path: path.clone(),
                bytes: meta.len(),
            })
        })
        .collect()
}

/// Whether a folder can take the copies, for the question to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CopyRoom {
    /// The folder is there.
    pub exists: bool,
    /// It is on Google Drive's streaming drive itself, so a copy in it would
    /// be as slow as the original.
    pub on_google_drive: bool,
    /// Free bytes on its drive; `None` when that can't be told.
    pub free_bytes: Option<u64>,
    /// What the copies need: a demo with a file of its name and size already
    /// in the folder, which no row uses, is counted as there.
    pub needed_bytes: u64,
    /// What the drive keeps free on top of them.
    pub headroom_bytes: u64,
}

/// [`CopyRoom`] of `folder` for `paths`; `taken` as in [`CopyRequest`]. Reads
/// no demo.
pub fn copy_room(folder: &Path, paths: &[String], taken: &[String]) -> CopyRoom {
    crate::sys::disk::forget_free_space();
    // As in the copy: a file is one demo's at most.
    let mut taken: Vec<String> = taken.iter().map(|p| path_key(p)).collect();
    CopyRoom {
        exists: folder.is_dir(),
        // Asked of a file in the folder, whose folder is then this one.
        on_google_drive: CloudCheck::new().is_on_streaming_drive(&folder.join("demo.dem")),
        free_bytes: crate::sys::disk::get_available_bytes(folder),
        needed_bytes: paths
            .iter()
            .filter_map(|path| bytes_to_copy(Path::new(path), folder, &mut taken))
            .sum(),
        headroom_bytes: FREE_SPACE_HEADROOM_BYTES,
    }
}

/// `demo`'s size, or `None` when `folder` has a file of its size that isn't in
/// `taken`, which it then joins, under one of the names the copy looks at
/// ([`names_for`]).
fn bytes_to_copy(demo: &Path, folder: &Path, taken: &mut Vec<String>) -> Option<u64> {
    let bytes = fs::metadata(demo).ok()?.len();
    for name in names_for(demo) {
        let there = folder.join(name);
        // The copy would take this name.
        let Ok(meta) = fs::metadata(&there) else {
            break;
        };
        let key = path_key(&there.to_string_lossy());
        if meta.is_file() && meta.len() == bytes && !taken.contains(&key) {
            taken.push(key);
            return None;
        }
    }
    Some(bytes)
}

/// What a copy job is asked for.
#[derive(Debug, Clone)]
pub struct CopyRequest {
    pub demos: Vec<KnownDemo>,
    pub folder: PathBuf,
    /// The files the project's rows use: never taken for a demo's copy, or
    /// two rows would share one file and its takes.
    pub taken: Vec<String>,
}

/// A demo with a whole copy at `to`. `made` is false when an identical file
/// was already there.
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

/// How a copy job ended. A cancelled one still lists the demos it finished.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CopyReport {
    pub copied: Vec<CopiedDemo>,
    pub failed: Vec<FailedDemo>,
    pub cancelled: bool,
}

/// What a job does with a demo right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyStep {
    /// Comparing it with a file of its name and size in the folder.
    Comparing,
    Copying,
}

/// Where a copy job is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CopyProgress {
    pub step: CopyStep,
    /// The demo's file name, its number from 1, and how many there are.
    pub file: String,
    pub demo: usize,
    pub demos: usize,
    pub done_bytes: u64,
    pub total_bytes: u64,
}

/// Why a demo has no copy.
#[derive(Debug)]
enum CopyError {
    Cancelled,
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
    /// The original isn't the demo the project scanned.
    NotAsScanned(PathBuf),
}

impl std::fmt::Display for CopyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            // Told by the report's `cancelled`, never shown.
            Self::Cancelled => "cancelled".to_string(),
            Self::Read { path, source } => messages::could_not_read(path.display(), source),
            Self::Write { path, source } => messages::could_not_write(path.display(), source),
            Self::NoRoom {
                folder,
                needed,
                free,
            } => messages::no_room(folder.display(), *needed, FREE_SPACE_HEADROOM_BYTES, *free),
            Self::Changed(path) => messages::changed_while_copied(path.display()),
            Self::NotAsScanned(path) => messages::not_as_scanned(path.display()),
        };
        f.write_str(&text)
    }
}

impl std::error::Error for CopyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } | Self::Write { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Copies `request`'s demos into its folder (see the module docs), one after
/// another, and gives each copy the original's analyzer cache entry, so the
/// game's Highlights tab has its highlights at once. A demo that fails is
/// reported and the rest go on; `cancel` ends the job. Every chunk goes to
/// `progress`; throttle it at the caller. Logs the start, the end and each
/// failure.
pub fn copy_demos(
    request: &CopyRequest,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&CopyProgress),
) -> CopyReport {
    let started = std::time::Instant::now();
    let bytes = request.demos.iter().map(|d| size_of(&d.path)).sum();
    log_markdown(&messages::copies_started(
        request.demos.len(),
        bytes,
        request.folder.display(),
    ));
    let free = |folder: &Path| {
        crate::sys::disk::forget_free_space();
        crate::sys::disk::get_available_bytes(folder)
    };
    let report = copy_demos_with(request, &free, cancel, progress);
    give_cache_entries(&crate::analyzer_cache_root(), &report.copied);
    for failed in &report.failed {
        log_markdown(&messages::copy_failed(&failed.why));
    }
    log_markdown(&messages::copies_ended(
        &report,
        started.elapsed().as_secs_f64(),
    ));
    report
}

/// Gives each copy its original's analyzer cache entry in `root`. Only one
/// made from the original as it is now: an original replaced or converted
/// since has the entry of another file. Best-effort: a copy without one is
/// analysed when first needed.
fn give_cache_entries(root: &Path, copied: &[CopiedDemo]) {
    for copy in copied {
        let from = Path::new(&copy.from);
        if analysis::cache::is_fresh(root, from) || analysis::cache::has_older_entry(root, from) {
            analysis::cache::follow_moved_demo(root, from, Path::new(&copy.to));
        }
    }
}

fn size_of(path: &str) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

/// [`copy_demos`] with the drive's free space asked of `free`, and no log.
fn copy_demos_with(
    request: &CopyRequest,
    free: &dyn Fn(&Path) -> Option<u64>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&CopyProgress),
) -> CopyReport {
    remove_left_behind(&request.folder);
    let sizes: Vec<u64> = request.demos.iter().map(|d| size_of(&d.path)).collect();
    let mut job = CopyJob {
        folder: &request.folder,
        taken: request.taken.iter().map(|p| path_key(p)).collect(),
        free,
        cancel,
        progress,
        at: CopyProgress {
            step: CopyStep::Copying,
            file: String::new(),
            demo: 0,
            demos: request.demos.len(),
            done_bytes: 0,
            total_bytes: sizes.iter().sum(),
        },
    };
    let mut report = CopyReport::default();
    let mut finished_bytes = 0;
    for (i, (demo, size)) in request.demos.iter().zip(sizes).enumerate() {
        job.at.demo = i + 1;
        job.at.file = file_name_of(Path::new(&demo.path));
        job.at.done_bytes = finished_bytes;
        match job.copy_one(demo) {
            Ok(copy) => report.copied.push(copy),
            Err(CopyError::Cancelled) => {
                report.cancelled = true;
                return report;
            }
            Err(e) => report.failed.push(FailedDemo {
                path: demo.path.clone(),
                why: e.to_string(),
            }),
        }
        finished_bytes += size;
    }
    job.at.done_bytes = job.at.total_bytes;
    (job.progress)(&job.at);
    report
}

/// Removes partial copies a Studio that ended mid-copy left in `folder`.
fn remove_left_behind(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        // The name first: the folder can hold thousands of demos, and the
        // name costs no read of the disk.
        if !entry
            .file_name()
            .to_string_lossy()
            .ends_with(PARTIAL_SUFFIX)
        {
            continue;
        }
        let untouched = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| SystemTime::now().duration_since(at).ok());
        if untouched.is_some_and(|age| age > PARTIAL_LEFT_BEHIND) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// A path as Windows compares it: either slash, any case.
fn path_key(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The names a demo's copy can have, in order: its own, then `name (2).dem`,
/// `name (3).dem` and so on.
fn names_for(demo: &Path) -> impl Iterator<Item = String> {
    let own = file_name_of(demo);
    let stem = demo
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ending = own[stem.len()..].to_string();
    std::iter::once(own).chain((2..).map(move |n: u32| format!("{stem} ({n}){ending}")))
}

/// A demo's size and modified time: the same before and after a copy when
/// nobody wrote to it meanwhile.
fn stamp_of(path: &Path) -> io::Result<(u64, Option<SystemTime>)> {
    let meta = fs::metadata(path)?;
    Ok((meta.len(), meta.modified().ok()))
}

/// One copy job under way.
struct CopyJob<'a> {
    folder: &'a Path,
    /// [`path_key`]s of the files no copy may be: the rows', and this job's.
    taken: Vec<String>,
    free: &'a dyn Fn(&Path) -> Option<u64>,
    cancel: &'a AtomicBool,
    progress: &'a mut dyn FnMut(&CopyProgress),
    at: CopyProgress,
}

impl CopyJob<'_> {
    fn copy_one(&mut self, demo: &KnownDemo) -> Result<CopiedDemo, CopyError> {
        let source = Path::new(&demo.path);
        let read_error = |source_error| CopyError::Read {
            path: source.to_path_buf(),
            source: source_error,
        };
        let (bytes, _) = stamp_of(source).map_err(read_error)?;
        // Written once and kept while a name is looked for that is free.
        let mut partial: Option<PartialCopy> = None;
        for name in names_for(source) {
            let to = self.folder.join(name);
            let to_text = to.to_string_lossy().into_owned();
            if self.taken.contains(&path_key(&to_text)) {
                continue;
            }
            if to.exists() {
                if size_of(&to_text) == bytes && to.is_file() && self.same_contents(source, &to)? {
                    check_scanned(demo, &to)?;
                    return Ok(self.finished(demo, to_text, false));
                }
                continue;
            }
            let whole = match partial.take() {
                Some(whole) => whole,
                None => self.write_partial(source, demo)?,
            };
            match move_no_replace(&whole.path, &to) {
                Ok(()) => {
                    whole.keep_date();
                    return Ok(self.finished(demo, to_text, true));
                }
                // Made there since it was looked for: the next name.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => partial = Some(whole),
                Err(e) => {
                    return Err(CopyError::Write {
                        path: to,
                        source: e,
                    });
                }
            }
        }
        // Every numbered name is taken, which no folder gets to.
        Err(CopyError::Write {
            path: self.folder.to_path_buf(),
            source: io::ErrorKind::AlreadyExists.into(),
        })
    }

    fn finished(&mut self, demo: &KnownDemo, to: String, made: bool) -> CopiedDemo {
        self.taken.push(path_key(&to));
        CopiedDemo {
            from: demo.path.clone(),
            to,
            made,
        }
    }

    fn check_cancel(&self) -> Result<(), CopyError> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(CopyError::Cancelled);
        }
        Ok(())
    }

    /// Whether two files of one size hold the same bytes. All of them are
    /// read: a copy made by hand that stopped early can have the full size
    /// and nothing but zeros past some point (#2059). The bytes compared count
    /// as the demo's progress, and count no more when the files differ.
    fn same_contents(&mut self, demo: &Path, other: &Path) -> Result<bool, CopyError> {
        self.at.step = CopyStep::Comparing;
        let before = self.at.done_bytes;
        (self.progress)(&self.at);
        let same = self.compare(demo, other)?;
        if !same {
            self.at.done_bytes = before;
        }
        Ok(same)
    }

    fn compare(&mut self, demo: &Path, other: &Path) -> Result<bool, CopyError> {
        let read_error = |path: &Path| {
            let path = path.to_path_buf();
            move |source| CopyError::Read { path, source }
        };
        let mut a = File::open(demo).map_err(read_error(demo))?;
        // A file that can't be read is no copy to use.
        let Ok(mut b) = File::open(other) else {
            return Ok(false);
        };
        let (mut chunk_a, mut chunk_b) = (vec![0; CHUNK_BYTES], vec![0; CHUNK_BYTES]);
        loop {
            self.check_cancel()?;
            let n = read_full(&mut a, &mut chunk_a).map_err(read_error(demo))?;
            let Ok(m) = read_full(&mut b, &mut chunk_b) else {
                return Ok(false);
            };
            if chunk_a[..n] != chunk_b[..m] {
                return Ok(false);
            }
            if n == 0 {
                return Ok(true);
            }
            self.at.done_bytes += n as u64;
            (self.progress)(&self.at);
        }
    }

    /// Writes `source`'s copy under a partial name in the folder, whole and
    /// checked: the size it had, unchanged meanwhile, and the file `demo` was
    /// scanned from.
    fn write_partial(&mut self, source: &Path, demo: &KnownDemo) -> Result<PartialCopy, CopyError> {
        self.at.step = CopyStep::Copying;
        (self.progress)(&self.at);
        let read_error = |e| CopyError::Read {
            path: source.to_path_buf(),
            source: e,
        };
        let before = stamp_of(source).map_err(read_error)?;
        let (bytes, modified) = before;
        if let Some(free) = (self.free)(self.folder)
            .filter(|&free| free < bytes.saturating_add(FREE_SPACE_HEADROOM_BYTES))
        {
            return Err(CopyError::NoRoom {
                folder: self.folder.to_path_buf(),
                needed: bytes,
                free,
            });
        }
        let path = self.folder.join(format!(
            "{}.{}{PARTIAL_SUFFIX}",
            file_name_of(source),
            std::process::id()
        ));
        // Under the name the copy gets, not the partial one, which is gone by
        // the time this is read.
        let write_error = |e| CopyError::Write {
            path: self.folder.join(file_name_of(source)),
            source: e,
        };
        let mut input = File::open(source).map_err(read_error)?;
        let mut partial = PartialCopy {
            file: OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&path)
                .map_err(write_error)?,
            path: path.clone(),
            modified,
        };
        let mut chunk = vec![0; CHUNK_BYTES];
        let mut copied = 0;
        loop {
            self.check_cancel()?;
            let n = input.read(&mut chunk).map_err(read_error)?;
            if n == 0 {
                break;
            }
            partial.file.write_all(&chunk[..n]).map_err(write_error)?;
            copied += n as u64;
            self.at.done_bytes += n as u64;
            (self.progress)(&self.at);
        }
        // On the disk before it gets a demo's name, so a power cut can't
        // leave a demo of the right size with nothing in it.
        partial.file.sync_all().map_err(write_error)?;
        self.check_cancel()?;
        if copied != bytes || stamp_of(source).map_err(read_error)? != before {
            return Err(CopyError::Changed(source.to_path_buf()));
        }
        check_scanned(demo, &partial.path)?;
        Ok(partial)
    }
}

/// `Err` when `copy`, the bytes of `demo`'s file, isn't what was scanned: the
/// original was replaced since, by another demo or a damaged copy (#1972), and
/// its highlights are times in the old one. An empty key (a project from
/// before keys were saved) can't tell.
fn check_scanned(demo: &KnownDemo, copy: &Path) -> Result<(), CopyError> {
    let differs = || {
        matches!(
            demo.compare(copy),
            FileMatch::Different | FileMatch::DifferentEnd
        )
    };
    if !demo.file_key.is_empty() && differs() {
        return Err(CopyError::NotAsScanned(PathBuf::from(&demo.path)));
    }
    Ok(())
}

/// Fills `chunk` as far as the file goes; how much was read.
fn read_full(file: &mut File, chunk: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < chunk.len() {
        match file.read(&mut chunk[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

/// A copy not yet under its own name. Removed when dropped; once moved to its
/// name there is nothing left to remove.
struct PartialCopy {
    /// Open until the copy has its name and its date.
    file: File,
    path: PathBuf,
    /// The original's date.
    modified: Option<SystemTime>,
}

impl PartialCopy {
    /// Gives the copy its original's date, which Studio shows as the demo's.
    /// Once it has its own name: a partial copy with an old date looks left
    /// behind to another Studio ([`remove_left_behind`]).
    fn keep_date(&self) {
        if let Some(modified) = self.modified {
            // A copy with today's date plays all the same.
            let _ = self.file.set_modified(modified);
        }
    }
}

impl Drop for PartialCopy {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
#[path = "local_copies_tests.rs"]
mod tests;
