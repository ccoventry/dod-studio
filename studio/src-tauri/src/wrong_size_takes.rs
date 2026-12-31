//! Takes captured at another picture size than the batch asked for. The game
//! draws 640x480 when it doesn't know the size it was started with, and says
//! nothing (`native::hlcr::take_size`), so a whole batch came out at 640x480,
//! marked Captured. The first such clip now ends the batch ([`SizeWatch`]),
//! since the size is the game's own and every clip would have it. The take
//! check marks what is on disk ([`mark_wrong_size_takes`]), for a watched
//! batch and one caught up on after a restart alike.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use lock_recover::lock_or_recover;
use native::capture_engine::{StopCause, StopReason};
use native::hlcr::take_size::{WrongSize, wrong_size};
use native::log_markdown;

use crate::capture_manager::{CaptureManifest, Records, VerifiedBlock};
use crate::messages::capture_size;

/// Marks each take at the wrong size: not captured, not renderable, so its
/// highlights stay to capture again and the clean-up leaves it alone. A take
/// already rendered and deleted has nothing left to look at.
pub(crate) fn mark_wrong_size_takes(manifest: &CaptureManifest, verified: &mut [VerifiedBlock]) {
    for block in verified.iter_mut().filter(|b| b.captured && !b.rendered) {
        let folder = Path::new(&block.take_folder);
        let Some(size) = wrong_size(folder, manifest.settings.as_ref()) else {
            continue;
        };
        block.wrong_size = Some(size);
        block.captured = false;
        block.renderable = false;
        log_markdown(&capture_size::take_verify_wrong_size(
            &block.take_key,
            &size,
            &block.take_folder,
        ));
    }
}

/// Ends the batch at its first clip of the wrong size.
pub(crate) struct SizeWatch {
    pub stop_cause: Arc<StopCause>,
    pub cancel: Arc<AtomicBool>,
}

impl SizeWatch {
    /// The clip `records` says is recording has stopped. Called before
    /// Render While Capturing hears of it, which hands no take over once the
    /// batch is ending, so the take is never rendered and deleted.
    pub(crate) fn clip_recorded(
        &self,
        manifest: &Mutex<Option<CaptureManifest>>,
        records: Records,
    ) {
        // Copied out first: a clip being moved to another drive waits on the
        // manifest, and the take is read from the disk.
        let recorded = lock_or_recover(manifest).as_ref().and_then(|m| {
            let block = m
                .blocks
                .get(crate::clip_verdicts::recording_block(m, records)?)?;
            Some((block.take_folder.clone(), m.settings.clone()))
        });
        let Some(size) =
            recorded.and_then(|(folder, settings)| wrong_size(&folder, settings.as_ref()))
        else {
            return;
        };
        // The reason goes in before the flag goes up (`StopCause::set`). A
        // batch that is ending already keeps the end it has.
        if !self.cancel.load(Ordering::Relaxed) {
            self.stop_cause
                .set(StopReason::WrongSize(capture_size::batch_stopped(&size)));
            self.cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// The settled take at `folder` against the size its batch asked for, for
/// Render While Capturing: a video whose header was not written yet as its clip
/// stopped went past the [`SizeWatch`], and must not be rendered and deleted.
/// `session_id` is its batch's: a take can settle after the next one started.
pub(crate) fn settled_wrong_size(
    manifest: &Mutex<Option<CaptureManifest>>,
    session_id: &str,
    folder: &Path,
) -> Option<WrongSize> {
    let settings = lock_or_recover(manifest)
        .as_ref()
        .filter(|m| m.session_id == session_id)?
        .settings
        .clone();
    wrong_size(folder, settings.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture_manager::verify_capture_takes_settling;
    use crate::test_support::Scratch;
    use native::hlcr::take_settings::CaptureSettings;

    /// Two clips of one demo, asked for at 854x480, in `root`'s `b0` and `b1`.
    fn manifest(root: &Path) -> CaptureManifest {
        CaptureManifest {
            session_id: "session_1".into(),
            blocks: (0..2)
                .map(|block_index| native::patch::types::CaptureBlock {
                    demo_name: "d".into(),
                    block_index,
                    drive_index: 0,
                    take_folder: root.join(format!("b{block_index}")),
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
            capture_fps: 120,
            capture_mode: "frame_sequence".into(),
            agr_fps: 0,
            streak_uids: vec![],
            one_alone: false,
            streak_sources: vec![],
            project_path: None,
            settings: Some(CaptureSettings {
                mode: "frame_sequence".into(),
                width: 854,
                height: 480,
                ..CaptureSettings::default()
            }),
        }
    }

    /// The take of clip `index`, with one frame of `width` x `height`.
    fn take(root: &Path, index: usize, width: i32, height: i32) {
        let all = root.join(format!("b{index}")).join("take0000").join("all");
        std::fs::create_dir_all(&all).unwrap();
        let mut frame = vec![0u8; 54];
        frame[18..22].copy_from_slice(&width.to_le_bytes());
        frame[22..26].copy_from_slice(&height.to_le_bytes());
        std::fs::write(all.join("00000.bmp"), frame).unwrap();
    }

    #[test]
    fn a_take_of_another_size_is_not_captured_and_says_so() {
        let scratch = Scratch::new("wrong_size_mark");
        take(scratch.path(), 0, 640, 480);
        take(scratch.path(), 1, 854, 480);
        let manifest = manifest(scratch.path());
        let verified = verify_capture_takes_settling(&manifest, None, &mut |_| {});
        let wrong = &verified[0];
        assert!(!wrong.captured && !wrong.renderable && !wrong.cut_short);
        assert_eq!(wrong.wrong_size.map(|s| s.got), Some((640, 480)));
        assert!(verified[1].captured && verified[1].wrong_size.is_none());
    }

    /// The watch after the first clip, whose take is `width` x `height`: the
    /// batch's stop reason and whether it is ending.
    fn after_first_clip(tag: &str, width: i32, height: i32) -> (Option<StopReason>, bool) {
        let scratch = Scratch::new(tag);
        take(scratch.path(), 0, width, height);
        let watch = SizeWatch {
            stop_cause: Arc::new(StopCause::default()),
            cancel: Arc::new(AtomicBool::new(false)),
        };
        let mut records = Records::default();
        records.demo_started(1);
        records.clip_started(Some(0));
        let manifest = Mutex::new(Some(manifest(scratch.path())));
        watch.clip_recorded(&manifest, records);
        (watch.stop_cause.get(), watch.cancel.load(Ordering::Relaxed))
    }

    #[test]
    fn the_first_clip_of_another_size_ends_the_batch() {
        let (reason, ending) = after_first_clip("wrong_size_stop", 640, 480);
        assert!(ending);
        let Some(StopReason::WrongSize(why)) = reason else {
            panic!("{reason:?}");
        };
        assert!(why.contains("640x480 instead of 854x480"), "{why}");
        let end = crate::capture_batch_end::BatchEnd::stopped_for(
            Records::default(),
            &StopReason::WrongSize(why.clone()),
        )
        .status_event(Some(0), Some(2), Some(0));
        assert_eq!(
            (end["error"].as_bool(), end["status"].as_str()),
            (Some(true), Some(why.as_str()))
        );
    }

    #[test]
    fn a_clip_of_the_size_asked_for_goes_on() {
        assert_eq!(
            after_first_clip("wrong_size_go_on", 854, 480),
            (None, false)
        );
    }

    #[test]
    fn a_settled_take_of_another_size_is_found() {
        let scratch = Scratch::new("wrong_size_settled");
        take(scratch.path(), 0, 640, 480);
        take(scratch.path(), 1, 854, 480);
        let manifest = Mutex::new(Some(manifest(scratch.path())));
        let settled = |session: &str, b: &str| {
            settled_wrong_size(&manifest, session, &scratch.path().join(b))
        };
        let found = settled("session_1", "b0").map(|s| s.got);
        assert_eq!(found, Some((640, 480)));
        assert_eq!(settled("session_1", "b1"), None);
        // The next batch's manifest says nothing of an earlier batch's take.
        assert_eq!(settled("session_0", "b0"), None);
    }

    /// A Cancel pressed first stays the user's Cancel.
    #[test]
    fn a_batch_that_is_ending_keeps_its_reason() {
        let scratch = Scratch::new("wrong_size_cancelled");
        take(scratch.path(), 0, 640, 480);
        let watch = SizeWatch {
            stop_cause: Arc::new(StopCause::default()),
            cancel: Arc::new(AtomicBool::new(true)),
        };
        let mut records = Records::default();
        records.demo_started(1);
        records.clip_started(Some(0));
        watch.clip_recorded(&Mutex::new(Some(manifest(scratch.path()))), records);
        assert_eq!(watch.stop_cause.get(), None);
    }
}
