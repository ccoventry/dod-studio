//! The take check's partial takes, by their own files (#1105, #2014).

use super::*;
use crate::capture_manager::verify_capture_takes_settling;
use crate::test_support::{Scratch, TakeSound, hlae_take};
use native::hlcr::take_length::PartialCause;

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
    let verified = checked(&manifest_of(&[&whole, &short, &obs]));
    assert!(verified[0].captured && verified[0].renderable && !verified[0].cut_short);
    assert!(!verified[1].captured && !verified[1].renderable && verified[1].cut_short);
    assert_eq!(
        verified[1].short_take,
        Some(PartialTake {
            cause: PartialCause::StoppedEarly,
            video_secs: Some(0.5),
            audio_secs: Some(3.0)
        })
    );
    // An OBS take's length isn't read: it isn't judged.
    assert!(verified[2].captured && !verified[2].cut_short);
}

/// A take still being finished when the batch ends looks short at first:
/// with a settle it is looked at again, and a whole one is captured.
#[test]
fn a_take_finished_during_the_settle_is_not_short() {
    let scratch = Scratch::new("short_take_settle_1105");
    let folder = scratch.join("chain_01_b0");
    hlae_take(&folder, 5, 3, TakeSound::Finished);
    let manifest = manifest_of(&[&folder]);
    let stream = folder.join("take0000").join("all");
    let writer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(50));
        for i in 5..30 {
            std::fs::write(stream.join(format!("{i:05}.bmp")), b"bmp").unwrap();
        }
    });
    let verified = verify_capture_takes_settling(
        &manifest,
        Some(std::time::Duration::from_millis(500)),
        &mut |_| {},
    );
    writer.join().unwrap();
    assert!(verified[0].captured && verified[0].short_take.is_none());
}

/// #2014 (review finding 31): a drive that went and came back while the
/// clip recorded, with nothing seeing it go (the last clip, a hold, a gap
/// between two looks, a batch without Render While Capturing), left frames
/// and sound that agree beside a wav HLAE never finished. Its files alone
/// make it partial: not captured, not renderable.
#[test]
fn a_take_hlae_never_finished_is_not_captured_with_no_drive_seen_gone() {
    let scratch = Scratch::new("cut_off_2014");
    let cut = scratch.join("chain_01_b0");
    hlae_take(&cut, 30, 3, TakeSound::Unfinished);
    let manifest = manifest_of(&[&cut]);
    let mut verified = checked(&manifest);
    // Its lengths agree, so the length check alone takes it for whole.
    assert!(verified[0].captured && verified[0].short_take.is_none());
    mark_cut_off_takes(&manifest, &mut verified, None);
    assert!(!verified[0].captured && !verified[0].renderable && verified[0].cut_short);
    assert_eq!(
        verified[0].short_take,
        Some(PartialTake {
            cause: PartialCause::CutOff,
            video_secs: Some(3.0),
            audio_secs: Some(3.0)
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
    mark_cut_off_takes(&manifest, &mut verified, None);
    assert!(
        verified
            .iter()
            .all(|v| v.captured && v.short_take.is_none())
    );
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
    mark_cut_off_takes(
        &manifest,
        &mut verified,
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
    mark_drive_went_takes(&manifest, &mut verified, &[0, 1, 7]);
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
    mark_drive_went_takes(&manifest, &mut verified, &[]);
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
    mark_cut_off_takes(&manifest, &mut verified, None);
    mark_drive_went_takes(&manifest, &mut verified, &[0]);
    assert_eq!(
        verified[0].short_take.map(|p| p.cause),
        Some(PartialCause::CutOff)
    );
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
    mark_cut_off_takes(&manifest, &mut verified, None);
    let dir = scratch.join("manifests");
    let file =
        crate::manifest_file::write_in(&dir, &manifest, "complete", Some(&verified)).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(
        json["verified"][0]["short_take"]["cause"],
        serde_json::json!("cut_off")
    );
}
