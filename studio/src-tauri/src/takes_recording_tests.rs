use super::*;
use crate::test_support::Scratch;
use native::patch::CaptureBlock;

/// A one-clip batch as its manifest plans it, its take on disk with a frame
/// just written and no sound (sound export off): only another window's batch
/// is judged by that.
fn batch(captures: &Scratch, session_id: &str) -> CaptureManifest {
    let take_folder = captures.path().join(session_id).join("chain_01_b0");
    let stream = take_folder.join("take0000").join("all");
    std::fs::create_dir_all(&stream).unwrap();
    std::fs::write(stream.join("00000.bmp"), b"bmp").unwrap();
    CaptureManifest {
        session_id: session_id.to_string(),
        blocks: vec![CaptureBlock {
            demo_name: "chain_01".to_string(),
            block_index: 0,
            drive_index: 0,
            take_folder,
            take_key: format!("{session_id}/chain_01_b0"),
            source_streak_indices: vec![0],
            start_tick: 0,
            end_tick: 100,
            record_start_tick: 0,
            record_stop_tick: 100,
            ramped_gaps: 0,
            plan: None,
            planned_bytes: None,
            route_link: None,
        }],
        capture_fps: 120,
        capture_mode: String::new(),
        agr_fps: 0,
        streak_uids: Vec::new(),
        streak_sources: Vec::new(),
        one_alone: false,
        project_path: None,
        settings: None,
    }
}

fn take_of(batch: &CaptureManifest) -> PathBuf {
    batch.blocks[0].take_folder.join("take0000")
}

fn own(watched: &[&CaptureManifest], session: Option<&CaptureManifest>) -> Option<OwnBatch> {
    Some(OwnBatch {
        watched: watched
            .iter()
            .map(|m| m.blocks[0].take_folder.clone())
            .collect(),
        session_id: session.map(|m| m.session_id.clone()),
    })
}

/// This Studio's own batch is judged by its markers, so a clip they say is
/// closed is listed at once; any other planned batch by its takes' files.
#[test]
fn only_the_running_batch_of_this_studio_goes_by_its_markers() {
    let captures = Scratch::new("takes_recording_own");
    let (mine, other) = (batch(&captures, "mine"), batch(&captures, "other"));
    let writing = |own: Option<OwnBatch>, planned: &[CaptureManifest]| {
        let look = look_from(own, planned);
        [&mine, &other].map(|m| look.may_be_writing(&take_of(m)))
    };
    let planned = [mine.clone(), other.clone()];
    assert_eq!(writing(own(&[], Some(&mine)), &planned), [false, true]);
    assert_eq!(writing(own(&[&mine], Some(&mine)), &planned), [true, true]);
    // Before its manifest is made there is no session to know it by.
    assert_eq!(writing(own(&[], None), &planned), [true, true]);
    // No batch here: what the markers last said is not asked, and a restart
    // leaves `mine` a batch nobody watches.
    assert_eq!(writing(None, &planned), [true, true]);
    assert_eq!(writing(None, &[]), [false, false], "nothing captures");
    assert_eq!(
        look_from(None, &planned).capture_fps(&take_of(&other)),
        Some(120)
    );
}

/// The calls that keep the watch right and the clean-ups that ask it need an
/// `AppHandle` and a running game, so they are checked in the source.
#[test]
fn the_batch_and_clean_up_ask_and_tell_the_watch() {
    /// `source` from `start` up to `end`.
    fn part<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
        let from = source.find(start).unwrap_or_else(|| panic!("no {start}"));
        let rest = &source[from..];
        &rest[..rest.find(end).unwrap_or_else(|| panic!("no {end}"))]
    }
    let capture = include_str!("capture_manager.rs");
    for (start, end, call) in [
        ("fn claim_batch(", "\n}", "batch_claimed()"),
        ("EngineEvent::DemoLoading(", "after_clip.", "demo_started()"),
        ("EngineEvent::ClipStarted(", "if let", "clip_started(&"),
        ("EngineEvent::ClipRecorded(", "if let", "clip_stopped()"),
    ] {
        let call = format!("crate::takes_recording::{call}");
        assert!(part(capture, start, end).contains(&call), "{start}: {call}");
    }

    let room = include_str!("capture_room_manager.rs");
    // Said before the wait for it starts, and after the stop.
    let recorded = part(room, "fn clip_recorded(", "std::thread::spawn(");
    assert!(recorded.contains("takes_recording::clip_settling(&block.folder)"));
    // A take that never settled stays left out of scans a moment longer.
    let settled = part(
        room,
        "let Some(bytes) = settled else {",
        "if let Some(held)",
    );
    let (never_settled, settled) = settled.split_once("};").expect("its else");
    assert!(never_settled.contains("takes_recording::clip_never_settled(&block.folder)"));
    assert!(settled.contains("takes_recording::clip_settled(&block.folder)"));

    // Or the scan for its render leaves out what was just handed over.
    let settle = part(include_str!("capture_room_settle.rs"), "fn settle(", "\n}");
    assert!(settle.contains("take_writing::is_settled(folder, steady)"));

    let cleanup = include_str!("take_cleanup_manager.rs");
    let finished = part(cleanup, "fn remove_finished(", "take_out_of_list(");
    assert!(finished.contains("takes_recording::look(&app).may_be_writing(path)"));
    let in_use = part(cleanup, "fn takes_in_use(", "\n}");
    assert!(in_use.contains("takes_recording::look(app).watched_take_keys()"));
}
