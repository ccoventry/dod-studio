//! Repairing damaged demos (#15): the Demo Auditor's Damaged Demos tab, the
//! Master Queue's and the Demo Analyzer's Repair buttons. The work is
//! `hl_demo_auditor::repair` (files) over `analysis::repair` (bytes); this is
//! the IPC around it: progress events, cancelling, and the activity log.

use lock_recover::lock_or_recover;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use analysis::repair::{Hole, RepairHooks, RepairProgress, RepairReport};
use hl_demo_auditor::repair::{
    DamagedDemo, FileRepair, UnreadDemo, find_damaged_demos, lost_directory_in, missing_end_in,
    repair_file,
};
use native::utils::duration_text::duration_text;
use tauri::{AppHandle, Emitter};

/// Progress events at most this often (~30 fps), per the event-loop rule.
const PROGRESS_EVERY_MS: u32 = 33;

#[derive(Default)]
pub struct DemoRepairManager {
    /// The running Find Damaged Demos' cancel flag.
    pub scan_cancel: Arc<AtomicBool>,
    /// Each running repair's cancel flag, by [`repair_key`] of the demo's path.
    pub repairs: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

/// One demo's key in [`DemoRepairManager::repairs`]: the Master Queue, the
/// Analyzer and the Auditor can spell one file's path differently.
fn repair_key(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

impl DemoRepairManager {
    /// Claims the demo at `path` for one repair: its cancel flag, or `None`
    /// while another repair of it runs. Two at once wrote two repairs of one
    /// demo, and the first to end dropped the second's cancel flag.
    fn claim(&self, path: &str) -> Option<Arc<AtomicBool>> {
        let mut repairs = lock_or_recover(&self.repairs);
        let key = repair_key(path);
        if repairs.contains_key(&key) {
            return None;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        repairs.insert(key, Arc::clone(&cancel));
        Some(cancel)
    }

    fn release(&self, path: &str) {
        lock_or_recover(&self.repairs).remove(&repair_key(path));
    }
}

/// What a repair came to, for the frontend.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RepairVerdict {
    Repaired,
    NotDamaged,
    /// Built, failed a check, not written.
    Refused,
    Cancelled,
}

/// One repair's result.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RepairResult {
    pub verdict: RepairVerdict,
    /// The repaired demo, when one was written.
    pub written: Option<String>,
    pub holes: Vec<Hole>,
    pub seconds_lost: f32,
    pub percent_kept: f32,
    /// The recording could not be read to its end after the last hole.
    pub ends_at_last_hole: bool,
    /// Updates of a connection stall put right (#2297): the whole repair of
    /// a demo with no holes, beside them otherwise.
    pub stall_updates: usize,
    /// Why a refused repair was not written, in words.
    pub reasons: Vec<String>,
}

impl RepairResult {
    fn plain(verdict: RepairVerdict) -> Self {
        Self {
            verdict,
            written: None,
            holes: Vec::new(),
            seconds_lost: 0.0,
            percent_kept: 100.0,
            ends_at_last_hole: false,
            stall_updates: 0,
            reasons: Vec::new(),
        }
    }

    fn from_report(verdict: RepairVerdict, report: &RepairReport) -> Self {
        Self {
            holes: report.holes.clone(),
            seconds_lost: report.seconds_lost(),
            percent_kept: report.percent_kept(),
            ends_at_last_hole: report.ends_at_last_hole,
            stall_updates: report.stall_updates,
            ..Self::plain(verdict)
        }
    }
}

/// Why `repair_demo_cmd` rejected, as the front end reads it
/// (`studio/src/repair_error.js`): the text to show, and whether a repair of
/// the same demo was already running, so this one tried nothing and leaves
/// what Highlight Details remembers of the last try (#1974). Told by the
/// flag, not the text (`MapDownloadError` is the pattern, #1650).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RepairCmdError {
    pub message: String,
    pub already_running: bool,
}

impl From<String> for RepairCmdError {
    fn from(message: String) -> Self {
        Self {
            message,
            already_running: false,
        }
    }
}

impl RepairCmdError {
    /// A second repair of the demo shown as `shown` while one runs.
    fn already_running(shown: &str) -> Self {
        Self {
            message: crate::messages::repair::already_repairing(shown),
            already_running: true,
        }
    }
}

/// A damaged demo as the Damaged Demos tab lists it.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DamagedRow {
    #[serde(flatten)]
    pub demo: DamagedDemo,
    /// One per signon, whatever map the damage is on: read by scanning the
    /// bytes for the server info (`native::demo_split::quick_maps`), which the
    /// damage doesn't stop. Two or more offer Repair & Split.
    pub maps: Vec<String>,
}

/// What Find Damaged Demos lists.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DamagedList {
    pub demos: Vec<DamagedRow>,
    /// Files with no demo in them, those whose start isn't a demo's, and
    /// those that couldn't be read
    /// ([`DamagedSearch`](hl_demo_auditor::repair::DamagedSearch)): the line
    /// that ends the search names them, so it never calls them fine.
    pub empty: Vec<PathBuf>,
    pub bad_start: Vec<PathBuf>,
    pub unread: Vec<UnreadDemo>,
}

/// The maps of the demo at `path`, by a byte scan; none when unreadable.
fn maps_of(path: &Path) -> Vec<String> {
    std::fs::read(path)
        .map(|bytes| maps_in(&bytes))
        .unwrap_or_default()
}

/// The maps a demo's `bytes` signon to, one per signon, by a byte scan for
/// the server info (`native::demo_split::quick_maps`), which damage doesn't
/// stop; none for a file without a demo header.
fn maps_in(bytes: &[u8]) -> Vec<String> {
    native::demo_split::header_protocol(bytes)
        .map(|protocol| native::demo_split::quick_maps(bytes, protocol))
        .unwrap_or_default()
}

/// What the Master Queue and the Demo Analyzer learn about a demo the
/// analyzer flags as damaged before they offer Repair (and Repair & Split).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct RepairCheck {
    /// The repair has a hole to cut out (`hl_demo_auditor::repair::is_repairable`);
    /// damage inside a frame whose header reads is none.
    pub repairable: bool,
    /// Every map the demo recorded, as the Damaged Demos tab lists them
    /// ([`maps_in`]). The analyzer's own list stops at the damage, so a demo
    /// damaged before its level change has more maps here, and its repair has
    /// more than one to split.
    pub maps: Vec<String>,
    /// The file has no directory: it was cut off before its end, so the
    /// console's `playdemo` refuses it until it is repaired, while `viewdemo`
    /// plays it up to the cut (#1983). Offered Repair then, which can still
    /// fail.
    pub no_directory: bool,
    /// The first hole is that cut, not a gap ahead of it
    /// ([`analysis::repair::FirstHole::cut_at_hole`]): the texts that say
    /// where the file breaks name a cut only then (#1983).
    pub cut_at_hole: bool,
    /// The file lacks the end of a recording that was finished, so a fuller
    /// copy of the demo can bring it back ([`analysis::repair::FirstHole::missing_end`]).
    pub missing_end: bool,
}

/// [`RepairCheck`] of a demo's `bytes`: one read of the file answers all,
/// and one walk of its frames finds the hole both answers need
/// (`is_repairable` is `find_first_hole(..).is_some()`): a large demo cut
/// near its end is walked once, not twice.
fn repair_check(bytes: &[u8]) -> RepairCheck {
    let hole = analysis::repair::find_first_hole(bytes);
    RepairCheck {
        repairable: hole.is_some(),
        maps: maps_in(bytes),
        no_directory: analysis::repair::lost_directory(bytes),
        cut_at_hole: hole.is_some_and(|h| h.cut_at_hole),
        missing_end: hole.is_some_and(|h| h.missing_end),
    }
}

/// Lists the demos in `folder` (and its subfolders when `recursive`) that
/// have a hole, emitting `repair_scan_progress` as it reads them.
#[tauri::command]
pub async fn find_damaged_demos_cmd(
    app_handle: AppHandle,
    state: tauri::State<'_, DemoRepairManager>,
    folder: String,
    recursive: bool,
) -> Result<DamagedList, String> {
    let cancel = Arc::clone(&state.scan_cancel);
    cancel.store(false, Ordering::SeqCst);
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let folder = crate::auditor_folder::as_typed(&folder);
        if let Err(why) = crate::auditor_folder::check(&folder) {
            native::log_markdown(&crate::messages::repair::damaged_scan_failed(&why));
            return Err(why);
        }
        let started = Instant::now();
        native::log_markdown(&crate::messages::repair::damaged_scan_started(
            &folder.display().to_string(),
            recursive,
        ));
        let last = AtomicU32::new(0);
        let mut progress = |done: usize, total: usize, demo: &Path| {
            let now = started.elapsed().as_millis() as u32;
            if done < total && now.saturating_sub(last.load(Ordering::Relaxed)) < PROGRESS_EVERY_MS
            {
                return;
            }
            last.store(now, Ordering::Relaxed);
            // A dropped progress event only leaves the bar a step behind.
            let _ = app_handle.emit(
                "repair_scan_progress",
                serde_json::json!({
                    "done": done,
                    "total": total,
                    "demo": demo.file_name().map(|n| n.to_string_lossy().to_string()),
                }),
            );
        };
        let search = find_damaged_demos(&folder, recursive, &cancel, &mut progress);
        let demos: Vec<DamagedRow> = without_kept_originals(search.damaged)
            .into_iter()
            .map(|demo| DamagedRow {
                maps: maps_of(&demo.path),
                demo,
            })
            .collect();
        for demo in &search.unread {
            native::log_markdown(&crate::messages::repair::damaged_scan_unread(
                demo.path.display(),
                &demo.error,
            ));
        }
        native::log_markdown(&crate::messages::repair::damaged_scan_ended(
            &crate::messages::repair::ScanCounts {
                damaged: demos.len(),
                empty: search.empty.len(),
                bad_start: search.bad_start.len(),
                unread: search.unread.len(),
            },
            &duration_text(started.elapsed().as_secs_f64()),
            cancel.load(Ordering::Relaxed),
        ));
        Ok(DamagedList {
            demos,
            empty: search.empty,
            bad_start: search.bad_start,
            unread: search.unread,
        })
    }))
    .await
}

#[tauri::command]
pub fn cancel_damaged_scan(state: tauri::State<'_, DemoRepairManager>) -> Result<(), String> {
    state.scan_cancel.store(true, Ordering::SeqCst);
    Ok(())
}

/// Repairs the demo at `path`, writing `<name>_repaired.dem` next to it, and
/// emits `repair_progress` (`{ path, progress: RepairProgress }`) as it goes:
/// at most every [`PROGRESS_EVERY_MS`], and always at a new step.
/// [`cancel_demo_repair`] stops it; nothing is written then.
#[tauri::command]
pub async fn repair_demo_cmd(
    app_handle: AppHandle,
    state: tauri::State<'_, DemoRepairManager>,
    path: String,
) -> Result<RepairResult, RepairCmdError> {
    let Some(cancel) = state.claim(&path) else {
        let shown = Path::new(&path).display().to_string();
        native::log_markdown(&crate::messages::repair::already_repairing_log(&shown));
        return Err(RepairCmdError::already_running(&shown));
    };
    let key = path.clone();
    let result = crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        repair_with_events(&app_handle, Path::new(&path), &cancel)
    }))
    .await;
    state.release(&key);
    result.map_err(RepairCmdError::from)
}

/// The [`RepairCheck`] of the demo at `path`: whether a repair would find a
/// hole to cut out, and every map it recorded. The Master Queue and the Demo
/// Analyzer ask before they offer Repair on a demo the analyzer flags as
/// damaged, since damage inside a frame whose header reads is not a hole, and
/// for Repair & Split, since their own map list stops at the damage. Reads
/// the whole file once, off the main thread.
#[tauri::command]
pub async fn demo_repairable(path: String) -> Result<RepairCheck, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let path = Path::new(&path);
        std::fs::read(path)
            .map(|bytes| repair_check(&bytes))
            .map_err(|e| crate::messages::repair::cannot_read(&path.display().to_string(), e))
    }))
    .await
}

/// Of `paths`, the demos cut off before their end: their directory doesn't
/// read, so the console's `playdemo` refuses them until they are repaired,
/// while `viewdemo` plays each up to its cut (#1983). Asked before a batch
/// and a preview, which offer to repair them first. Reads each file's header and
/// directory only, off the main thread; logs how many it found, and each
/// demo it could not read.
#[tauri::command]
pub async fn demos_without_directory(paths: Vec<String>) -> Result<Vec<CutOffDemo>, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let started = Instant::now();
        let check = cut_off_among(&paths);
        for (path, err) in &check.unreadable {
            native::log_markdown(&crate::messages::repair::cut_off_check_unreadable(
                path, err,
            ));
        }
        native::log_markdown(&crate::messages::repair::cut_off_check_ended(
            paths.len(),
            check.found.len(),
            check.unreadable.len(),
            &duration_text(started.elapsed().as_secs_f64()),
        ));
        Ok(check.found)
    }))
    .await
}

/// A demo cut off before its end, for the ask before a batch or a preview.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct CutOffDemo {
    pub path: String,
    /// It lacks the end of a recording that was finished, so a new copy of
    /// the demo can bring it back ([`missing_end_in`]).
    pub missing_end: bool,
}

/// What [`cut_off_among`] found.
#[derive(Debug, Default, PartialEq)]
struct CutOffCheck {
    /// The demos with no directory.
    found: Vec<CutOffDemo>,
    /// The demos that could not be read, with why: no answer either way, and
    /// whether one is there at all is the missing-demo check's.
    unreadable: Vec<(String, String)>,
}

/// The paths in `paths` whose demo has no directory, each once, and those
/// that could not be read.
fn cut_off_among(paths: &[String]) -> CutOffCheck {
    let mut seen = std::collections::HashSet::new();
    let mut check = CutOffCheck::default();
    for path in paths.iter().filter(|p| seen.insert(repair_key(p))) {
        let file = Path::new(path);
        let missing_end =
            lost_directory_in(file).and_then(|lost| lost.then(|| missing_end_in(file)).transpose());
        match missing_end {
            Ok(Some(missing_end)) => check.found.push(CutOffDemo {
                path: path.clone(),
                missing_end,
            }),
            Ok(None) => {}
            Err(err) => check.unreadable.push((path.clone(), err.to_string())),
        }
    }
    check
}

/// Stops the running repair of the demo at `path`, at its next check.
#[tauri::command]
pub fn cancel_demo_repair(
    state: tauri::State<'_, DemoRepairManager>,
    path: String,
) -> Result<(), String> {
    if let Some(flag) = lock_or_recover(&state.repairs).get(&repair_key(&path)) {
        flag.store(true, Ordering::SeqCst);
    }
    Ok(())
}

/// Runs one repair with its progress events and activity-log lines.
fn repair_with_events(
    app_handle: &AppHandle,
    path: &Path,
    cancel: &AtomicBool,
) -> Result<RepairResult, String> {
    let shown = path.display().to_string();
    let started = Instant::now();
    native::log_markdown(&crate::messages::repair::repair_started(&shown));
    let last = AtomicU32::new(0);
    let mut last_step = None;
    let mut progress = |p: RepairProgress| {
        let now = started.elapsed().as_millis() as u32;
        if last_step == Some(p.step)
            && p.fraction < 1.0
            && now.saturating_sub(last.load(Ordering::Relaxed)) < PROGRESS_EVERY_MS
        {
            return;
        }
        last_step = Some(p.step);
        last.store(now, Ordering::Relaxed);
        // A dropped progress event only leaves the bar a step behind.
        let _ = app_handle.emit(
            "repair_progress",
            serde_json::json!({ "path": shown, "progress": p }),
        );
    };
    let is_cancelled = || cancel.load(Ordering::Relaxed);
    let outcome = repair_file(
        path,
        RepairHooks {
            progress: &mut progress,
            is_cancelled: &is_cancelled,
        },
    );
    let took = duration_text(started.elapsed().as_secs_f64());
    let result = match outcome {
        Err(_) if cancel.load(Ordering::Relaxed) => {
            native::log_markdown(&crate::messages::repair::repair_cancelled(&shown, &took));
            RepairResult::plain(RepairVerdict::Cancelled)
        }
        Err(e) => {
            native::log_markdown(&crate::messages::repair::repair_failed(&shown, &e, &took));
            return Err(e);
        }
        Ok(FileRepair::NotDamaged) => {
            native::log_markdown(&crate::messages::repair::repair_not_damaged(&shown, &took));
            RepairResult::plain(RepairVerdict::NotDamaged)
        }
        Ok(FileRepair::Refused { report, reasons }) => {
            let reasons: Vec<String> = reasons
                .iter()
                .map(hl_demo_auditor::messages::refusal)
                .collect();
            native::log_markdown(&crate::messages::repair::repair_refused(
                &shown, &reasons, &took,
            ));
            RepairResult {
                reasons,
                ..RepairResult::from_report(RepairVerdict::Refused, &report)
            }
        }
        Ok(FileRepair::Repaired {
            path: written,
            report,
        }) => {
            native::forget_analysis(&written);
            native::log_markdown(&crate::messages::repair::repair_done(
                &shown,
                &written.display().to_string(),
                &report,
                &took,
            ));
            RepairResult {
                written: Some(written.to_string_lossy().to_string()),
                ..RepairResult::from_report(RepairVerdict::Repaired, &report)
            }
        }
    };
    Ok(result)
}

/// The damaged demos found, without the originals an in-place convert kept
/// (#1553): one has the same holes as its converted demo, which is listed,
/// so once is enough.
fn without_kept_originals(found: Vec<DamagedDemo>) -> Vec<DamagedDemo> {
    found
        .into_iter()
        .filter(|demo| !native::patch::protocol47_files::kept::is_kept_original(&demo.path))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The front end tells a repair turned away because one of the same demo
    /// runs from one that failed by the flag alone (#1974).
    #[test]
    fn a_repair_already_running_is_told_apart_from_a_failure() {
        let busy = serde_json::to_value(RepairCmdError::already_running("C:\\d\\a.dem")).unwrap();
        assert_eq!(busy["already_running"], true);
        assert_eq!(busy["message"], "C:\\d\\a.dem is already being repaired");
        let failed = serde_json::to_value(RepairCmdError::from("no read".to_string())).unwrap();
        assert_eq!(failed["already_running"], false);
        assert_eq!(failed["message"], "no read");
    }

    /// A kept original beside its converted demo is left out; the
    /// converted demo, and a protocol-47 demo that only has a `_p47` name,
    /// stay listed.
    #[test]
    fn the_damaged_list_leaves_out_kept_originals() {
        let dir = std::env::temp_dir().join(format!("repair_kept_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p48 = fixture();
        let p47 = native::patch::protocol47::with_protocol_swapped(&p48).unwrap();
        std::fs::write(dir.join("match.dem"), &p48).unwrap();
        std::fs::write(dir.join("match_p47.dem"), &p47).unwrap();
        std::fs::write(dir.join("alone_p47.dem"), &p47).unwrap();
        let row = |name: &str| DamagedDemo {
            path: dir.join(name),
            size_bytes: 1,
            first_hole: analysis::repair::FirstHole {
                after_secs: 0.0,
                byte_offset: 0,
                bytes_unread: 0,
                no_directory: false,
                cut_at_hole: false,
                all_there: false,
                wrong_address: false,
                missing_end: false,
            },
            repaired: None,
        };
        let left: Vec<PathBuf> = without_kept_originals(vec![
            row("match.dem"),
            row("match_p47.dem"),
            row("alone_p47.dem"),
        ])
        .into_iter()
        .map(|d| d.path)
        .collect();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(left, vec![dir.join("match.dem"), dir.join("alone_p47.dem")]);
    }

    #[test]
    fn a_demo_is_repaired_by_one_job_at_a_time_however_its_path_is_spelt() {
        let manager = DemoRepairManager::default();
        let first = manager.claim(r"C:\demos\m1_h1.dem").expect("free");
        assert!(manager.claim("c:/Demos/M1_H1.dem").is_none());
        assert!(manager.claim(r"C:\demos\m3_h2.dem").is_some());
        manager.release("c:/Demos/M1_H1.dem");
        assert!(!first.load(Ordering::SeqCst));
        assert!(manager.claim(r"C:\demos\m1_h1.dem").is_some());
    }

    fn fixture() -> Vec<u8> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../test-fixtures/ci_fixture.dem"
        );
        std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    /// A server info as a level change writes it: `maps/<map>.bsp` where
    /// `quick_maps` looks for it.
    fn server_info(map: &str) -> Vec<u8> {
        let mut b = vec![11];
        b.extend_from_slice(&48i32.to_le_bytes());
        b.extend_from_slice(&[0; 4 + 4 + 16]);
        b.extend_from_slice(&[32, 4, 1]);
        b.extend_from_slice(b"dod\0My Server\0");
        b.extend_from_slice(format!("maps/{map}.bsp\0").as_bytes());
        b
    }

    #[test]
    fn a_demo_damaged_before_its_level_change_lists_the_maps_after_it() {
        let mut bytes = fixture();
        let first = maps_in(&bytes);
        assert_eq!(first.len(), 1, "the fixture records one map");
        // Damage mid-file, then a level change to another map after it: the
        // analyzer's parse stops at the damage and never sees that map.
        let at = bytes.len() / 2;
        bytes[at..at + 300_000].fill(0xEE);
        let change = server_info("dod_flash");
        let later = at + 400_000;
        bytes[later..later + change.len()].copy_from_slice(&change);
        let check = repair_check(&bytes);
        assert!(check.repairable);
        assert_eq!(check.maps, [first[0].as_str(), "dod_flash"]);
        // A healthy demo: nothing to repair, its one map.
        assert_eq!(
            repair_check(&fixture()),
            RepairCheck {
                repairable: false,
                maps: first,
                no_directory: false,
                cut_at_hole: false,
                missing_end: false,
            }
        );
    }

    #[test]
    fn a_demo_cut_off_before_its_end_is_repairable_and_says_why() {
        let whole = fixture();
        let cut = &whole[..whole.len() / 3];
        let check = repair_check(cut);
        assert!(check.repairable && check.no_directory, "{check:?}");
        assert_eq!(
            check.repairable,
            hl_demo_auditor::repair::is_repairable(cut)
        );
        assert!(check.cut_at_hole && check.missing_end, "{check:?}");
        assert_eq!(check.maps, maps_in(&whole));
    }

    /// A gap in a file that also lost its directory: no directory, but the
    /// first hole is the gap, so the texts name a gap there, not a cut (#1983).
    #[test]
    fn a_gap_in_a_file_cut_off_later_is_not_said_to_be_the_cut() {
        let mut bytes = fixture();
        let at = bytes.len() / 3;
        bytes[at..at + 300_000].fill(0xEE);
        let cut = &bytes[..bytes.len() * 2 / 3];
        let check = repair_check(cut);
        assert!(check.repairable && check.no_directory, "{check:?}");
        assert_eq!(
            check.repairable,
            hl_demo_auditor::repair::is_repairable(cut)
        );
        // The end it lost is missing all the same.
        assert!(!check.cut_at_hole && check.missing_end, "{check:?}");
    }

    #[test]
    fn only_the_demos_cut_off_before_their_end_are_listed() {
        let scratch = crate::test_support::Scratch::new("cut_off_demos");
        let whole = fixture();
        let fine = scratch.path().join("fine.dem");
        let cut = scratch.path().join("cut.dem");
        std::fs::write(&fine, &whole).unwrap();
        std::fs::write(&cut, &whole[..whole.len() / 2]).unwrap();
        // The game crashed while recording: no directory offset yet.
        let crashed = scratch.path().join("crashed.dem");
        let mut unfinished = whole[..whole.len() / 2].to_vec();
        unfinished[540..544].fill(0);
        std::fs::write(&crashed, &unfinished).unwrap();
        let paths: Vec<String> = [&fine, &cut, &cut, &crashed]
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        let check = cut_off_among(&paths);
        let found = |demo: &std::path::Path, missing_end| CutOffDemo {
            path: demo.to_string_lossy().to_string(),
            missing_end,
        };
        assert_eq!(check.found, [found(&cut, true), found(&crashed, false)]);
        assert!(check.unreadable.is_empty(), "{check:?}");
    }

    #[test]
    fn a_demo_that_cannot_be_read_is_counted_not_dropped() {
        let scratch = crate::test_support::Scratch::new("cut_off_unreadable");
        let gone = scratch
            .path()
            .join("gone.dem")
            .to_string_lossy()
            .to_string();
        let check = cut_off_among(std::slice::from_ref(&gone));
        assert!(check.found.is_empty());
        assert_eq!(check.unreadable.len(), 1, "{check:?}");
        assert_eq!(check.unreadable[0].0, gone);
    }

    /// `monday-wsod25_r07_m1_h2.dem` (3 maps, its first break at 11:58,
    /// before the level change), from `DOD_DAMAGED_MULTIMAP_DEMO` or the PRE
    /// install's `dod` folder: the check finds the break and all three maps.
    #[test]
    #[ignore = "needs a demo damaged before its level change (DOD_DAMAGED_MULTIMAP_DEMO or the PRE install)"]
    fn a_real_demo_damaged_before_its_level_change_lists_all_its_maps() {
        let path = std::env::var_os("DOD_DAMAGED_MULTIMAP_DEMO")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(
                    r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life - PRE-Anniversary for Movies\dod\monday-wsod25_r07_m1_h2.dem",
                )
            });
        let started = Instant::now();
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let check = repair_check(&bytes);
        eprintln!(
            "{}: {:?} in {:.2} s",
            path.display(),
            check,
            started.elapsed().as_secs_f64()
        );
        assert!(check.repairable);
        assert_eq!(check.maps.len(), 3, "{:?}", check.maps);
    }
}
