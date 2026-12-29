//! Backing demos up to a folder (#1331): the Demo Auditor's Backups tab.
//!
//! The user picks one or more backup folders (a USB drive, a NAS, a synced
//! cloud folder) and the folders their demos are in. [`scan`] says which demos
//! have a copy in a backup folder and where, matched by contents
//! (`hl_demo_auditor::find_folder_backups`), so a renamed copy counts.
//! [`copy_demos`] copies the missing ones to one of the backup folders, their
//! folders kept (`layout.rs`), and [`compare_demos`] reads demos and the copies
//! a scan matched them with in full, to be sure that they are the same.
//!
//! Demos are only ever read: nothing here moves, renames, replaces or deletes
//! one, on either side. A demo whose data is only in the cloud is not opened
//! by the scan, since that would download it.
//!
//! A backup folder inside a scanned folder is fine: its files count as backups,
//! not as demos to back up. A scanned folder inside a backup folder is
//! refused, since its demos would be their own backups, by whatever paths the
//! two were picked (`sys::file_identity`, `own_folder.rs`).

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Instant;

use hl_demo_auditor::test_demos::TestDemoFilter;
use hl_demo_auditor::{
    AuditProgress, BackupSearch, Damaged, DemoStatus, DifferentFile, Likeness, Md5,
    find_folder_backups, scan_roots_and_left_out,
};
use serde::Serialize;

use crate::log_markdown;
use crate::messages::demo_backup as messages;
use crate::shared::audit_keys;
use crate::shared::movie_copy::FREE_SPACE_HEADROOM_BYTES;
use crate::sys::cloud_file::CloudCheck;
use crate::sys::file_identity::{is_same_file, share_a_drive};
use crate::sys::one_folder::Folders;

mod compare;
mod copy;
mod layout;
mod own_folder;
mod whole_read;

pub use compare::{
    CompareProgress, CompareReport, CompareRequest, ComparedCopy, DemoAndCopies, Found,
    compare_demos,
};
pub use copy::{
    CopiedDemo, CopyProgress, CopyReport, CopyRequest, CopyStep, FailedDemo, copy_demos,
};
use layout::{Root, outermost_roots};
use own_folder::{Drives, OwnFolders, Pair, Told, where_they_part};

/// Why a scan or a copy can't start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupError {
    /// None of the folders with demos is there.
    NoDemoFolder(Vec<String>),
    /// None of the backup folders is there: a drive unplugged, a NAS off.
    NoBackupFolder(Vec<String>),
    /// `folder`'s demos are in the backup folder `backup` themselves.
    InsideBackup { folder: PathBuf, backup: PathBuf },
    /// `folder`, among the demos, and `backup`, among the backups, are one
    /// folder that a server shows in two ways. `is_inside`: one inside a listed
    /// folder with demos, not that folder itself.
    OneFolder {
        folder: PathBuf,
        backup: PathBuf,
        is_inside: bool,
    },
}

impl std::fmt::Display for BackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::NoDemoFolder(folders) => messages::no_demo_folder(folders),
            Self::NoBackupFolder(folders) => messages::no_backup_folder(folders),
            Self::InsideBackup { folder, backup } => {
                messages::inside_backup(folder.display(), backup.display())
            }
            Self::OneFolder {
                folder,
                backup,
                is_inside,
            } => messages::one_folder(folder.display(), backup.display(), *is_inside),
        };
        f.write_str(&text)
    }
}

impl std::error::Error for BackupError {}

/// A backup folder as the page lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FolderState {
    pub path: String,
    /// It is there now: false for an unplugged drive or a NAS that is off.
    pub exists: bool,
    /// Free bytes on its drive; `None` when that can't be told.
    pub free_bytes: Option<u64>,
    /// How many of those a copy job leaves free.
    pub kept_free_bytes: u64,
}

/// Each of `folders` as it is now. Asks the drives again, so a drive plugged
/// in or filled since shows.
pub fn folder_states(folders: &[String]) -> Vec<FolderState> {
    crate::sys::disk::forget_free_space();
    folders
        .iter()
        .map(|folder| {
            let path = Path::new(folder);
            let exists = path.is_dir();
            FolderState {
                path: folder.clone(),
                exists,
                free_bytes: exists
                    .then(|| crate::sys::disk::get_available_bytes(path))
                    .flatten(),
                kept_free_bytes: FREE_SPACE_HEADROOM_BYTES,
            }
        })
        .collect()
}

/// The folders a scan compares.
#[derive(Debug, Clone, Default)]
pub struct ScanRequest {
    pub folders: Vec<String>,
    pub backups: Vec<String>,
}

/// A copy of a demo in a backup folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackupCopy {
    pub path: String,
    pub likeness: Likeness,
    /// When all of it was last read, in seconds since 1970, if it was.
    pub read_whole_at: Option<u64>,
    /// It may be the demo itself, shown a second time by a server, another Google
    /// account or another program's drive: the drives don't tell.
    pub may_be_demo: bool,
    /// [`hl_demo_auditor::FolderCopy::by_checksum`].
    pub by_checksum: bool,
}

/// A file that is no backup of a demo, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoBackup {
    pub path: String,
    pub why: String,
    /// It holds what the demo did before that went bad.
    pub is_good: bool,
}

impl From<DifferentFile> for NoBackup {
    fn from(file: DifferentFile) -> Self {
        let path = file.path.display();
        let why = match file.damaged {
            Damaged::Demo => messages::demo_went_bad(path),
            Damaged::File => messages::copy_went_bad(path),
            Damaged::Either => messages::differs_in_the_middle(path),
        };
        Self {
            path: text(&file.path),
            why,
            is_good: file.damaged == Damaged::Demo,
        }
    }
}

/// One demo in the scanned folders, backed up when `copies` isn't empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScannedDemo {
    pub path: String,
    pub size_bytes: u64,
    pub copies: Vec<BackupCopy>,
    /// Why files that look like a copy, or were one, are no backup of it: a
    /// compare found them different.
    pub no_backup: Vec<NoBackup>,
    /// The demo isn't what it was at an earlier read, and wasn't found the same as
    /// a backup since.
    pub went_bad: bool,
    /// Not surely backed up, and copying it downloads it from the cloud first.
    pub in_cloud: bool,
    /// It couldn't be read, so it can't be compared.
    pub unreadable: bool,
}

/// What a scan found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Scan {
    /// By path.
    pub demos: Vec<ScannedDemo>,
    /// Picked folders and backup folders that weren't there, so nothing in
    /// them was looked at.
    pub missing_folders: Vec<String>,
    pub missing_backups: Vec<String>,
    /// Folders inside the others whose demos were not looked at: links to a
    /// folder elsewhere, and ones that can't be opened.
    pub left_out: Vec<String>,
    /// Files in the backup folders that may be a copy of a demo, by their size,
    /// and can't be read, so they count as none.
    pub unread_backups: Vec<String>,
    /// The backup folders on a drive that has demos in the listed folders: it
    /// takes both along when it fails.
    pub same_drive: Vec<String>,
    /// How many demos of DoD Studio's own tests were left out (#2135).
    pub test_demos: usize,
    /// Cancelled: `demos` is empty, since half an answer would call demos not
    /// backed up whose copies it never reached.
    pub cancelled: bool,
}

/// Which demos in `request`'s folders have a copy in its backup folders.
/// `cache_file` is the Duplicates check's memory of each demo's key, read and
/// added to, so a second scan opens only new files. Opens no file that is only
/// in the cloud, and asks Google Drive for the checksum it keeps of one instead.
/// Logs its start and end.
pub fn scan(
    request: &ScanRequest,
    cache_file: &Path,
    cancel: &AtomicBool,
    progress: Option<Sender<AuditProgress>>,
) -> Result<Scan, BackupError> {
    let cloud = RefCell::new(CloudCheck::new());
    let mut drives = Drives::new();
    let mut tools = ScanTools {
        in_cloud: &mut |path| cloud.borrow_mut().is_online_only(path),
        checksum: &mut |path| cloud.borrow_mut().checksum(path),
        ask_drives: &mut |pair| drives.ask(pair),
        cancel,
        progress,
    };
    let scan = scan_with(request, cache_file, &mut tools)?;
    if !scan.cancelled {
        cloud.borrow().log_drives_met();
    }
    Ok(scan)
}

/// What a scan works with.
struct ScanTools<'a> {
    /// Whether a file's data is only in the cloud.
    in_cloud: &'a mut dyn FnMut(&Path) -> bool,
    /// The checksum its cloud drive keeps of such a file.
    checksum: &'a mut dyn FnMut(&Path) -> Option<Md5>,
    /// Whether a folder of demos and one of backups are one.
    ask_drives: &'a mut dyn FnMut(&Pair<'_>) -> Told,
    cancel: &'a AtomicBool,
    progress: Option<Sender<AuditProgress>>,
}

/// [`scan`] with its tools given.
fn scan_with(
    request: &ScanRequest,
    cache_file: &Path,
    tools: &mut ScanTools<'_>,
) -> Result<Scan, BackupError> {
    let started = Instant::now();
    let refused = |e: &BackupError| log_markdown(&messages::scan_failed(e));
    let mut own = OwnFolders::new(&mut *tools.ask_drives);
    let (roots, backups) =
        check_folders(&request.folders, &request.backups, &mut own).inspect_err(refused)?;
    log_markdown(&messages::scan_started(roots.len(), backups.len()));
    let (cancel, progress) = (tools.cancel, &tools.progress);

    let listed = list_files(&roots, &backups, cancel, progress);
    let mut cache = audit_keys::load(cache_file);
    let mut search = BackupSearch {
        in_cloud: &mut *tools.in_cloud,
        checksum: &mut *tools.checksum,
        cache: &mut cache,
        cancel,
        progress,
    };
    let found = find_folder_backups(&listed.demos, &listed.copies, &mut search);
    if found.is_some() {
        let walked: Vec<PathBuf> = roots
            .iter()
            .chain(&backups)
            .map(|r| r.given.clone())
            .collect();
        cache.prune_unseen_under(&walked, &listed.left_out, false);
    }
    audit_keys::save(&mut cache, cache_file);

    let mut scan = Scan {
        test_demos: listed.test_demos,
        missing_folders: missing(&request.folders),
        missing_backups: missing(&request.backups),
        ..Scan::default()
    };
    let secs = started.elapsed().as_secs_f64();
    let Some(found) = found.filter(|_| !cancel.load(Ordering::Relaxed)) else {
        scan.cancelled = true;
        log_markdown(&messages::scan_cancelled(secs));
        return Ok(scan);
    };
    // A drive that went away during the walk is named itself, not each of its
    // folders.
    let went_away = |folder: &Path| {
        let mut missing = scan.missing_folders.iter().chain(&scan.missing_backups);
        missing.any(|gone| folder.starts_with(gone))
    };
    let left_out = listed.left_out.iter().filter(|f| !went_away(f));
    let left_out = left_out.map(|f| text(f)).collect();
    scan.left_out = left_out;
    scan.same_drive = beside_the_demos(&roots, &backups);
    scan.unread_backups = found.unread_backups.iter().map(|f| text(f)).collect();
    let judged = judge_copies(
        found.demos,
        (&roots, &backups),
        &mut own,
        &mut *tools.in_cloud,
        cancel,
        progress,
    );
    let Some(demos) = judged.inspect_err(refused)? else {
        scan.cancelled = true;
        log_markdown(&messages::scan_cancelled(started.elapsed().as_secs_f64()));
        return Ok(scan);
    };
    scan.demos = demos;
    log_markdown(&messages::scan_ended(
        &scan,
        (found.reads, found.checksums),
        secs,
    ));
    Ok(scan)
}

/// The demos with the files that match them, without those that are the demo
/// itself by another path. `None` when cancelled.
fn judge_copies(
    demos: Vec<DemoStatus>,
    (roots, backups): (&[Root], &[Root]),
    own: &mut OwnFolders<'_>,
    in_cloud: &mut dyn FnMut(&Path) -> bool,
    cancel: &AtomicBool,
    progress: &Option<Sender<AuditProgress>>,
) -> Result<Option<Vec<ScannedDemo>>, BackupError> {
    // Each question can wait on a slow drive.
    let is_cancelled = || cancel.load(Ordering::Relaxed);
    // Only a file on the same drive can be a demo by another name, and only
    // then is each pair worth asking about.
    let links_possible = !beside_the_demos(roots, backups).is_empty();
    // The copies Studio made of the very demo they are listed for.
    let mut own_copies: HashSet<(String, String)> = HashSet::new();
    let mut is_the_demo =
        |made_from_it: bool, demo: (&Path, &Path), copy: (&Path, &Path)| match made_from_it {
            true => own.is_the_demo_now(demo, copy, in_cloud),
            false => own.tell(demo, copy, in_cloud) == Folders::One,
        };
    let mut judged = Vec::new();
    for demo in demos {
        if is_cancelled() {
            return Ok(None);
        }
        if let Some(progress) = progress {
            let _ = progress.send(AuditProgress::Hashing(text(&demo.path)));
        }
        let mut copies: Vec<BackupCopy> = Vec::new();
        for copy in demo.copies {
            // A hard link to the demo is the demo, not a second copy.
            if links_possible && is_same_file(&copy.path, &demo.path) {
                continue;
            }
            let found_in = (root_of(&demo.path, roots), root_of(&copy.path, backups));
            if copy.made_from_it {
                own_copies.insert((text(&demo.path), text(&copy.path)));
            }
            if let (Some(root), Some(backup)) = found_in
                && is_the_demo(copy.made_from_it, (&demo.path, root), (&copy.path, backup))
            {
                let (folder, backup) = where_they_part((&demo.path, root), (&copy.path, backup));
                return Err(BackupError::OneFolder {
                    is_inside: folder != root,
                    folder,
                    backup,
                });
            }
            copies.push(BackupCopy {
                path: text(&copy.path),
                likeness: copy.likeness,
                read_whole_at: copy.read_whole_at,
                may_be_demo: false,
                by_checksum: copy.by_checksum,
            });
        }
        judged.push(ScannedDemo {
            path: text(&demo.path),
            size_bytes: demo.size,
            copies,
            no_backup: demo.different.into_iter().map(NoBackup::from).collect(),
            went_bad: demo.went_bad,
            in_cloud: false,
            unreadable: demo.unreadable,
        });
    }
    for demo in &mut judged {
        if is_cancelled() {
            return Ok(None);
        }
        for copy in &mut demo.copies {
            let is_own_copy = own_copies.contains(&(demo.path.clone(), copy.path.clone()));
            copy.may_be_demo =
                !is_own_copy && own.is_in_doubt(Path::new(&demo.path), Path::new(&copy.path));
        }
        let is_sure = |c: &BackupCopy| c.likeness != Likeness::SizeOnly && !c.may_be_demo;
        demo.in_cloud =
            !demo.copies.iter().any(is_sure) && !demo.unreadable && in_cloud(Path::new(&demo.path));
    }
    Ok((!is_cancelled()).then_some(judged))
}

/// The listed folder that `path` was found in.
fn root_of<'r>(path: &Path, roots: &'r [Root]) -> Option<&'r Path> {
    let mut folders = roots.iter().map(|root| root.given.as_path());
    folders.find(|folder| path.starts_with(folder))
}

/// The `backups` on a drive that one of `roots` is on.
fn beside_the_demos(roots: &[Root], backups: &[Root]) -> Vec<String> {
    let is_beside = |b: &&Root| roots.iter().any(|r| share_a_drive(&r.given, &b.given));
    let beside = backups.iter().filter(is_beside);
    beside.map(|b| text(&b.given)).collect()
}

/// The folders with demos and the backup folders that are there, once it is
/// sure that no demo would be its own backup.
fn check_folders(
    folders: &[String],
    backups: &[String],
    own: &mut OwnFolders<'_>,
) -> Result<(Vec<Root>, Vec<Root>), BackupError> {
    let roots = outermost_roots(folders);
    if roots.is_empty() {
        return Err(BackupError::NoDemoFolder(folders.to_vec()));
    }
    let backup_roots = outermost_roots(backups);
    if backup_roots.is_empty() {
        return Err(BackupError::NoBackupFolder(backups.to_vec()));
    }
    for root in &roots {
        if let Some(backup) = backup_roots
            .iter()
            .find(|backup| backup.place_of(root).is_some())
        {
            return Err(BackupError::InsideBackup {
                folder: root.given.clone(),
                backup: backup.given.clone(),
            });
        }
    }
    if let Some((root, backup)) = own.one_of_both(&roots, &backup_roots) {
        return Err(BackupError::OneFolder {
            folder: root.given.clone(),
            backup: backup.given.clone(),
            is_inside: false,
        });
    }
    Ok((roots, backup_roots))
}

/// The demo files on both sides, by path.
struct Listed {
    /// Without those in a backup folder inside a scanned one.
    demos: Vec<PathBuf>,
    copies: Vec<PathBuf>,
    /// [`Scan::left_out`].
    left_out: Vec<PathBuf>,
    /// [`Scan::test_demos`].
    test_demos: usize,
}

fn list_files(
    roots: &[Root],
    backups: &[Root],
    cancel: &AtomicBool,
    progress: &Option<Sender<AuditProgress>>,
) -> Listed {
    let walk = |roots: &[Root]| {
        let folders: Vec<PathBuf> = roots.iter().map(|r| r.given.clone()).collect();
        let mut walked = scan_roots_and_left_out(&folders, false, cancel, progress);
        walked.demos.sort();
        walked
    };
    // Each backup folder inside a scanned one, by the path the walk finds it.
    let of_backups: Vec<PathBuf> = roots
        .iter()
        .flat_map(|root| {
            let places = backups.iter().filter_map(|backup| root.place_of(backup));
            places.map(|place| root.given.join(place))
        })
        .collect();
    let mut found = walk(roots);
    let in_backup = |path: &Path| of_backups.iter().any(|backup| path.starts_with(backup));
    found.demos.retain(|demo| !in_backup(demo));
    let picked: Vec<&Path> = roots.iter().map(|r| r.given.as_path()).collect();
    let test_filter = TestDemoFilter::saved(&picked);
    let test_demos = test_filter.take_out(&mut found.demos);
    if test_demos > 0 {
        let line = crate::messages::test_demos::left_out(test_demos, "the backup check");
        log_markdown(&line);
    }
    let mut copies = walk(backups);
    // Uncounted: a test removes its demos, so one is no backup of a player's.
    if !test_filter.lists_test_demos() {
        let picked: Vec<&Path> = backups.iter().map(|b| b.given.as_path()).collect();
        TestDemoFilter::saved(&picked).take_out(&mut copies.demos);
    }
    // A link to a folder that is listed itself was looked in there. One in a
    // backup folder that leads to the demos stays named: no backup is there.
    let is_listed = |folder: &Path, listed: &[&[Root]]| {
        let there = Root::new(folder);
        let mut roots = listed.iter().copied().flatten();
        leads_elsewhere(folder, &there.canonical)
            && roots.any(|root| root.place_of(&there).is_some())
    };
    found
        .left_out
        .retain(|folder| !is_listed(folder, &[roots, backups]));
    copies
        .left_out
        .retain(|folder| !is_listed(folder, &[backups]));
    let mut left_out = found.left_out;
    left_out.extend(copies.left_out);
    left_out.sort();
    left_out.dedup();
    Listed {
        demos: found.demos,
        copies: copies.demos,
        left_out,
        test_demos,
    }
}

/// Whether `folder`, whose canonical path is `canonical`, is a link to another
/// place. A closed folder is no link, and a disk mounted as a folder leads to
/// itself: neither was looked in anywhere.
fn leads_elsewhere(folder: &Path, canonical: &Path) -> bool {
    let (Some(parent), Some(name)) = (folder.parent(), folder.file_name()) else {
        return false;
    };
    canonical != folder
        && std::fs::canonicalize(parent).is_ok_and(|parent| parent.join(name) != canonical)
}

fn missing(folders: &[String]) -> Vec<String> {
    let gone = |folder: &&String| !folder.trim().is_empty() && !Path::new(folder).is_dir();
    folders.iter().filter(gone).cloned().collect()
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests;
