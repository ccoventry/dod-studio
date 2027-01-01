use super::*;
use crate::hlcr::scanner::scan_folder_background;
use crate::test_support::Scratch;

/// How a take's `sound.wav` stands.
#[derive(Clone, Copy)]
enum Sound {
    /// Its header's `data` size not filled in, with sound after it.
    Recording,
    Finished,
    /// No wav: the game's sound export is off.
    Off,
}

/// One clip of a batch in `capture`, recorded as far as `sound` says, or not
/// started (`None`).
fn block(capture: &Scratch, index: usize, sound: Option<Sound>) -> CaptureBlock {
    let folder = capture.join("session_1").join(format!("chain_01_b{index}"));
    if let Some(sound) = sound {
        let take = folder.join("take0000");
        std::fs::create_dir_all(take.join("all")).unwrap();
        for frame in 0..3 {
            std::fs::write(take.join("all").join(format!("{frame:05}.bmp")), b"bmp").unwrap();
        }
        write_sound(&take, sound);
    }
    CaptureBlock {
        demo_name: "chain_01".into(),
        block_index: index,
        drive_index: 0,
        take_folder: folder,
        take_key: format!("session_1/chain_01_b{index}"),
        source_streak_indices: vec![index],
        start_tick: 0,
        end_tick: 0,
        record_start_tick: 0,
        record_stop_tick: 0,
        ramped_gaps: 0,
        plan: None,
        planned_bytes: None,
        route_link: None,
    }
}

fn write_sound(take: &Path, sound: Sound) {
    const SOUND_BYTES: u32 = 88_200;
    let size = match sound {
        Sound::Recording => 0,
        Sound::Finished => SOUND_BYTES,
        Sound::Off => return,
    };
    let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&[1, 0, 2, 0]);
    wav.extend_from_slice(&22_050u32.to_le_bytes());
    wav.extend_from_slice(&SOUND_BYTES.to_le_bytes());
    wav.extend_from_slice(&[4, 0, 16, 0]);
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&size.to_le_bytes());
    wav.resize(wav.len() + SOUND_BYTES as usize, 0);
    std::fs::write(take.join("sound.wav"), wav).unwrap();
}

/// Gives the take's frames the time `written`.
fn date_frames(block: &CaptureBlock, written: SystemTime) {
    for frame in std::fs::read_dir(block.take_folder.join("take0000/all")).unwrap() {
        let file = std::fs::File::options()
            .write(true)
            .open(frame.unwrap().path())
            .unwrap();
        file.set_modified(written).unwrap();
    }
}

fn long_ago() -> SystemTime {
    SystemTime::now() - CLOSES_WITHIN * 2
}

/// Puts `video` in the take as its stream's `name`, for its frames.
fn write_video(block: &CaptureBlock, name: &str, video: &[u8]) {
    let stream = block.take_folder.join("take0000").join("all");
    let _ = std::fs::remove_dir_all(&stream);
    std::fs::create_dir_all(&stream).unwrap();
    std::fs::write(stream.join(name), video).unwrap();
}

/// An AVI of `riff_size`, its header's `RIFF` size as its writer left it.
fn avi(riff_size: u32) -> Vec<u8> {
    let mut avi = b"RIFF".to_vec();
    avi.extend_from_slice(&riff_size.to_le_bytes());
    avi.extend_from_slice(b"AVI ");
    avi.resize(8 + WHOLE_RIFF as usize, 0);
    avi
}
const WHOLE_RIFF: u32 = 100;

/// What Scan for Takes lists in `capture` given `look`, by clip number, and
/// how many it says are still recording.
fn scan(capture: &Scratch, look: CaptureLook) -> (Vec<String>, usize) {
    let (clip_tx, clip_rx) = std::sync::mpsc::channel();
    let (status_tx, _status) = std::sync::mpsc::channel();
    scan_folder_background(vec![capture.path().to_path_buf()], clip_tx, status_tx);
    let mut clips: Vec<ClipData> = clip_rx.try_iter().collect();
    let left_out = leave_out_being_written(&mut clips, &[look]);
    let listed = clips
        .iter()
        .filter_map(|c| c.take_folder.split("chain_01_").nth(1))
        .map(|rest| rest[..2].to_string())
        .collect();
    (listed, left_out)
}

/// The clip the running batch records is left out in every capture mode, and
/// listed once its files are closed.
#[test]
fn the_clip_being_recorded_is_left_out_of_a_scan() {
    for sound in [Sound::Recording, Sound::Off] {
        let capture = Scratch::new("take_writing_recording");
        let blocks = [
            block(&capture, 0, Some(Sound::Finished)),
            block(&capture, 1, Some(sound)),
            block(&capture, 2, None),
        ];
        let watched = WatchedBlocks::default();
        let look_at = |now: Instant| {
            let mut look = CaptureLook::new(watched.at(now));
            look.add_batch(&blocks, 300, BatchOf::ThisStudio);
            look
        };
        let now = Instant::now();
        watched.started(&blocks[1].take_folder);
        assert_eq!(scan(&capture, look_at(now)), (vec!["b0".to_string()], 1));

        write_sound(&blocks[1].take_folder.join("take0000"), Sound::Finished);
        watched.stopped(now);
        assert_eq!(scan(&capture, look_at(now)).1, 1, "its video still closes");
        let closed = now + CLOSES_WITHIN;
        assert_eq!(
            scan(&capture, look_at(closed)),
            (vec!["b0".to_string(), "b1".to_string()], 0)
        );
    }
}

/// Render While Capturing queues a clip the moment it settles, so its own scan
/// has to find it then, and no earlier scan before it.
#[test]
fn a_settled_clip_is_listed_at_once() {
    let watched = WatchedBlocks::default();
    let (first, second) = (Path::new("D:/cap/s/b0"), Path::new("D:/cap/s/b1"));
    let now = Instant::now();
    watched.started(first);
    watched.stopped(now);
    watched.settling(first);
    let later = now + CLOSES_WITHIN * 2;
    watched.started(second);
    assert_eq!(watched.at(later), [first, second]);
    watched.settled(Path::new("d:\\CAP\\s\\b0\\"));
    assert_eq!(watched.at(later), [second]);
    // Looked at for as long as that takes on a slow drive (#2273), but one
    // that never settles is not held for good.
    watched.stopped(later);
    watched.settling(second);
    let much_later = later + Duration::from_secs(3600);
    assert_eq!(watched.at(much_later), [second]);
    watched.never_settled(second, much_later);
    assert_eq!(watched.at(much_later), [second]);
    assert!(watched.at(much_later + SETTLE_MARGIN).is_empty());
    watched.started(first);
    watched.clear();
    assert!(watched.at(now).is_empty());
}

/// The next demo loads while a clip is still looked at, and ends only one
/// whose own stop was never heard (#2273).
#[test]
fn the_next_demo_ends_no_clip_that_is_still_settling() {
    let watched = WatchedBlocks::default();
    let (unheard, last) = (Path::new("D:/cap/s/b0"), Path::new("D:/cap/s/b1"));
    let now = Instant::now();
    watched.started(unheard);
    watched.started(last);
    watched.stopped(now);
    watched.settling(last);
    assert_eq!(watched.at(now), [unheard, last]);
    assert_eq!(watched.at(now + CLOSES_WITHIN), [last]);
    watched.stopped(now + Duration::from_secs(2));
    let much_later = now + Duration::from_secs(3600);
    assert_eq!(watched.at(much_later), [last]);
    watched.settled(last);
    assert!(watched.at(much_later).is_empty());
}

/// Two clips that stop at the same tick in two demos, the first of which was
/// skipped: Render While Capturing looks at the skipped one's folder, and the
/// clip that was captured is listed without its answer.
#[test]
fn a_look_at_another_clip_holds_no_finished_one() {
    let watched = WatchedBlocks::default();
    let (skipped, captured) = (Path::new("D:/cap/s/b0"), Path::new("D:/cap/s/b1"));
    let now = Instant::now();
    watched.started(captured);
    watched.stopped(now);
    watched.settling(skipped);
    assert_eq!(watched.at(now), [captured]);
    assert!(watched.at(now + CLOSES_WITHIN).is_empty());
}

#[test]
fn giving_up_on_a_take_ends_no_clip_being_recorded_there() {
    let watched = WatchedBlocks::default();
    let clip = Path::new("D:/cap/s/b0");
    let now = Instant::now();
    watched.started(clip);
    watched.never_settled(clip, now);
    assert_eq!(watched.at(now + SETTLE_MARGIN * 2), [clip]);
}

/// A batch another Studio window runs: the take it writes to is the one that
/// records, sound or no sound.
#[test]
fn the_clip_another_window_records_is_left_out() {
    for (sound, left_out) in [
        (Sound::Recording, 1),
        (Sound::Off, 1),
        // Between two clips.
        (Sound::Finished, 0),
    ] {
        let capture = Scratch::new("take_writing_elsewhere");
        let blocks = [
            block(&capture, 0, Some(Sound::Off)),
            block(&capture, 1, Some(sound)),
            block(&capture, 2, None),
        ];
        date_frames(&blocks[0], long_ago());
        let mut look = CaptureLook::default();
        look.add_batch(&blocks, 300, BatchOf::Elsewhere);
        let (listed, count) = scan(&capture, look);
        assert_eq!(count, left_out);
        assert_eq!(listed.len(), 2 - left_out);
    }
}

/// An OBS clip gets the name a scan looks for once OBS has closed it, so the
/// newest one another window's batch has on disk is done, while the next one
/// records under OBS's own name.
#[test]
fn another_windows_finished_obs_clip_stays_listed() {
    let capture = Scratch::new("take_writing_obs");
    let blocks = [
        block(&capture, 0, Some(Sound::Off)),
        block(&capture, 1, Some(Sound::Off)),
    ];
    // Enough of an MP4 for `scanner::media_probe` to find its sound track.
    let mut with_sound = b"\0\0\0\x10ftypisom\0\0\0\0".to_vec();
    with_sound.extend_from_slice(b"hdlr\0\0\0\0\0\0\0\0soun");
    write_video(&blocks[0], "video.mp4", &with_sound);
    write_video(&blocks[1], "2026-01-01 12-00-00.mp4", &with_sound);
    let mut look = CaptureLook::default();
    look.add_batch(&blocks, 300, BatchOf::Elsewhere);
    assert_eq!(scan(&capture, look), (vec!["b0".to_string()], 0));
}

/// A batch's manifest can stay planned after it is over (Studio was
/// restarted meanwhile). Its last take has no sound to say it's done, and is
/// left out only for moments after its last frame, not for as long as some
/// game captures.
#[test]
fn a_stale_batchs_finished_take_stays_listed_while_another_captures() {
    let capture = Scratch::new("take_writing_stale");
    let stale = [block(&capture, 0, Some(Sound::Off))];
    let other = Scratch::new("take_writing_stale_other");
    let running = [block(&other, 0, Some(Sound::Recording))];
    let look = || {
        let mut look = CaptureLook::new(vec![running[0].take_folder.clone()]);
        look.add_batch(&running, 300, BatchOf::ThisStudio);
        look.add_batch(&stale, 300, BatchOf::Elsewhere);
        look
    };
    assert_eq!(scan(&capture, look()), (vec![], 1), "it just got a frame");
    // The second: a network drive's clock an hour ahead.
    for written in [long_ago(), SystemTime::now() + CLOSES_WITHIN * 360] {
        date_frames(&stale[0], written);
        assert_eq!(scan(&capture, look()), (vec!["b0".to_string()], 0));
    }
}

/// HLAE closes the sound file, and its FFmpeg the video after it, however
/// long that takes: the video's own header says when.
#[test]
fn a_take_whose_video_is_still_being_closed_is_left_out() {
    for batch_of in [BatchOf::ThisStudio, BatchOf::Elsewhere] {
        let capture = Scratch::new("take_writing_video_open");
        let blocks = [block(&capture, 0, Some(Sound::Finished))];
        let look = || {
            let mut look = CaptureLook::default();
            look.add_batch(&blocks, 300, batch_of);
            look
        };
        // As FFmpeg versions leave it while they write.
        for unfinished in [0, u32::MAX] {
            write_video(&blocks[0], "video.avi", &avi(unfinished));
            assert_eq!(scan(&capture, look()), (vec![], 1), "{batch_of:?}");
        }
        write_video(&blocks[0], "video.avi", &avi(WHOLE_RIFF));
        assert_eq!(scan(&capture, look()), (vec!["b0".to_string()], 0));
    }
}

/// A take whose video FFmpeg is slow to close isn't handed over while a scan
/// would leave it out, and one it never closes doesn't wait for good.
#[test]
fn a_quiet_take_is_settled_once_its_video_is_closed() {
    let capture = Scratch::new("take_writing_settled");
    let take = block(&capture, 0, Some(Sound::Finished));
    let settled = |looks| is_settled(&take.take_folder, looks);
    assert_eq!([1, 2].map(settled), [false, true], "frames, no video");
    write_video(&take, "video.avi", &avi(0));
    assert_eq!([2, 9, 10].map(settled), [false, false, true]);
    write_video(&take, "video.avi", &avi(WHOLE_RIFF));
    assert_eq!([1, 2].map(settled), [false, true]);
}

/// With no capture running, a take whose sound was never finished is a
/// cut-short one and stays listed; so does one of an older batch while
/// another captures.
#[test]
fn a_cut_short_take_stays_listed() {
    let capture = Scratch::new("take_writing_cut_short");
    block(&capture, 0, Some(Sound::Recording));
    assert_eq!(scan(&capture, CaptureLook::default()).1, 0);

    let other = Scratch::new("take_writing_cut_short_other");
    let blocks = [block(&other, 0, Some(Sound::Recording))];
    let mut look = CaptureLook::new(vec![blocks[0].take_folder.clone()]);
    look.add_batch(&blocks, 300, BatchOf::ThisStudio);
    assert_eq!(scan(&capture, look), (vec!["b0".to_string()], 0));
}

/// A HUD pair is one take.
#[test]
fn a_hud_pair_being_recorded_counts_once() {
    let capture = Scratch::new("take_writing_hud");
    let recording = block(&capture, 0, Some(Sound::Recording));
    for stream in ["hudcolor", "hudalpha"] {
        let folder = recording.take_folder.join("take0000").join(stream);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("00000.bmp"), b"bmp").unwrap();
    }
    let look = CaptureLook::new(vec![recording.take_folder]);
    // What clean-up is told to leave alone.
    assert_eq!(look.watched_take_keys().len(), 1);
    assert_eq!(scan(&capture, look), (vec![], 1));
}

/// A take rendered before its batch ends has no rate in its own file yet.
#[test]
fn a_take_of_a_running_batch_has_its_batchs_rate() {
    let capture = Scratch::new("take_writing_rate");
    let blocks = [block(&capture, 0, None)];
    let mut look = CaptureLook::default();
    look.add_batch(&blocks, 120, BatchOf::ThisStudio);
    let take = blocks[0].take_folder.join("take0000");
    assert_eq!(look.capture_fps(&take), Some(120));
    assert_eq!(look.capture_fps(Path::new("D:/other/take0000")), None);
    look.add_batch(&blocks, 0, BatchOf::ThisStudio);
    assert_eq!(look.capture_fps(&take), None, "0 is no rate");
}
