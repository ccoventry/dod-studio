use super::super::fake_obs::{FakeObs, Reply};
use super::*;
use crate::test_support::Scratch;

fn scratch(name: &str) -> Scratch {
    Scratch::new(format_args!("obs_{name}"))
}

/// The layout is load-bearing: the scanner, `take_key` and the renderer all
/// key off `<take>/take0000/<stream>/video.*`.
#[test]
fn folds_a_recording_into_the_stream_folder() {
    let root = scratch("fold");
    let dest = root
        .join("dodstudio_chain_01_b0")
        .join(TAKE_FOLDER)
        .join(STREAM_FOLDER);
    std::fs::create_dir_all(&dest).unwrap();
    let recorded = dest.join("2026-08-28 03-26-01.mp4");
    std::fs::write(&recorded, b"x").unwrap();

    let out = fold_into_take(&recorded, &dest).unwrap();
    assert_eq!(out.file_name().unwrap(), "video.mp4");
    assert!(out.is_file());
    assert!(!recorded.exists(), "the original name should be gone");
    let _ = std::fs::remove_dir_all(&root);
}

/// The container is the user's setting. Renaming an MKV to `.avi` would
/// make it lie to every tool that reads it afterwards.
#[test]
fn keeps_the_container_extension_obs_actually_wrote() {
    let root = scratch("ext");
    let dest = root.join("b0").join(TAKE_FOLDER).join(STREAM_FOLDER);
    std::fs::create_dir_all(&dest).unwrap();
    for (name, want) in [("a.mkv", "video.mkv"), ("b.AVI", "video.avi")] {
        let rec = dest.join(name);
        std::fs::write(&rec, b"x").unwrap();
        let out = fold_into_take(&rec, &dest).unwrap();
        assert_eq!(out.file_name().unwrap(), want);
    }
    let _ = std::fs::remove_dir_all(&root);
}

fn session_recording(dest: &Path, obs_started: std::time::Instant) -> ObsSession {
    ObsSession::recording_for_test(dest, obs_started)
}

/// A start whose wait for OBS's last recording ran out ends the batch,
/// with why (#2027): the session ends it only on a refused
/// `StartRecord`, so this pins the wait's error to that.
#[test]
fn a_start_that_waited_out_the_last_recording_ends_the_batch() {
    let mut session = session_recording(Path::new("unused"), std::time::Instant::now());
    session.note_start_failure(&super::super::client::still_stopping(
        std::time::Duration::from_secs(10),
    ));
    let refused = session.refused().expect("the batch is told to end");
    assert!(refused.contains("still recording 10 s"), "got: {refused}");
    assert_eq!(session.skipped.len(), 1);
}

/// Cancel while a start waits on OBS's last recording ends the start
/// quietly: a cancel is not an OBS failure, so nothing goes on the
/// batch's list of OBS problems and the batch is not refused.
#[test]
fn a_start_cancelled_while_waiting_is_not_an_obs_failure() {
    use super::super::fake_obs::{Reply, serve};

    let root = scratch("cancel_wait");
    let obs = serve(|kind, _| match kind {
        "GetRecordStatus" => Reply::ok(serde_json::json!({ "outputActive": true })),
        _ => Reply::ok(serde_json::json!({})),
    });
    let client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
    let mut session = session_recording(Path::new("unused"), std::time::Instant::now());
    session.active = None;
    session.take_folders = TakeFolders::by_demo(vec![vec![root.join("chain_01_b0")]]);
    session.client = Arc::new(Mutex::new(Some(client)));
    session.cancel = Arc::new(AtomicBool::new(true));

    session.begin_block();

    assert!(session.skipped.is_empty(), "got: {:?}", session.skipped);
    assert_eq!(session.refused(), None);
    assert!(!session.is_dead());
    assert!(session.active.is_none(), "nothing is recording");
    assert_eq!(obs.sent("StartRecord"), 0);
    let _ = std::fs::remove_dir_all(&root);
}

/// A session whose next block starts against a fake OBS answering with
/// `reply`, its current block already stopped.
fn session_starting_against(
    root: &Path,
    reply: impl FnMut(&str, &serde_json::Value) -> Reply + Send + 'static,
) -> (ObsSession, FakeObs) {
    let obs = super::super::fake_obs::serve(reply);
    let client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
    let mut session = ObsSession::planned_for_test(vec![vec![root.join("chain_01_b0")]]);
    session.client = Arc::new(Mutex::new(Some(client)));
    (session, obs)
}

const WAITED: std::time::Duration = std::time::Duration::from_millis(9);

#[test]
fn a_go_ahead_while_obs_records_logs_recording() {
    let session = session_recording(Path::new("unused"), std::time::Instant::now());

    assert!(session.has_active_block());
    assert_eq!(
        session.go_ahead_line(WAITED),
        crate::messages::obs_recording_game_waited(9)
    );
}

/// A block whose start OBS refused records nothing, so the go-ahead's
/// log line must not say the clip is recording (#2071). The refusal is
/// `SetRecordDirectory`'s, which leaves the batch going, so the line says
/// the game plays on.
#[test]
fn a_block_whose_start_obs_refused_is_not_recording() {
    let root = scratch("refused_start");
    let (mut session, obs) = session_starting_against(&root, |kind, _| match kind {
        "GetRecordStatus" => Reply::ok(serde_json::json!({ "outputActive": false })),
        "SetRecordDirectory" => Reply::err("refused"),
        _ => Reply::ok(serde_json::json!({})),
    });

    session.begin_block();

    assert_eq!(session.skipped.len(), 1, "got: {:?}", session.skipped);
    assert!(!session.has_active_block());
    assert_eq!(obs.sent("StartRecord"), 0);
    assert_eq!(
        session.go_ahead_line(WAITED),
        crate::messages::obs_not_recording_game_plays_on(9)
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// #2271's case: a block whose take folder can't be made records
/// nothing, so its clip is handed over as unrecorded, once.
#[test]
fn a_block_whose_take_folder_cannot_be_made_is_reported_unrecorded() {
    let root = scratch("unmakeable_take");
    let block = root.join("chain_01_b0");
    std::fs::create_dir_all(&block).unwrap();
    // A file where the stream folder's parent goes.
    std::fs::write(block.join(TAKE_FOLDER), b"x").unwrap();
    let mut session = ObsSession::planned_for_test(vec![vec![block.clone()]]);

    session.begin_block();

    assert!(!session.has_active_block());
    assert_eq!(session.take_unrecorded(), std::slice::from_ref(&block));
    assert!(session.take_unrecorded().is_empty());
    // Said on disk too, for a catch-up after Studio closed mid-batch.
    assert_eq!(take_state::read(&block), Some(not_recorded()));
    let _ = std::fs::remove_dir_all(&root);
}

fn not_recorded() -> ObsTakeState {
    ObsTakeState {
        not_recorded: true,
        ..ObsTakeState::default()
    }
}

/// #2271: a block whose start OBS refused is handed over as unrecorded
/// too.
#[test]
fn a_block_whose_start_failed_is_reported_unrecorded() {
    let root = scratch("unrecorded_start");
    let (mut session, _obs) = session_starting_against(&root, |kind, _| match kind {
        "GetRecordStatus" => Reply::ok(serde_json::json!({ "outputActive": false })),
        "SetRecordDirectory" => Reply::err("refused"),
        _ => Reply::ok(serde_json::json!({})),
    });

    session.begin_block();

    assert_eq!(session.take_unrecorded(), [root.join("chain_01_b0")]);
    assert_eq!(
        take_state::read(&root.join("chain_01_b0")),
        Some(not_recorded())
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// Review of #2271: a Cancel during the start's wait is the user's, so
/// the clip is not handed over as one OBS did not record: it reads as
/// not reached, as before.
#[test]
fn a_cancelled_start_is_not_reported_unrecorded() {
    let root = scratch("cancelled_start_unrecorded");
    let (mut session, _obs) = session_starting_against(&root, |kind, _| match kind {
        "GetRecordStatus" => Reply::ok(serde_json::json!({ "outputActive": true })),
        _ => Reply::ok(serde_json::json!({})),
    });
    session.cancel = Arc::new(AtomicBool::new(true));

    session.begin_block();

    assert!(!session.has_active_block());
    assert!(session.take_unrecorded().is_empty());
    assert_eq!(take_state::read(&root.join("chain_01_b0")), None);
    let _ = std::fs::remove_dir_all(&root);
}

/// A refused `StartRecord` ends the batch in the same pass
/// (`ObsSession::refused`), so the go-ahead's line must not say the game
/// plays on (#2071).
#[test]
fn a_go_ahead_after_a_refused_start_record_says_the_batch_ends() {
    let root = scratch("refused_start_record");
    let (mut session, _obs) = session_starting_against(&root, |kind, _| match kind {
        "GetRecordStatus" => Reply::ok(serde_json::json!({ "outputActive": false })),
        "StartRecord" => Reply::err("refused"),
        _ => Reply::ok(serde_json::json!({})),
    });

    session.begin_block();

    assert!(session.is_dead(), "got: {:?}", session.skipped);
    let line = session.go_ahead_line(WAITED);
    assert_eq!(line, crate::messages::obs_not_recording_batch_ends(9));
    assert!(!line.contains("plays on"), "{line}");
    let _ = std::fs::remove_dir_all(&root);
}

/// A Cancel during the start's wait is the user's, not a failure, and
/// ends the batch in the same pass (#2071).
#[test]
fn a_go_ahead_after_a_cancelled_start_has_no_failed_wording() {
    let root = scratch("cancelled_start_line");
    let (mut session, _obs) = session_starting_against(&root, |kind, _| match kind {
        "GetRecordStatus" => Reply::ok(serde_json::json!({ "outputActive": true })),
        _ => Reply::ok(serde_json::json!({})),
    });
    session.cancel = Arc::new(AtomicBool::new(true));

    session.begin_block();

    let line = session.go_ahead_line(WAITED);
    assert_eq!(line, crate::messages::obs_not_recording_batch_ends(9));
    assert!(!line.contains("fail"), "{line}");
    let _ = std::fs::remove_dir_all(&root);
}

fn start_record_at(at: std::time::Instant) -> Marker {
    Marker {
        at,
        ..super::super::log_tail::parse_marker("[dod-studio] START_RECORD - Tick 900").unwrap()
    }
}

/// Connects `session` to a fake OBS whose `StopRecord` succeeds, naming a
/// recording it leaves in `dest`: a clean stop, which a session with no
/// client never has (#2066).
fn stops_cleanly(session: &mut ObsSession, dest: &Path) -> super::super::fake_obs::FakeObs {
    use super::super::fake_obs::{Reply, serve};
    let recorded = dest.join("2026-12-17 05-00-00.mp4");
    std::fs::write(&recorded, b"x").unwrap();
    let path = recorded.to_string_lossy().into_owned();
    let obs = serve(move |kind, _| match kind {
        "StopRecord" => Reply::ok(serde_json::json!({ "outputPath": path }))
            .then_record_state("OBS_WEBSOCKET_OUTPUT_STOPPED"),
        _ => Reply::ok(serde_json::json!({})),
    });
    let client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
    session.client = Arc::new(Mutex::new(Some(client)));
    obs
}

/// The safety net (#1109): a recording OBS started after the clip's
/// first frame is reported once, with the take it belongs to.
#[test]
fn a_recording_that_started_after_the_clip_is_reported_late_once() {
    let root = scratch("late");
    let block = root.join("chain_01_b0");
    let dest = block.join(TAKE_FOLDER).join(STREAM_FOLDER);
    std::fs::create_dir_all(&dest).unwrap();
    let clip = std::time::Instant::now();
    let obs = clip + std::time::Duration::from_millis(120);
    let mut session = session_recording(&dest, obs);
    assert_eq!(
        session.on_marker(&start_record_at(clip)),
        Some(LateStart {
            take_folder: block.clone(),
            late: std::time::Duration::from_millis(120),
        })
    );
    assert_eq!(session.on_marker(&start_record_at(clip)), None, "once");
    // Kept beside the take for a catch-up after a restart (#20).
    assert_eq!(
        take_state::read(&block),
        Some(ObsTakeState {
            recording: true,
            frozen_ms: None,
            started_late_ms: Some(120),
            salvaged: false,
            not_recorded: false,
            cut_by_batch_end: false,
            cut_by_demo_end: false,
            lead_ms: None,
            lead_prompt: false,
            ran_on_ms: None,
        })
    );
    // The stop ends the recording and keeps the late start.
    let _obs = stops_cleanly(&mut session, &dest);
    session.finish();
    assert_eq!(
        take_state::read(&block),
        Some(ObsTakeState {
            recording: false,
            frozen_ms: None,
            started_late_ms: Some(120),
            salvaged: false,
            not_recorded: false,
            cut_by_batch_end: false,
            cut_by_demo_end: false,
            lead_ms: None,
            lead_prompt: false,
            ran_on_ms: None,
        })
    );

    // OBS started inside the lead-in: in time, but its lead is kept for
    // the kill times (#2067), and that OBS's word came promptly, so the
    // lead counts from it (#1674).
    let mut session = session_recording(&dest, clip);
    let first_frame = clip + std::time::Duration::from_millis(400);
    assert_eq!(session.on_marker(&start_record_at(first_frame)), None);
    let _obs = stops_cleanly(&mut session, &dest);
    session.finish();
    assert_eq!(
        take_state::read(&block),
        Some(ObsTakeState {
            lead_ms: Some(400),
            lead_prompt: true,
            ..ObsTakeState::default()
        })
    );

    // OBS's word came late (a retried start): the lead counts from the
    // ask, so it is kept as not prompt.
    let mut session = session_recording(&dest, clip);
    session.obs_started = Some(RecordStarted {
        at: clip + std::time::Duration::from_millis(800),
        earliest: clip,
        waited_for_previous: None,
    });
    let first_frame = clip + std::time::Duration::from_millis(1600);
    assert_eq!(session.on_marker(&start_record_at(first_frame)), None);
    let _obs = stops_cleanly(&mut session, &dest);
    session.finish();
    assert_eq!(
        take_state::read(&block),
        Some(ObsTakeState {
            lead_ms: Some(1600),
            ..ObsTakeState::default()
        })
    );

    // OBS ahead of the clip, as the lead-in (and the game's wait) leaves it.
    let mut session = session_recording(&dest, clip);
    let first_frame = clip + std::time::Duration::from_millis(900);
    assert_eq!(session.on_marker(&start_record_at(first_frame)), None);
    // A recording stopped in time leaves no state file.
    take_state::save(
        &block,
        ObsTakeState {
            recording: true,
            frozen_ms: None,
            started_late_ms: None,
            salvaged: false,
            not_recorded: false,
            cut_by_batch_end: false,
            cut_by_demo_end: false,
            lead_ms: None,
            lead_prompt: false,
            ran_on_ms: None,
        },
    );
    let _obs = stops_cleanly(&mut session, &dest);
    session.finish();
    assert_eq!(take_state::read(&block), None);
    assert_eq!(
        started_late(clip, clip),
        None,
        "at the same moment: in time"
    );
}

/// A stop that fails (#2066): the take is salvaged from what OBS left in
/// the stream folder, and its state says so for the take check and
/// Render While Capturing, keeping a late start.
#[test]
fn a_take_salvaged_after_a_failed_stop_is_marked_salvaged() {
    let root = scratch("salvaged");
    let block = root.join("chain_01_b0");
    let dest = block.join(TAKE_FOLDER).join(STREAM_FOLDER);
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::write(dest.join("2026-12-17 05-00-00.mp4"), b"x").unwrap();
    // No client, and none to be had: the stop fails, as it does once OBS
    // is gone.
    let mut session = session_recording(&dest, std::time::Instant::now());
    session.active_late_ms = Some(80);
    session.finish();
    assert_eq!(session.take_salvaged(), vec![block.clone()]);
    assert!(session.take_salvaged().is_empty(), "handed over once");
    assert!(session.is_dead(), "with no OBS to reach, the batch ends");
    assert_eq!(session.recorded.len(), 1);
    assert!(session.recorded[0].salvaged);
    assert!(dest.join("video.mp4").is_file());
    assert_eq!(
        take_state::read(&block),
        Some(ObsTakeState {
            recording: false,
            frozen_ms: None,
            started_late_ms: Some(80),
            salvaged: true,
            not_recorded: false,
            cut_by_batch_end: false,
            cut_by_demo_end: false,
            lead_ms: None,
            lead_prompt: false,
            ran_on_ms: None,
        })
    );

    // Nothing to salvage: the take is still not whole, and says so.
    let empty = root.join("chain_01_b1");
    let dest = empty.join(TAKE_FOLDER).join(STREAM_FOLDER);
    std::fs::create_dir_all(&dest).unwrap();
    let mut session = session_recording(&dest, std::time::Instant::now());
    session.finish();
    assert!(session.recorded.is_empty());
    assert!(take_state::is_salvaged(&empty));
    assert_eq!(session.take_salvaged(), vec![empty.clone()]);
    let _ = std::fs::remove_dir_all(&root);
}

/// Review of #2109: the fault that fails the stop (a full or vanished
/// capture drive) can fail the state file's write too. The batch still
/// hears of the salvage, in memory.
#[test]
fn a_salvage_whose_state_file_cannot_be_written_is_still_reported() {
    let root = scratch("salvaged_unwritable");
    let block = root.join("chain_01_b0");
    let dest = block.join(TAKE_FOLDER).join(STREAM_FOLDER);
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::write(dest.join("2026-12-17 05-00-00.mp4"), b"x").unwrap();
    // A folder where the state file goes: every write of it fails.
    std::fs::create_dir_all(block.join(take_state::FILE)).unwrap();
    let mut session = session_recording(&dest, std::time::Instant::now());
    session.finish();
    assert!(!take_state::is_salvaged(&block), "nothing on disk says so");
    assert_eq!(session.take_salvaged(), vec![block.clone()]);
    let _ = std::fs::remove_dir_all(&root);
}

/// Review of #2109: the state on disk says `recording` until the stop
/// has answered, so a Studio that closes while a failing stop waits
/// leaves a take the catch-up names partial, never one that reads whole.
#[test]
fn the_state_says_recording_until_the_stop_answers() {
    use super::super::fake_obs::{Reply, serve};
    let root = scratch("state_during_stop");
    let block = root.join("chain_01_b0");
    let dest = block.join(TAKE_FOLDER).join(STREAM_FOLDER);
    std::fs::create_dir_all(&dest).unwrap();
    take_state::save(
        &block,
        ObsTakeState {
            recording: true,
            frozen_ms: None,
            started_late_ms: None,
            salvaged: false,
            not_recorded: false,
            cut_by_batch_end: false,
            cut_by_demo_end: false,
            lead_ms: None,
            lead_prompt: false,
            ran_on_ms: None,
        },
    );
    let seen = Arc::new(Mutex::new(None));
    let seen_by_obs = Arc::clone(&seen);
    let block_for_obs = block.clone();
    let obs = serve(move |kind, _| {
        if kind == "StopRecord" {
            *seen_by_obs.lock().unwrap() = take_state::read(&block_for_obs);
            return Reply::err("output not running");
        }
        Reply::ok(serde_json::json!({}))
    });
    let client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
    let mut session = session_recording(&dest, std::time::Instant::now());
    session.client = Arc::new(Mutex::new(Some(client)));
    session.finish();
    assert_eq!(
        seen.lock().unwrap().map(|s| s.recording),
        Some(true),
        "while the stop waits"
    );
    assert_eq!(
        take_state::read(&block),
        Some(ObsTakeState {
            recording: false,
            frozen_ms: None,
            started_late_ms: None,
            salvaged: true,
            not_recorded: false,
            cut_by_batch_end: false,
            cut_by_demo_end: false,
            lead_ms: None,
            lead_prompt: false,
            ran_on_ms: None,
        }),
        "once it failed"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// OBS reporting a path that is not there is exactly the "capture ran and
/// produced nothing" case this path has to fail loudly on.
#[test]
fn a_missing_recording_is_an_error_not_a_silent_pass() {
    let root = scratch("missing");
    let err = fold_into_take(&root.join("nope.mp4"), &root).unwrap_err();
    assert!(err.contains("no file is there"), "got: {err}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The game skipped the batch's first demo, whose clips send no triggers:
/// the next demo's clip starts into its own take folder, not theirs.
#[test]
fn a_clip_after_a_skipped_demo_records_into_its_own_folder() {
    let root = scratch("skipped_demo");
    let demo = |clips: [&str; 2]| clips.map(|c| root.join(c)).to_vec();
    let mut session = ObsSession::planned_for_test(vec![
        demo(["chain_01_b0", "chain_01_b1"]),
        demo(["chain_02_b0", "chain_02_b1"]),
    ]);
    for line in [
        "BATCH_PROBLEM\tdemo 1 of 2 skipped: the demo stopped playing",
        "DEMO_START 2 2 2",
        "NEXT_CLIP 2 2 1 2",
        "AUDIO_SYNC - Tick 800",
    ] {
        let line = format!("[dod-studio] {line}");
        session.on_marker(&super::super::log_tail::parse_marker(&line).unwrap());
    }
    // With no OBS connection the start fails, naming the folder it chose.
    assert_eq!(session.take_unrecorded(), [root.join("chain_02_b0")]);
}

/// The session of a batch of two demos with a clip each, recording the first
/// one's, and the OBS it records with.
fn recording_the_first_of_two_demos(name: &str) -> (Scratch, ObsSession, FakeObs) {
    let root = scratch(name);
    let dest = root
        .join("chain_01_b0")
        .join(TAKE_FOLDER)
        .join(STREAM_FOLDER);
    std::fs::create_dir_all(&dest).unwrap();
    let file = dest.join("2026-12-31 20-00-00.mp4");
    std::fs::write(&file, b"x").unwrap();
    let obs = super::super::fake_obs::serve(move |kind, _| match kind {
        "StopRecord" => Reply::ok(serde_json::json!({ "outputPath": file }))
            .then_record_state("OBS_WEBSOCKET_OUTPUT_STOPPED"),
        // The next clip's start is no part of this.
        "SetRecordDirectory" => Reply::err("refused"),
        _ => Reply::ok(serde_json::json!({})),
    });
    let mut session = session_recording(&dest, std::time::Instant::now());
    session.client = Arc::new(Mutex::new(Some(ObsClient::connect(&obs.url, "").unwrap())));
    session.take_folders = TakeFolders::by_demo(vec![
        vec![root.join("chain_01_b0")],
        vec![root.join("chain_02_b0")],
    ]);
    session.take_folders.take_next().unwrap();
    (root, session, obs)
}

fn hear(session: &mut ObsSession, line: &str) {
    let line = format!("[dod-studio] {line}");
    session.on_marker(&super::super::log_tail::parse_marker(&line).unwrap());
}

/// The demo stops mid-clip, so its `STOP_RECORD` never comes: the recording
/// ends at the first word of it, and the take says that it isn't the whole
/// clip. That word is the hook's skip, the next demo's start where there is no
/// events pipe to bring the skip, or the next demo's trigger when its other
/// markers were lost.
#[test]
fn a_clip_whose_demo_stops_ends_its_recording_and_is_partial() {
    let skip = "BATCH_PROBLEM\tdemo 1 of 2 skipped: the demo stopped playing";
    let next_demo = [
        "DEMO_START 2 2 1",
        "NEXT_CLIP 2 2 1 1",
        "AUDIO_SYNC - Tick 800",
    ];
    for (case, first_word) in [skip, next_demo[0], next_demo[1], next_demo[2]]
        .into_iter()
        .enumerate()
    {
        let (root, mut session, obs) =
            recording_the_first_of_two_demos(&format!("demo_stops_{case}"));
        hear(&mut session, first_word);
        assert_eq!(obs.sent("StopRecord"), 1, "stopped at {first_word}");
        assert!(!session.has_active_block());
        assert_eq!(
            take_state::partial_take(&root.join("chain_01_b0").join(TAKE_FOLDER)),
            Some(take_state::PartialTake::CutByDemoEnd)
        );
        assert_eq!(session.recorded.len(), 1, "what it recorded is kept");
        assert!(session.take_salvaged().is_empty(), "OBS's stop worked");
        if first_word != next_demo[2] {
            hear(&mut session, next_demo[2]);
        }
        assert_eq!(obs.sent("StopRecord"), 1);
        assert_eq!(session.take_unrecorded(), [root.join("chain_02_b0")]);
    }
}

/// The hook sends a skip at once, and a clip's `STOP_RECORD` only comes when
/// the engine next prints: for a clip at its demo's end, the word that the
/// next demo can't be loaded is the first of the two.
#[test]
fn a_skip_of_the_next_demo_leaves_the_clip_to_its_own_stop() {
    let (root, mut session, obs) = recording_the_first_of_two_demos("next_demo_skipped");
    hear(
        &mut session,
        "BATCH_PROBLEM\tdemo 2 of 2 skipped: its file is gone",
    );
    assert!(session.has_active_block());
    hear(&mut session, "STOP_RECORD - Tick 900");
    assert_eq!(obs.sent("StopRecord"), 1);
    assert_eq!(
        take_state::partial_take(&root.join("chain_01_b0").join(TAKE_FOLDER)),
        None
    );
}

/// A `STOP_RECORD` lost between two clips of one demo: the first is whole,
/// with some of the demo after it, so it isn't marked partial.
#[test]
fn a_lost_stop_within_a_demo_leaves_its_clip_whole() {
    let (root, mut session, obs) = recording_the_first_of_two_demos("stop_lost");
    let clips = ["chain_01_b0", "chain_01_b1"].map(|clip| root.join(clip));
    session.take_folders = TakeFolders::by_demo(vec![clips.to_vec()]);
    session.take_folders.take_next().unwrap();
    hear(&mut session, "AUDIO_SYNC - Tick 800");
    assert_eq!(obs.sent("StopRecord"), 1);
    assert_eq!(take_state::partial_take(&clips[0].join(TAKE_FOLDER)), None);
}

/// What says nothing of the demo of the clip recording: its own start, a skip
/// of an earlier demo from a pipe that connected late, and another batch's.
#[test]
fn word_of_another_demo_leaves_the_recording_running() {
    let mut session = session_recording(Path::new("unused"), std::time::Instant::now());
    session.take_folders = TakeFolders::by_demo(vec![vec!["a".into()], vec!["b".into()]]);
    session.take_folders.take_next().unwrap();
    session.take_folders.take_next().unwrap();
    for line in [
        "DEMO_START 2 2 1",
        "NEXT_CLIP 2 2 1 1",
        "BATCH_PROBLEM\tdemo 1 of 2 skipped: the demo stopped playing",
        "BATCH_PROBLEM\tdemo 2 of 5 skipped: the demo stopped playing",
        "DEMO_START 3 5 1",
    ] {
        hear(&mut session, line);
        assert!(session.has_active_block(), "{line}");
    }
}

/// OBS gone for good at a clip's end may record on, which the batch's last
/// word says; gone between two clips, it records nothing.
#[test]
fn obs_lost_at_a_clips_end_may_still_be_recording() {
    let root = scratch("left_recording");
    let dest = root.join("b0").join(TAKE_FOLDER).join(STREAM_FOLDER);
    std::fs::create_dir_all(&dest).unwrap();
    let mut session = session_recording(&dest, std::time::Instant::now());
    session.finish();
    assert!(session.is_dead());
    assert!(session.lost_reason().contains("still be recording"));

    let mut session = ObsSession::planned_for_test(vec![vec![root.join("b1")]]);
    session.begin_block();
    assert!(session.is_dead());
    assert!(!session.lost_reason().contains("still be recording"));
}

/// The same for an OBS that goes away when asked to start, and not for one
/// gone before it was asked.
#[test]
fn obs_lost_as_a_clip_starts_may_still_be_recording() {
    for (gone_at, may_record) in [("StartRecord", true), ("SetRecordDirectory", false)] {
        let root = scratch(&format!("lost_at_{gone_at}"));
        let gone = std::sync::atomic::AtomicBool::new(false);
        let obs = super::super::fake_obs::serve_all(move |kind, _| {
            if kind == gone_at {
                gone.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            (!gone.load(std::sync::atomic::Ordering::SeqCst))
                .then(|| Reply::ok(serde_json::json!({ "outputActive": false })))
        });
        let mut session = ObsSession::planned_for_test(vec![vec![root.join("b0")]]);
        session.client = Arc::new(Mutex::new(Some(ObsClient::connect(&obs.url, "").unwrap())));
        session.begin_block();
        assert!(session.is_dead(), "{gone_at}");
        assert_eq!(
            session.lost_reason().contains("still be recording"),
            may_record,
            "{gone_at}"
        );
    }
}
