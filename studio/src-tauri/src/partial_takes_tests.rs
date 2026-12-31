//! The take check's partial takes, by their own files (#1105, #2014).

use super::*;
use crate::capture_manager::{CutBy, Records, verify_capture_takes_settling};
use crate::test_support::{Scratch, TakeSound, hlae_take};
use native::hlcr::take_length::{MeasuredAgainst, PartialCause};
use std::path::Path;

/// A 10 fps batch whose blocks' takes are at `folders`, in order.
fn manifest_of(folders: &[&Path]) -> CaptureManifest {
    CaptureManifest {
        session_id: "s".into(),
        blocks: folders
            .iter()
            .enumerate()
            .map(|(i, folder)| native::patch::types::CaptureBlock {
                demo_name: "chain_01".into(),
                block_index: i,
                drive_index: 0,
                take_folder: folder.to_path_buf(),
                take_key: format!("s/chain_01_b{i}"),
                source_streak_indices: vec![],
                start_tick: 0,
                end_tick: 0,
                record_start_tick: 100 * (i as i32 + 1),
                record_stop_tick: 0,
                ramped_gaps: 0,
                plan: None,
                planned_bytes: None,
                route_link: None,
            })
            .collect(),
        capture_fps: 10,
        capture_mode: "frames".into(),
        agr_fps: 0,
        streak_uids: vec![],
        one_alone: false,
        streak_sources: vec![],
        project_path: None,
        settings: None,
    }
}

/// An OBS take under `block`: its video's frames aren't counted, and it
/// has no wav.
fn obs_take(block: &Path) {
    let stream = block.join("take0000").join("all");
    std::fs::create_dir_all(&stream).unwrap();
    std::fs::write(stream.join("video.mp4"), b"mp4").unwrap();
}

/// The blocks as the take check first finds them: every take on disk.
fn checked(manifest: &CaptureManifest) -> Vec<VerifiedBlock> {
    verify_capture_takes_settling(manifest, None, &mut |_| {})
}

/// #1105: a take whose video FFmpeg stopped writing mid-clip, while the
/// game wrote the audio to the end. It is a partial take, like a
/// Cancel's: not captured, not renderable, so nothing renders or deletes
/// it.
#[test]
fn a_take_that_stopped_writing_early_is_not_captured() {
    let scratch = Scratch::new("short_take_1105");
    let (whole, short, obs) = (
        scratch.join("chain_01_b0"),
        scratch.join("chain_01_b1"),
        scratch.join("chain_01_b2"),
    );
    // 10 fps: the whole take has 3.0 s of video to 3 s of audio, the
    // short one 0.5 s to 3 s.
    hlae_take(&whole, 30, 3, TakeSound::Finished);
    hlae_take(&short, 5, 3, TakeSound::Finished);
    obs_take(&obs);
    let manifest = manifest_of(&[&whole, &short, &obs]);
    let mut verified = checked(&manifest);
    mark_files_partial(&manifest, &mut verified, None, None);
    assert!(verified[0].captured && verified[0].renderable && !verified[0].cut_short);
    assert!(!verified[1].captured && !verified[1].renderable && verified[1].cut_short);
    assert_eq!(
        verified[1].short_take,
        Some(PartialTake {
            cause: PartialCause::StoppedEarly,
            video_secs: Some(0.5),
            audio_secs: Some(3.0),
            against: MeasuredAgainst::Sound,
        })
    );
    // An OBS take's length isn't read: it isn't judged.
    assert!(verified[2].captured && !verified[2].cut_short);
}

/// A clip Render While Capturing finished, whose take delete stopped partway
/// at a file another program opened: the frames left are fewer than its sound
/// needs, but the clip was captured whole.
#[test]
fn a_finished_take_whose_delete_stopped_still_counts_as_captured() {
    use native::hlcr::take_meta::{self, RenderOutcome, SessionMeta};
    let scratch = Scratch::new("stopped_delete_captured");
    let finished = scratch.path().join("chain_01_b0");
    let failed = scratch.path().join("chain_01_b1");
    for (folder, outcome) in [
        (&finished, RenderOutcome::Finished),
        (&failed, RenderOutcome::Failed),
    ] {
        hlae_take(folder, 5, 3, TakeSound::Finished);
        // Read, not built, so a field added to an attempt needs no change here.
        let attempt = serde_json::from_value(serde_json::json!({
            "started_unix_ms": 1,
            "stream": "all",
            "codec": "prores",
            "fps": 10,
            "outcome": outcome,
        }));
        let meta = SessionMeta {
            renders: vec![attempt.unwrap()],
            ..SessionMeta::new(String::new(), 0)
        };
        take_meta::write(folder, &meta).unwrap();
    }
    let manifest = manifest_of(&[&finished, &failed]);

    let mut verified = checked(&manifest);
    mark_files_partial(&manifest, &mut verified, None, None);
    assert!(verified[0].captured && !verified[0].cut_short);
    assert_eq!(verified[0].short_take, None);
    // A render that failed says nothing about the take: it is still judged.
    assert!(!verified[1].captured && verified[1].cut_short);
}

/// #2300: a take HLAE wrote with the game's sound export off has no wav.
/// It is still captured and renderable (it renders with a silent track),
/// and with no sound to measure, a short one is held to the block's plan,
/// by the take check and by a catch-up's look alike.
#[test]
fn a_take_with_no_sound_is_captured_and_held_to_its_plan() {
    let scratch = Scratch::new("silent_take_2300");
    let (whole, short, unplanned) = (
        scratch.join("chain_01_b0"),
        scratch.join("chain_01_b1"),
        scratch.join("chain_01_b2"),
    );
    // 10 fps: 3.0 s of video each, against plans of 3 s, 10 s and none.
    for folder in [&whole, &short, &unplanned] {
        hlae_take(folder, 30, 0, TakeSound::Finished);
        std::fs::remove_file(folder.join("take0000").join("sound.wav")).unwrap();
    }
    let mut manifest = manifest_of(&[&whole, &short, &unplanned]);
    let plan = |secs| native::hlcr::take_plan::TakePlan {
        length_secs: secs,
        kill_offsets_secs: vec![],
        sped_up: vec![],
        lead_secs: None,
        kills: Vec::new(),
    };
    for (block, planned) in
        manifest
            .blocks
            .iter_mut()
            .zip([Some(plan(3.0)), Some(plan(10.0)), None])
    {
        block.plan = planned;
    }

    let mut verified = checked(&manifest);
    mark_files_partial(&manifest, &mut verified, None, None);
    assert!(verified[0].captured && verified[0].renderable && !verified[0].cut_short);
    assert!(!verified[1].captured && !verified[1].renderable && verified[1].cut_short);
    assert_eq!(
        verified[1].short_take,
        Some(PartialTake {
            cause: PartialCause::StoppedEarly,
            video_secs: Some(3.0),
            audio_secs: Some(10.0),
            against: MeasuredAgainst::Plan,
        })
    );
    // No plan to hold it to: not judged.
    assert!(verified[2].captured && verified[2].renderable && !verified[2].cut_short);

    let mut caught_up = checked(&manifest);
    mark_short_takes(&manifest, &mut caught_up);
    assert_eq!(caught_up[1].short_take, verified[1].short_take);
    assert!(caught_up[0].captured && caught_up[2].captured);
}

/// A take still being finished when the batch ends looks short at first:
/// with a settle it is looked at again, and a whole one is captured.
#[test]
fn a_take_finished_during_the_settle_is_not_short() {
    let scratch = Scratch::new("short_take_settle_1105");
    let folder = scratch.join("chain_01_b0");
    hlae_take(&folder, 5, 3, TakeSound::Finished);
    let manifest = manifest_of(&[&folder]);
    let mut verified = checked(&manifest);
    let stream = folder.join("take0000").join("all");
    let writer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(50));
        for i in 5..30 {
            std::fs::write(stream.join(format!("{i:05}.bmp")), b"bmp").unwrap();
        }
    });
    mark_files_partial(
        &manifest,
        &mut verified,
        None,
        Some(std::time::Duration::from_millis(500)),
    );
    writer.join().unwrap();
    assert!(verified[0].captured && verified[0].short_take.is_none());
}

/// #2014: a drive that went and came back while the clip recorded, with
/// nothing seeing it go (the last clip, a hold, a gap between two looks, a
/// batch without Render While Capturing), left frames and sound that agree
/// beside a wav HLAE never finished. Its files alone make it partial: not
/// captured, not renderable.
#[test]
fn a_take_hlae_never_finished_is_not_captured_with_no_drive_seen_gone() {
    let scratch = Scratch::new("cut_off_2014");
    let cut = scratch.join("chain_01_b0");
    hlae_take(&cut, 30, 3, TakeSound::Unfinished);
    let manifest = manifest_of(&[&cut]);
    let mut verified = checked(&manifest);
    mark_files_partial(&manifest, &mut verified, None, None);
    assert!(!verified[0].captured && !verified[0].renderable && verified[0].cut_short);
    assert_eq!(
        verified[0].short_take,
        Some(PartialTake {
            cause: PartialCause::CutOff,
            video_secs: Some(3.0),
            audio_secs: Some(3.0),
            against: MeasuredAgainst::Sound,
        })
    );
}

/// A whole take, and one with no wav to read (OBS), stay captured: only a
/// sound file left unfinished counts.
#[test]
fn a_whole_or_soundless_take_is_never_cut_off() {
    let scratch = Scratch::new("cut_off_whole_2014");
    let (whole, obs) = (scratch.join("chain_01_b0"), scratch.join("chain_01_b1"));
    hlae_take(&whole, 30, 3, TakeSound::Finished);
    obs_take(&obs);
    let manifest = manifest_of(&[&whole, &obs]);
    let mut verified = checked(&manifest);
    mark_files_partial(&manifest, &mut verified, None, None);
    assert!(
        verified
            .iter()
            .all(|v| v.captured && v.short_take.is_none())
    );
}

/// An AGR take as HLAE leaves it before the batch's end moves its sound:
/// the `.agr` in the block, `take0000/sound.wav` beside an empty stream
/// folder.
fn agr_take(block: &Path, sound: TakeSound) {
    std::fs::create_dir_all(block).unwrap();
    std::fs::write(block.join("chain_01_b0.agr"), b"afxGameRecord").unwrap();
    hlae_take(block, 0, 3, sound);
}

/// An AGR take has a sound file, so one HLAE never finished is cut off, its
/// video length unknown.
#[test]
fn an_agr_take_hlae_never_finished_is_not_captured() {
    let scratch = Scratch::new("cut_off_agr_2014");
    let cut = scratch.join("chain_01_b0");
    agr_take(&cut, TakeSound::Unfinished);
    let manifest = manifest_of(&[&cut]);
    let mut verified = checked(&manifest);
    mark_files_partial(&manifest, &mut verified, None, None);
    assert!(!verified[0].captured);
    assert_eq!(
        verified[0].short_take,
        Some(PartialTake {
            cause: PartialCause::CutOff,
            video_secs: None,
            audio_secs: Some(3.0),
            against: MeasuredAgainst::Sound,
        })
    );
}

/// A whole AGR take stays captured.
#[test]
fn a_whole_agr_take_is_captured() {
    let scratch = Scratch::new("cut_off_agr_whole_2014");
    let whole = scratch.join("chain_01_b0");
    agr_take(&whole, TakeSound::Finished);
    let manifest = manifest_of(&[&whole]);
    let mut verified = checked(&manifest);
    mark_files_partial(&manifest, &mut verified, None, None);
    assert!(verified[0].captured && verified[0].short_take.is_none());
}

/// The game is killed the moment the batch ends: a sound file HLAE fills
/// in during the settle is whole.
#[test]
fn a_take_finished_during_the_settle_is_not_cut_off() {
    let scratch = Scratch::new("cut_off_settle_2014");
    let folder = scratch.join("chain_01_b0");
    hlae_take(&folder, 30, 3, TakeSound::Unfinished);
    let manifest = manifest_of(&[&folder]);
    let mut verified = checked(&manifest);
    let wav = folder.join("take0000").join("sound.wav");
    let writer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::write(&wav, crate::test_support::wav_bytes(3000, 3000)).unwrap();
    });
    mark_files_partial(
        &manifest,
        &mut verified,
        None,
        Some(std::time::Duration::from_millis(500)),
    );
    writer.join().unwrap();
    assert!(verified[0].captured && verified[0].short_take.is_none());
}

/// #2014, the owner's step 20b: a take Render While Capturing saw its drive
/// go away under is not captured unless its files show it whole.
#[test]
fn a_take_whose_drive_went_is_captured_only_when_its_files_show_it_whole() {
    let scratch = Scratch::new("drive_went_2014");
    let (whole, obs) = (scratch.join("chain_01_b0"), scratch.join("chain_01_b1"));
    hlae_take(&whole, 30, 3, TakeSound::Finished);
    obs_take(&obs);
    let manifest = manifest_of(&[&whole, &obs]);
    let mut verified = checked(&manifest);
    mark_files_partial(&manifest, &mut verified, Some(&|| vec![0, 1, 7]), None);
    assert!(verified[0].captured && !verified[0].cut_short);
    // Nothing in an OBS take can show it whole.
    assert!(!verified[1].captured && !verified[1].renderable && verified[1].cut_short);
    assert_eq!(
        verified[1].short_take.map(|p| p.cause),
        Some(PartialCause::DriveWent)
    );
}

/// A take whose drive was not seen gone is left to its files alone.
#[test]
fn a_take_not_on_the_drive_went_list_is_not_marked_for_it() {
    let scratch = Scratch::new("drive_went_not_listed_2014");
    let obs = scratch.join("chain_01_b0");
    obs_take(&obs);
    let manifest = manifest_of(&[&obs]);
    let mut verified = checked(&manifest);
    mark_files_partial(&manifest, &mut verified, None, None);
    assert!(verified[0].captured && verified[0].short_take.is_none());
}

/// A take its files already showed cut off keeps that reason when its drive
/// was also seen gone: the files say more.
#[test]
fn a_cut_off_take_keeps_its_cause_when_its_drive_went_too() {
    let scratch = Scratch::new("drive_went_cut_off_2014");
    let cut = scratch.join("chain_01_b0");
    hlae_take(&cut, 30, 3, TakeSound::Unfinished);
    let manifest = manifest_of(&[&cut]);
    let mut verified = checked(&manifest);
    mark_files_partial(&manifest, &mut verified, Some(&|| vec![0]), None);
    assert_eq!(
        verified[0].short_take.map(|p| p.cause),
        Some(PartialCause::CutOff)
    );
}

/// A batch caught up on after a restart names an unfinished take by why it
/// ended (`catch_up_takes`), so its short check leaves one alone.
#[test]
fn the_catch_up_short_check_leaves_an_unfinished_take_alone() {
    let scratch = Scratch::new("short_only_2014");
    let cut = scratch.join("chain_01_b0");
    hlae_take(&cut, 30, 3, TakeSound::Unfinished);
    let manifest = manifest_of(&[&cut]);
    let mut verified = checked(&manifest);
    mark_short_takes(&manifest, &mut verified);
    assert!(verified[0].captured && verified[0].short_take.is_none());
}

/// Records for a batch that ended with one more clip started than stopped:
/// the first clip was recording when it ended.
fn one_clip_recording() -> Records {
    let mut records = Records::default();
    records.clip_started(None);
    records
}

/// The take check, whole: a take HLAE never finished, with no markers to
/// say a clip was recording, ends cut off and not captured.
#[test]
fn the_take_check_marks_an_unfinished_take_cut_off() {
    let scratch = Scratch::new("ended_cut_off_2014");
    let cut = scratch.join("chain_01_b0");
    hlae_take(&cut, 30, 3, TakeSound::Unfinished);
    let manifest = manifest_of(&[&cut]);
    let mut verified = checked(&manifest);
    mark_ended_batch_takes(
        &manifest,
        &mut verified,
        None,
        Records::default(),
        CutBy::Cancel,
        None,
    );
    assert!(!verified[0].captured && verified[0].cut_by.is_none());
    assert_eq!(
        verified[0].short_take.map(|p| p.cause),
        Some(PartialCause::CutOff)
    );
}

/// #2020's step 47: the batch's last clip, its stick pulled while it
/// recorded, left an AVI whose header was never finished (no frames) beside
/// a wav with sound whose size was never filled in. The take check calls it
/// cut off, as Render While Capturing's line does, not "no video frames".
#[test]
fn the_take_check_calls_a_take_with_no_frames_and_unfinished_sound_cut_off() {
    let scratch = Scratch::new("ended_cut_off_no_frames_2014");
    let cut = scratch.join("chain_01_b1");
    crate::test_support::unfinished_avi_take(&cut, crate::test_support::wav_bytes(0, 1530));
    let manifest = manifest_of(&[&cut]);
    let mut verified = checked(&manifest);
    mark_ended_batch_takes(
        &manifest,
        &mut verified,
        None,
        Records::default(),
        CutBy::Cancel,
        None,
    );
    assert!(!verified[0].captured && !verified[0].renderable);
    assert_eq!(
        verified[0].short_take,
        Some(PartialTake {
            cause: PartialCause::CutOff,
            video_secs: Some(0.0),
            audio_secs: Some(1.53),
            against: MeasuredAgainst::Sound,
        })
    );
}

/// The same take with a clip still recording when Cancel ended the batch is
/// named by the Cancel: its sound is unfinished because the batch ended.
#[test]
fn the_take_check_names_a_take_the_batchs_end_cut_by_that_end() {
    let scratch = Scratch::new("ended_cancel_2014");
    let cut = scratch.join("chain_01_b0");
    hlae_take(&cut, 30, 3, TakeSound::Unfinished);
    let manifest = manifest_of(&[&cut]);
    let mut verified = checked(&manifest);
    mark_ended_batch_takes(
        &manifest,
        &mut verified,
        None,
        one_clip_recording(),
        CutBy::Cancel,
        None,
    );
    assert!(!verified[0].captured && verified[0].cut_short);
    assert_eq!(verified[0].cut_by, Some(CutBy::Cancel));
    assert_eq!(verified[0].short_take, None);
}

/// The take check reads the drive-went list: an OBS take on it is partial
/// because its drive went.
#[test]
fn the_take_check_marks_an_obs_take_whose_drive_went() {
    let scratch = Scratch::new("ended_drive_went_2014");
    let obs = scratch.join("chain_01_b0");
    obs_take(&obs);
    let manifest = manifest_of(&[&obs]);
    let mut verified = checked(&manifest);
    mark_ended_batch_takes(
        &manifest,
        &mut verified,
        Some(&|| vec![0]),
        Records::default(),
        CutBy::Cancel,
        None,
    );
    assert!(!verified[0].captured);
    assert_eq!(
        verified[0].short_take.map(|p| p.cause),
        Some(PartialCause::DriveWent)
    );
}

/// The drive-went list is asked again after the settle wait: a settling
/// take's look that first sees an OBS take's drive gone during the wait
/// still makes that take partial.
#[test]
fn the_take_check_asks_for_the_drive_went_list_again_after_the_settle() {
    let scratch = Scratch::new("ended_drive_went_late_2014");
    let (obs, cut) = (scratch.join("chain_01_b0"), scratch.join("chain_01_b1"));
    obs_take(&obs);
    hlae_take(&cut, 30, 3, TakeSound::Unfinished);
    let manifest = manifest_of(&[&obs, &cut]);
    let mut verified = checked(&manifest);
    let asked = std::cell::Cell::new(0);
    let drive_went = || {
        asked.set(asked.get() + 1);
        if asked.get() == 1 { vec![] } else { vec![0] }
    };
    mark_ended_batch_takes(
        &manifest,
        &mut verified,
        Some(&drive_went),
        Records::default(),
        CutBy::Cancel,
        Some(std::time::Duration::from_millis(10)),
    );
    assert!(!verified[0].captured);
    assert_eq!(
        verified[0].short_take.map(|p| p.cause),
        Some(PartialCause::DriveWent)
    );
    assert_eq!(
        verified[1].short_take.map(|p| p.cause),
        Some(PartialCause::CutOff)
    );
}

/// The settle wait is taken for a take that can't show itself whole even
/// when no take looked partial: an OBS take alone, its drive seen gone only
/// by a look that lands during the wait (here 50 ms after the first ask),
/// is still made partial.
#[test]
fn the_take_check_asks_for_the_drive_went_list_again_without_another_partial_take() {
    let scratch = Scratch::new("ended_drive_went_late_alone_2014");
    let obs = scratch.join("chain_01_b0");
    obs_take(&obs);
    let manifest = manifest_of(&[&obs]);
    let mut verified = checked(&manifest);
    let first_ask = std::cell::Cell::new(None::<std::time::Instant>);
    let drive_went = || {
        let first = *first_ask.get().get_or_insert_with(std::time::Instant::now);
        first_ask.set(Some(first));
        if first.elapsed() >= std::time::Duration::from_millis(50) {
            vec![0]
        } else {
            vec![]
        }
    };
    mark_ended_batch_takes(
        &manifest,
        &mut verified,
        Some(&drive_went),
        Records::default(),
        CutBy::Cancel,
        Some(std::time::Duration::from_millis(200)),
    );
    assert!(!verified[0].captured);
    assert_eq!(
        verified[0].short_take.map(|p| p.cause),
        Some(PartialCause::DriveWent)
    );
}

/// Without Render While Capturing there is no drive-went list to change,
/// so an OBS take alone is captured and the take check doesn't wait.
#[test]
fn the_take_check_skips_the_settle_wait_without_a_drive_went_list() {
    let scratch = Scratch::new("ended_no_room_obs_2014");
    let obs = scratch.join("chain_01_b0");
    obs_take(&obs);
    let manifest = manifest_of(&[&obs]);
    let mut verified = checked(&manifest);
    let started = std::time::Instant::now();
    mark_ended_batch_takes(
        &manifest,
        &mut verified,
        None,
        Records::default(),
        CutBy::Cancel,
        Some(std::time::Duration::from_secs(5)),
    );
    assert!(verified[0].captured && verified[0].short_take.is_none());
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

/// The take check leaves a whole take captured.
#[test]
fn the_take_check_keeps_a_whole_take_captured() {
    let scratch = Scratch::new("ended_whole_2014");
    let whole = scratch.join("chain_01_b0");
    hlae_take(&whole, 30, 3, TakeSound::Finished);
    let manifest = manifest_of(&[&whole]);
    let mut verified = checked(&manifest);
    mark_ended_batch_takes(
        &manifest,
        &mut verified,
        Some(&|| vec![0]),
        Records::default(),
        CutBy::Cancel,
        None,
    );
    assert!(verified[0].captured && verified[0].renderable && !verified[0].cut_short);
}

/// The reason travels with the block into the manifest file the batch
/// leaves (#19), for a look after the fact.
#[test]
fn a_partial_takes_cause_is_written_to_the_manifest_file() {
    let scratch = Scratch::new("cut_off_manifest_2014");
    let cut = scratch.join("chain_01_b0");
    hlae_take(&cut, 30, 3, TakeSound::Unfinished);
    let manifest = manifest_of(&[&cut]);
    let mut verified = checked(&manifest);
    mark_files_partial(&manifest, &mut verified, None, None);
    let dir = scratch.join("manifests");
    let file =
        crate::manifest_file::write_in(&dir, &manifest, "complete", Some(&verified)).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(
        json["verified"][0]["short_take"]["cause"],
        serde_json::json!("cut_off")
    );
}
