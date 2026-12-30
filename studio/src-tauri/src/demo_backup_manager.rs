//! The Demo Auditor's Backups tab (#1331): the IPC around
//! `native::demo_backup`, which says which demos have a copy in the backup
//! folders, compares the two in full and copies the missing ones.
//! `studio/src/backup_pane.js` draws it.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Instant;

use hl_demo_auditor::AuditProgress;
use native::demo_backup::{
    self, CompareProgress, CompareReport, CompareRequest, CopyProgress, CopyReport, CopyRequest,
    DemoAndCopies, FolderState, Scan, ScanRequest,
};
use native::messages::demo_backup as messages;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::audit_manager::key_cache_file;
use crate::copy_throttle::{Moment, throttled};

/// One scan, compare or copy at a time: a scan during a copy would list the demos
/// still to come as not backed up.
#[derive(Default)]
pub struct DemoBackupManager {
    cancel: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
}

impl DemoBackupManager {
    /// Takes the one place there is, until the answer is dropped. Refused and
    /// logged, by `not_started`'s line, when another job runs.
    fn start(&self, not_started: fn(&str) -> String) -> Result<Running, String> {
        if self.running.swap(true, Ordering::SeqCst) {
            let why = crate::messages::DEMO_BACKUP_ALREADY_RUNNING.to_string();
            native::log_markdown(&not_started(&why));
            return Err(why);
        }
        self.cancel.store(false, Ordering::SeqCst);
        Ok(Running(Arc::clone(&self.running)))
    }

    /// Asks the running job to stop; false when none runs, so that a cancel
    /// that came before its job started isn't taken for one that worked.
    fn stop(&self) -> bool {
        self.cancel.store(true, Ordering::SeqCst);
        self.running.load(Ordering::SeqCst)
    }
}

/// Held while a job runs.
struct Running(Arc<AtomicBool>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// `demo_backup_scan_progress`: `total` is 0 while folders are still being
/// listed.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
struct ScanProgress {
    folders: usize,
    total: usize,
    done: usize,
    current: String,
}

impl ScanProgress {
    fn take(&mut self, msg: AuditProgress) {
        match msg {
            AuditProgress::Scanning(folder) => {
                self.folders += 1;
                self.current = folder;
            }
            AuditProgress::Keying(total) => self.total = total,
            AuditProgress::Hashing(file) => {
                self.done += 1;
                self.current = file;
            }
            _ => {}
        }
    }
}

/// Emits `demo_backup_scan_progress` ([`ScanProgress`]) for what is sent, until
/// the sender is dropped.
fn emit_scan_progress(app_handle: AppHandle) -> mpsc::Sender<AuditProgress> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let started = Instant::now();
        let last_emit = AtomicU32::new(u32::MAX);
        let mut at = ScanProgress::default();
        while let Ok(msg) = rx.recv() {
            at.take(msg);
            let now_ms = started.elapsed().as_millis().min(u32::MAX as u128 - 1) as u32;
            if crate::scan_manager::progress_emit_due(&last_emit, now_ms) {
                let _ = app_handle.emit("demo_backup_scan_progress", &at);
            }
        }
    });
    tx
}

/// Whether each of `folders` is there and how much room it has.
#[tauri::command]
pub async fn demo_backup_folders(folders: Vec<String>) -> Result<Vec<FolderState>, String> {
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        demo_backup::folder_states(&folders)
    }))
    .await
}

/// Which demos in `folders` have a copy in one of `backups`, emitting
/// `demo_backup_scan_progress` ([`ScanProgress`]). [`cancel_demo_backup`]
/// stops it. `Err` when a folder rules it out or another scan or copy runs.
#[tauri::command]
pub async fn scan_demo_backups(
    app_handle: AppHandle,
    state: tauri::State<'_, DemoBackupManager>,
    folders: Vec<String>,
    backups: Vec<String>,
) -> Result<Scan, String> {
    let running = state.start(|why| messages::scan_failed(why))?;
    let cancel = Arc::clone(&state.cancel);
    let request = ScanRequest { folders, backups };
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let _running = running;
        let checking = emit_scan_progress(app_handle);
        demo_backup::scan(&request, &key_cache_file(), &cancel, Some(checking))
            .map_err(|e| e.to_string())
    }))
    .await
}

/// Compares each of `demos`, found by a scan of `folders` with `backups`, with
/// its copies in full, emitting `demo_backup_compare_progress`
/// ([`CompareProgress`], [`throttled`]), then checks the folders again as
/// [`scan_demo_backups`] does. [`cancel_demo_backup`] stops it; what
/// was compared by then counts. A demo that can't be compared is in the report.
#[tauri::command]
pub async fn compare_demo_backups(
    app_handle: AppHandle,
    state: tauri::State<'_, DemoBackupManager>,
    demos: Vec<DemoAndCopies>,
    folders: Vec<String>,
    backups: Vec<String>,
    again: bool,
) -> Result<CompareReport, String> {
    let running = state.start(|why| messages::compare_not_started(why))?;
    let cancel = Arc::clone(&state.cancel);
    let request = CompareRequest {
        demos,
        folders,
        backups,
        again,
    };
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let _running = running;
        let moment = |p: &CompareProgress| Moment {
            demo: p.demo,
            step: (),
            finished: p.done_bytes == p.total_bytes,
        };
        let checking = emit_scan_progress(app_handle.clone());
        let mut send = throttled(moment, |p| {
            let _ = app_handle.emit("demo_backup_compare_progress", p);
        });
        let file = key_cache_file();
        demo_backup::compare_demos(&request, &file, &cancel, &mut send, Some(checking))
            .map_err(|e| e.to_string())
    }))
    .await
}

/// Copies `demos`, found by a scan of `folders`, to `backup`, emitting
/// `demo_backup_copy_progress` ([`CopyProgress`], [`throttled`]).
/// [`cancel_demo_backup`] stops it; the copies finished by then stay. A demo
/// that fails is in the report.
#[tauri::command]
pub async fn copy_demo_backups(
    app_handle: AppHandle,
    state: tauri::State<'_, DemoBackupManager>,
    demos: Vec<String>,
    folders: Vec<String>,
    backup: String,
) -> Result<CopyReport, String> {
    let running = state.start(|why| messages::copy_not_started(why))?;
    let cancel = Arc::clone(&state.cancel);
    let request = CopyRequest {
        demos,
        folders,
        backup,
    };
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let _running = running;
        let moment = |p: &CopyProgress| Moment {
            demo: p.demo,
            step: p.step,
            finished: p.done_bytes == p.total_bytes,
        };
        let mut send = throttled(moment, |p| {
            let _ = app_handle.emit("demo_backup_copy_progress", p);
        });
        demo_backup::copy_demos(&request, &key_cache_file(), &cancel, &mut send)
            .map_err(|e| e.to_string())
    }))
    .await
}

/// Stops the running job at its next file or chunk; false when none runs.
#[tauri::command]
pub fn cancel_demo_backup(state: tauri::State<'_, DemoBackupManager>) -> bool {
    state.stop()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(manager: &DemoBackupManager) -> Result<Running, String> {
        manager.start(|why| messages::copy_not_started(why))
    }

    #[test]
    fn a_second_job_is_refused_until_the_first_ends() {
        let manager = DemoBackupManager::default();
        let first = start(&manager).ok();
        assert!(first.is_some());
        assert!(start(&manager).is_err());
        drop(first);
        assert!(start(&manager).is_ok());
    }

    #[test]
    fn a_cancel_says_whether_there_was_a_job_to_stop() {
        let manager = DemoBackupManager::default();
        assert!(!manager.stop());
        let running = start(&manager).ok();
        assert!(manager.stop());
        drop(running);
        assert!(!manager.stop());
    }

    #[test]
    fn a_new_job_forgets_the_last_ones_cancel() {
        let manager = DemoBackupManager::default();
        manager.cancel.store(true, Ordering::SeqCst);
        let _running = start(&manager).ok();
        assert!(!manager.cancel.load(Ordering::SeqCst));
    }

    #[test]
    fn the_scans_progress_counts_folders_then_files() {
        let mut at = ScanProgress::default();
        for msg in [
            AuditProgress::Scanning("D:/demos".into()),
            AuditProgress::Scanning("E:/backup".into()),
            AuditProgress::Keying(7),
            AuditProgress::Hashing("D:/demos/a.dem".into()),
        ] {
            at.take(msg);
        }
        assert_eq!(
            at,
            ScanProgress {
                folders: 2,
                total: 7,
                done: 1,
                current: "D:/demos/a.dem".into(),
            }
        );
    }
}
