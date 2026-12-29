//! Comparing demos with their backups in full (#1331). A scan matches a copy that
//! Studio didn't make by its size, start and end, and damage between those
//! wouldn't show. Here all of both files is compared: the copy is read from start
//! to end, and the demo too unless Studio's analysis of it had all of it in
//! memory. A demo is backed up for sure once one of its copies has every byte the same.
//!
//! What was read is remembered (`KeyCache`), so the next scan knows it, and an
//! unchanged file isn't read again. But a drive can spoil a file and leave its
//! size and date, so a job can also be asked to read every backup `again`: then
//! nothing remembered counts, no copy is passed over once another one is the
//! same, and what an earlier read found says which of the two files changed.
//!
//! No demo is written to, on either side. A file whose data is only in the
//! cloud isn't read, since that would download it. Google Drive tells the
//! checksum it keeps of all of such a file, and the other one's own is compared
//! with that instead.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use hl_demo_auditor::{
    ContentHashes, KeyCache, KeyEntry, Md5, Stamp, canonical_unopened, stamp_unopened,
};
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
    /// The demo isn't what it was when it was last read. The copy still is, or
    /// only its checksum is known, and that is another one.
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
    /// When all of the copy was read, in seconds since 1970, if that is known.
    pub read_whole_at: Option<u64>,
    /// It is the same by the checksum its cloud drive, or the demo's, keeps.
    pub by_checksum: bool,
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
    /// The copies that aren't what they were when they were last read, or can't
    /// be read: another demo is no more backed up by one than before that read.
    pub changed: Vec<String>,
    pub cancelled: bool,
    /// Why the job stopped before its last demo: no backup folder is there now.
    pub stopped: Option<String>,
    /// The files read only from what Windows held of them.
    pub from_memory: usize,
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
/// `cache_file`. Every chunk goes to `progress`; throttle it at the caller. Logs
/// the start, the end, the copies that aren't the same and the failures.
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
    log_markdown(&match request.again {
        true => messages::read_again_started(files_of(&request.demos)),
        false => messages::compare_started(request.demos.len()),
    });
    let mut cache = audit_keys::load(cache_file);
    let cloud = RefCell::new(CloudCheck::new());
    let mut tools = CompareTools {
        in_cloud: &mut |path| cloud.borrow_mut().is_online_only(path),
        checksum: &mut |path| cloud.borrow_mut().checksum(path),
        own,
        read: &mut ReadWhole::from_drive,
        cache: &mut cache,
        cache_file,
        cancel,
        progress,
        again: request.again,
    };
    let report = compare_demos_with(&request.demos, (&roots, &backups), &mut tools);
    for line in messages::compare_ended(&report, started.elapsed().as_secs_f64()) {
        log_markdown(&line);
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
    /// The checksum a cloud drive keeps of such a file.
    pub(super) checksum: &'a mut dyn FnMut(&Path) -> Option<Md5>,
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
        disproved: HashSet::new(),
        told_same: HashMap::new(),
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

/// How two files were found to be the same.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SameBy {
    Reading,
    /// By the checksum a cloud drive keeps of one of them.
    Checksum,
}

/// A file's MD5, and what tells whether it still holds.
#[derive(Clone, Copy)]
struct FileMd5 {
    /// From before the MD5 was found.
    stamp: Stamp,
    md5: Md5,
    /// Its other hash, unless its cloud drive told the MD5.
    full: Option<u64>,
}

impl FileMd5 {
    fn is_told(&self) -> bool {
        self.full.is_none()
    }
}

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
    /// The MD5 of that, if it is known.
    md5_before: Option<Md5>,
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
    /// The files that a cloud drive told another checksum of than the one of what
    /// was remembered of them.
    disproved: HashSet<PathBuf>,
    /// Those told the same checksum as the other file of a pair, with that one's
    /// other hash.
    told_same: HashMap<PathBuf, (Stamp, Option<u64>)>,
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
        let ended = self.compare_copies(demo, size);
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
        let is_repaired = !same.is_empty() && are_all_read;
        if has_good_copy || (self.has_changed(path) && !is_repaired) {
            self.report.went_bad.push(demo.demo.clone());
        } else if !same.is_empty() {
            same.iter().for_each(|copy| self.found_good(copy));
            self.found_good(path);
        }
        self.drop_older_reads([path].into_iter().chain(demo.copies.iter().map(Path::new)));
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

    /// Takes out what demos were told of a copy by what it held at an earlier
    /// read, before this job found that it changed.
    fn drop_outdated(&mut self) {
        let mut place = 0;
        self.report.compared.retain(|c| {
            place += 1;
            let before = self.outdated_before.get(&c.copy).copied().unwrap_or(0);
            c.found != Found::Same || place > before
        });
    }

    /// Drops what was read of `files` before a cloud drive told, by its checksum,
    /// that they hold something else, whatever was found of their demo.
    fn drop_older_reads<'p>(&mut self, files: impl Iterator<Item = &'p Path>) {
        for path in files {
            let Some(&(stamp, full)) = self.told_same.get(path) else {
                continue;
            };
            let entry = entry_of(path, self.tools.cache);
            let read = entry.and_then(|entry| entry.full_of_demo());
            if read.is_some() && read != full {
                let name = canonical_unopened(path);
                self.tools.cache.forget_contents(&name, Some(stamp));
            }
        }
    }

    /// What `path` holds now is what a later read has to find.
    fn found_good(&mut self, path: &Path) {
        let name = canonical_unopened(path);
        let cache = &mut *self.tools.cache;
        if let Some(&(stamp, full)) = self.told_same.get(path) {
            cache.told_good(&name, stamp, full);
        } else if let Some(stamp) = stamp_unopened(path) {
            cache.found_good(&name, stamp);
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
        check_cancel(self.tools.cancel).map_err(|_| Ended::Cancelled)?;
        // Those in the cloud first: a checksum settles one by reading the demo
        // alone, and what that read found serves the others.
        let is_in_cloud = |copy: &&String| (self.tools.in_cloud)(Path::new(copy));
        let (there, here): (Vec<_>, Vec<_>) = demo.copies.iter().partition(is_in_cloud);
        for (i, copy) in there.into_iter().chain(here).enumerate() {
            check_cancel(self.tools.cancel).map_err(|_| Ended::Cancelled)?;
            let of_copy = Part {
                before: size / parts * (i.min(reads - 1) as u64 + 1),
                parts,
                size,
            };
            let compared = self.compare_copy(Path::new(&demo.demo), copy, of_copy);
            let by_checksum = matches!(compared, Ok(Ok(SameBy::Checksum)));
            let (found, why) = match compared {
                Ok(Ok(_)) => (Found::Same, None),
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
                    let line = match &why {
                        CompareError::Read(ReadError::Failed { .. }) => messages::keep_backups(why),
                        _ => why.to_string(),
                    };
                    // What keeps the demo from its copies is the same for each.
                    if !failures.contains(&line) {
                        failures.push(line);
                    }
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
                read_whole_at: self.read_whole_at(Path::new(copy)),
                by_checksum,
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

    /// The MD5 of `path` before this job read it, if it did and that is known.
    fn md5_before(&self, path: &Path) -> Option<Md5> {
        match self.read_now.get(path) {
            Some(read) => read.md5_before,
            None => entry_of(path, self.tools.cache)?.md5_held_before(),
        }
    }

    /// Whether this job found other contents in `path` than an earlier one.
    fn has_changed(&self, path: &Path) -> bool {
        let is_other = self.read_now.get(path).is_some_and(|read| {
            let now = read.whole.hashes.full;
            read.held_before.is_some_and(|before| before != now)
        });
        is_other || self.disproved.contains(path)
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
    ) -> Result<Result<SameBy, NotTheSame>, NotCompared> {
        let copy = Path::new(copy);
        let (roots, backups) = self.folders;
        let demo_root = listed_folder_of(demo, roots).map_err(NotCompared::for_the_demo)?;
        let backup = listed_folder_of(copy, backups)?;
        // Before minutes go into the demo for a copy that is gone.
        if let Err(e) = std::fs::symlink_metadata(copy) {
            return Ok(Err(unreadable(copy, e)));
        }
        let in_cloud = [demo, copy].map(|file| (self.tools.in_cloud)(file));
        // Before minutes go into a demo or copy that was replaced since the scan.
        // One that is gone says so when it is read.
        let sizes = stamp_unopened(demo).zip(stamp_unopened(copy));
        let is_replaced = sizes.is_some_and(|(demo, copy)| demo.size != copy.size);
        if in_cloud != [false, false] && is_replaced {
            let why = messages::differs_since_the_check(copy.display());
            return Ok(Err((Found::Different, why)));
        }
        let told_of_demo = self
            .told_in_cloud(demo, in_cloud[0])
            .map_err(NotCompared::for_the_demo)?;
        let told = (told_of_demo, self.told_in_cloud(copy, in_cloud[1])?);
        if let Some(is_demo) = self.ask_if_the_demo((demo, demo_root), (copy, backup)) {
            return Ok(Err(is_demo));
        }
        match told {
            (None, None) => self.compare_by_reading((demo, demo_root), (copy, backup), of_copy),
            // Neither can be read, and two accounts of Google Drive's can show
            // one file, which has one checksum.
            (Some(_), Some(_)) => Err(CompareError::InCloud(text(demo)).into()),
            told => self.compare_by_checksum((demo, demo_root), (copy, backup), told, of_copy),
        }
    }

    /// Compares two files of which the cloud drive `told` the checksum of one,
    /// each with the listed folder it is in. The other one is here.
    fn compare_by_checksum(
        &mut self,
        (demo, demo_root): (&Path, &Path),
        (copy, backup): (&Path, &Path),
        told: (Option<FileMd5>, Option<FileMd5>),
        of_copy: Part,
    ) -> Result<Result<SameBy, NotTheSame>, NotCompared> {
        // Reading this one is all there is to do, but for the other copies that
        // are read again.
        let part = |of_file: Part| match self.tools.again {
            true => of_file,
            false => Part {
                before: 0,
                parts: 1,
                ..of_file
            },
        };
        let (of_demo, of_copy) = (
            part(Part {
                before: 0,
                ..of_copy
            }),
            part(of_copy),
        );
        self.note_reading(demo)?;
        self.note_reading(copy)?;
        let (original, there) = match told {
            (Some(original), _) => {
                let known = self.known_copy(demo, copy);
                match self.md5_of(copy, known, of_copy) {
                    Err(CompareError::Read(e)) => return self.failed_copy(copy, backup, e),
                    there => (original, there?),
                }
            }
            (None, there) => {
                let known = self.known_demo(demo);
                let original = self.md5_of(demo, known, of_demo).map_err(|e| match e {
                    CompareError::Read(e) => NotCompared::for_the_demo(gone_or(e, demo_root)),
                    // A copy that is here can still be compared by reading.
                    e => e.into(),
                })?;
                let Some(there) = there else {
                    return Err(CompareError::InCloud(text(copy)).into());
                };
                (original, there)
            }
        };
        self.check_unchanged((demo, demo_root), &original)?;
        self.check_unchanged((copy, backup), &there)?;
        if original.md5 == there.md5 {
            let (told, stamp) = match there.is_told() {
                true => (copy, there.stamp),
                false => (demo, original.stamp),
            };
            let full = original.full.or(there.full);
            // Whether it is good is for all its copies to say (`compare_one`).
            if self.before(told).is_some_and(|before| Some(before) != full) {
                let name = canonical_unopened(told);
                self.tools.cache.found_another(&name, stamp);
                self.disproved.insert(told.to_path_buf());
            }
            self.told_same.insert(told.to_path_buf(), (stamp, full));
            return Ok(Ok(SameBy::Checksum));
        }
        Ok(Err(self.why_other_checksum((demo, original), (copy, there))))
    }

    /// Which of the two changed where their checksums differ, one of them told by
    /// a drive. What was remembered of that one, where it isn't known to hold
    /// that still, is no proof any more, or the next scan would go by it.
    fn why_other_checksum(
        &mut self,
        (demo, original): (&Path, FileMd5),
        (copy, there): (&Path, FileMd5),
    ) -> NotTheSame {
        let (read, now, told, told_now) = match there.is_told() {
            true => (demo, original, copy, there),
            false => (copy, there, demo, original),
        };
        let entry = entry_of(told, self.tools.cache);
        // It held what the other one does, and has another checksum.
        let is_another = entry
            .as_ref()
            .is_some_and(|e| [e.full_of_demo(), e.held_before()].contains(&now.full));
        let read_was_told = self.md5_before(read) == Some(told_now.md5);
        // By its own MD5, or as the other one was when it had that MD5.
        let is_as_told = entry.is_some_and(|e| {
            let is_as_read_was = [None, self.before(read)].contains(&e.full_of_demo());
            e.md5 == Some(told_now.md5) || (read_was_told && is_as_read_was)
        });
        let canonical = canonical_unopened(told);
        if is_another {
            self.tools.cache.found_another(&canonical, told_now.stamp);
            self.disproved.insert(told.to_path_buf());
        } else if !is_as_told {
            let stamp = Some(told_now.stamp);
            self.tools.cache.forget_contents(&canonical, stamp);
        }
        let (demo_changed, copy_changed) = match there.is_told() {
            true => (read_was_told, is_another),
            false => (is_another, read_was_told),
        };
        let copy = copy.display();
        match (demo_changed, copy_changed) {
            (false, true) => (Found::Different, messages::copy_went_bad(copy)),
            (true, false) => (Found::DemoWentBad, messages::demo_went_bad(copy)),
            (false, false) if self.has_changed(read) => match there.is_told() {
                true => (Found::DemoWentBad, messages::demo_changed(copy)),
                false => (Found::Different, messages::copy_changed(copy)),
            },
            _ => (Found::Different, messages::other_checksum(copy)),
        }
    }

    /// What a read of `copy` that ended with `e` says of it.
    fn failed_copy(
        &mut self,
        copy: &Path,
        backup: &Path,
        e: ReadError,
    ) -> Result<Result<SameBy, NotTheSame>, NotCompared> {
        match e {
            ReadError::Failed { source, .. } if backup.is_dir() => {
                // An earlier read of it is no proof any more.
                let stamp = stamp_unopened(copy);
                let name = canonical_unopened(copy);
                self.tools.cache.forget_contents(&name, stamp);
                Ok(Err(unreadable(copy, source)))
            }
            e => Err(gone_or(e, backup).into()),
        }
    }

    /// Compares two files by reading both, each with the listed folder it is in.
    fn compare_by_reading(
        &mut self,
        (demo, demo_root): (&Path, &Path),
        (copy, backup): (&Path, &Path),
        of_copy: Part,
    ) -> Result<Result<SameBy, NotTheSame>, NotCompared> {
        let of_demo = Part {
            before: 0,
            ..of_copy
        };
        self.note_reading(demo)?;
        let original = match self.known_demo(demo) {
            Some(known) => Ok(known),
            None => self.read(demo, of_demo, false),
        };
        let original = original.map_err(|e| NotCompared::for_the_demo(gone_or(e, demo_root)))?;
        let there = match self.known_copy(demo, copy) {
            Some(known) => Ok(known),
            // Its data can have gone to the cloud while the demo was read.
            None if (self.tools.in_cloud)(copy) => {
                return Err(CompareError::InCloud(text(copy)).into());
            }
            None => {
                self.note_reading(copy)?;
                self.read(copy, of_copy, false)
            }
        };
        let there = match there {
            Err(e) => return self.failed_copy(copy, backup, e),
            Ok(there) => there,
        };
        // Reading the other one can take minutes.
        if stamp_unopened(demo) != Some(original.stamp) {
            let changed = ReadError::Changed(demo.to_path_buf());
            return Err(gone_or(changed, demo_root).into());
        }
        if original.hashes == there.hashes {
            return Ok(Ok(SameBy::Reading));
        }
        Ok(Err(why_different(
            copy,
            (original.hashes, there.hashes),
            (self.before(demo), self.before(copy)),
        )))
    }

    /// [`Self::known`] of the demo itself: an analysis had all of it in memory.
    /// As in the scan (`find_folder_backups`) that says nothing of one in the
    /// cloud, which can be its copy by another account.
    fn known_demo(&mut self, demo: &Path) -> Option<ReadWhole> {
        let is_read_now = self.read_now.contains_key(demo);
        if self.tools.again || is_read_now || (self.tools.in_cloud)(demo) {
            return self.known(demo);
        }
        ReadWhole::remembered_demo(demo, self.tools.cache)
    }

    /// [`Self::known`] of a copy of `demo`. One that isn't what it was may have
    /// been replaced, and its copy with it, under the same size and date.
    fn known_copy(&mut self, demo: &Path, copy: &Path) -> Option<ReadWhole> {
        let is_doubted = self.is_known_bad(demo)
            && !self.read_now.contains_key(copy)
            && !(self.tools.in_cloud)(copy);
        match is_doubted {
            true => None,
            false => self.known(copy),
        }
    }

    /// What this job goes by without reading `path`: an earlier read of all of
    /// it, or with `again` only one of its own.
    fn known(&self, path: &Path) -> Option<ReadWhole> {
        if let Some(read) = self.read_now.get(path) {
            let is_as_it_was = stamp_unopened(path) == Some(read.whole.stamp);
            return is_as_it_was.then_some(read.whole);
        }
        (!self.tools.again)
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

    /// The checksum its drive tells of a file whose data is only in the cloud, as
    /// `in_cloud` says. `None` for a file that is here, or whose contents are
    /// [`Self::known`]; without either nothing can be said of it.
    fn told_in_cloud(
        &mut self,
        path: &Path,
        in_cloud: bool,
    ) -> Result<Option<FileMd5>, CompareError> {
        if !in_cloud {
            return Ok(None);
        }
        // The stamp first: a file replaced from here on shows.
        let stamp = stamp_unopened(path);
        let told = stamp.zip((self.tools.checksum)(path));
        let canonical = canonical_unopened(path);
        let cache = &mut *self.tools.cache;
        let told = told.filter(|&(stamp, md5)| cache.is_told_of_it_now(&canonical, stamp, md5));
        match told.is_some() || self.known(path).is_some() {
            true => Ok(told.map(|(stamp, md5)| FileMd5 {
                stamp,
                md5,
                full: None,
            })),
            false => Err(CompareError::InCloud(text(path))),
        }
    }

    /// The MD5 of a file that is here, by what is `known` of it, else read now
    /// and remembered.
    fn md5_of(
        &mut self,
        path: &Path,
        known: Option<ReadWhole>,
        part: Part,
    ) -> Result<FileMd5, CompareError> {
        let read = match known {
            Some(ReadWhole { md5: Some(_), .. }) => known,
            // One that is remembered without its MD5 can be in the cloud by now.
            _ if (self.tools.in_cloud)(path) => return Err(CompareError::InCloud(text(path))),
            _ => Some(self.read(path, part, true)?),
        };
        let found = read.and_then(|read| {
            Some(FileMd5 {
                stamp: read.stamp,
                md5: read.md5?,
                full: Some(read.hashes.full),
            })
        });
        Ok(found.ok_or_else(|| ReadError::Changed(path.to_path_buf()))?)
    }

    /// Refuses a file that changed since its MD5 was found, which can be minutes
    /// ago: the other one is read in between.
    fn check_unchanged(
        &mut self,
        (path, folder): (&Path, &Path),
        found: &FileMd5,
    ) -> Result<(), CompareError> {
        let is_as_it_was = stamp_unopened(path) == Some(found.stamp)
            && (!found.is_told() || (self.tools.checksum)(path) == Some(found.md5));
        match is_as_it_was {
            true => Ok(()),
            false => Err(gone_or(ReadError::Changed(path.to_path_buf()), folder)),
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

    /// `path`'s contents, `with_md5` its MD5 too, read now and remembered. It is
    /// `part` of its demo's share of the bar.
    fn read(&mut self, path: &Path, part: Part, with_md5: bool) -> Result<ReadWhole, ReadError> {
        // Read a second time for its MD5, it was that before the first.
        let (held_before, md5_before) = (self.before(path), self.md5_before(path));
        let CompareTools {
            read: read_file,
            cache,
            cancel,
            progress,
            ..
        } = &mut *self.tools;
        let finished = self.finished_bytes;
        let at = &mut self.at;
        let mut on_bytes = |bytes: u64| {
            // A second copy starts where the first one did.
            at.done_bytes = at.done_bytes.max(finished + part.done(bytes));
            progress(at);
        };
        let read = match with_md5 {
            true => ReadWhole::from_drive_with_md5(path, cancel, &mut on_bytes)?,
            false => read_file(path, cancel, &mut on_bytes)?,
        };
        self.report.from_memory += usize::from(read.from_memory);
        read.remember(path, cache);
        let known_md5 = || entry_of(path, cache).and_then(|entry| entry.md5);
        let read = ReadWhole {
            md5: read.md5.or_else(known_md5),
            ..read
        };
        let now = ReadNow {
            whole: read,
            held_before,
            md5_before,
        };
        self.read_now.insert(path.to_path_buf(), now);
        // What its drive told of it before is the older by now.
        self.told_same.remove(path);
        Ok(read)
    }
}

/// What is remembered of the file at `path`, if it is as it was then.
fn entry_of(path: &Path, cache: &KeyCache) -> Option<KeyEntry> {
    cache.sure_entry(&canonical_unopened(path), stamp_unopened(path)?)
}

/// What to say of `copy`, whose contents aren't its demo's (`now`: the demo's
/// and its own). `before` is the hash of each at an earlier read: where one of
/// the two holds what the other did then, that other one changed.
fn why_different(
    copy: &Path,
    now: (ContentHashes, ContentHashes),
    before: (Option<u64>, Option<u64>),
) -> NotTheSame {
    let copy = copy.display();
    let (demo_changed, copy_changed) = (before.0 == Some(now.1.full), before.1 == Some(now.0.full));
    if copy_changed && !demo_changed {
        return (Found::Different, messages::copy_went_bad(copy));
    }
    if demo_changed && !copy_changed {
        return (Found::DemoWentBad, messages::demo_went_bad(copy));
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
