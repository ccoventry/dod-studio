//! The WAD files a demo's map needs and the game lacks (#1592,
//! `native::maps::map_wads`), for the checks before Review, Launch Preview
//! and a capture batch, and getting them into the game folder's `_addon`
//! (`native::maps::wad_fetch`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::map_builds_manager::game_root;
use native::maps::map_wads;
use native::maps::wad_fetch::{self, WadSource, WadSources, WadStep};
use native::utils::download::{Control, STALL_LIMIT};
use serde::Serialize;

/// A demo whose map the game would stop on.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DemoMissingWads {
    pub demo_path: String,
    pub demo_name: String,
    pub map_name: String,
    pub wads: Vec<String>,
}

/// The demos of `demo_paths` whose map is missing a WAD the game opens, for
/// a launch of the install `game_path` points at. Reads each demo's header
/// and each map's entity and texture headers; writes nothing.
#[tauri::command]
pub async fn demo_missing_wads(
    demo_paths: Vec<String>,
    game_path: String,
) -> Result<Vec<DemoMissingWads>, String> {
    let root = game_root(&game_path)?;
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let demos: Vec<PathBuf> = demo_paths.iter().map(PathBuf::from).collect();
        Ok(map_wads::demos_missing_wads(&demos, &root)
            .into_iter()
            .map(|found| DemoMissingWads {
                demo_name: found
                    .demo
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                demo_path: found.demo.to_string_lossy().into_owned(),
                map_name: found.map_name,
                wads: found.wads,
            })
            .collect())
    }))
    .await
}

/// One WAD's outcome.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WadResult {
    pub name: String,
    /// `mirror` | `copy` | `alreadyThere`, or absent when it failed.
    pub source: Option<&'static str>,
    /// The URL or file it came from.
    pub from: Option<String>,
    pub installed_path: Option<String>,
    pub error: Option<String>,
    /// Left out because the Cancel was pressed (#1616): the frontend says so
    /// once rather than toasting each as a failure.
    pub cancelled: bool,
}

fn wad_result(
    name: &str,
    result: Result<wad_fetch::WadOutcome, wad_fetch::GetWadError>,
) -> WadResult {
    match result {
        Ok(outcome) => {
            let (source, from) = match outcome.source {
                WadSource::Mirror(url) => ("mirror", Some(url)),
                WadSource::Copy(path) => ("copy", Some(path.to_string_lossy().into_owned())),
                WadSource::AlreadyThere => ("alreadyThere", None),
            };
            WadResult {
                name: name.to_string(),
                source: Some(source),
                from,
                installed_path: Some(outcome.installed.to_string_lossy().into_owned()),
                error: None,
                cancelled: false,
            }
        }
        Err(e) => WadResult {
            name: name.to_string(),
            source: None,
            from: None,
            installed_path: None,
            cancelled: e == wad_fetch::GetWadError::Cancelled,
            error: Some(e.to_string()),
        },
    }
}

/// One `wad_download_progress` event. `step` is `"downloading"` or
/// `"copying"`; `index` counts from 1.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WadProgress {
    pub wad: String,
    pub index: usize,
    pub count: usize,
    pub step: &'static str,
    pub done: u64,
    pub total: Option<u64>,
}

/// The `job` of the last Get WADs the Cancel was pressed on. A job id the
/// frontend makes, not a flag reset at the start, so a Cancel pressed before
/// the download reached the backend still counts (#1616).
static CANCELLED_JOB: AtomicU64 = AtomicU64::new(0);

/// Stops the Get WADs `job`: the WAD being fetched stops at once, and the
/// rest are left out. A job that already ended is not touched.
#[tauri::command]
pub fn cancel_wad_download(job: u64) {
    CANCELLED_JOB.store(job, Ordering::SeqCst);
}

/// Puts each of `wads` into the `_addon` folder of the install `game_path`
/// points at: from the map mirror, else copied from another Half-Life install
/// on this PC. Writes only `<game folder>_addon\<name>.wad`, never over a
/// file there. Only ever reached from a click.
///
/// Sends `wad_download_progress` ([`WadProgress`]) at most every ~33 ms per
/// WAD, and its last count. A mirror that sends nothing for
/// [`STALL_LIMIT`] counts as failing; [`cancel_wad_download`] with the same
/// `job` stops it, each WAD left out answering with the cancel's error.
#[tauri::command]
pub async fn get_missing_wads(
    app: tauri::AppHandle,
    wads: Vec<String>,
    game_path: String,
    job: u64,
) -> Result<Vec<WadResult>, String> {
    use tauri::Emitter;
    let root = game_root(&game_path)?;
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        // This install first: its other game folders (a movie copy such as
        // `dod_movies`) often hold a WAD its `dod` lacks.
        let installs = std::iter::once(root.clone())
            .chain(
                native::sys::installs::find(Some(Path::new(&game_path)))
                    .into_iter()
                    .map(|i| PathBuf::from(i.path)),
            )
            .collect();
        let sources = WadSources {
            mirror: native::maps::DEFAULT_MIRROR.to_string(),
            installs,
        };
        let addon = native::shared::paths::addon_dir(&root);
        let count = wads.len();
        let mut meters: Vec<crate::download_progress::DownloadMeter> =
            (0..count).map(|_| Default::default()).collect();
        let mut emit = |index: usize, step: WadStep| {
            let (name, chunk, total) = match step {
                WadStep::Downloaded { chunk, total } => ("downloading", chunk, total),
                WadStep::Copied { chunk, total } => ("copying", chunk, total),
            };
            let Some(meter) = meters.get_mut(index) else {
                return;
            };
            let due = meter.chunk(chunk, total, std::time::Instant::now());
            let done = meter.progress();
            // The last chunk always goes out, so the bar ends full.
            if due.is_some() || total.is_some_and(|t| done.downloaded >= t) {
                let _ = app.emit(
                    "wad_download_progress",
                    WadProgress {
                        wad: wads.get(index).cloned().unwrap_or_default(),
                        index: index + 1,
                        count,
                        step: name,
                        done: done.downloaded,
                        total: done.total,
                    },
                );
            }
        };
        let is_cancelled = || CANCELLED_JOB.load(Ordering::SeqCst) == job;
        let control = Control {
            stall: STALL_LIMIT,
            is_cancelled: &is_cancelled,
        };
        let results = wad_fetch::get_wads(&wads, &addon, &sources, control, &mut emit);
        Ok(wads
            .iter()
            .zip(results)
            .map(|(name, result)| wad_result(name, result))
            .collect())
    }))
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_progress_event_is_shaped_as_the_frontend_reads_it() {
        let json = serde_json::to_value(WadProgress {
            wad: "anjou2.wad".into(),
            index: 1,
            count: 2,
            step: "copying",
            done: 100,
            total: Some(200),
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "wad": "anjou2.wad", "index": 1, "count": 2,
                "step": "copying", "done": 100, "total": 200,
            })
        );
    }

    #[test]
    fn a_failed_wad_carries_its_error_and_no_source() {
        let r = wad_result(
            "x.wad",
            Err(wad_fetch::GetWadError::NotAWadName("x".into())),
        );
        assert!(r.source.is_none());
        assert!(r.error.is_some());
        assert!(!r.cancelled);
    }

    #[test]
    fn a_cancelled_wad_says_so_to_the_frontend() {
        let r = wad_result("x.wad", Err(wad_fetch::GetWadError::Cancelled));
        let json = serde_json::to_value(&r).unwrap();
        assert_eq!(json["cancelled"], serde_json::json!(true));
        assert!(r.error.is_some());
    }
}
