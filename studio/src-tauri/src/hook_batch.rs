//! The Studio half of a batch that seeks (#434, step 3): when a batch can run
//! from the hook DLL on the original demos, writes the hook's batch file in
//! place of patching each demo. `native::patch::runtime_batch` builds the
//! file; goldsrc-hooks `batch.rs` runs it. Before the file: highlights with
//! no demo-player times get them from a fresh read of their demo
//! (`viewdemo_refresh`). A demo on another drive than the game plays where it
//! is, by its full path, when the hook DLL can open it that way (#779); for
//! an older DLL it is copied into the game's folder for the batch
//! (`source_copies`). A demo over the engine's entity limit plays from its
//! trimmed copy (`trimmed_demos`, #207), and a protocol-47 demo, which
//! `viewdemo` refuses, from its converted copy (`protocol48_demos`, #1549).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use native::patch::runtime_batch::RuntimeBatch;
use native::patch::{CaptureStreak, PatchJob, PatcherConfig};
use tauri::Emitter;

/// The batch file, beside Studio's other files in AppData.
fn batch_file_path() -> PathBuf {
    native::shared::paths::get_appdata_dir().join("dodstudio_batch.txt")
}

/// The game folder for `config` (`dod`, or the Game Folder setting, #402).
fn dod_dir(config: &PatcherConfig) -> Result<PathBuf, String> {
    native::shared::paths::mod_dir_for_exe(Path::new(&config.game_path))
        .ok_or_else(|| crate::messages::hook_batch::game_path_has_no_folder(&config.game_path))
}

/// [`fill_viewdemo_times`] before a capture batch, with a status line per
/// demo in the Capture footer. A demo that still yields none is left as it is:
/// `prepare` then says so and the batch is patched.
pub fn refresh_viewdemo_times(app: &tauri::AppHandle, streaks: &mut [CaptureStreak]) {
    fill_viewdemo_times(streaks, |name, i, total| {
        let _ = app.emit(
            "capture_status",
            serde_json::json!({
                "running": true,
                "stage": "reading_again",
                "index": i,
                "total": total,
                "status": crate::messages::reading_demo_again(name, i + 1, total),
            }),
        );
    });
}

/// Reads again every demo whose highlights have kills but no demo-player
/// times (a project saved before they existed), and fills them in, one
/// demo at a time. `reading(name, index, total)` is told before each demo.
pub fn fill_viewdemo_times(streaks: &mut [CaptureStreak], reading: impl Fn(&str, u32, u32)) {
    use native::patch::viewdemo_refresh::{demos_needing_times, fill_times};
    let demos = demos_needing_times(streaks);
    let total = demos.len() as u32;
    for (i, demo) in demos.iter().enumerate() {
        let name = Path::new(demo)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| demo.clone());
        reading(&name, i as u32, total);
        match native::patch::scan_demo_for_highlights(Path::new(demo)) {
            Ok((_, fresh, ..)) => {
                let filled = fill_times(streaks, demo, &fresh);
                native::log_markdown(&crate::messages::preview::read_again_filled(&name, filled));
            }
            Err(e) => native::log_markdown(&crate::messages::preview::read_again_failed(&name, e)),
        }
    }
}

/// Writes the hook's batch file for `jobs` and returns it with the copies it
/// plays from, or says why this batch has to be patched instead. Nothing is
/// copied for a batch that then can't run this way. A demo in `trimmed` (the
/// original's path to the copy that plays: trimmed, #207, or converted from
/// protocol 47, #1549, `protocol48_demos::plays_from`) is played from the copy.
pub fn prepare(
    jobs: &[PatchJob],
    streaks: &[CaptureStreak],
    config: &PatcherConfig,
    trimmed: &HashMap<String, PathBuf>,
) -> Result<RuntimeBatch, String> {
    prepare_as(jobs, streaks, config, trimmed, batch_file_path(), |text| {
        text
    })
}

/// [`prepare`] for Watch in Game (#2113): the same batch without its
/// recording lines (`native::patch::watch_batch::watch_file`), in a file of
/// its own, so a watch never overwrites a capture's.
pub fn prepare_watch(
    jobs: &[PatchJob],
    streaks: &[CaptureStreak],
    config: &PatcherConfig,
    trimmed: &HashMap<String, PathBuf>,
) -> Result<RuntimeBatch, String> {
    let path = native::shared::paths::get_appdata_dir().join(native::patch::watch_batch::FILE_NAME);
    prepare_as(jobs, streaks, config, trimmed, path, |text| {
        native::patch::watch_batch::watch_file(&text)
    })
}

/// [`prepare`], writing to `path` the batch file `shape` makes of a
/// capture's.
fn prepare_as(
    jobs: &[PatchJob],
    streaks: &[CaptureStreak],
    config: &PatcherConfig,
    trimmed: &HashMap<String, PathBuf>,
    path: PathBuf,
    shape: impl FnOnce(String) -> String,
) -> Result<RuntimeBatch, String> {
    if let Some(why) = native::patch::seek_route::cannot_seek(config) {
        return Err(why.to_string());
    }
    let dll = config
        .goldsrc_hooks_dll()
        .ok_or_else(|| native::patch::seek_route::CannotSeek::NoHookDll.to_string())?;
    let other_drives = native::preview_in_place::hook_plays_other_drives(&dll);
    let dod_dir = dod_dir(config)?;
    // What the game opens for each demo: its trimmed copy, or itself.
    let played = |demo: &str| -> String {
        trimmed
            .get(demo)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| demo.to_string())
    };
    let played_demos: Vec<String> = jobs
        .iter()
        .filter(|j| !j.blocks.is_empty())
        .map(|j| played(&j.source_demo))
        .collect();
    let demos: Vec<&str> = played_demos.iter().map(String::as_str).collect();
    let swept = native::patch::source_copies::remove_stale(&dod_dir);
    if swept > 0 {
        native::log_markdown(&crate::messages::preview::stale_demo_copies_removed(
            swept,
            dod_dir.display(),
        ));
    }
    let copies = native::patch::source_copies::plan(&dod_dir, demos.iter().copied(), other_drives)
        .map_err(crate::messages::failed_to_copy_demos_for_batch)?;
    // Demos on another drive the hook opens by their full path.
    let mut in_place: Vec<&str> = Vec::new();
    if other_drives {
        for &demo in &demos {
            let path = Path::new(demo);
            if !in_place.contains(&demo)
                && !copies.iter().any(|c| c.source.as_path() == path)
                && native::preview_in_place::viewdemo_arg(&dod_dir, path).is_none()
            {
                in_place.push(demo);
            }
        }
    }
    // Keyed by the original, as the batch file's jobs are: a copy beside
    // the game of what it plays, else the trimmed copy itself.
    let play_as: HashMap<String, PathBuf> = jobs
        .iter()
        .filter(|j| !j.blocks.is_empty())
        .filter_map(|j| {
            let plays = PathBuf::from(played(&j.source_demo));
            let target = copies
                .iter()
                .find(|c| c.source == plays)
                .map(|c| c.copy.clone())
                .or_else(|| trimmed.get(&j.source_demo).cloned())?;
            Some((j.source_demo.clone(), target))
        })
        .collect();
    // The file first: a batch that can't run this way copies nothing.
    let text = native::patch::runtime_batch::batch_file_playing(
        jobs,
        streaks,
        config.decal_flush,
        &play_as,
        // OBS records in real time: each clip waits for it to start (#1109).
        config.capture_mode == native::patch::CaptureMode::Obs,
    )
    .map(shape)?;
    if !copies.is_empty() {
        let needed: u64 = copies.iter().map(|c| c.bytes).sum();
        let free = native::sys::disk::get_available_bytes(&dod_dir);
        native::patch::source_copies::space_check(free, needed)
            .map_err(crate::messages::failed_to_copy_demos_for_batch)?;
        native::patch::source_copies::copy_all(&copies)
            .map_err(crate::messages::failed_to_copy_demos_for_batch)?;
    }
    // Last, so a copy made just now is there to look at (#1978).
    let text = native::patch::handed_demos::batch_with_checks(&text);
    let batch = RuntimeBatch::new(path, &text);
    if let Err(e) = std::fs::write(&batch.file, text) {
        native::patch::source_copies::remove_all(copies.iter().map(|c| c.copy.as_path()));
        return Err(crate::messages::preview::could_not_write_batch_file(
            batch.file.display(),
            e,
        ));
    }
    native::log_markdown(&crate::messages::preview::seek_between_clips_batch(
        batch.file.display(),
    ));
    for demo in &in_place {
        native::log_markdown(&crate::messages::preview::demo_played_in_place(
            Path::new(demo).display(),
        ));
    }
    Ok(RuntimeBatch {
        source_copies: copies.into_iter().map(|c| c.copy).collect(),
        other_drives_in_place: !in_place.is_empty(),
        // `reuse_game` is the caller's to set, for a batch in the open game
        // (#725).
        ..batch
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #2273: Watch in Game refused a highlight from a project saved before
    /// the demo-player times existed. A fresh read fills them in, and a
    /// highlight that has them has nothing read.
    #[test]
    fn a_highlight_from_an_old_project_gets_its_demo_player_times() {
        let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-fixtures/ci_fixture.dem");
        let (_, mut streaks, ..) = native::patch::scan_demo_for_highlights(&demo).unwrap();
        streaks.truncate(1);
        let times = streaks[0].viewdemo_times.clone();
        assert!(times.iter().any(|t| *t > 0.0), "{times:?}");
        let told = std::cell::RefCell::new(Vec::new());
        let fill = |streaks: &mut [CaptureStreak]| {
            fill_viewdemo_times(streaks, |name, i, total| {
                told.borrow_mut().push((name.to_string(), i, total));
            });
        };

        fill(&mut streaks);
        assert!(told.borrow().is_empty());
        streaks[0].viewdemo_times.clear();
        fill(&mut streaks);
        assert_eq!(streaks[0].viewdemo_times, times);
        assert_eq!(told.take(), [("ci_fixture.dem".to_string(), 0, 1)]);
    }
}
