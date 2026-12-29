//! Backing demos up to a folder (#1331): the Demo Auditor's Backups tab.
//!
//! The user picks one or more backup folders (a USB drive, a NAS, a synced
//! cloud folder) and the folders their demos are in. [`scan`] says which demos
//! have a copy in a backup folder and where, matched by contents
//! (`hl_demo_auditor::find_folder_backups`), so a renamed copy counts.
//! [`copy_demos`] copies the missing ones to one of the backup folders, their
//! folders kept (`layout.rs`).
//!
//! Demos are only ever read: nothing here moves, renames, replaces or deletes
//! one, on either side. A demo whose data is only in the cloud is not opened
//! by the scan, since that would download it.
//!
//! A backup folder inside a scanned folder is fine: its files count as backups,
//! not as demos to back up. A scanned folder inside a backup folder is
//! refused, since its demos would be their own backups, by whatever paths the
//! two were picked (`sys::file_identity`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Instant;

use hl_demo_auditor::{
    AuditProgress, BackupSearch, KeyCache, Likeness, find_folder_backups, scan_roots_and_left_out,
};
use serde::Serialize;

use crate::log_markdown;
use crate::messages::demo_backup as messages;
use crate::shared::movie_copy::FREE_SPACE_HEADROOM_BYTES;
use crate::sys::cloud_file::CloudCheck;
use crate::sys::file_identity::is_same_file;

mod copy;
mod layout;

pub use copy::{
    CopiedDemo, CopyProgress, CopyReport, CopyRequest, CopyStep, FailedDemo, copy_demos,
};
use layout::{Root, outermost_roots};

/// Why a scan or a copy can't start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupError {
    /// None of the folders with demos is there.
    NoDemoFolder(Vec<String>),
    /// None of the backup folders is there: a drive unplugged, a NAS off.
    NoBackupFolder(Vec<String>),
    /// `folder`'s demos are in the backup folder `backup` themselves.
    InsideBackup { folder: PathBuf, backup: PathBuf },
}

impl std::fmt::Display for BackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::NoDemoFolder(folders) => messages::no_demo_folder(folders),
            Self::NoBackupFolder(folders) => messages::no_backup_folder(folders),
            Self::InsideBackup { folder, backup } => {
                messages::inside_backup(folder.display(), backup.display())
            }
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
}

/// One demo in the scanned folders, backed up when `copies` isn't empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScannedDemo {
    pub path: String,
    pub size_bytes: u64,
    pub copies: Vec<BackupCopy>,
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
    /// Cancelled: `demos` is empty, since half an answer would call demos not
    /// backed up whose copies it never reached.
    pub cancelled: bool,
}

/// Which demos in `request`'s folders have a copy in its backup folders.
/// `cache_file` is the Duplicates check's memory of each demo's key, read and
/// added to, so a second scan opens only new files. Opens no file that is only
/// in the cloud. Logs its start and end.
pub fn scan(
    request: &ScanRequest,
    cache_file: &Path,
    cancel: &AtomicBool,
    progress: Option<Sender<AuditProgress>>,
) -> Result<Scan, BackupError> {
    let mut cloud = CloudCheck::new();
    let mut in_cloud = |path: &Path| cloud.is_online_only(path);
    let scan = scan_with(request, cache_file, &mut in_cloud, cancel, progress)?;
    if !scan.cancelled {
        cloud.log_drives_met();
    }
    Ok(scan)
}

/// [`scan`] with the files that are only in the cloud told by `in_cloud`.
fn scan_with(
    request: &ScanRequest,
    cache_file: &Path,
    in_cloud: &mut dyn FnMut(&Path) -> bool,
    cancel: &AtomicBool,
    progress: Option<Sender<AuditProgress>>,
) -> Result<Scan, BackupError> {
    let started = Instant::now();
    let (roots, backups) = check_folders(&request.folders, &request.backups)
        .inspect_err(|e| log_markdown(&messages::scan_failed(e)))?;
    log_markdown(&messages::scan_started(roots.len(), backups.len()));

    let listed = list_files(&roots, &backups, cancel, &progress);
    let mut cache = KeyCache::load(cache_file);
    let mut search = BackupSearch {
        in_cloud: &mut *in_cloud,
        cache: &mut cache,
        cancel,
        progress: &progress,
    };
    let found = find_folder_backups(&listed.demos, &listed.copies, &mut search);
    // What is in a folder left out was not found, and is not gone.
    if found.is_some() && listed.left_out.is_empty() {
        let walked: Vec<PathBuf> = roots
            .iter()
            .chain(&backups)
            .map(|r| r.given.clone())
            .collect();
        cache.prune_unseen_under(&walked, false);
    }
    // Only a memory: a failed save costs the next scan time, nothing else.
    let _ = cache.save(cache_file);

    let mut scan = Scan {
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
    let links_possible = share_a_drive(&roots, &backups);
    for demo in found.demos {
        // Each pair can be two questions to a slow drive.
        if cancel.load(Ordering::Relaxed) {
            scan.demos.clear();
            scan.cancelled = true;
            log_markdown(&messages::scan_cancelled(started.elapsed().as_secs_f64()));
            return Ok(scan);
        }
        // A hard link to the demo is the demo, not a second copy.
        let copies: Vec<BackupCopy> = demo
            .copies
            .into_iter()
            .filter(|copy| !links_possible || !is_same_file(&copy.path, &demo.path))
            .map(|copy| BackupCopy {
                path: text(&copy.path),
                likeness: copy.likeness,
            })
            .collect();
        let surely = copies.iter().any(|c| c.likeness != Likeness::SizeOnly);
        scan.demos.push(ScannedDemo {
            in_cloud: !surely && !demo.unreadable && in_cloud(&demo.path),
            path: text(&demo.path),
            size_bytes: demo.size,
            copies,
            unreadable: demo.unreadable,
        });
    }
    log_markdown(&messages::scan_ended(&scan, found.reads, secs));
    Ok(scan)
}

/// Whether a file in `roots` can be one in `backups` by another name: only
/// files on one drive can, and only then is each pair worth asking about.
fn share_a_drive(roots: &[Root], backups: &[Root]) -> bool {
    let drives = |roots: &[Root]| -> Vec<u64> {
        let known = roots.iter().filter_map(|r| r.identity);
        known.map(|id| id.volume()).collect()
    };
    let of_backups = drives(backups);
    drives(roots).iter().any(|drive| of_backups.contains(drive))
}

/// The folders with demos and the backup folders that are there, once it is
/// sure that no demo would be its own backup.
fn check_folders(
    folders: &[String],
    backups: &[String],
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
    Ok((roots, backup_roots))
}

/// The demo files on both sides, by path.
struct Listed {
    /// Without those in a backup folder inside a scanned one.
    demos: Vec<PathBuf>,
    copies: Vec<PathBuf>,
    /// [`Scan::left_out`].
    left_out: Vec<PathBuf>,
}

fn list_files(
    roots: &[Root],
    backups: &[Root],
    cancel: &AtomicBool,
    progress: &Option<Sender<AuditProgress>>,
) -> Listed {
    let walk = |roots: &[Root]| {
        let folders: Vec<PathBuf> = roots.iter().map(|r| r.given.clone()).collect();
        let mut walked = scan_roots_and_left_out(&folders, cancel, progress);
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
    let mut copies = walk(backups);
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
