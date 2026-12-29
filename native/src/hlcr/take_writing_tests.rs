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
        watched.stopped(ClosedBy::Time, now);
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
    watched.stopped(ClosedBy::Settling, now);
    let later = now + CLOSES_WITHIN * 2;
    watched.started(second);
    assert_eq!(watched.at(later), [first, second]);
    watched.settled(Path::new("d:\\CAP\\s\\b0\\"));
    assert_eq!(watched.at(later), [second]);
    // One that never settles is not held for good.
    watched.stopped(ClosedBy::Settling, later);
    assert!(watched.at(later + SETTLES_WITHIN).is_empty());
    watched.started(first);
    watched.clear();
    assert!(watched.at(now).is_empty());
}

/// A batch another Studio window runs: its newest take is the one that may
/// still record, sound or no sound.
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
        let mut look = CaptureLook::default();
        look.add_batch(&blocks, 300, BatchOf::Elsewhere);
        assert_eq!(look.take_keys().len(), left_out);
        let (listed, count) = scan(&capture, look);
        assert_eq!(count, left_out);
        assert_eq!(listed.len(), 2 - left_out);
    }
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
