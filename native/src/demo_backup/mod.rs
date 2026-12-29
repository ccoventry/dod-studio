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
//! refused, since its demos would be their own backups.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Instant;

use hl_demo_auditor::{AuditProgress, KeyCache, Likeness, find_folder_backups, scan_roots};
use serde::Serialize;

use crate::log_markdown;
use crate::messages::demo_backup as messages;
use crate::sys::cloud_file::CloudCheck;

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
    /// Matched by its size alone: one of the two is only in the cloud.
    pub size_only: bool,
}

/// One demo in the scanned folders, backed up when `copies` isn't empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScannedDemo {
    pub path: String,
    pub size_bytes: u64,
    pub copies: Vec<BackupCopy>,
    /// Not backed up, and copying it downloads it from the cloud first.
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
    let started = Instant::now();
    let (roots, backups) = check_folders(&request.folders, &request.backups)
        .inspect_err(|e| log_markdown(&messages::scan_failed(e)))?;
    log_markdown(&messages::scan_started(roots.len(), backups.len()));

    let (demos, copies) = list_files(&roots, &backups, cancel, &progress);
    let mut cache = KeyCache::load(cache_file);
    let mut cloud = CloudCheck::new();
    let found = find_folder_backups(
        &demos,
        &copies,
        &mut |path| cloud.is_online_only(path),
        cancel,
        &progress,
        &mut cache,
    );
    if found.is_some() {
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
    scan.demos = found
        .demos
        .into_iter()
        .map(|demo| ScannedDemo {
            in_cloud: demo.copies.is_empty()
                && !demo.unreadable
                && cloud.is_online_only(&demo.path),
            path: text(&demo.path),
            size_bytes: demo.size,
            copies: demo
                .copies
                .into_iter()
                .map(|copy| BackupCopy {
                    path: text(&copy.path),
                    size_only: copy.likeness == Likeness::SizeOnly,
                })
                .collect(),
            unreadable: demo.unreadable,
        })
        .collect();
    cloud.log_drives_met();
    log_markdown(&messages::scan_ended(&scan, found.reads, secs));
    Ok(scan)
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
            .find(|b| root.canonical.starts_with(&b.canonical))
        {
            return Err(BackupError::InsideBackup {
                folder: root.given.clone(),
                backup: backup.given.clone(),
            });
        }
    }
    Ok((roots, backup_roots))
}

/// The demos in `roots`, without those in a backup folder inside one of them,
/// and the demos in `backups`, both by path.
fn list_files(
    roots: &[Root],
    backups: &[Root],
    cancel: &AtomicBool,
    progress: &Option<Sender<AuditProgress>>,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let walk = |roots: &[Root]| {
        let folders: Vec<PathBuf> = roots.iter().map(|r| r.given.clone()).collect();
        let mut files = scan_roots(&folders, cancel, progress);
        files.sort();
        files
    };
    let mut demos = walk(roots);
    demos.retain(|demo| {
        !roots
            .iter()
            .any(|root| backups.iter().any(|backup| root.has_in(demo, backup)))
    });
    (demos, walk(backups))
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
