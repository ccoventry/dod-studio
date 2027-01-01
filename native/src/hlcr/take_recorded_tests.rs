use super::*;
use crate::hlcr::take_meta::RenderOutcome;
use crate::test_support::Scratch;
use std::time::Duration;

fn set_modified(file: &Path, unix_ms: u64) {
    let at = filetime::FileTime::from_system_time(UNIX_EPOCH + Duration::from_millis(unix_ms));
    filetime::set_file_mtime(file, at).unwrap();
}

fn attempt_at(started_unix_ms: u64) -> RenderAttempt {
    RenderAttempt {
        started_unix_ms,
        stream: "all".to_string(),
        codec: "prores".to_string(),
        custom_codec_args: String::new(),
        fps: 120,
        outcome: RenderOutcome::Finished,
        output_path: "E:/out/a.mov".to_string(),
        output_size_bytes: None,
        stops_short: None,
        error: None,
        take: None,
        take_recorded_unix_ms: None,
    }
}

/// The oldest of the files the take was recorded into: each stream's first
/// frame or video and the wavs. Later frames and Studio's own files don't
/// count.
#[test]
fn a_take_is_recorded_from_its_oldest_first_frame_video_or_wav() {
    let root = Scratch::new("take_recorded_oldest");
    let take = root.join("take0000");
    for stream in ["all", "hudcolor", "obs"] {
        std::fs::create_dir_all(take.join(stream)).unwrap();
    }
    let all = take.join("all").join("00000.bmp");
    let later = take.join("all").join("00001.bmp");
    let hud = take.join("hudcolor").join("00000.bmp");
    let video = take.join("obs").join("video.mkv");
    let wav = take.join("sound.wav");
    let ours = take.join("dodstudio_take.json");
    for (file, at) in [
        (&all, 5_000),
        (&later, 1_000),
        (&hud, 4_000),
        (&video, 3_000),
        (&wav, 9_000),
        (&ours, 500),
    ] {
        std::fs::write(file, b"x").unwrap();
        set_modified(file, at);
    }
    assert_eq!(recorded_unix_ms(&take), Some(3_000));

    std::fs::remove_file(&video).unwrap();
    assert_eq!(recorded_unix_ms(&take), Some(4_000));
}

/// A wav alone still dates the take; a folder holding nothing it was
/// recorded into has no time, and then every attempt may be its render.
#[test]
fn a_take_with_none_of_its_files_has_no_recorded_time() {
    let root = Scratch::new("take_recorded_none");
    let take = root.join("take0000");
    std::fs::create_dir_all(take.join("all")).unwrap();
    assert_eq!(recorded_unix_ms(&take), None);
    assert_eq!(recorded_unix_ms(&root.join("gone")), None);
    assert!(may_be_its_render(&attempt_at(1), None));

    let wav = take.join("sound.wav");
    std::fs::write(&wav, b"x").unwrap();
    set_modified(&wav, 2_000);
    assert_eq!(recorded_unix_ms(&take), Some(2_000));
}

/// A render that started before the take was recorded is never its own;
/// one that started then or later may be.
#[test]
fn only_renders_started_once_the_take_was_recorded_are_kept() {
    let root = Scratch::new("take_recorded_filter");
    let take = root.join("take0000");
    std::fs::create_dir_all(take.join("all")).unwrap();
    let frame = take.join("all").join("00000.bmp");
    std::fs::write(&frame, b"x").unwrap();
    set_modified(&frame, 10_000);

    assert!(!may_be_its_render(&attempt_at(9_999), Some(10_000)));
    assert!(may_be_its_render(&attempt_at(10_000), Some(10_000)));
    let kept = renders_since_recorded(
        &take,
        vec![attempt_at(9_000), attempt_at(10_000), attempt_at(12_000)],
    );
    let starts: Vec<u64> = kept.iter().map(|a| a.started_unix_ms).collect();
    assert_eq!(starts, [10_000, 12_000]);
}

fn attempt_for(started_unix_ms: u64, take_recorded_unix_ms: u64) -> RenderAttempt {
    RenderAttempt {
        take_recorded_unix_ms: Some(take_recorded_unix_ms),
        ..attempt_at(started_unix_ms)
    }
}

/// #2365: an attempt that stored its take's time counts only while the take
/// still tells that time, within FAT's 2 s, whenever it started: a drive
/// whose clock runs ahead of the PC's dates the take after its render's
/// start, and another take moved into the folder tells another time.
#[test]
fn a_stored_take_time_decides_whatever_the_start() {
    assert!(may_be_its_render(&attempt_for(9_000, 10_000), Some(10_000)));
    assert!(may_be_its_render(&attempt_for(9_000, 10_000), Some(12_000)));
    assert!(may_be_its_render(&attempt_for(9_000, 10_000), Some(8_000)));
    assert!(!may_be_its_render(
        &attempt_for(9_000, 10_000),
        Some(12_001)
    ));
    assert!(!may_be_its_render(
        &attempt_for(20_000, 10_000),
        Some(5_000)
    ));
    assert!(!may_be_its_render(
        &attempt_for(20_000, 10_000),
        Some(3_610_000)
    ));
    // An older build's attempt, with no stored time, keeps the start check.
    assert!(!may_be_its_render(&attempt_at(9_000), Some(10_000)));
    assert!(may_be_its_render(&attempt_at(20_000), Some(10_000)));
    // A take whose time can't be read counts every attempt, as before.
    assert!(may_be_its_render(&attempt_for(9_000, 10_000), None));
}

/// The first frame the stored time was read from is gone, and the sound was
/// written later.
#[test]
fn a_render_from_after_the_sound_was_written_can_be_of_what_is_gone() {
    let sound = Some(60_000);
    let gone = |attempt| may_have_rendered_what_is_gone(&attempt, sound);
    assert!(gone(attempt_for(70_000, 5_000)));
    assert!(gone(attempt_at(70_000)));
    // A drive whose clock is ahead: the stored time is the sound's.
    assert!(gone(attempt_for(30_000, 60_000)));
    // An older recording's, at the same place.
    assert!(!gone(attempt_for(30_000, 5_000)));
    assert!(!gone(attempt_at(30_000)));
    assert!(may_have_rendered_what_is_gone(&attempt_at(1), None));
}

/// #2365: an older build's attempt that started before an attempt turned
/// down by its stored time doesn't count either, so it can't stand in for
/// that newer attempt as the stream's last; one started after it still does.
#[test]
fn an_older_builds_attempt_before_a_turned_down_one_is_not_counted() {
    let root = Scratch::new("take_recorded_turned_down");
    let take = root.join("take0000");
    std::fs::create_dir_all(take.join("all")).unwrap();
    let frame = take.join("all").join("00000.bmp");
    std::fs::write(&frame, b"x").unwrap();
    set_modified(&frame, 10_000);

    let kept = renders_since_recorded(
        &take,
        vec![
            attempt_at(11_000),
            attempt_for(12_000, 500_000),
            attempt_for(13_000, 10_000),
            attempt_at(14_000),
        ],
    );
    let starts: Vec<u64> = kept.iter().map(|a| a.started_unix_ms).collect();
    assert_eq!(starts, [13_000, 14_000]);
}
