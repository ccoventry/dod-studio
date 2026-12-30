//! Comparing demos with their backups in full (#1331). A scan matches a copy that
//! Studio didn't make by its size, start and end, and damage between those
//! wouldn't show. Here both files are read from start to end; a demo is backed
//! up for sure once one of its copies has every byte the same.
//!
//! What was read is remembered (`KeyCache`), so the next scan knows it, and an
//! unchanged file isn't read again. But a drive can spoil a file and leave its
//! size and date, so a job can also be asked to read every backup `again`: then
//! nothing remembered counts, no copy is passed over once another one is the
//! same, and what an earlier read found says which of the two files changed.
//!
//! No demo is written to, on either side. A file whose data is only in the
//! cloud isn't read, since that would download it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::time::Instant;

use hl_demo_auditor::{
    AuditProgress, ContentHashes, KeyCache, KeyEntry, canonical_unopened, shown_path,
    stamp_unopened,
};
use serde::{Deserialize, Serialize};

use super::copy::FailedDemo;
use super::layout::Root;
use super::own_folder::{Drives, OwnFolders, Pair};
use super::whole_read::{ReadError, ReadWhole, check_cancel};
use super::{BackupError, Scan, ScanRequest, check_folders, root_of, scan, text};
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
    /// Reads every file anew, and each of a demo's copies.
    pub again: bool,
}

/// What a compare found of a copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Found {
    /// Every byte is the demo's.
    Same,
    Different,
    /// The demo isn't what it was when it was last read, and the copy still is.
    DemoWentBad,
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
    /// When all of the copy was read, in seconds since 1970, if that is known. Of
    /// one that is the same, the time of the demo's read where that is earlier.
    pub read_whole_at: Option<u64>,
    /// What to say of a copy that isn't the same.
    pub why: Option<String>,
}

/// How a compare job ended. What it compared counts, however it ended.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CompareReport {
    pub compared: Vec<ComparedCopy>,
    /// What wasn't compared, under its demo, with one line for each copy: in use,
    /// only in the cloud, its folder gone. A demo that has a copy with every byte
    /// the same is in it only when all were to be read again.
    pub failed: Vec<FailedDemo>,
    /// The demos with no copy known to be the same that are only in the cloud:
    /// backing one up downloads it first.
    pub in_cloud: Vec<String>,
    /// The demos that aren't what they were when they were last read, with no
    /// copy that is the same.
    pub went_bad: Vec<String>,
    /// The demos that went bad before this job, and hold what they did before that
    /// again.
    pub repaired: Vec<String>,
    /// The copies that aren't what they were when they were last read, or can't
    /// be read: another demo is no more backed up by one than before that read.
    pub changed: Vec<String>,
    pub cancelled: bool,
    /// Why the job stopped before its last demo: no backup folder is there now.
    pub stopped: Option<String>,
    /// The files read only from what Windows held of them.
    pub from_memory: usize,
    /// A check of the same folders after the job, which goes by all that it
    /// found: the word on every demo's copies. `None` when the job didn't come to
    /// its end, its finds couldn't be saved, or the check failed.
    pub checked: Option<Scan>,
    /// What was found couldn't be written anywhere, so a Studio that is closed
    /// now knows nothing of this.
    pub not_saved: bool,
}

/// Where a compare job is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CompareProgress {
    /// The demo's file name, its number from 1, and how many there are.
    pub file: String,
    pub demo: usize,
    pub demos: usize,
    /// Of the demos' sizes, each shared out evenly over the files read for it:
    /// the demo and its copy, or with `again` each of its copies.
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
    /// A bad file couldn't be kept in mind ([`audit_keys::note_reading`]).
    CantNote(PathBuf, std::io::Error),
}

impl std::fmt::Display for CompareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::Read(e) => return e.fmt(f),
            Self::InCloud(path) => messages::only_in_the_cloud(path),
            Self::NotFromScan(path) => messages::not_from_scan(path),
            Self::FolderGone(folder) => messages::folder_gone(folder),
            Self::CantNote(file, e) => messages::cant_note(file.display(), e),
        };
        f.write_str(&text)
    }
}

impl std::error::Error for CompareError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read(e) => std::error::Error::source(e),
            Self::CantNote(_, e) => Some(e),
            _ => None,
        }
    }
}

impl From<ReadError> for CompareError {
    fn from(e: ReadError) -> Self {
        Self::Read(e)
    }
}

/// Compares each of `request`'s demos with its copies until one is the same, or
/// with `again` with all of them (see the module docs). A file that can't be
/// read is reported and the rest go on, unless no backup folder is there any
/// more; `cancel` ends the job at the next chunk. What was read goes in
/// `cache_file`, and a check of the folders by that ends the job
/// ([`CompareReport::checked`]), its progress sent to `checking`. Every chunk goes
/// to `progress`; throttle it at the caller. Logs the start, the end, the copies
/// that aren't the same and the failures.
pub fn compare_demos(
    request: &CompareRequest,
    cache_file: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&CompareProgress),
    checking: Option<Sender<AuditProgress>>,
) -> Result<CompareReport, BackupError> {
    let started = Instant::now();
    let mut drives = Drives::new();
    let mut ask = |pair: &Pair<'_>| drives.ask(pair);
    let mut own = OwnFolders::new(&mut ask);
    let (roots, backups) = check_folders(&request.folders, &request.backups, &mut own)
        .inspect_err(|e| log_markdown(&messages::compare_not_started(e)))?;
    log_markdown(&match request.again {
        true => messages::read_again_started(files_of(&request.demos)),
        false => messages::compare_started(request.demos.len()),
    });
    let mut cache = audit_keys::load(cache_file);
    let mut cloud = CloudCheck::new();
    let mut tools = CompareTools {
        in_cloud: &mut |path| cloud.is_online_only(path),
        own,
        read: &mut ReadWhole::from_drive,
        cache: &mut cache,
        cache_file,
        cancel,
        progress,
        again: request.again,
    };
    let mut report = compare_demos_with(&request.demos, (&roots, &backups), &mut tools);
    for line in messages::compare_ended(&report, started.elapsed().as_secs_f64()) {
        log_markdown(&line);
    }
    if !report.cancelled && report.stopped.is_none() && !report.not_saved {
        let folders = ScanRequest {
            folders: request.folders.clone(),
            backups: request.backups.clone(),
        };
        // A failure is logged there, and the job's own finds stand without it.
        let checked = scan(&folders, cache_file, cancel, checking).ok();
        report.checked = checked.filter(|scan| !scan.cancelled);
    }
    Ok(report)
}

/// The backups of `demos`, each once: alike demos share theirs.
fn files_of(demos: &[DemoAndCopies]) -> usize {
    let copies: HashSet<_> = demos.iter().flat_map(|d| &d.copies).collect();
    copies.len()
}

/// [`ReadWhole::from_drive`], or a test's own.
pub(super) type ReadFile<'a> =
    dyn FnMut(&Path, &AtomicBool, &mut dyn FnMut(u64)) -> Result<ReadWhole, ReadError> + 'a;

/// What a compare job works with.
pub(super) struct CompareTools<'a> {
    /// Whether opening a file would download it.
    pub(super) in_cloud: &'a mut dyn FnMut(&Path) -> bool,
    /// Whether a copy is the demo itself.
    pub(super) own: OwnFolders<'a>,
    pub(super) read: &'a mut ReadFile<'a>,
    pub(super) cache: &'a mut KeyCache,
    pub(super) cache_file: &'a Path,
    pub(super) cancel: &'a AtomicBool,
    pub(super) progress: &'a mut dyn FnMut(&CompareProgress),
    /// [`CompareRequest::again`].
    pub(super) again: bool,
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
        read_now: HashMap::new(),
        reading: Vec::new(),
        outdated_before: HashMap::new(),
        named: Vec::new(),
        doubted: HashSet::new(),
    };
    for (i, (demo, size)) in demos.iter().zip(sizes).enumerate() {
        job.at.demo = i + 1;
        job.at.file = file_name_of(Path::new(&demo.demo));
        job.at.done_bytes = job.finished_bytes;
        (job.tools.progress)(&job.at);
        let compared = job.report.compared.len();
        let troubles = |report: &CompareReport| {
            report.went_bad.len() + report.failed.len() + report.changed.len()
        };
        let troubles_before = troubles(&job.report);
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
            Err(Ended::CantNote(why)) => {
                job.report.stopped = Some(why);
                break;
            }
        }
        job.finished_bytes += size;
        // Unknown to a Studio that starts again, a bad file counts as good.
        let mut new = job.report.compared[compared..].iter();
        let is_bad = new.any(|c| c.found != Found::Same) || troubles(&job.report) > troubles_before;
        if is_bad || (i + 1) % DEMOS_PER_SAVE == 0 {
            job.save_cache();
        }
    }
    if !job.report.cancelled && job.report.stopped.is_none() {
        job.at.done_bytes = job.at.total_bytes;
        (job.tools.progress)(&job.at);
    }
    job.drop_outdated();
    job.save_cache();
    if job.tools.again {
        audit_keys::end_reading(job.tools.cache_file);
    }
    job.report
}

/// Why a job ends before its last demo.
enum Ended {
    Cancelled,
    /// A drive pulled out would fail every demo after this one.
    NoBackupFolder,
    /// A bad file found from here on could count as good again.
    CantNote(String),
}

/// What was learned of a copy that isn't the same, with what to say of it.
type NotTheSame = (Found, String);

/// Why nothing was learned of a copy, and whether that is for its demo.
struct NotCompared {
    why: CompareError,
    for_the_demo: bool,
}

impl NotCompared {
    fn for_the_demo(why: CompareError) -> Self {
        Self {
            why,
            for_the_demo: true,
        }
    }
}

impl From<CompareError> for NotCompared {
    fn from(why: CompareError) -> Self {
        Self {
            why,
            for_the_demo: false,
        }
    }
}

/// A file that a compare job read itself.
struct ReadNow {
    whole: ReadWhole,
    /// The hash it had before ([`KeyEntry::held_before`]).
    held_before: Option<u64>,
    /// The hash an earlier read found that wasn't that any more.
    bad_before: Option<u64>,
}

/// One compare job under way.
struct CompareJob<'a, 't> {
    /// The folders with demos and the backup folders.
    folders: (&'a [Root], &'a [Root]),
    tools: &'a mut CompareTools<'t>,
    report: CompareReport,
    at: CompareProgress,
    /// The sizes of the demos before this one.
    finished_bytes: u64,
    read_now: HashMap<PathBuf, ReadNow>,
    /// The files of the demo at hand that were or are read again.
    reading: Vec<PathBuf>,
    /// For each of [`CompareReport::changed`], how many results there were before
    /// the demo whose compare found that.
    outdated_before: HashMap<String, usize>,
    /// What [`Self::name_good_file`] said: the demo, the file as it is listed and
    /// as the cache names it, and the hash it held.
    named: Vec<(String, String, PathBuf, u64)>,
    /// The files whose earlier reads count no more ([`Self::doubt`]).
    doubted: HashSet<PathBuf>,
}

/// Which part of a demo's share of the bar reading a file fills.
#[derive(Clone, Copy)]
struct Part {
    /// How much is before it.
    before: u64,
    /// Its own part of the demo's size, as a divisor.
    parts: u64,
    size: u64,
}

impl Part {
    /// How much of the demo's share is done after `bytes` of the file.
    fn done(self, bytes: u64) -> u64 {
        (self.before + bytes / self.parts).min(self.size)
    }
}

impl CompareJob<'_, '_> {
    fn save_cache(&mut self) {
        self.report.not_saved = !audit_keys::save(self.tools.cache, self.tools.cache_file);
    }

    /// Compares `demo` with its copies, and says so of a demo that went bad, also
    /// when the job ended before a copy was read.
    fn compare_one(&mut self, demo: &DemoAndCopies, size: u64) -> Result<(), Ended> {
        let (compared, failed) = (self.report.compared.len(), self.report.failed.len());
        self.reading.clear();
        let was_bad = self.is_known_bad(Path::new(&demo.demo));
        let ended = self.compare_copies(demo, size);
        self.name_good_file(demo, compared);
        let results = &self.report.compared[compared..];
        let path = Path::new(&demo.demo);
        let copies = |found: Found| -> Vec<PathBuf> {
            let found = results.iter().filter(|c| c.found == found);
            found.map(|c| PathBuf::from(&c.copy)).collect()
        };
        let same = copies(Found::Same);
        let has_good_copy = !copies(Found::DemoWentBad).is_empty();
        let unreadable = copies(Found::Unreadable);
        // One that is the same can have gone bad with it, or be made since.
        let are_all_read = ended.is_ok() && self.report.failed.len() == failed;
        // As bad as it was, it is no repair, whatever was put over its copy:
        // only Compare in Full, asked for once it is repaired, takes it for one.
        let read = self.read_now.get(path);
        let is_as_bad = read.is_some_and(|r| r.bad_before == Some(r.whole.hashes.full));
        let is_repaired = !same.is_empty() && are_all_read && !(self.tools.again && is_as_bad);
        if has_good_copy || (self.has_changed(path) && !is_repaired) {
            self.report.went_bad.push(demo.demo.clone());
        } else if !same.is_empty() {
            same.iter().for_each(|copy| self.found_good(copy));
            self.found_good(path);
        }
        if was_bad && is_known_good(path, self.tools.cache) {
            self.report.repaired.push(demo.demo.clone());
        }
        for copy in &demo.copies {
            let path = Path::new(copy);
            let is_unreadable = unreadable.iter().any(|u| u == path);
            let is_known = self.report.changed.contains(copy);
            if is_unreadable || (self.has_changed(path) && !is_known) {
                self.outdated_before.insert(copy.clone(), compared);
                if !is_known {
                    self.report.changed.push(copy.clone());
                }
            }
        }
        ended
    }

    /// Names a file that still holds what `demo`, which isn't that any more, did
    /// when it was last read, where none of its results from `first` on has: the
    /// job ended before one was read, or each copy went bad as the demo did.
    fn name_good_file(&mut self, demo: &DemoAndCopies, first: usize) {
        let path = Path::new(&demo.demo);
        let mut results = self.report.compared[first..].iter();
        if !self.has_changed(path) || results.any(|c| c.found == Found::DemoWentBad) {
            return;
        }
        let (Some(hash), Some(stamp)) = (self.before(path), stamp_unopened(path)) else {
            return;
        };
        // Not the demo or a file this job found changed, by another path.
        let is_other = |file: &Path| {
            let mut read = self.read_now.iter();
            !read.any(|(path, read)| {
                let has_changed = read.held_before == Some(hash) && read.whole.hashes.full != hash;
                has_changed && is_same_file(path, file)
            })
        };
        let good = self.tools.cache.file_holding(hash, stamp.size, is_other);
        let Some(good) = good else {
            return;
        };
        let is_it = |copy: &&String| canonical_unopened(Path::new(copy)) == good;
        let copy = match demo.copies.iter().find(is_it) {
            Some(copy) => copy.clone(),
            None => shown_path(&good),
        };
        let read_whole_at = self.read_whole_at(&good);
        self.named
            .push((demo.demo.clone(), copy.clone(), good.clone(), hash));
        self.report.compared.push(ComparedCopy {
            demo: demo.demo.clone(),
            found: Found::DemoWentBad,
            read_whole_at,
            why: Some(messages::demo_went_bad(
                &copy,
                read_whole_at,
                root_of(Path::new(&copy), self.folders.1).is_some(),
            )),
            copy,
        });
    }

    /// Takes out what demos were told of a copy by what it held at an earlier
    /// read, before this job found that it changed.
    fn drop_outdated(&mut self) {
        let mut place = 0;
        self.report.compared.retain(|c| {
            place += 1;
            let before = self.outdated_before.get(&c.copy).copied().unwrap_or(0);
            c.found != Found::Same || place > before
        });
        // Only now: the places above are of the whole list.
        for (demo, copy, good, hash) in std::mem::take(&mut self.named) {
            if entry_of(&good, self.tools.cache).and_then(|e| e.full) != Some(hash) {
                let is_it = |c: &ComparedCopy| {
                    c.found == Found::DemoWentBad && c.demo == demo && c.copy == copy
                };
                self.report.compared.retain(|c| !is_it(c));
            }
        }
    }

    /// What `path` holds now is what a later read has to find.
    fn found_good(&mut self, path: &Path) {
        if let Some(stamp) = stamp_unopened(path) {
            let path = canonical_unopened(path);
            self.tools.cache.found_good(&path, stamp);
        }
    }

    /// Whether `demo` went bad by what an earlier job found: a copy that is the
    /// same can have gone bad with it.
    fn is_known_bad(&self, demo: &Path) -> bool {
        entry_of(demo, self.tools.cache).is_some_and(|entry| entry.went_bad)
    }

    fn compare_copies(&mut self, demo: &DemoAndCopies, size: u64) -> Result<(), Ended> {
        let mut all = self.tools.again || self.is_known_bad(Path::new(&demo.demo));
        let mut failures = Vec::new();
        let mut is_backed_up = false;
        // A second copy is read only where the first one isn't the same.
        let reads = if all { demo.copies.len() } else { 1 };
        let parts = reads as u64 + 1;
        for (i, copy) in demo.copies.iter().enumerate() {
            check_cancel(self.tools.cancel).map_err(|_| Ended::Cancelled)?;
            let of_copy = Part {
                before: size / parts * (i.min(reads - 1) as u64 + 1),
                parts,
                size,
            };
            let (found, why) = match self.compare_copy(Path::new(&demo.demo), copy, of_copy) {
                Ok(Ok(())) => (Found::Same, None),
                Ok(Err((found, why))) => (found, Some(why)),
                Err(NotCompared {
                    why: CompareError::Read(ReadError::Cancelled),
                    ..
                }) => return Err(Ended::Cancelled),
                Err(NotCompared {
                    why: why @ CompareError::CantNote(..),
                    ..
                }) => return Err(Ended::CantNote(why.to_string())),
                Err(NotCompared {
                    why: CompareError::FolderGone(_),
                    ..
                }) if !self.folders.1.iter().any(|b| b.given.is_dir()) => {
                    return Err(Ended::NoBackupFolder);
                }
                Err(NotCompared { why, for_the_demo }) => {
                    failures.push(match &why {
                        CompareError::Read(ReadError::Failed { .. }) => messages::keep_backups(why),
                        _ => why.to_string(),
                    });
                    // Its other copies would fail the same way.
                    if for_the_demo {
                        break;
                    }
                    continue;
                }
            };
            self.report.compared.push(ComparedCopy {
                demo: demo.demo.clone(),
                copy: copy.clone(),
                found,
                read_whole_at: match found {
                    Found::Same => self.same_until(Path::new(&demo.demo), Path::new(copy)),
                    _ => self.read_whole_at(Path::new(copy)),
                },
                why,
            });
            is_backed_up |= found == Found::Same;
            all |= self.has_changed(Path::new(&demo.demo));
            if is_backed_up && !all {
                return Ok(());
            }
        }
        let failed = failures.into_iter().map(|why| FailedDemo {
            path: demo.demo.clone(),
            why,
        });
        self.report.failed.extend(failed);
        if !is_backed_up && (self.tools.in_cloud)(Path::new(&demo.demo)) {
            self.report.in_cloud.push(demo.demo.clone());
        }
        Ok(())
    }

    /// The hash of `path` before this job read it, if it did.
    fn before(&self, path: &Path) -> Option<u64> {
        match self.read_now.get(path) {
            Some(read) => read.held_before,
            None => entry_of(path, self.tools.cache)?.held_before(),
        }
    }

    /// Whether this job read other contents in `path` than an earlier one.
    fn has_changed(&self, path: &Path) -> bool {
        self.read_now.get(path).is_some_and(|read| {
            let now = read.whole.hashes.full;
            read.held_before.is_some_and(|before| before != now)
        })
    }

    /// [`hl_demo_auditor::FolderCopy::read_whole_at`] of `copy`.
    fn same_until(&self, demo: &Path, copy: &Path) -> Option<u64> {
        let both = self.read_whole_at(demo).zip(self.read_whole_at(copy));
        both.map(|(demo, copy)| demo.min(copy))
    }

    fn read_whole_at(&self, copy: &Path) -> Option<u64> {
        let entry = entry_of(copy, self.tools.cache)?;
        entry.full.and(entry.full_at)
    }

    /// Compares every byte of `copy` with `demo`'s.
    fn compare_copy(
        &mut self,
        demo: &Path,
        copy: &str,
        of_copy: Part,
    ) -> Result<Result<(), NotTheSame>, NotCompared> {
        let copy = Path::new(copy);
        let (roots, backups) = self.folders;
        let demo_root = listed_folder_of(demo, roots).map_err(NotCompared::for_the_demo)?;
        let backup = listed_folder_of(copy, backups)?;
        // Before minutes go into the demo for a copy that is gone.
        if let Err(e) = std::fs::symlink_metadata(copy) {
            return Ok(Err(unreadable(copy, e)));
        }
        self.check_not_in_cloud(demo)
            .map_err(NotCompared::for_the_demo)?;
        self.check_not_in_cloud(copy)?;
        if let Some(is_demo) = self.ask_if_the_demo((demo, demo_root), (copy, backup)) {
            return Ok(Err(is_demo));
        }
        let of_demo = Part {
            before: 0,
            ..of_copy
        };
        self.note_reading(demo)?;
        let original = match self.known(demo) {
            Some(known) => Ok(known),
            None => self.read(demo, of_demo),
        };
        let original = original.map_err(|e| NotCompared::for_the_demo(gone_or(e, demo_root)))?;
        self.note_reading(copy)?;
        // A demo that isn't what it was may have been replaced, and its copy with
        // it, under the same size and date.
        if self.is_known_bad(demo) {
            self.doubt(copy);
        }
        let there = match self.known(copy) {
            Some(known) => Ok(known),
            None => self.read(copy, of_copy),
        };
        let there = match there {
            Err(ReadError::Failed { source, .. }) if backup.is_dir() => {
                // An earlier read of it is no proof any more.
                let stamp = stamp_unopened(copy);
                let name = canonical_unopened(copy);
                self.tools.cache.forget_contents(&name, stamp);
                return Ok(Err(unreadable(copy, source)));
            }
            read => read.map_err(|e| gone_or(e, backup))?,
        };
        // Reading the other one can take minutes.
        if stamp_unopened(demo) != Some(original.stamp) {
            let changed = ReadError::Changed(demo.to_path_buf());
            return Err(gone_or(changed, demo_root).into());
        }
        if original.hashes == there.hashes {
            return Ok(Ok(()));
        }
        // By an earlier read of one of them, which can have been of another file
        // with its path, size and date: a backup folder that was swapped.
        if self.doubt(demo) | self.doubt(copy) {
            return self.compare_copy(demo, &text(copy), of_copy);
        }
        Ok(Err(why_different(
            (copy, self.read_whole_at(copy)),
            (original.hashes, there.hashes),
            (self.before(demo), self.before(copy)),
        )))
    }

    /// Has `path` read anew though an earlier read of it is known, unless that
    /// would download it or this job read it. Whether it will.
    fn doubt(&mut self, path: &Path) -> bool {
        let is_settled = self.read_now.contains_key(path) || (self.tools.in_cloud)(path);
        !is_settled && self.doubted.insert(path.to_path_buf())
    }

    /// What this job goes by without reading `path`: an earlier read of all of
    /// it, or with `again` only one of its own.
    fn known(&self, path: &Path) -> Option<ReadWhole> {
        if let Some(read) = self.read_now.get(path) {
            let is_as_it_was = stamp_unopened(path) == Some(read.whole.stamp);
            return is_as_it_was.then_some(read.whole);
        }
        (!self.tools.again && !self.doubted.contains(path))
            .then(|| ReadWhole::remembered(path, self.tools.cache))
            .flatten()
    }

    /// Notes on the disk that `path` is read again, if it is.
    fn note_reading(&mut self, path: &Path) -> Result<(), CompareError> {
        if !self.tools.again || self.known(path).is_some() {
            return Ok(());
        }
        self.reading.push(path.to_path_buf());
        let cache_file = self.tools.cache_file;
        audit_keys::note_reading(cache_file, &self.reading)
            .map_err(|e| CompareError::CantNote(audit_keys::unsaved_file(cache_file), e))
    }

    /// Refuses a file whose data is only in the cloud, unless its contents are
    /// known.
    fn check_not_in_cloud(&mut self, path: &Path) -> Result<(), CompareError> {
        let is_known = self.known(path).is_some();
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

    /// `path`'s contents, read now and remembered. It is `part` of its demo's
    /// share of the bar.
    fn read(&mut self, path: &Path, part: Part) -> Result<ReadWhole, ReadError> {
        let CompareTools {
            read: read_file,
            cache,
            cancel,
            progress,
            ..
        } = &mut *self.tools;
        let before = entry_of(path, cache);
        let held_before = before.as_ref().and_then(|entry| entry.held_before());
        let bad_before = before
            .filter(|entry| entry.went_bad)
            .and_then(|entry| entry.full);
        let finished = self.finished_bytes;
        let at = &mut self.at;
        let mut on_bytes = |bytes: u64| {
            // A second copy starts where the first one did.
            at.done_bytes = at.done_bytes.max(finished + part.done(bytes));
            progress(at);
        };
        let read = read_file(path, cancel, &mut on_bytes)?;
        self.report.from_memory += usize::from(read.from_memory);
        read.remember(path, cache);
        let now = ReadNow {
            whole: read,
            held_before,
            bad_before,
        };
        self.read_now.insert(path.to_path_buf(), now);
        Ok(read)
    }
}

/// Whether all of the file at `path` was read, and it isn't known to be bad: not
/// so of one that nothing can be told of, as on a drive that is gone.
pub(super) fn is_known_good(path: &Path, cache: &KeyCache) -> bool {
    entry_of(path, cache).is_some_and(|entry| entry.full.is_some() && !entry.went_bad)
}

/// What is remembered of the file at `path`, if it is as it was then.
fn entry_of(path: &Path, cache: &KeyCache) -> Option<KeyEntry> {
    cache.sure_entry(&canonical_unopened(path), stamp_unopened(path)?)
}

/// What to say of `copy`, last read at `read_whole_at`, whose contents aren't its demo's (`now`: the demo's
/// and its own). `before` is the hash of each at an earlier read: where one of
/// the two holds what the other did then, that other one changed.
fn why_different(
    (copy, read_whole_at): (&Path, Option<u64>),
    now: (ContentHashes, ContentHashes),
    before: (Option<u64>, Option<u64>),
) -> NotTheSame {
    let copy = copy.display();
    let (demo_changed, copy_changed) = (before.0 == Some(now.1.full), before.1 == Some(now.0.full));
    if copy_changed && !demo_changed {
        return (Found::Different, messages::copy_went_bad(copy));
    }
    if demo_changed && !copy_changed {
        return (
            Found::DemoWentBad,
            messages::demo_went_bad(copy, read_whole_at, true),
        );
    }
    // What the scan matched them by.
    let ends = |h: ContentHashes| (h.size, h.head, h.tail);
    let why = match ends(now.0) == ends(now.1) {
        true => messages::differs_in_the_middle(copy),
        false => messages::differs_since_the_check(copy),
    };
    (Found::Different, why)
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
