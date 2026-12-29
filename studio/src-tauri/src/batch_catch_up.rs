// batch_catch_up.rs
// Catching up on a capture batch Studio stopped watching (#545, part 2).
//
// A batch keeps running after Studio closes (the hook holds the schedule), but
// the end-of-batch take check that marks highlights Captured ran in Studio.
// Such a batch leaves its manifest at outcome "planned". On the next start,
// Studio checks those batches' takes on disk the same way a live batch does at
// its end and hands the frontend what it found; `batch_catch_up.js` marks the
// highlights. The manifest is then rewritten as "unwatched", so a batch is
// caught up on once. One with clips on a capture drive that isn't there stays
// planned, and the next start checks it again (`catch_up_drives`).
//
// A batch another Studio window is still running is planned too, and is left
// to that window (`batch_owner`).
//
// While a game with HLAE in it is running, a planned batch may still be
// going, so the check waits until no such game is left. Reconnecting to that
// game's events pipe to resume live progress is not done: the batch's
// progress state lived in the Studio that closed.

use crate::batch_owner::BatchOwner;
use crate::capture_manager::{
    CaptureManifest, VerifiedBlock, record_capture_settings, verify_capture_takes_settling,
};
use crate::catch_up_drives::out_of_reach;
use crate::catch_up_takes::{
    apply_console_log, apply_obs_not_recorded, apply_obs_take_states, apply_unfinished_takes,
    follow_moved_takes, read_console_log,
};
use native::log_markdown;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::Emitter;

/// The outcome a caught-up batch's manifest is rewritten with.
const OUTCOME_UNWATCHED: &str = "unwatched";

/// How often the wait for a running game to close looks again. Only a
/// process staying alive is watched, so it need not be quick.
const GAME_POLL: Duration = Duration::from_millis(2000);

/// The event the deferred check sends once the game has closed, with the
/// batches it caught up on (possibly none).
pub const CATCH_UP_EVENT: &str = "batch_catch_up";

/// One caught-up batch, for the frontend to map back to highlights.
#[derive(Debug, Clone, Serialize)]
pub struct CaughtUpBatch {
    pub session_id: String,
    /// The project file the batch was started from, when it had one.
    pub project_path: Option<String>,
    /// Index-aligned with the batch's payload, as each block's
    /// `source_streak_indices` count.
    pub streak_uids: Vec<String>,
    pub streak_sources: Vec<String>,
    /// One clip captured alone, whose tick is left as it is.
    pub one_alone: bool,
    pub blocks: Vec<VerifiedBlock>,
    /// The manifest's mode and rates, which `batch_catch_up.js` records with
    /// each take as a watched batch does.
    pub capture_mode: String,
    pub capture_fps: i32,
    pub agr_fps: i32,
    /// What the batch captured with (part of #1085); `None` for a manifest
    /// from before it was recorded.
    pub capture_settings: Option<native::hlcr::take_settings::CaptureSettings>,
    /// How many of `blocks` couldn't be looked for, as the capture folders in
    /// `missing_folders` are on drives that aren't there: the batch comes
    /// back at the next start.
    pub unchecked: usize,
    pub missing_folders: Vec<String>,
}

/// What the startup check found.
#[derive(Debug, Clone, Serialize)]
pub struct CatchUpStart {
    /// Batches checked now.
    pub batches: Vec<CaughtUpBatch>,
    /// A game was running, so the remaining batches are checked once it
    /// closes and arrive as a [`CATCH_UP_EVENT`].
    pub waiting_for_game: bool,
}

/// Planned manifests in `dir` that can be mapped back to highlights. One
/// written before the highlight ids existed cannot, and is left alone; a
/// Test Capture's never marks a highlight or feeds its take back (#2113).
fn catchable_in(dir: &Path) -> Vec<CaptureManifest> {
    crate::manifest_file::read_planned_in(dir)
        .into_iter()
        .filter(|m| !m.streak_uids.is_empty() && !m.blocks.is_empty())
        .filter(|m| !crate::test_capture::is_test_session(&m.session_id))
        .collect()
}

/// Checks `manifest`'s takes on disk, records the capture settings beside
/// them as a watched batch does, and rewrites its manifest as unwatched,
/// unless some of its clips couldn't be looked for.
/// `log` is the game's console log (`log_path`), which says which clip the
/// game was recording when it closed (`catch_up_takes`).
fn catch_up_one(
    dir: &Path,
    mut manifest: CaptureManifest,
    log: Option<&str>,
    log_path: &Path,
) -> CaughtUpBatch {
    // A build before #2450 planned the batch with passwords as typed.
    if let Some(settings) = &mut manifest.settings {
        settings.hide_passwords();
    }
    follow_moved_takes(&mut manifest);
    // The batch ended long ago: no take is still being flushed.
    let mut blocks = verify_capture_takes_settling(&manifest, None, &mut |_| {});
    // Before the console log: a clip OBS did not record has no partial take.
    apply_obs_not_recorded(&manifest, &mut blocks);
    apply_console_log(&manifest, &mut blocks, log, log_path);
    apply_unfinished_takes(&manifest, &mut blocks);
    apply_obs_take_states(&manifest, &mut blocks);
    let captured = blocks.iter().filter(|b| b.captured).count();
    log_markdown(&crate::messages::catch_up::session_ran_while_closed(
        &manifest.session_id,
        captured,
        blocks.len(),
    ));
    // An AGR take's sound goes beside its `.agr` (#450).
    if manifest.capture_mode == native::patch::CaptureMode::Agr.to_str_id() {
        native::hlcr::agr_take::place_batch_sounds(&manifest.blocks);
    }
    record_capture_settings(&manifest, &blocks);
    let away = out_of_reach(&blocks);
    let missing_folders: Vec<String> = away
        .folders
        .iter()
        .map(|f| f.display().to_string())
        .collect();
    if away.clips == 0 {
        crate::manifest_file::write_in(dir, &manifest, OUTCOME_UNWATCHED, Some(&blocks));
    } else {
        log_markdown(&crate::messages::catch_up::clips_out_of_reach(
            &manifest.session_id,
            away.clips,
            missing_folders.join(", "),
        ));
    }
    CaughtUpBatch {
        unchecked: away.clips,
        missing_folders,
        session_id: manifest.session_id,
        project_path: manifest.project_path,
        streak_uids: manifest.streak_uids,
        streak_sources: manifest.streak_sources,
        one_alone: manifest.one_alone,
        blocks,
        capture_mode: manifest.capture_mode,
        capture_fps: manifest.capture_fps,
        agr_fps: manifest.agr_fps,
        capture_settings: manifest.settings,
    }
}

/// Catches up on the planned batches in `dir`; with `only`, just those
/// sessions. `log_path` is the game's console log, read once for them all.
fn catch_up_in(dir: &Path, only: Option<&[String]>, log_path: &Path) -> Vec<CaughtUpBatch> {
    let named = |m: &CaptureManifest| only.is_none_or(|ids| ids.contains(&m.session_id));
    // Held until each batch is caught up on.
    let mine: Vec<(String, BatchOwner)> = catchable_in(dir)
        .into_iter()
        .filter(named)
        .filter_map(|m| {
            let owner = crate::batch_owner::claim(dir, &m.session_id);
            if owner.is_none() {
                log_markdown(&crate::messages::catch_up::another_studio_has_it(
                    &m.session_id,
                ));
            }
            Some((m.session_id, owner?))
        })
        .collect();
    // Read again: a Studio that let go of one in between has given it its
    // outcome.
    let batches: Vec<CaptureManifest> = catchable_in(dir)
        .into_iter()
        .filter(|m| mine.iter().any(|(id, _)| *id == m.session_id))
        .collect();
    if batches.is_empty() {
        return Vec::new();
    }
    let log = read_console_log(log_path);
    batches
        .into_iter()
        .map(|m| catch_up_one(dir, m, log.as_deref(), log_path))
        .collect()
}

/// The console log of the game Studio is set up for: `-condebug` writes it
/// beside `hl.exe`.
fn console_log_of(app: &tauri::AppHandle) -> PathBuf {
    let hl = PathBuf::from(crate::game_process_manager::saved_settings(app).hl_path);
    native::shared::paths::console_log_path(hl.parent().unwrap_or(Path::new("")))
}

/// The running games that could be capturing a batch from before Studio
/// closed: a game with no HLAE in it (started from Steam) can't be, so the
/// catch-up doesn't wait for it, and Start Capture Batch isn't held up by it.
pub(crate) fn games_that_may_be_capturing() -> Vec<u32> {
    crate::game_process_manager::running_game_pids()
        .into_iter()
        .filter(|&pid| {
            native::patch::batch_reuse::may_be_capturing(
                native::sys::modules::loaded_modules(pid).as_deref(),
            )
        })
        .collect()
}

/// Run once when Studio starts, before any batch of its own. With no game
/// running that could be capturing, every planned batch is checked now.
/// With one running, the
/// sessions planned at this moment are checked once no game is left, so a
/// batch this Studio starts in the meantime is never mistaken for one.
#[tauri::command]
pub async fn catch_up_unwatched_batches(app: tauri::AppHandle) -> Result<CatchUpStart, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let dir = crate::manifest_file::manifests_dir();
        let log_path = console_log_of(&app);
        let running = crate::game_process_manager::running_game_pids().len();
        let capturing = games_that_may_be_capturing().len();
        if capturing < running {
            log_markdown(&crate::messages::catch_up::games_without_hlae(
                running - capturing,
            ));
        }
        if capturing == 0 {
            return Ok(CatchUpStart {
                batches: catch_up_in(&dir, None, &log_path),
                waiting_for_game: false,
            });
        }
        let ids: Vec<String> = catchable_in(&dir)
            .into_iter()
            .map(|m| m.session_id)
            .collect();
        if ids.is_empty() {
            return Ok(CatchUpStart {
                batches: Vec::new(),
                waiting_for_game: false,
            });
        }
        log_markdown(&crate::messages::catch_up::checking_batches_once_game_closes(ids.len()));
        std::thread::spawn(move || {
            while !games_that_may_be_capturing().is_empty() {
                std::thread::sleep(GAME_POLL);
            }
            let batches = catch_up_in(&dir, Some(&ids), &log_path);
            // Sent even when empty: it also tells the frontend the wait is
            // over, so Start Capture Batch stops refusing (#20).
            if let Err(e) = app.emit(CATCH_UP_EVENT, &batches) {
                log_markdown(&crate::messages::catch_up::could_not_tell_window_checked(e));
            }
        });
        Ok(CatchUpStart {
            batches: Vec::new(),
            waiting_for_game: true,
        })
    }))
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture_manager::CutBy;
    use crate::test_support::Scratch;
    use native::patch::CaptureBlock;

    fn block(take_folder: &Path, index: usize, sources: Vec<usize>) -> CaptureBlock {
        CaptureBlock {
            demo_name: "dodstudio_chain_01".to_string(),
            block_index: index,
            drive_index: 0,
            take_folder: take_folder.to_path_buf(),
            take_key: format!("s/chain_01_b{index}"),
            source_streak_indices: sources,
            start_tick: 0,
            end_tick: 100,
            record_start_tick: 0,
            record_stop_tick: 100,
            ramped_gaps: 0,
            plan: None,
            planned_bytes: None,
            route_link: None,
        }
    }

    /// A console log that isn't there: the takes are judged by what they hold.
    fn no_log() -> PathBuf {
        PathBuf::from("Z:/no such game/qconsole.log")
    }

    fn manifest(session_id: &str, blocks: Vec<CaptureBlock>, uids: &[&str]) -> CaptureManifest {
        CaptureManifest {
            session_id: session_id.to_string(),
            blocks,
            capture_fps: 0,
            capture_mode: String::new(),
            agr_fps: 0,
            streak_uids: uids.iter().map(|s| s.to_string()).collect(),
            streak_sources: uids.iter().map(|_| "a.dem".to_string()).collect(),
            one_alone: false,
            project_path: Some("p.json".to_string()),
            settings: None,
        }
    }

    #[test]
    fn a_planned_batch_is_checked_on_disk_once() {
        let manifests = Scratch::new("catch_up_manifests");
        let takes = Scratch::new("catch_up_takes");
        let done = takes.path().join("b0");
        std::fs::create_dir_all(&done).unwrap();
        std::fs::write(done.join("00000.tga"), b"x").unwrap();
        let missing = takes.path().join("b1");

        let mut m = manifest(
            "session_a",
            vec![block(&done, 0, vec![0, 1]), block(&missing, 1, vec![2])],
            &["u0", "u1", "u2"],
        );
        m.one_alone = true;
        crate::manifest_file::write_in(&manifests, &m, "planned", None).unwrap();

        let batches = catch_up_in(&manifests, None, &no_log());
        assert_eq!(batches.len(), 1);
        let b = &batches[0];
        assert!(b.one_alone);
        assert_eq!(b.session_id, "session_a");
        assert_eq!(b.project_path.as_deref(), Some("p.json"));
        assert_eq!(b.streak_uids, vec!["u0", "u1", "u2"]);
        let captured: Vec<bool> = b.blocks.iter().map(|v| v.captured).collect();
        assert_eq!(captured, vec![true, false]);

        // Rewritten as unwatched, so the next start leaves it alone.
        assert!(catch_up_in(&manifests, None, &no_log()).is_empty());
    }

    /// A second window started while the first one gets its demos ready or
    /// checks its takes: the batch is the first one's to end.
    #[test]
    fn a_batch_another_studio_is_running_is_left_to_it() {
        let manifests = Scratch::new("catch_up_other_studio");
        let takes = Scratch::new("catch_up_other_studio_takes");
        let m = manifest(
            "session_a",
            vec![block(&takes.path().join("b0"), 0, vec![0])],
            &["u0"],
        );
        crate::manifest_file::write_in(&manifests, &m, "planned", None).unwrap();
        let other = crate::batch_owner::claim(&manifests, "session_a").unwrap();

        assert!(catch_up_in(&manifests, None, &no_log()).is_empty());
        assert_eq!(crate::manifest_file::read_planned_in(&manifests).len(), 1);

        // That Studio is gone, its batch without an outcome.
        drop(other);
        assert_eq!(catch_up_in(&manifests, None, &no_log()).len(), 1);
        assert!(crate::manifest_file::read_planned_in(&manifests).is_empty());
    }

    /// The capture drive is unplugged at this start: the clip found is
    /// reported, and the batch is there for the start that finds the drive.
    #[cfg(windows)]
    #[test]
    fn a_batch_on_a_drive_that_is_not_there_is_checked_again() {
        let missing = (b'D'..=b'Z')
            .map(|letter| format!("{}:/", letter as char))
            .find(|root| !Path::new(root).exists())
            .expect("a drive letter nothing is mounted at");
        let manifests = Scratch::new("catch_up_drive_away");
        let takes = Scratch::new("catch_up_drive_away_takes");
        let done = takes.path().join("b0");
        std::fs::create_dir_all(&done).unwrap();
        std::fs::write(done.join("00000.tga"), b"x").unwrap();
        let away = Path::new(&missing).join("caps/session_a/b1");
        let m = manifest(
            "session_a",
            vec![block(&done, 0, vec![0]), block(&away, 1, vec![1])],
            &["u0", "u1"],
        );
        crate::manifest_file::write_in(&manifests, &m, "planned", None).unwrap();

        for _start in 0..2 {
            let batches = catch_up_in(&manifests, None, &no_log());
            assert_eq!(batches.len(), 1);
            let captured: Vec<bool> = batches[0].blocks.iter().map(|v| v.captured).collect();
            assert_eq!(captured, vec![true, false]);
            assert_eq!(batches[0].unchecked, 1);
            assert_eq!(batches[0].missing_folders.len(), 1);
        }
    }

    #[test]
    fn a_test_capture_is_never_caught_up() {
        let manifests = Scratch::new("catch_up_test_capture");
        let takes = Scratch::new("catch_up_test_capture_takes");
        let done = takes.path().join("b0");
        std::fs::create_dir_all(&done).unwrap();
        std::fs::write(done.join("00000.tga"), b"x").unwrap();
        let m = manifest(
            "test_capture_20261217_100000",
            vec![block(&done, 0, vec![0])],
            &["u0"],
        );
        crate::manifest_file::write_in(&manifests, &m, "planned", None).unwrap();
        assert!(catch_up_in(&manifests, None, &no_log()).is_empty());
    }

    /// A clip sent to another drive just before Studio closed: its manifest
    /// file names the drive it left, and the catch-up finds its take where
    /// it went, through its link (#1489).
    #[test]
    fn a_take_sent_to_another_drive_counts_as_captured() {
        let manifests = Scratch::new("catch_up_moved_batch");
        let takes = Scratch::new("catch_up_moved_batch_takes");
        let (a, b) = (
            takes.path().join("a").join("session_m"),
            takes.path().join("b").join("session_m"),
        );
        for take in [a.join("b0"), b.join("b1")] {
            std::fs::create_dir_all(&take).unwrap();
            std::fs::write(take.join("00000.tga"), b"x").unwrap();
        }
        let mut blocks = vec![
            block(&a.join("b0"), 0, vec![0]),
            block(&a.join("b1"), 1, vec![1]),
        ];
        for block in &mut blocks {
            block.route_link = Some(takes.path().join(format!("_take_m_{}", block.block_index)));
        }
        // Clip 1's link still points where Studio sent it.
        let link = takes.path().join("_take_m_1");
        native::sys::junction::create(&link, &b).unwrap();
        let m = manifest("session_m", blocks, &["u0", "u1"]);
        crate::manifest_file::write_in(&manifests, &m, "planned", None).unwrap();

        let batches = catch_up_in(&manifests, None, &no_log());
        let _ = native::sys::junction::remove(&link);
        let captured: Vec<bool> = batches[0].blocks.iter().map(|v| v.captured).collect();
        assert_eq!(captured, vec![true, true]);
    }

    #[test]
    fn a_caught_up_batch_records_the_settings_it_captured_with() {
        let manifests = Scratch::new("catch_up_settings");
        let takes = Scratch::new("catch_up_settings_takes");
        let done = takes.path().join("b0");
        std::fs::create_dir_all(&done).unwrap();
        std::fs::write(done.join("00000.tga"), b"x").unwrap();
        let settings = native::hlcr::take_settings::CaptureSettings {
            width: 1920,
            lines: vec!["mirv_fov 90".to_string()],
            hash: "v1-0123456789abcdef".to_string(),
            ..Default::default()
        };
        let mut m = manifest("session_s", vec![block(&done, 0, vec![0])], &["u0"]);
        m.capture_fps = 120;
        m.capture_mode = "frame_sequence".to_string();
        m.settings = Some(settings.clone());
        crate::manifest_file::write_in(&manifests, &m, "planned", None).unwrap();

        let batches = catch_up_in(&manifests, None, &no_log());
        let b = &batches[0];
        assert_eq!(b.capture_settings.as_ref(), Some(&settings));
        assert_eq!(
            (b.capture_mode.as_str(), b.capture_fps),
            ("frame_sequence", 120)
        );
        let beside = native::hlcr::take_meta::read_for_take(&done).expect("take file");
        assert_eq!(beside.settings, Some(settings));
    }

    #[test]
    fn a_batch_planned_by_an_older_build_is_caught_up_without_its_password() {
        let manifests = Scratch::new("catch_up_password");
        let takes = Scratch::new("catch_up_password_takes");
        let done = takes.path().join("b0");
        std::fs::create_dir_all(&done).unwrap();
        std::fs::write(done.join("00000.tga"), b"x").unwrap();
        let mut m = manifest("session_p", vec![block(&done, 0, vec![0])], &["u0"]);
        m.capture_fps = 120;
        m.capture_mode = "frame_sequence".to_string();
        let mut as_typed = native::hlcr::take_settings::CaptureSettings {
            lines: vec!["rcon_password madeup1".to_string()],
            ..Default::default()
        };
        as_typed.hash = as_typed.hash_of();
        let old_hash = as_typed.hash.clone();
        m.settings = Some(as_typed);
        crate::manifest_file::write_in(&manifests, &m, "planned", None).unwrap();

        let batches = catch_up_in(&manifests, None, &no_log());
        let sent = batches[0].capture_settings.as_ref().expect("settings");
        assert_eq!(sent.lines, ["rcon_password <hidden>"]);
        assert_eq!(sent.hash, sent.hash_of());
        assert_ne!(sent.hash, old_hash, "the old one was over the password");
        let beside = native::hlcr::take_meta::read_for_take(&done).expect("take file");
        assert_eq!(beside.settings.as_ref(), Some(sent));
    }

    #[test]
    fn a_take_hlae_never_finished_is_not_captured() {
        let manifests = Scratch::new("catch_up_unfinished");
        let takes = Scratch::new("catch_up_unfinished_takes");
        let whole = takes.path().join("b0");
        let cut = takes.path().join("b1");
        for (folder, data_size) in [(&whole, 8u32), (&cut, 0u32)] {
            let take = folder.join("take0000");
            std::fs::create_dir_all(take.join("all")).unwrap();
            std::fs::write(take.join("all").join("00000.tga"), b"x").unwrap();
            std::fs::write(take.join("sound.wav"), wav(data_size, 8)).unwrap();
        }
        let m = manifest(
            "session_a",
            vec![block(&whole, 0, vec![0]), block(&cut, 1, vec![1])],
            &["u0", "u1"],
        );
        crate::manifest_file::write_in(&manifests, &m, "planned", None).unwrap();

        let batches = catch_up_in(&manifests, None, &no_log());
        let b = &batches[0].blocks;
        assert_eq!(
            b.iter().map(|v| v.captured).collect::<Vec<_>>(),
            vec![true, false]
        );
        assert!(b[1].cut_short);
        assert_eq!(b[1].cut_by, Some(CutBy::GameClosed));
        assert!(cut.join("take0000").join("sound.wav").exists());
    }

    /// A 16-bit stereo wav header saying `data_size` bytes, followed by
    /// `bytes` bytes of silence.
    fn wav(data_size: u32, bytes: usize) -> Vec<u8> {
        let mut w = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&2u16.to_le_bytes());
        w.extend_from_slice(&22050u32.to_le_bytes());
        w.extend_from_slice(&(22050u32 * 4).to_le_bytes());
        w.extend_from_slice(&4u16.to_le_bytes());
        w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&data_size.to_le_bytes());
        w.resize(w.len() + bytes, 0);
        w
    }

    #[test]
    fn only_the_named_sessions_and_mappable_manifests_are_caught_up() {
        let manifests = Scratch::new("catch_up_only");
        let takes = Scratch::new("catch_up_only_takes");
        let folder = takes.path().join("b0");
        for id in ["session_a", "session_b"] {
            let m = manifest(id, vec![block(&folder, 0, vec![0])], &["u0"]);
            crate::manifest_file::write_in(&manifests, &m, "planned", None).unwrap();
        }
        // From before the highlight ids: nothing to map it back to.
        let old = manifest("session_old", vec![block(&folder, 0, vec![0])], &[]);
        crate::manifest_file::write_in(&manifests, &old, "planned", None).unwrap();

        let ids = vec!["session_b".to_string()];
        let batches = catch_up_in(&manifests, Some(&ids), &no_log());
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].session_id, "session_b");

        let left: Vec<String> = crate::manifest_file::read_planned_in(&manifests)
            .into_iter()
            .map(|m| m.session_id)
            .collect();
        assert_eq!(left, vec!["session_a", "session_old"]);
    }
}
