//! The demo folder scan's commands and its state (#1174). The scan itself is
//! `scan_manager.rs`.

use crate::messages;
use crate::scan_manager;
use native::maps::wall_check::WallMaps;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub struct ScanManager {
    pub is_scanning: Arc<AtomicBool>,
    /// The id of the scan Cancel was last clicked for (#1737; 0 = none). Each
    /// scan stops only when this is its own id, so a click for one scan
    /// cannot stop another, and nothing is reset when a scan starts.
    pub stop_requested: Arc<AtomicU64>,
    /// The id of the scan that started last: only to say in the activity log
    /// when a Cancel names another one.
    running_id: AtomicU64,
}

/// Whether Cancel was clicked for scan `scan_id`.
pub fn stop_asked(stop_requested: &AtomicU64, scan_id: u64) -> bool {
    stop_requested.load(Ordering::SeqCst) == scan_id
}

impl ScanManager {
    /// A scan with `scan_id` is starting.
    fn started(&self, scan_id: u64) {
        self.running_id.store(scan_id, Ordering::SeqCst);
    }

    /// Cancel was clicked for scan `scan_id`.
    fn cancel(&self, scan_id: u64) {
        self.stop_requested.store(scan_id, Ordering::SeqCst);
        let running = self.running_id.load(Ordering::SeqCst);
        if running != scan_id {
            native::log_markdown(&messages::scan::cancel_ignored(scan_id, running));
        }
    }
}

impl Default for ScanManager {
    fn default() -> Self {
        Self {
            is_scanning: Arc::new(AtomicBool::new(false)),
            stop_requested: Arc::new(AtomicU64::new(0)),
            running_id: AtomicU64::new(0),
        }
    }
}

#[tauri::command]
#[expect(
    clippy::too_many_arguments,
    reason = "each argument is Tauri's own or one the page sends by name"
)]
pub async fn scan_directory(
    app_handle: tauri::AppHandle,
    scan_state: tauri::State<'_, ScanManager>,
    scan_id: u64,
    paths: Vec<String>,
    known: Option<Vec<crate::scan_known::QueuedDemo>>,
    workers: Option<usize>,
    include_subfolders: Option<bool>,
    game_path: Option<String>,
) -> Result<scan_manager::ScanOutcome, String> {
    SCANS_STARTED.fetch_add(1, Ordering::SeqCst);
    scan_state.started(scan_id);
    scan_manager::scan_directory_impl(
        crate::scan_events::ScanEvents::new(app_handle, scan_id),
        Arc::clone(&scan_state.is_scanning),
        Arc::clone(&scan_state.stop_requested),
        paths,
        known.unwrap_or_default(),
        scan_manager::ScanOptions {
            workers: workers.unwrap_or(scan_manager::SCAN_CONCURRENCY),
            // Missing: today's walk into every subfolder (#531).
            include_subfolders: include_subfolders.unwrap_or(true),
            maps: WallMaps::new(game_path.as_deref().map(Path::new)),
        },
    )
    .await
}

/// Counts scans started: an estimate still reading older cache entries when
/// a scan starts has no one waiting for it and stops (#1619).
static SCANS_STARTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Held while an estimate reads. Each estimate reads on several threads
/// (#1714), and Rescan Recent Sessions asks for one per outdated session at
/// once (up to 10), so they take turns: one estimate's threads at a time.
static ESTIMATE_TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Runs `estimate` once no other estimate is reading. Called only on a
/// blocking-pool thread, never the main thread or an event handler.
fn one_estimate_at_a_time<T>(estimate: impl FnOnce() -> T) -> T {
    let _turn = lock_recover::lock_or_recover(&ESTIMATE_TURN);
    estimate()
}

/// What a rescan of `paths` has to do, for the rescan prompt's time line
/// (#937): stats each demo and reads its older cache entries, whole when the
/// first bytes don't settle it (#1619), on several threads (#1714), opening no
/// demo: a few hundred take about a second on a cold SATA SSD with 8 threads
/// (longer on fewer cores, or a slow or cloud drive, hence off the main
/// thread). Starting a scan stops it.
#[tauri::command]
pub async fn estimate_rescan(
    paths: Vec<String>,
) -> Result<analysis::cache::RescanEstimate, String> {
    let scans_then = SCANS_STARTED.load(Ordering::SeqCst);
    messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let started = std::time::Instant::now();
        let estimate = one_estimate_at_a_time(|| {
            analysis::cache::RescanEstimate::new_while(
                &native::analyzer_cache_root(),
                &paths,
                || SCANS_STARTED.load(Ordering::SeqCst) == scans_then,
            )
        });
        let ms = started.elapsed().as_millis();
        match estimate {
            Some(e) => {
                native::log_markdown(&messages::scan::rescan_estimate_line(
                    paths.len(),
                    (e.cached, e.upgradable, e.to_parse),
                    ms,
                ));
                Ok(e)
            }
            None => {
                native::log_markdown(&messages::scan::rescan_estimate_stopped_line(
                    paths.len(),
                    ms,
                ));
                Err(messages::scan::RESCAN_ESTIMATE_STOPPED.to_string())
            }
        }
    }))
    .await
}

/// Total physical RAM in bytes, for the scan worker box's hint line (#246).
#[tauri::command]
pub async fn system_memory_bytes() -> Result<u64, String> {
    messages::flatten_spawn_blocking(tokio::task::spawn_blocking(|| {
        let mut sys = sysinfo::System::new();
        sys.refresh_memory();
        Ok(sys.total_memory())
    }))
    .await
}

#[tauri::command]
pub fn cancel_scan(scan_state: tauri::State<'_, ScanManager>, scan_id: u64) -> Result<(), String> {
    scan_state.cancel(scan_id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{ScanManager, one_estimate_at_a_time, stop_asked};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn cancel_stops_only_the_scan_it_was_clicked_for() {
        let scans = ScanManager::default();
        scans.started(1);
        scans.started(2);
        // A click for scan 1 arrives after scan 2 started.
        scans.cancel(1);
        assert!(!stop_asked(&scans.stop_requested, 2), "scan 2 keeps going");
        assert!(stop_asked(&scans.stop_requested, 1));
        scans.cancel(2);
        assert!(stop_asked(&scans.stop_requested, 2));
    }

    #[test]
    fn a_cancel_that_arrives_before_its_scan_starts_still_stops_it() {
        let scans = ScanManager::default();
        scans.cancel(2);
        scans.started(2);
        assert!(
            stop_asked(&scans.stop_requested, 2),
            "no reset at start wipes it"
        );
        scans.started(3);
        assert!(
            !stop_asked(&scans.stop_requested, 3),
            "the next scan is not stopped"
        );
    }

    #[test]
    fn estimates_asked_for_at_once_read_one_at_a_time() {
        // Rescan Recent Sessions asks for up to 10 at once (#1714).
        let reading = AtomicUsize::new(0);
        let most = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..6 {
                scope.spawn(|| {
                    one_estimate_at_a_time(|| {
                        let now = reading.fetch_add(1, Ordering::SeqCst) + 1;
                        most.fetch_max(now, Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(10));
                        reading.fetch_sub(1, Ordering::SeqCst);
                    });
                });
            }
        });
        assert_eq!(most.load(Ordering::SeqCst), 1);
    }
}
