// map_manager.rs
// Whether the demos on screen can actually be played, and on the right map.
//
// Kept out of the scan pipeline deliberately. Scanning parses every frame of
// every demo and is the slow, threaded part of loading a folder; this reads the
// 544-byte header of each demo (8 KB more when it has no checksum) and one map
// file per distinct map, so it runs after a scan without slowing it, and a failure here costs a badge rather than the folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use native::maps::build_plan;
use native::maps::map_check::{self, MapStatus};
use native::maps::map_fetch;
use native::maps::map_wads;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapCheckRow {
    pub demo_path: String,
    pub demo_name: String,
    pub map_name: String,
    /// The build the demo was recorded on: the header's, or an HLTV demo's
    /// from its server info (#1539). Absent when the demo states none, such as
    /// a local single-player recording.
    pub expected_checksum: Option<u32>,
    /// The installed map's build, when it is a different one (`wrongBuild`).
    pub installed_checksum: Option<u32>,
    /// A `wrongBuild` demo whose server sent a `client.dll` hash: recorded on
    /// an older release of the game. `false` otherwise.
    pub older_release: bool,
    /// A copy beside the map (`dod_armory_b5.61e9d38d.bsp.bak`) that is the
    /// build the demo wants, for a `wrongBuild` or `missing` row: one click
    /// adds it to Studio's map builds (#1547).
    pub copy_beside: Option<String>,
    /// The user's own `dod_addon\maps\<map>.bsp`, when one is there: the game
    /// plays it, and Studio never puts a build over it (#1547).
    pub addon_file: Option<String>,
    /// `ok` | `fromLibrary` (plays on `expectedChecksum` from Studio's map
    /// builds, #1547) | `wrongBuild` | `missing` | `unverifiable` |
    /// `unreadableMap` | `unreadableDemo`
    pub state: String,
    pub detail: String,
    /// The WAD files the map names that the game opens and can't find
    /// (#1592): it stops with a Fatal Error loading the map. Empty when the
    /// map has them all, embeds every texture, or is missing itself.
    pub missing_wads: Vec<String>,
    /// Whether the demo can be played at all.
    pub playable: bool,
}

/// Where maps live for a configured `hl.exe`, or an error a person can act on.
fn maps_dir(game_path: &str) -> Result<PathBuf, String> {
    let exe = Path::new(game_path);
    map_check::maps_dir_for_exe(exe)
        .ok_or_else(|| crate::messages::no_map_folder_beside_exe(game_path))
}

/// Check a list of demos against the maps a launch from Studio plays them
/// on: the installed map, or the build from Studio's map builds it puts in
/// place (#1547, `build_plan::status_for_launch`).
///
/// Map files are read once each however many demos want them, because the
/// checksum walks the whole file and a folder of 400 demos covers maybe twenty
/// maps.
#[tauri::command]
pub async fn check_demo_maps(
    demo_paths: Vec<String>,
    game_path: String,
) -> Result<Vec<MapCheckRow>, String> {
    let dir = maps_dir(&game_path)?;
    let Some(root) = Path::new(&game_path).parent().map(Path::to_path_buf) else {
        return Err(crate::messages::no_map_folder_beside_exe(&game_path));
    };

    tokio::task::spawn_blocking(move || {
        let present_wads = map_wads::wads_in(&map_wads::wad_search_dirs(
            &root,
            &native::shared::paths::game_folder(),
        ));
        let mut seen: HashMap<String, (MapStatus, Option<String>, Option<String>, Vec<String>)> =
            HashMap::new();
        let mut rows = Vec::with_capacity(demo_paths.len());

        for path in demo_paths {
            let p = PathBuf::from(&path);
            let demo_name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path.clone());

            let reference = match map_check::map_reference(&p) {
                Ok(r) => r,
                Err(e) => {
                    rows.push(MapCheckRow {
                        demo_path: path,
                        demo_name,
                        map_name: String::new(),
                        expected_checksum: None,
                        installed_checksum: None,
                        older_release: false,
                        copy_beside: None,
                        addon_file: None,
                        state: "unreadableDemo".to_string(),
                        detail: e,
                        missing_wads: Vec::new(),
                        playable: false,
                    });
                    continue;
                }
            };

            // Keyed on name AND wanted build: two demos of the same map name
            // wanting different builds are genuinely different questions.
            let cache_key = format!(
                "{}:{}",
                reference.map_name,
                reference.expected_checksum.unwrap_or(0)
            );
            let (status, copy_beside, addon_file, missing_wads) = seen
                .entry(cache_key)
                .or_insert_with(|| {
                    let status = build_plan::status_for_launch(&reference, &root);
                    let copy = copy_beside(&status, &reference, &dir);
                    let addon_file = build_plan::users_slot_file(&root, &reference.map_name)
                        .map(|p| p.to_string_lossy().into_owned());
                    let wads = map_wads::launch_map_file(&reference, &status, &root)
                        .map(|file| map_wads::missing_for_map_file(&file, &present_wads))
                        .unwrap_or_default();
                    (status, copy, addon_file, wads)
                })
                .clone();

            let state = match &status {
                MapStatus::Ok { .. } => "ok",
                MapStatus::FromLibrary { .. } => "fromLibrary",
                MapStatus::WrongBuild { .. } => "wrongBuild",
                MapStatus::Missing => "missing",
                MapStatus::Unverifiable => "unverifiable",
                MapStatus::Unreadable { .. } => "unreadableMap",
            };

            let installed_checksum = match &status {
                MapStatus::WrongBuild { found, .. } => Some(*found),
                _ => None,
            };
            rows.push(MapCheckRow {
                demo_path: path,
                demo_name,
                installed_checksum,
                older_release: matches!(status, MapStatus::WrongBuild { .. })
                    && map_check::recorded_on_older_release(&p),
                copy_beside,
                addon_file,
                detail: status.summary(&reference.map_name),
                playable: status.is_playable() && missing_wads.is_empty(),
                missing_wads,
                map_name: reference.map_name,
                expected_checksum: reference.expected_checksum,
                state: state.to_string(),
            });
        }

        rows
    })
    .await
    .map_err(crate::messages::map_check_failed)
}

/// For a demo whose map is missing or another build: a copy beside the
/// installed map that is the demo's build, read-only, for the warning's
/// one-click add. Looks in the maps folder and the addon's.
fn copy_beside(
    status: &MapStatus,
    reference: &map_check::MapReference,
    maps_dir: &Path,
) -> Option<String> {
    if !matches!(status, MapStatus::WrongBuild { .. } | MapStatus::Missing) {
        return None;
    }
    let checksum = reference.expected_checksum?;
    let mut dirs = vec![maps_dir.to_path_buf()];
    if let Some(root) = maps_dir.parent().and_then(Path::parent) {
        dirs.push(native::shared::paths::addon_dir(root).join("maps"));
    }
    native::maps::build_library::copy_beside_with_build(&dirs, &reference.map_name, checksum)
        .map(|p| p.to_string_lossy().into_owned())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapFetchResult {
    pub map_name: String,
    pub installed_path: String,
    pub checksum: u32,
    pub bytes: u64,
    pub already_correct: bool,
    /// Where an existing file was moved to, when one was in the way. Nothing is
    /// ever overwritten in place.
    pub replaced_path: Option<String>,
}

/// Why `download_map` failed, as the banner reads it: the text to show, and
/// whether the user's Cancel caused it (told from the error, not from the
/// banner's own flag, #1650).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MapDownloadError {
    pub message: String,
    pub cancelled: bool,
}

impl From<String> for MapDownloadError {
    fn from(message: String) -> Self {
        Self {
            message,
            cancelled: false,
        }
    }
}

impl From<map_fetch::FetchMapError> for MapDownloadError {
    fn from(e: map_fetch::FetchMapError) -> Self {
        Self {
            message: e.to_string(),
            cancelled: e.is_cancelled(),
        }
    }
}

/// One `map_download_progress` event. `step` is `"downloading"` or
/// `"checking"` (the checksum read and the install).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapDownloadProgress {
    pub map: String,
    pub step: &'static str,
    pub downloaded: u64,
    pub total: Option<u64>,
}

/// The map download job the banner's Cancel was last pressed on (#1616).
static CANCELLED: crate::download_cancel::CancelledJob =
    crate::download_cancel::CancelledJob::new();

/// Stops the map download `job` at once; nothing of it is installed.
#[tauri::command]
pub fn cancel_map_download(job: u64) {
    CANCELLED.cancel(job);
}

/// Download one map and install it, verified against the build the demo wants.
///
/// This writes into the user's game folder and talks to the network, so it is
/// only ever reached from an explicit action — never from a scan, and never as
/// a side effect of starting a capture.
///
/// Sends `map_download_progress` ([`MapDownloadProgress`]) as it goes: bytes
/// at most every ~33 ms, the last count, then the check (#957). A mirror that
/// sends nothing for `STALL_LIMIT` fails it; [`cancel_map_download`] with
/// the same `job` stops it (#1616).
#[tauri::command]
pub async fn download_map(
    app: tauri::AppHandle,
    map_name: String,
    expected_checksum: Option<u32>,
    game_path: String,
    job: u64,
) -> Result<MapFetchResult, MapDownloadError> {
    use tauri::Emitter;
    let dir = maps_dir(&game_path)?;

    tokio::task::spawn_blocking(move || {
        let started = std::time::Instant::now();
        native::log_markdown(&crate::messages::map_download_started(
            &map_name,
            dir.display(),
        ));
        let mut meter = crate::download_progress::DownloadMeter::default();
        let emit = |step: &'static str, p: crate::download_progress::DownloadProgress| {
            let _ = app.emit(
                "map_download_progress",
                MapDownloadProgress {
                    map: map_name.clone(),
                    step,
                    downloaded: p.downloaded,
                    total: p.total,
                },
            );
        };
        let is_cancelled = || CANCELLED.is_cancelled(job);
        let control = native::utils::download::Control {
            stall: native::utils::download::STALL_LIMIT,
            is_cancelled: &is_cancelled,
        };
        let request = map_fetch::MapRequest {
            map_name: &map_name,
            expected: expected_checksum,
            maps_dir: &dir,
            mirror: map_fetch::DEFAULT_MIRROR,
        };
        let result =
            map_fetch::fetch_map_with_progress(&request, control, &mut |step| match step {
                map_fetch::FetchStep::Downloaded { chunk, total } => {
                    if let Some(p) = meter.chunk(chunk, total, std::time::Instant::now()) {
                        emit("downloading", p);
                    }
                }
                map_fetch::FetchStep::Checking => {
                    emit("downloading", meter.progress());
                    emit("checking", meter.progress());
                }
            });
        let ms = started.elapsed().as_millis();
        native::log_markdown(&match &result {
            Ok(o) => crate::messages::map_download_ended(&map_name, o.bytes, ms),
            Err(e) => crate::messages::map_download_stopped(&map_name, e, ms),
        });
        result
            .map(|o| MapFetchResult {
                map_name: o.map_name,
                installed_path: o.installed.to_string_lossy().to_string(),
                checksum: o.checksum,
                bytes: o.bytes,
                already_correct: o.already_correct,
                replaced_path: o.replaced.map(|p| p.to_string_lossy().to_string()),
            })
            .map_err(MapDownloadError::from)
    })
    .await
    .map_err(|e| MapDownloadError::from(crate::messages::map_download_failed(e)))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_download_event_is_shaped_as_the_banner_reads_it() {
        let json = serde_json::to_value(MapDownloadProgress {
            map: "dod_anzio".into(),
            step: "downloading",
            downloaded: 2_100_000,
            total: Some(6_000_000),
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "map": "dod_anzio",
                "step": "downloading",
                "downloaded": 2_100_000,
                "total": 6_000_000,
            })
        );
    }

    #[test]
    fn only_a_cancel_sets_the_cancelled_flag() {
        use map_fetch::FetchMapError;
        let cancelled = MapDownloadError::from(FetchMapError::Cancelled);
        assert!(cancelled.cancelled);
        let failed = MapDownloadError::from(FetchMapError::MirrorNotHttps);
        assert!(!failed.cancelled);
        assert_eq!(failed.message, FetchMapError::MirrorNotHttps.to_string());
        assert!(!MapDownloadError::from("no folder".to_string()).cancelled);
        assert_eq!(
            serde_json::to_value(&cancelled).unwrap(),
            serde_json::json!({ "message": cancelled.message, "cancelled": true })
        );
    }

    #[test]
    fn a_game_path_with_no_map_folder_says_so_rather_than_failing_later() {
        let err = maps_dir("Z:/nowhere/hl.exe").unwrap_err();
        assert!(err.contains("dod/maps"), "{}", err);
    }
}
