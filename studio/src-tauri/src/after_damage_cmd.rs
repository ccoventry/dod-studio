//! The highlights a damaged demo still holds after the damage (#2299), for
//! Highlight Details: `analysis::after_damage`'s try, with its progress events,
//! cancelling and the activity log. The try writes nothing: Repair does.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use analysis::after_damage::{AfterDamage, TryHooks, after_damage};
use analysis::repair::RepairError;
use lock_recover::lock_or_recover;
use native::maps::wall_check::WallMaps;
use native::utils::duration_text::duration_text;
use tauri::{AppHandle, Emitter};

use crate::capture_manager::SerializedStreak;
use crate::messages::after_damage as messages;
use crate::scan_manager::{progress_emit_due, with_facts};

/// The tries asked for and not ended, each with its cancel flag, by the id the
/// page gave it. A cancel can arrive before its try, so either makes the flag.
#[derive(Default)]
pub struct AfterDamageTries {
    flags: Mutex<HashMap<u64, Arc<AtomicBool>>>,
    /// Held by the try that runs: each holds a whole demo's analysis, so they
    /// take turns.
    turn: Arc<Mutex<()>>,
}

impl AfterDamageTries {
    fn flag(&self, try_id: u64) -> Arc<AtomicBool> {
        Arc::clone(lock_or_recover(&self.flags).entry(try_id).or_default())
    }

    fn ended(&self, try_id: u64) {
        lock_or_recover(&self.flags).remove(&try_id);
    }
}

/// What a repair of a damaged demo would add to its list.
#[derive(Debug, Clone, serde::Serialize)]
pub struct FoundAfterDamage {
    /// Frames a second of the repaired demo.
    pub tickrate: f32,
    /// How many maps the repaired demo recorded; the highlights are the first's.
    pub maps: usize,
    /// The highlights with a kill after the damage. For showing only: their
    /// ticks are the repaired demo's, which no file holds.
    pub streaks: Vec<SerializedStreak>,
}

/// Tries a repair of the damaged demo at `path` in memory and lists the
/// highlights it would bring back: those with a kill after `damage_secs`, the
/// demo's `damage.read_up_to_secs`. `None` when nothing after the damage can be
/// read, or [`cancel_highlights_after_damage`] stopped it. Emits
/// `after_damage_progress` (`{ try_id, fraction }`) as it goes, at most every
/// ~33 ms. `game_path` is the game's exe, for the tags that need the map.
#[tauri::command]
pub async fn highlights_after_damage(
    app_handle: AppHandle,
    state: tauri::State<'_, AfterDamageTries>,
    try_id: u64,
    path: String,
    damage_secs: f32,
    game_path: Option<String>,
) -> Result<Option<FoundAfterDamage>, String> {
    let cancel = state.flag(try_id);
    let turn = Arc::clone(&state.turn);
    let result = crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let _turn = lock_or_recover(&turn);
        let mut emit = |fraction: f32| {
            // A dropped progress event only leaves the line a step behind.
            let _ = app_handle.emit(
                "after_damage_progress",
                serde_json::json!({ "try_id": try_id, "fraction": fraction }),
            );
        };
        let maps = WallMaps::new(game_path.as_deref().map(Path::new));
        find_after_damage(Path::new(&path), damage_secs, &maps, &cancel, &mut emit)
    }))
    .await;
    state.ended(try_id);
    result
}

/// Stops the try `try_id`, at its next check.
#[tauri::command]
pub fn cancel_highlights_after_damage(state: tauri::State<'_, AfterDamageTries>, try_id: u64) {
    state.flag(try_id).store(true, Ordering::SeqCst);
}

/// One try, with its activity-log lines; `emit` gets the throttled progress.
fn find_after_damage(
    path: &Path,
    damage_secs: f32,
    maps: &WallMaps,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(f32),
) -> Result<Option<FoundAfterDamage>, String> {
    if cancel.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let started = Instant::now();
    let shown = path.display();
    native::log_markdown(&messages::started(&shown));
    let last_emit = AtomicU32::new(u32::MAX);
    let hooks = TryHooks {
        progress: &mut |fraction| {
            if progress_emit_due(&last_emit, started.elapsed().as_millis() as u32) {
                emit(fraction);
            }
        },
        is_cancelled: &|| cancel.load(Ordering::Relaxed),
    };
    let tried = std::fs::read(path)
        .map_err(|e| crate::messages::repair::cannot_read(&shown.to_string(), e))
        .map(|bytes| after_damage(bytes, damage_secs, hooks));
    let took = duration_text(started.elapsed().as_secs_f64());
    let found = match tried {
        Err(e) => {
            native::log_markdown(&messages::failed(&shown, &e, &took));
            return Err(e);
        }
        Ok(Err(RepairError::Cancelled)) => {
            native::log_markdown(&messages::cancelled(&shown, &took));
            None
        }
        Ok(Err(e)) => {
            native::log_markdown(&messages::failed(&shown, &e, &took));
            None
        }
        Ok(Ok(AfterDamage::Unreadable)) => {
            native::log_markdown(&messages::unreadable(&shown, &took));
            None
        }
        Ok(Ok(AfterDamage::Read {
            analysis,
            highlights,
        })) => {
            let (tickrate, rows) = native::patch::rows_to_show(path, &analysis, &highlights);
            native::log_markdown(&messages::found(&shown, rows.len(), &took));
            let map = maps.of(path, &analysis);
            let streaks = rows
                .into_iter()
                .map(|row| with_facts(row, &analysis, map.as_deref()))
                .collect();
            Some(FoundAfterDamage {
                tickrate,
                maps: analysis.state.signon_maps.len(),
                streaks,
            })
        }
    };
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    /// The fixture with 300 KB of it overwritten in the middle, between its
    /// first highlight and its second.
    fn damaged_fixture(scratch: &Scratch) -> std::path::PathBuf {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-fixtures/ci_fixture.dem");
        let mut bytes =
            std::fs::read(&fixture).unwrap_or_else(|e| panic!("{}: {e}", fixture.display()));
        let at = bytes.len() / 2;
        bytes[at..at + 300_000].fill(0xEE);
        let path = scratch.path().join("damaged.dem");
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// A try of the demo at `path` with this `cancel` flag, which `emit` can set.
    fn try_it(
        path: &Path,
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(f32),
    ) -> Result<Option<FoundAfterDamage>, String> {
        let (_, analysis) = native::patch::scan_demo_for_highlights_with_analysis(path)
            .map_err(|e| e.to_string())?;
        let damage = analysis.demo_info.damage.expect("damaged");
        find_after_damage(
            path,
            damage.read_up_to_secs,
            &WallMaps::default(),
            cancel,
            emit,
        )
    }

    #[test]
    fn the_rows_after_the_damage_have_their_facts_and_nothing_a_batch_could_use() {
        let scratch = Scratch::new("after_damage");
        let path = damaged_fixture(&scratch);
        let found = try_it(&path, &AtomicBool::new(false), &mut |_| {})
            .unwrap()
            .expect("it resumes");
        assert_eq!(found.maps, 1);
        assert_eq!(found.streaks.len(), 2);
        for streak in &found.streaks {
            assert_eq!(streak.shots.len(), streak.kills.len());
            assert_eq!(streak.source_key, None);
            assert!(streak.frame_times.is_empty());
        }
        let written: Vec<_> = std::fs::read_dir(scratch.path()).unwrap().collect();
        assert_eq!(written.len(), 1, "the try writes no file");
    }

    #[test]
    fn a_try_cancelled_on_its_way_finds_nothing() {
        let scratch = Scratch::new("after_damage_cancelled");
        let path = damaged_fixture(&scratch);
        let cancel = AtomicBool::new(false);
        let found = try_it(&path, &cancel, &mut |_| {
            cancel.store(true, Ordering::SeqCst);
        });
        assert!(found.unwrap().is_none());
    }

    #[test]
    fn a_missing_file_is_an_error_that_names_it() {
        let scratch = Scratch::new("after_damage_missing");
        let missing = scratch.path().join("gone.dem");
        let maps = WallMaps::default();
        let gone = find_after_damage(&missing, 1.0, &maps, &AtomicBool::new(false), &mut |_| {});
        assert!(gone.unwrap_err().contains("gone.dem"));
    }

    #[test]
    fn a_cancel_before_its_try_still_stops_it_and_no_other() {
        let tries = AfterDamageTries::default();
        tries.flag(7).store(true, Ordering::SeqCst);
        assert!(tries.flag(7).load(Ordering::SeqCst));
        assert!(!tries.flag(8).load(Ordering::SeqCst));
        tries.ended(7);
        tries.ended(8);
        assert!(lock_or_recover(&tries.flags).is_empty());
    }
}
