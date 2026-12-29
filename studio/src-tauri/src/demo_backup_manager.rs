//! The Demo Auditor's Backups tab (#1331): the IPC around
//! `native::demo_backup`, which says which demos have a copy in the backup
//! folders and copies the missing ones. `studio/src/backup_pane.js` draws it.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use hl_demo_auditor::AuditProgress;
use native::demo_backup::{
    self, CopyProgress, CopyReport, CopyRequest, CopyStep, FolderState, Scan, ScanRequest,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::audit_manager::key_cache_file;

/// The least time between two copy progress events (CLAUDE.md's ~33 ms).
const PROGRESS_EVERY: Duration = Duration::from_millis(33);

/// One scan or copy at a time: a scan during a copy would list the demos
/// still to come as not backed up.
#[derive(Default)]
pub struct DemoBackupManager {
    cancel: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
}

impl DemoBackupManager {
    /// Takes the one place there is, until the answer is dropped. Refused and
    /// logged when a scan or a copy runs.
    fn start(&self) -> Result<Running, String> {
        if self.running.swap(true, Ordering::SeqCst) {
            let why = crate::messages::DEMO_BACKUP_ALREADY_RUNNING.to_string();
            native::log_markdown(&native::messages::demo_backup::copy_not_started(&why));
            return Err(why);
        }
        self.cancel.store(false, Ordering::SeqCst);
        Ok(Running(Arc::clone(&self.running)))
    }
}

/// Held while a scan or a copy runs.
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
    let running = state.start()?;
    let cancel = Arc::clone(&state.cancel);
    let request = ScanRequest { folders, backups };
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let _running = running;
        let (tx, rx) = mpsc::channel();
        // Ends when the scan drops its sender.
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
        demo_backup::scan(&request, &key_cache_file(), &cancel, Some(tx)).map_err(|e| e.to_string())
    }))
    .await
}

/// Copies `demos`, found by a scan of `folders`, to `backup`, emitting
/// `demo_backup_copy_progress` ([`CopyProgress`]) at most every
/// [`PROGRESS_EVERY`], and at once when the demo or the step changes.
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
    let running = state.start()?;
    let cancel = Arc::clone(&state.cancel);
    let request = CopyRequest {
        demos,
        folders,
        backup,
    };
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let _running = running;
        let mut send = throttled(|p| {
            let _ = app_handle.emit("demo_backup_copy_progress", p);
        });
        demo_backup::copy_demos(&request, &key_cache_file(), &cancel, &mut send)
            .map_err(|e| e.to_string())
    }))
    .await
}

/// Stops the running scan or copy at its next file or chunk.
#[tauri::command]
pub fn cancel_demo_backup(state: tauri::State<'_, DemoBackupManager>) {
    state.cancel.store(true, Ordering::SeqCst);
}

/// Calls `send` with each progress, at most every [`PROGRESS_EVERY`] while it
/// is about one demo's one step.
fn throttled(mut send: impl FnMut(&CopyProgress)) -> impl FnMut(&CopyProgress) {
    let mut last: Option<(Instant, usize, CopyStep)> = None;
    move |p: &CopyProgress| {
        let same_step = |&(at, demo, step): &(Instant, usize, CopyStep)| {
            demo == p.demo && step == p.step && at.elapsed() < PROGRESS_EVERY
        };
        let finished = p.done_bytes == p.total_bytes;
        if !finished && last.as_ref().is_some_and(same_step) {
            return;
        }
        last = Some((Instant::now(), p.demo, p.step));
        send(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_job_is_refused_until_the_first_ends() {
        let manager = DemoBackupManager::default();
        let first = manager.start().ok();
        assert!(first.is_some());
        assert!(manager.start().is_err());
        drop(first);
        assert!(manager.start().is_ok());
    }

    #[test]
    fn a_new_job_forgets_the_last_ones_cancel() {
        let manager = DemoBackupManager::default();
        manager.cancel.store(true, Ordering::SeqCst);
        let _running = manager.start().ok();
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

    #[test]
    fn a_new_demo_a_new_step_and_the_end_are_sent_at_once() {
        let mut sent = Vec::new();
        let at = |step, demo, done_bytes| CopyProgress {
            step,
            file: "a.dem".into(),
            demo,
            demos: 2,
            done_bytes,
            total_bytes: 100,
        };
        let mut send = throttled(|p| sent.push((p.step, p.demo, p.done_bytes)));
        for p in [
            at(CopyStep::Copying, 1, 0),
            at(CopyStep::Copying, 1, 10),
            at(CopyStep::Checking, 1, 25),
            at(CopyStep::Copying, 2, 50),
            at(CopyStep::Checking, 2, 100),
        ] {
            send(&p);
        }
        drop(send);
        assert_eq!(
            sent,
            [
                (CopyStep::Copying, 1, 0),
                (CopyStep::Checking, 1, 25),
                (CopyStep::Copying, 2, 50),
                (CopyStep::Checking, 2, 100),
            ]
        );
    }
}
