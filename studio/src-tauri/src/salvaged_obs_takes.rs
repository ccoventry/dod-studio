//! OBS takes salvaged after OBS's stop failed (#2066). When OBS's
//! `StopRecord` fails at a clip's end (its recording had already ended, or
//! the connection dropped), the session folds whatever OBS wrote into the
//! take (`obs::session`) and notes it in the take's state file
//! (`obs::take_state`, `salvaged`). That file plays, but it may end where
//! OBS's recording did, not at the clip's end. Such a take is marked here:
//! not captured, not renderable, left on disk and named by why. The take
//! check (`capture_manager`'s `verify_capture_takes_settling`, for a watched
//! batch and a caught-up one alike) reads the state file; a watched batch
//! also heard of the salvage from the session (`EngineEvent::ObsSalvaged`,
//! `clip_verdicts::apply`), since the fault that failed the stop (a full or
//! vanished capture drive) can fail the state file's write too.

use std::path::{Path, PathBuf};

use native::log_markdown;

use crate::capture_manager::{CaptureManifest, VerifiedBlock};

/// Marks each captured, unrendered take of an OBS batch whose state says it
/// was salvaged as cut off. Left as they are: a take OBS also started late,
/// which the late start already names (`clip_verdicts`, and the catch-up's
/// `apply_obs_take_states`), and a take Render While Capturing already
/// rendered. The clip the batch's end cut gives the end as its reason
/// instead (`mark_cut_short`).
pub(crate) fn mark_salvaged_obs_takes(manifest: &CaptureManifest, verified: &mut [VerifiedBlock]) {
    if manifest.capture_mode != native::patch::CaptureMode::Obs.to_str_id() {
        return;
    }
    for v in verified.iter_mut().filter(|v| v.captured && !v.rendered) {
        let Some(state) = native::obs::take_state::read(Path::new(&v.take_folder)) else {
            continue;
        };
        if !state.salvaged || state.started_late_ms.is_some() {
            continue;
        }
        mark(v);
    }
}

/// Marks each captured, unrendered take whose folder is in `folders` (the
/// salvages the batch heard of) as salvaged, unless OBS also started it late
/// (`mark_started_late` runs first and names that) or the batch's end cut it
/// (already not captured). One already marked from its state file is no
/// longer captured, so it is marked once. Each reported take's state file is
/// made to say so too (`take_state::note_salvaged`): the Render tab's Scan and
/// take cleanup read only the disk (#2110), and the session's own write may
/// have failed with the drive.
pub(crate) fn mark_reported_salvaged(verified: &mut [VerifiedBlock], folders: &[PathBuf]) {
    for folder in folders {
        native::obs::take_state::note_salvaged(folder);
    }
    for v in verified.iter_mut() {
        if !v.captured || v.rendered || v.started_late_ms.is_some() {
            continue;
        }
        if folders.iter().any(|f| Path::new(&v.take_folder) == f) {
            mark(v);
        }
    }
}

fn mark(v: &mut VerifiedBlock) {
    v.obs_salvaged = true;
    v.captured = false;
    v.renderable = false;
    log_markdown(&crate::messages::capture::take_verify_obs_salvaged(
        &v.take_key,
        &v.take_folder,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture_manager::{CutBy, Records, verify_capture_takes_settling};
    use crate::clip_verdicts::mark_cut_short;
    use crate::test_support::Scratch;
    use native::obs::take_state::{self, ObsTakeState};

    fn manifest(mode: &str, folders: &[PathBuf]) -> CaptureManifest {
        CaptureManifest {
            session_id: "session_1".into(),
            blocks: folders
                .iter()
                .enumerate()
                .map(|(block_index, folder)| native::patch::types::CaptureBlock {
                    demo_name: "d".into(),
                    block_index,
                    drive_index: 0,
                    take_folder: folder.clone(),
                    take_key: format!("session_1/d_b{block_index}"),
                    source_streak_indices: vec![block_index],
                    start_tick: 0,
                    end_tick: 1,
                    record_start_tick: 0,
                    record_stop_tick: 1,
                    ramped_gaps: 0,
                    plan: None,
                    planned_bytes: None,
                    route_link: None,
                })
                .collect(),
            capture_fps: 60,
            capture_mode: mode.into(),
            agr_fps: 0,
            streak_uids: vec![],
            one_alone: false,
            streak_sources: vec![],
            project_path: None,
            settings: None,
        }
    }

    /// An OBS take as the session leaves it, `video.mp4` in
    /// `take0000\all`, with `state` beside it.
    fn obs_take(block: &Path, state: Option<ObsTakeState>) {
        let all = block.join("take0000").join("all");
        std::fs::create_dir_all(&all).unwrap();
        std::fs::write(all.join("video.mp4"), b"x").unwrap();
        // Renderable without probing the video: a sound file beside it.
        std::fs::write(block.join("take0000").join("sound.wav"), b"RIFF").unwrap();
        if let Some(state) = state {
            take_state::save(block, state);
        }
    }

    fn salvaged(started_late_ms: Option<u64>) -> Option<ObsTakeState> {
        Some(ObsTakeState {
            recording: false,
            frozen_ms: None,
            started_late_ms,
            salvaged: true,
            not_recorded: false,
            cut_by_batch_end: false,
            cut_by_demo_end: false,
            lead_ms: None,
            lead_prompt: false,
            ran_on_ms: None,
        })
    }

    /// #2066: of two OBS takes, the one salvaged after OBS's stop failed is
    /// not captured and says why; the whole one stays captured.
    #[test]
    fn a_salvaged_obs_take_is_not_captured() {
        let scratch = Scratch::new("salvaged_obs_take");
        let whole = scratch.path().join("b0");
        let cut_off = scratch.path().join("b1");
        obs_take(&whole, None);
        obs_take(&cut_off, salvaged(None));
        let verified =
            verify_capture_takes_settling(&manifest("obs", &[whole, cut_off]), None, &mut |_| {});
        assert!(verified[0].captured && verified[0].renderable && !verified[0].obs_salvaged);
        let v = &verified[1];
        assert!(!v.captured && !v.renderable && v.obs_salvaged);
        assert!(v.bytes > 0, "its file is still sized for Last Batch");
    }

    /// A take OBS also started late keeps the late start as its reason.
    #[test]
    fn a_salvaged_take_that_started_late_is_named_late() {
        let scratch = Scratch::new("salvaged_obs_take_late");
        let block = scratch.path().join("b0");
        obs_take(&block, salvaged(Some(300)));
        let verified = verify_capture_takes_settling(&manifest("obs", &[block]), None, &mut |_| {});
        assert!(verified[0].captured && !verified[0].obs_salvaged);
    }

    /// The clip the batch's end cut gives the end as its reason, even when
    /// its stop failed too.
    #[test]
    fn a_salvaged_take_the_end_cut_is_cut_short() {
        let scratch = Scratch::new("salvaged_obs_take_cut");
        let block = scratch.path().join("b0");
        obs_take(&block, salvaged(None));
        let manifest = manifest("obs", &[block]);
        let mut verified = verify_capture_takes_settling(&manifest, None, &mut |_| {});
        assert!(verified[0].obs_salvaged);
        let mut records = Records::default();
        records.clip_started(None);
        mark_cut_short(&manifest, &mut verified, records, CutBy::Cancel);
        let v = &verified[0];
        assert!(v.cut_short && !v.captured && !v.obs_salvaged);
        assert_eq!(v.cut_by, Some(CutBy::Cancel));
    }

    /// Only OBS mode writes the state; another mode's take is left alone
    /// even with a stray file.
    #[test]
    fn other_capture_modes_are_left_as_they_are() {
        let scratch = Scratch::new("salvaged_obs_take_mode");
        let block = scratch.path().join("b0");
        obs_take(&block, salvaged(None));
        let verified = verify_capture_takes_settling(
            &manifest("direct_to_video", &[block]),
            None,
            &mut |_| {},
        );
        assert!(!verified[0].obs_salvaged);
    }

    /// Review of #2109: a salvage the batch heard of marks the take though
    /// no state file says so (its write failed with the drive), once; a take
    /// OBS also started late, or one the end cut, keeps that reason.
    #[test]
    fn a_reported_salvage_marks_the_take_without_its_state_file() {
        let scratch = Scratch::new("salvaged_obs_take_reported");
        let blocks: Vec<PathBuf> = (0..3)
            .map(|i| scratch.path().join(format!("b{i}")))
            .collect();
        for block in &blocks {
            obs_take(block, None);
        }
        let manifest = manifest("obs", &blocks);
        let mut verified = verify_capture_takes_settling(&manifest, None, &mut |_| {});
        assert!(
            verified.iter().all(|v| v.captured),
            "nothing on disk says so"
        );
        verified[1].started_late_ms = Some(300);
        verified[1].captured = false;
        verified[2].cut_short = true;
        verified[2].captured = false;
        mark_reported_salvaged(&mut verified, &blocks);
        mark_reported_salvaged(&mut verified, &blocks);
        assert!(verified[0].obs_salvaged && !verified[0].captured && !verified[0].renderable);
        assert!(!verified[1].obs_salvaged, "the late start names it");
        assert!(!verified[2].obs_salvaged, "the end names it");
        // The disk says so now too, for the Render tab and take cleanup
        // (review of #2114).
        assert_eq!(
            native::obs::take_state::partial_take(&blocks[0].join("take0000")),
            Some(native::obs::take_state::PartialTake::Salvaged)
        );
    }
}
