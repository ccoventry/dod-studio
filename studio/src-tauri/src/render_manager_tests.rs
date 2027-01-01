use super::autosave::fixtures::{autosave_job, session, settings};
use super::autosave::mark_finished_in_autosave_to;
use super::start::{StartBy, StartClaim};

/// A hand-off with no queue count, as the tests from before #2011 make it.
const HANDOFF: StartBy = StartBy::Handoff {
    clears_seen: None,
    ends_seen: None,
    cancels_seen: None,
};
use super::scan_merge::{MissingFolders, ScannedTake};
use super::*;
use native::hlcr::autosave::{
    EndedRow, RenderJob as AutosaveJob, RenderJobStatus as AutosaveJobStatus,
};
use native::hlcr::scanner::ClipType;
use std::collections::HashSet;

/// A hand-off's refusal as the user reads it (#2011).
fn handoff_refusal(manager: &RenderManager, error: String, clears_seen: Option<usize>) -> String {
    manager.cleared_since_queue(
        error,
        clears_seen,
        crate::messages::render::HANDOFF_EMPTIED_BY_CLEAR,
    )
}

#[test]
fn the_scan_count_is_sent_at_most_every_33_ms_and_once_at_the_end() {
    let start = std::time::Instant::now();
    let at = |ms: u64| start + std::time::Duration::from_millis(ms);
    let mut throttle = ScanCountThrottle::default();
    assert_eq!(throttle.found_one(at(0)), Some(1));
    assert_eq!(throttle.found_one(at(10)), None);
    assert_eq!(throttle.found_one(at(20)), None);
    assert_eq!(throttle.found_one(at(40)), Some(4));
    assert_eq!(throttle.last(), None, "the last count went out already");
    assert_eq!(throttle.found_one(at(50)), None);
    assert_eq!(throttle.last(), Some(5));
}

pub(super) fn attempt(stream: &str, outcome: RenderOutcome, path: &str) -> RenderAttempt {
    RenderAttempt {
        started_unix_ms: 1,
        stream: stream.to_string(),
        codec: "prores".to_string(),
        custom_codec_args: String::new(),
        fps: 300,
        outcome,
        output_path: path.to_string(),
        output_size_bytes: Some(7),
        stops_short: None,
        error: None,
        take: None,
        take_recorded_unix_ms: None,
    }
}

/// #2067: a finished render whose file can't hold its kill times has them
/// listed in app data, under the fingerprint the project keeps.
#[test]
fn a_finished_avi_has_its_kill_times_listed_under_its_fingerprint() {
    use native::hlcr::take_meta::{self, SessionMeta};
    use native::hlcr::take_plan::{PlannedKill, TakePlan};
    let scratch = crate::test_support::Scratch::new("render_kill_list");
    let take = scratch.path().join("take");
    std::fs::create_dir_all(&take).unwrap();
    let mut meta = SessionMeta::new("s", 300);
    meta.plan = Some(TakePlan {
        length_secs: 10.0,
        kill_offsets_secs: vec![2.0],
        sped_up: vec![],
        lead_secs: None,
        kills: vec![PlannedKill {
            at_secs: 2.0,
            headshot: true,
            weapon: "K98".to_string(),
        }],
    });
    take_meta::write(&take, &meta).unwrap();
    let video = scratch.path().join("clip.avi");
    std::fs::write(&video, video.display().to_string()).unwrap();
    let render = attempt("all", RenderOutcome::Finished, &video.to_string_lossy());
    let hash = leave_marks_of_render(&render, "s/take", &take.to_string_lossy()).unwrap();
    let list = kill_list::list_dir().join(format!("{hash}.txt"));
    assert_eq!(std::fs::read_to_string(&list).unwrap(), "v1//2.000,hs,K98");
    let _ = std::fs::remove_file(list);
}

fn entry(stream: &str, outcome: RenderOutcome, path: &str, exists: bool) -> HistoryEntry {
    HistoryEntry {
        attempt: attempt(stream, outcome, path),
        output_exists: exists,
        may_be_its_render: true,
    }
}

#[test]
fn a_stream_rendered_before_is_staged_from_its_newest_surviving_output() {
    let history = vec![
        entry("all", RenderOutcome::Finished, "E:/out/old.mov", true),
        entry("all", RenderOutcome::Failed, "", false),
        entry("hud:hud", RenderOutcome::Finished, "E:/out/hud.mov", true),
        entry("all", RenderOutcome::Finished, "E:/out/new.mov", true),
    ];
    assert_eq!(
        last_finished_output(&history, "all"),
        Some(("E:/out/new.mov".to_string(), Some(7)))
    );
    assert_eq!(
        last_finished_output(&history, "hud:hud"),
        Some(("E:/out/hud.mov".to_string(), Some(7)))
    );
    assert_eq!(last_finished_output(&history, "other"), None);
}

/// #2365: a finished render that can't be of the take as it is now is another
/// recording's at the same path, never this one's; an older one that can be
/// still counts.
#[test]
fn a_render_of_another_take_at_the_same_path_does_not_count() {
    let mut other = entry("all", RenderOutcome::Finished, "E:/out/other.mov", true);
    other.may_be_its_render = false;
    let own = entry("all", RenderOutcome::Finished, "E:/out/own.mov", true);
    assert_eq!(
        last_finished_output(std::slice::from_ref(&other), "all"),
        None
    );
    assert_eq!(
        last_finished_output(&[own, other], "all"),
        Some(("E:/out/own.mov".to_string(), Some(7)))
    );
}

/// A take whose finished render's video had 7 bytes (`attempt`), and that
/// video's path.
fn take_rendered_to(scratch: &crate::test_support::Scratch, video: &str) -> (String, PathBuf) {
    use native::hlcr::take_meta::{self, SessionMeta};
    let take = scratch.path().join("take");
    std::fs::create_dir_all(&take).unwrap();
    let video = scratch.path().join(video);
    let mut meta = SessionMeta::new("s", 300);
    meta.renders = vec![attempt(
        "all",
        RenderOutcome::Finished,
        &video.to_string_lossy(),
    )];
    take_meta::write(&take, &meta).unwrap();
    (take.to_string_lossy().into_owned(), video)
}

/// What a scan of `take` stages as its finished video.
fn staged_video(take: &str) -> Option<(String, Option<u64>)> {
    let history = history_for(take, &mut CloudCheck::new());
    assert_eq!(history.len(), 1);
    last_finished_output(&history, "all")
}

#[test]
fn a_video_that_took_an_old_ones_name_does_not_stage_the_old_take_as_finished() {
    use native::hlcr::clip_id::stream_tag::write_stream_tag;
    let scratch = crate::test_support::Scratch::new("render_name_taken");
    let (take, video) = take_rendered_to(&scratch, "clip.mov");
    std::fs::write(&video, b"another video").unwrap();
    assert_eq!(staged_video(&take), None);
    std::fs::write(&video, b"7 bytes").unwrap();
    let there = Some((video.to_string_lossy().into_owned(), Some(7)));
    assert_eq!(staged_video(&take), there);
    // The size alone can't tell two uncompressed videos of one length apart.
    write_stream_tag(&video, "v1/s/other/99/all").unwrap();
    assert_eq!(staged_video(&take), None);
}

#[test]
fn a_recovered_row_whose_name_was_taken_has_no_video() {
    let scratch = crate::test_support::Scratch::new("render_recover_name_taken");
    let (take, video) = take_rendered_to(&scratch, "clip.mov");
    let mut saved = autosave_job("old", AutosaveJobStatus::Completed, true);
    saved.take_folder = take;
    saved.output_path = video.to_string_lossy().into_owned();
    let mut no_history = saved.clone();
    no_history.take_folder = "Z:/no-such-takes/gone".to_string();
    let session = session(vec![saved, no_history]);
    let recovered = || -> Vec<_> {
        recovered_jobs(&session)
            .into_iter()
            .map(|job| (job.status, job.output_path, job.output_size_bytes))
            .collect()
    };
    let row = |path: &Path, size| {
        let path = path.to_string_lossy().into_owned();
        ("Finished".to_string(), path, size)
    };
    std::fs::write(&video, b"another video").unwrap();
    assert_eq!(
        recovered(),
        [row(Path::new(""), None), row(&video, Some(13))]
    );
    std::fs::write(&video, b"7 bytes").unwrap();
    assert_eq!(recovered(), [row(&video, Some(7)), row(&video, Some(7))]);
    // Nothing took its name: the video's drive may only be unplugged.
    std::fs::remove_file(&video).unwrap();
    assert_eq!(recovered(), [row(&video, None), row(&video, None)]);
}

#[test]
fn a_finished_row_loses_the_name_a_new_render_took() {
    let row = |id: &str, path: &str, start: u64| {
        let mut job = ended_job(10, None, false);
        job.id = id.to_string();
        job.status = "Finished".to_string();
        job.output_path = path.to_string();
        let mut past = entry("all", RenderOutcome::Finished, path, true);
        past.attempt.started_unix_ms = start;
        job.history = vec![past];
        job
    };
    // Row 1 is rendered again, after its own video went; row 3's path is the
    // same one from an export folder saved with the other slash.
    let mut jobs = vec![
        row("0", "E:/out/clip.mov", 1),
        row("1", "E:/out/CLIP.mov", 2),
        row("2", "E:/out/other.mov", 3),
        row("3", "E:\\out/clip.mov", 4),
    ];
    give_video(&mut jobs, "1", "E:/out/CLIP.mov".to_string(), Some(20));
    let videos: Vec<_> = jobs
        .iter()
        .map(|j| (j.output_path.as_str(), j.output_size_bytes))
        .collect();
    let other_size = ended_job(10, None, false).output_size_bytes;
    assert_eq!(
        videos,
        [
            ("", None),
            ("E:/out/CLIP.mov", Some(20)),
            ("E:/out/other.mov", other_size),
            ("", None)
        ]
    );
    assert!(jobs.iter().all(|j| j.status == "Finished"));
    let there: Vec<_> = jobs.iter().map(|j| j.history[0].output_exists).collect();
    assert_eq!(there, [false, false, true, false]);
}

#[test]
fn a_deleted_or_failed_render_does_not_count() {
    let history = vec![
        entry("all", RenderOutcome::Finished, "E:/out/gone.mov", false),
        entry("all", RenderOutcome::Cancelled, "", false),
    ];
    assert_eq!(last_finished_output(&history, "all"), None);
    assert_eq!(last_finished_output(&[], "all"), None);
}

#[test]
fn a_recovered_batch_starts_with_a_config_rebuilt_from_autosave_and_settings() {
    let manager = RenderManager::new();
    let views = manager.install_recovered(
        session(vec![
            autosave_job("a", AutosaveJobStatus::Pending, true),
            autosave_job("b", AutosaveJobStatus::Completed, true),
        ]),
        &settings(),
    );
    assert_eq!(views.len(), 2);
    let (config, starting) = start_config_of(&manager).expect("a recovered batch starts");
    assert_eq!(starting, 1);
    assert_eq!(config.source_folder, "Z:/no-such-takes");
    assert_eq!(config.fps, 300);
    assert_eq!(config.target_codec, RenderCodec::from_str_id("prores"));
    assert_eq!(config.export_directories, vec![PathBuf::from("E:/exports")]);
    assert_eq!(config.max_concurrent_renders, 3);
    assert!(!config.ffmpeg_path.is_empty());
    // Each job keeps its own settings, not the batch's.
    assert_eq!(views[0].codec_id, "h264");
    // A take with no recorded capture rate: the job's own Source FPS.
    assert!(
        views[0]
            .settings_summary
            .ends_with("@ 60fps (Render Settings)"),
        "{}",
        views[0].settings_summary
    );
}

/// "Resumable renders" off (#1451): the cleanup before a batch makes room
/// for the clips alone, with no fallback, so no take goes for segments.
#[test]
fn with_resumable_renders_off_the_first_wave_needs_the_clips_alone() {
    let clip = |frames: usize| ClipData {
        take_folder: "Z:/no-such-take".to_string(),
        clip_type: ClipType::Single,
        img_folder: "all".to_string(),
        wav_file: Some("sound.wav".to_string()),
        base_name: "t".to_string(),
        frame_count: frames,
        width: 64,
        height: 48,
        date: String::new(),
        video_file: None,
        alpha_folder: None,
        clip_name: None,
        partial: None,
        has_no_sound: false,
    };
    let queued: Vec<JobTake> = [100, 300]
        .into_iter()
        .map(|frames| JobTake {
            clip: clip(frames),
            codec: RenderCodec::ProRes422,
            custom_args: String::new(),
            fps: 300,
        })
        .collect();
    let (pieces, fallback) = first_wave_pieces(&queued, 2, PieceRoom::ClipAlone);
    assert_eq!(pieces, [64 * 48 * 3 * 300, 64 * 48 * 3 * 100]);
    assert_eq!(fallback, None);
    let (_, fallback) = first_wave_pieces(&queued, 2, PieceRoom::SegmentsFirst);
    assert_eq!(fallback, Some(pieces));
}

/// #1918 review: the footer and the room made before a batch copy the rows
/// out with `takes_in`, which hands each the rate its render is given
/// (`render_rate`: the batch's when known, else Render Settings'), so both
/// are worked out for the frames the render reads. A take whose own file
/// has a rate is still read at that one, which `native` decides
/// (`take_meta::render_fps`). A finished row needs no room.
#[test]
fn takes_in_hands_each_row_the_rate_its_render_is_given() {
    let manager = RenderManager::new();
    let mut rendering = ended_job(100, Some(60), false);
    rendering.fps = 300;
    let mut finished = ended_job(100, Some(60), false);
    finished.status = "Finished".to_string();
    *lock_or_recover(&manager.jobs) = vec![rendering, finished];
    let takes = manager.takes_in(&["Queued", "Rendering"]);
    assert_eq!(takes.len(), 1, "a finished row needs no room");
    assert_eq!(takes[0].fps, 60, "the batch's rate, not Render Settings'");
}

/// Segment room is only planned for when the setting is on and an
/// export folder's path is short enough for a segment folder (#1451
/// review): otherwise no take goes for room the render won't use.
#[test]
fn segment_room_is_planned_only_with_the_setting_on_and_a_short_enough_folder() {
    let short = PathBuf::from("D:/clips");
    let long = PathBuf::from(format!("D:/{}", "a".repeat(200)));
    let both = [long.clone(), short.clone()];
    assert_eq!(PieceRoom::for_batch(true, &both), PieceRoom::SegmentsFirst);
    assert_eq!(PieceRoom::for_batch(false, &both), PieceRoom::ClipAlone);
    assert_eq!(PieceRoom::for_batch(true, &[long]), PieceRoom::ClipAlone);
}

/// A job started after "Resumable renders" or "Colours" (#2128) was changed
/// mid-batch renders with the new value, like the export folders (#1430).
#[test]
fn a_job_started_after_the_setting_changes_gets_the_new_value() {
    let manager = RenderManager::new();
    let handles = manager.handles();
    let jobs = recovered_jobs(&session(vec![autosave_job(
        "a",
        AutosaveJobStatus::Pending,
        true,
    )]));
    let per_job = |handles: &SchedulerHandles| PerJob {
        export_directories: Vec::new(),
        thread_share: 1,
        clip_tag: None,
        resumable: handles.resumable.is_on(),
        colours: handles.colours.now(),
        live_thread_share: Default::default(),
        segment_runners: Default::default(),
    };
    let config = RenderConfig::default();
    let before = job_config(&config, &jobs[0], per_job(&handles));
    assert!(before.resumable_renders);
    assert_eq!(before.colours, RenderColours::Untagged);
    manager.resumable().saved(false);
    manager.colours().saved("bt709");
    let after = job_config(&config, &jobs[0], per_job(&handles));
    assert!(!after.resumable_renders);
    assert_eq!(after.colours, RenderColours::Bt709);
    assert!(
        config.resumable_renders,
        "the batch's own config is not what decides"
    );
}

/// A running job reads the share the scheduler sets after it started, so
/// its next segment recounts its threads (#1512).
#[test]
fn a_started_job_follows_the_schedulers_thread_share() {
    let jobs = recovered_jobs(&session(vec![autosave_job(
        "a",
        AutosaveJobStatus::Pending,
        true,
    )]));
    let live = native::hlcr::renderer::thread_share::LiveThreadShare::new(3);
    let config = job_config(
        &RenderConfig::default(),
        &jobs[0],
        PerJob {
            export_directories: Vec::new(),
            thread_share: 3,
            clip_tag: None,
            resumable: true,
            colours: RenderColours::Untagged,
            live_thread_share: live.clone(),
            segment_runners: Default::default(),
        },
    );
    live.set(1);
    assert_eq!(
        config.max_concurrent_renders, 3,
        "the share it started with"
    );
    assert_eq!(config.live_thread_share.current(), Some(1));
}

#[test]
fn reset_to_queued_on_a_recovered_finished_row_can_start() {
    let manager = RenderManager::new();
    manager.install_recovered(
        session(vec![autosave_job("b", AutosaveJobStatus::Completed, true)]),
        &settings(),
    );
    assert_eq!(
        start_config_of(&manager).unwrap_err(),
        crate::messages::NOTHING_QUEUED_TO_RENDER
    );
    for job in manager.jobs.lock().unwrap().iter_mut() {
        requeue(job);
    }
    assert!(start_config_of(&manager).is_ok());
}

#[test]
fn a_queued_job_saved_without_its_take_asks_for_a_scan() {
    let manager = RenderManager::new();
    manager.install_recovered(
        session(vec![autosave_job("old", AutosaveJobStatus::Pending, false)]),
        &settings(),
    );
    let err = start_config_of(&manager).unwrap_err();
    assert!(
        err.starts_with("recovered batch: scan again to set "),
        "{}",
        err
    );
    assert!(err.contains("old"), "{}", err);
}

#[test]
fn the_autosave_prompt_stays_away_while_the_process_holds_a_batch() {
    let manager = RenderManager::new();
    assert!(!manager.holds_batch());
    assert!(manager.views().is_empty());
    manager.install_recovered(
        session(vec![autosave_job("a", AutosaveJobStatus::Pending, true)]),
        &settings(),
    );
    assert!(manager.holds_batch());
    assert_eq!(manager.views().len(), 1);
}

// -- The recovery file follows every way a batch starts (#1690) ------------

fn saved(path: &Path) -> RenderSessionData {
    serde_json::from_str(&std::fs::read_to_string(path).expect("a recovery file")).unwrap()
}

fn entry_of<'a>(session: &'a RenderSessionData, name: &str) -> &'a AutosaveJob {
    session
        .jobs
        .iter()
        .find(|j| j.take_folder.ends_with(name))
        .unwrap_or_else(|| panic!("no entry for {name}"))
}

/// The status saved for a row that a recovery queues or lists as finished;
/// one that comes back Cancelled or Error is read with `ended_of`.
fn status_of(session: &RenderSessionData, name: &str) -> AutosaveJobStatus {
    let entry = entry_of(session, name);
    assert_eq!(entry.ended, None, "{name} had ended");
    entry.status.clone()
}

fn ended_of(session: &RenderSessionData, name: &str) -> Option<EndedRow> {
    entry_of(session, name).ended.clone()
}

/// A manager holding takes `a` (Completed) and `b` (Pending) as a recovery
/// leaves them, with the recovery file written to a fresh folder.
fn recovered_manager(tag: &str) -> (RenderManager, crate::test_support::Scratch, PathBuf) {
    recovered_manager_of(
        tag,
        vec![
            autosave_job("a", AutosaveJobStatus::Completed, true),
            autosave_job("b", AutosaveJobStatus::Pending, true),
        ],
    )
}

fn recovered_manager_of(
    tag: &str,
    entries: Vec<AutosaveJob>,
) -> (RenderManager, crate::test_support::Scratch, PathBuf) {
    let dir = crate::test_support::Scratch::new(tag);
    let path = dir.path().join(".render_autosave.json");
    std::fs::write(&path, serde_json::to_string(&session(entries)).unwrap()).unwrap();
    let manager = RenderManager::new();
    manager.recover_from(&path, &settings()).unwrap();
    (manager, dir, path)
}

/// Start as `start_queued_render` runs it: the claim, the FFmpeg check
/// passed, then the write.
fn start(manager: &RenderManager, path: &Path) -> Result<(RenderConfig, usize), String> {
    let StartClaim::Run(config, starting) = manager.claim_start(false)? else {
        unreachable!("a plain Start never hands off");
    };
    manager.commit_start();
    manager.write_start_autosave_to(path, &config);
    Ok((config, starting))
}

/// `start_config` with the list locked, as `claim_start` calls it.
fn start_config_of(manager: &RenderManager) -> Result<(RenderConfig, usize), String> {
    manager.start_config(&lock_or_recover(&manager.jobs))
}

/// The scheduler's real end of batch, which needs every row settled.
fn end_batch(manager: &RenderManager, path: &Path) {
    assert!(
        manager.handles().end_batch_if_idle(path),
        "rows still active"
    );
}

/// The scheduler's cancel pass, where a test needs only what it does to the
/// rows, not whether the page would be sent the list.
fn cancel_pass(manager: &RenderManager) {
    let _sends_the_list = manager.handles().cancel_rows_if_clearing();
}

fn id_of(manager: &RenderManager, folder_end: char) -> String {
    lock_or_recover(&manager.jobs)
        .iter()
        .find(|j| j.clip.take_folder.ends_with(folder_end))
        .expect("a row")
        .id
        .clone()
}

fn set_status(manager: &RenderManager, folder_end: char, status: &str) {
    for j in lock_or_recover(&manager.jobs).iter_mut() {
        if j.clip.take_folder.ends_with(folder_end) {
            j.status = status.to_string();
        }
    }
}

#[test]
fn a_recovered_batch_keeps_its_file_until_it_ends() {
    let (_manager, _dir, path) = recovered_manager("rm_1690_recover");
    assert!(path.exists(), "Recover removed the file");
}

#[test]
fn start_on_a_recovered_batch_writes_the_recovery_file() {
    let (manager, _dir, path) = recovered_manager("rm_1690_start_recovered");
    std::fs::remove_file(&path).unwrap();
    start(&manager, &path).expect("starts");
    let on_disk = saved(&path);
    assert_eq!(status_of(&on_disk, "a"), AutosaveJobStatus::Completed);
    assert_eq!(status_of(&on_disk, "b"), AutosaveJobStatus::Pending);
}

#[test]
fn start_after_a_retry_of_a_finished_batch_writes_the_recovery_file() {
    let (manager, _dir, path) = recovered_manager("rm_1690_retry");
    for job in lock_or_recover(&manager.jobs).iter_mut() {
        job.status = "Finished".to_string();
    }
    end_batch(&manager, &path);
    let ids: Vec<String> = lock_or_recover(&manager.jobs)
        .iter()
        .filter(|j| j.clip.take_folder.ends_with('b'))
        .map(|j| j.id.clone())
        .collect();
    let previous = manager
        .requeue_rows(&path, |j| ids.contains(&j.id) && is_terminal(j))
        .expect("requeued");
    assert_eq!(previous, ["Finished"]);
    assert!(!path.exists(), "no batch runs yet, so nothing is written");
    start(&manager, &path).expect("starts");
    let on_disk = saved(&path);
    assert_eq!(status_of(&on_disk, "a"), AutosaveJobStatus::Completed);
    assert_eq!(status_of(&on_disk, "b"), AutosaveJobStatus::Pending);
}

/// A second Reset click that lands once the scheduler started the row: put
/// back to Queued, a second FFmpeg would render the take beside the first,
/// which nothing could cancel any more.
#[test]
fn a_reset_leaves_a_row_that_is_rendering_alone() {
    let (manager, _dir, path) = recovered_manager("rm_reset_rendering");
    set_status(&manager, 'a', "Rendering");
    set_status(&manager, 'b', "Error");
    let a = id_of(&manager, 'a');
    let running = manager.reset_ended_rows(&path, |j| j.id == a);
    assert_eq!(running, Ok(vec![]));
    assert_eq!(lock_or_recover(&manager.jobs)[0].status, "Rendering");
    let all = manager.reset_ended_rows(&path, |_| true);
    assert_eq!(all, Ok(vec!["Error".to_string()]));
}

/// A render sends its Finished status a moment before the update that records
/// its video: a batch ended in between would lose the video from the project
/// and the take's history.
#[test]
fn a_batch_waits_for_the_last_renders_end_to_be_recorded() {
    let (manager, _dir, path) = recovered_manager("rm_end_recorded");
    set_status(&manager, 'a', "Finished");
    set_status(&manager, 'b', "Finished");
    lock_or_recover(&manager.jobs)[1].begin_attempt(5_000);
    assert!(!manager.handles().end_batch_if_idle(&path));
    lock_or_recover(&manager.jobs)[1].current_attempt = None;
    assert!(manager.handles().end_batch_if_idle(&path));
}

/// In that same moment a row can't be taken out: with no row left, the update
/// that records its video finds nothing to record (#2273).
#[test]
fn a_row_whose_render_is_still_ending_is_not_taken_out() {
    let (manager, _dir, path) = recovered_manager("rm_end_not_removed");
    set_status(&manager, 'a', "Finished");
    set_status(&manager, 'b', "Finished");
    lock_or_recover(&manager.jobs)[1].begin_attempt(5_000);
    let (a, b) = (id_of(&manager, 'a'), id_of(&manager, 'b'));
    let take = lock_or_recover(&manager.jobs)[1].clip.take_folder.clone();

    assert_eq!(
        manager.remove_ended_row(&b),
        Err(crate::messages::job_still_rendering(&b))
    );
    assert_eq!(manager.remove_ended_rows(&[a, b.clone()]), 1);
    assert_eq!(row_count(&manager), 1);
    assert_eq!(manager.take_statuses(&take), ["Rendering"]);
    assert_eq!(manager.reset_ended_rows(&path, |_| true), Ok(vec![]));

    lock_or_recover(&manager.jobs)[0].current_attempt = None;
    assert_eq!(manager.take_statuses(&take), ["Finished"]);
    assert_eq!(manager.remove_ended_row(&b), Ok(()));
    assert_eq!(row_count(&manager), 0);
}

/// Delete Take refuses a take that renders whatever way its folder is
/// spelled: a Destination can be typed `D:/Captures`.
#[test]
fn a_takes_rows_are_found_by_any_spelling_of_its_folder() {
    let (manager, _dir, _path) = recovered_manager("rm_spelling");
    let take = r"D:\Captures\s\b\take0000";
    {
        let mut jobs = lock_or_recover(&manager.jobs);
        jobs[1].clip.take_folder = take.to_string();
        jobs[1].status = "Rendering".to_string();
    }
    for spelled in [
        take,
        r"D:/captures\s\b\take0000",
        "D:/Captures/s/b/take0000/",
    ] {
        assert_eq!(manager.take_statuses(spelled), ["Rendering"], "{spelled}");
        assert!(manager.drop_idle_take_rows(spelled).is_err(), "{spelled}");
        assert!(manager.take_rows_of(&[spelled.to_string()]).is_err());
        let several = ["D:/elsewhere".to_string(), spelled.to_string()];
        let statuses = manager.statuses_of_takes(&several);
        assert_eq!(statuses, [vec![], vec!["Rendering".to_string()]]);
    }
}

/// Delete Take and take cleanup take the folder next, so no row of it stays.
#[test]
fn a_deleted_takes_rows_go_by_any_spelling_of_its_folder() {
    type Drop = fn(&RenderManager) -> Result<(), String>;
    const SPELLED: &str = "D:/captures/s/b/TAKE0000/";
    let drops: [Drop; 2] = [
        |manager| manager.drop_idle_take_rows(SPELLED),
        |manager| manager.take_rows_of(&[SPELLED.to_string()]).map(drop),
    ];
    for (i, drop) in drops.into_iter().enumerate() {
        let (manager, _dir, _path) = recovered_manager(&format!("rm_spelling_drop_{i}"));
        {
            let mut jobs = lock_or_recover(&manager.jobs);
            jobs[1].clip.take_folder = r"D:\Captures\s\b\take0000".to_string();
            jobs[1].status = "Finished".to_string();
        }
        drop(&manager).unwrap();
        let left: Vec<String> = lock_or_recover(&manager.jobs)
            .iter()
            .map(|j| j.id.clone())
            .collect();
        assert_eq!(left, ["0"], "drop {i}");
    }
}

/// A row a scan spelled another way still finds its entry in the recovery
/// file, or its render would be offered again after a crash.
#[test]
fn a_rows_recovery_entry_is_found_by_any_spelling_of_its_folder() {
    let (manager, _dir, _path) = recovered_manager("rm_spelling_entry");
    let mut clip = lock_or_recover(&manager.jobs)[1].clip.clone();
    clip.take_folder = clip.take_folder.to_uppercase() + "/";
    let mut held = lock_or_recover(&manager.render_session);
    let session = held.as_mut().unwrap();
    assert!(autosave::autosave_entry(session, &clip).is_some());
}

fn take_of(manager: &RenderManager, folder_end: char) -> String {
    let id = id_of(manager, folder_end);
    let jobs = lock_or_recover(&manager.jobs);
    let job = jobs.iter().find(|j| j.id == id).expect("a row");
    job.clip.take_folder.clone()
}

/// Each row's take (its folder's last letter) and status, in list order.
fn rows_of(manager: &RenderManager) -> Vec<(char, String)> {
    lock_or_recover(&manager.jobs)
        .iter()
        .map(|j| (j.clip.take_folder.chars().last().unwrap(), j.status.clone()))
        .collect()
}

/// Four takes, of which b and d are queued.
fn four_takes(tag: &str) -> (RenderManager, crate::test_support::Scratch, PathBuf) {
    recovered_manager_of(
        tag,
        vec![
            autosave_job("a", AutosaveJobStatus::Completed, true),
            autosave_job("b", AutosaveJobStatus::Pending, true),
            autosave_job("c", AutosaveJobStatus::Completed, true),
            autosave_job("d", AutosaveJobStatus::Pending, true),
        ],
    )
}

/// A take Delete Take couldn't delete is still on disk, so its row goes back
/// where it was; the one that went stays off the list (#2273). A queued render
/// left the queue with the delete, as the question before it says.
#[test]
fn a_take_that_could_not_be_deleted_keeps_its_place_in_the_list() {
    let (manager, _dir, _path) = four_takes("rm_delete_failed");
    let [a, b, c] = ['a', 'b', 'c'].map(|take| take_of(&manager, take));
    let taken = manager.take_rows_of(&[a, b.clone(), c.clone()]).unwrap();
    assert_eq!(rows_of(&manager), [('d', "Queued".to_string())]);

    let stayed = [b, c];
    assert_eq!(manager.put_back(taken, &stayed), stayed);
    let listed = [('b', "Cancelled"), ('c', "Finished"), ('d', "Queued")];
    assert_eq!(rows_of(&manager), listed.map(|(t, s)| (t, s.to_string())));
}

/// The row before them was removed meanwhile.
#[test]
fn rows_that_stood_together_come_back_in_order() {
    let (manager, _dir, _path) = four_takes("rm_delete_order");
    let [b, c] = ['b', 'c'].map(|take| take_of(&manager, take));
    let taken = manager.take_rows_of(&[b.clone(), c.clone()]).unwrap();
    let a = id_of(&manager, 'a');
    manager.remove_ended_row(&a).unwrap();
    manager.put_back(taken, &[b, c]);
    let order: Vec<char> = rows_of(&manager)
        .into_iter()
        .map(|(take, _)| take)
        .collect();
    assert_eq!(order, ['d', 'b', 'c']);
}

/// The last row leaves the list while the other's delete is tried: that one
/// can still be rendered with the settings it was queued with (#2273).
#[test]
fn the_only_take_can_be_rendered_after_a_failed_delete() {
    let (manager, _dir, path) = recovered_manager("rm_delete_only");
    let b = take_of(&manager, 'b');
    let taken = manager.take_rows_of(std::slice::from_ref(&b)).unwrap();
    let a = id_of(&manager, 'a');
    manager.remove_ended_row(&a).unwrap();
    settle_batch_state_to(&manager, &path);

    manager.put_back(taken, &[b]);
    assert!(start(&manager, &path).is_err(), "it isn't queued");
    manager.reset_ended_rows(&path, |_| true).unwrap();
    let (_config, starting) = start(&manager, &path).expect("starts");
    assert_eq!(starting, 1);
}

/// A take listed `D:/Captures/...` and deleted as `D:\Captures\...` is one
/// take: its row comes back, and not beside one a scan listed meanwhile.
#[test]
fn a_row_comes_back_by_any_spelling_of_its_folder() {
    for listed_again in [false, true] {
        let (manager, _dir, _path) = four_takes(&format!("rm_delete_spelling_{listed_again}"));
        lock_or_recover(&manager.jobs)[1].clip.take_folder = "D:/Captures/s/b".to_string();
        let spelled = [r"d:\captures\s\b".to_string()];
        let taken = manager.take_rows_of(&spelled).unwrap();
        assert_eq!(row_count(&manager), 3);
        if listed_again {
            let mut row = lock_or_recover(&manager.jobs)[0].clone();
            row.clip.take_folder = r"D:\Captures\s\b".to_string();
            lock_or_recover(&manager.jobs).push(row);
        }
        let back = manager.put_back(taken, &spelled);
        assert_eq!(back.is_empty(), listed_again);
        assert_eq!(row_count(&manager), 4);
    }
}

/// Clear Queue during the delete means the rows that were out, too: one that
/// has emptied the list, and one that waits for the batch's end.
#[test]
fn a_cleared_list_gets_no_row_of_a_failed_delete() {
    for running in [false, true] {
        let (manager, _dir, path) = recovered_manager("rm_delete_cleared");
        let b = take_of(&manager, 'b');
        let taken = manager.take_rows_of(std::slice::from_ref(&b)).unwrap();
        manager.is_rendering.store(running, Ordering::SeqCst);
        manager.clear_or_defer(&path);
        let left = row_count(&manager);
        assert_eq!(manager.put_back(taken, &[b]), Vec::<String>::new());
        assert_eq!(row_count(&manager), left);
    }
}

/// In that same moment the capture beside it and take cleanup still see a
/// render: the video's size, which the room for the next clip is worked out
/// from, isn't known yet (#2273).
#[test]
fn a_render_that_is_still_ending_counts_as_rendering() {
    let (manager, _dir, _path) = recovered_manager("rm_end_still_rendering");
    set_status(&manager, 'a', "Finished");
    set_status(&manager, 'b', "Finished");
    let take = lock_or_recover(&manager.jobs)[1].clip.take_folder.clone();
    let seen = || {
        let status = manager.renders_under(&take).remove(0).status;
        let busy = manager.busy_take_keys().contains(&folder_key(&take));
        (status, manager.has_pending_renders(), busy)
    };

    lock_or_recover(&manager.jobs)[1].begin_attempt(5_000);
    assert_eq!(seen(), ("Rendering".to_string(), true, true));

    lock_or_recover(&manager.jobs)[1].current_attempt = None;
    assert_eq!(seen(), ("Finished".to_string(), false, false));
}

/// The capture beside the renders is told that a row's video stops short, as
/// its history has it, and only of the video the row has now (#2273).
#[test]
fn a_takes_render_says_whether_its_video_stops_short() {
    let (manager, _dir, _path) = recovered_manager("rm_video_stops_short");
    let take = lock_or_recover(&manager.jobs)[1].clip.take_folder.clone();
    let stream = attempt_stream(&lock_or_recover(&manager.jobs)[1].clip);
    let short_after = |history: &[bool]| {
        lock_or_recover(&manager.jobs)[1].history = history
            .iter()
            .map(|&stops_short| {
                let mut render = entry(&stream, RenderOutcome::Finished, "E:/out/b.mov", true);
                render.attempt.stops_short =
                    stops_short.then_some(native::hlcr::take_meta::StopsShort { frames: 1, of: 9 });
                render
            })
            .collect();
        manager.renders_under(&take).remove(0).video_stops_short
    };
    assert!(!short_after(&[]));
    assert!(short_after(&[true]));
    assert!(short_after(&[false, true]));
    assert!(!short_after(&[true, false]), "rendered whole since");
}

/// The NVENC session error says to lower Max Concurrent Renders and retry:
/// the Start after it runs the number Settings has now, not the last scan's.
#[test]
fn a_start_runs_as_many_renders_at_once_as_settings_has_now() {
    let (manager, _dir, _path) = recovered_manager("rm_renders_at_once");
    let at_once = || {
        let (config, _) = start_config_of(&manager).expect("starts");
        config.max_concurrent_renders
    };
    assert_eq!(at_once(), 3, "the batch's own until Settings load");
    manager.renders_at_once().saved(2);
    assert_eq!(at_once(), 2);
}

/// The scheduler's passes read the number through its handles: one saved
/// after Start took them reaches the batch that is running.
#[test]
fn a_running_batch_follows_a_number_saved_after_it_started() {
    let (manager, _dir, _path) = recovered_manager("rm_renders_at_once_running");
    let (config, _) = start_config_of(&manager).expect("starts");
    let handles = manager.handles();
    assert_eq!(handles.batch_renders(&config), 3);
    manager.renders_at_once().saved(1);
    assert_eq!(handles.batch_renders(&config), 1);
}

#[test]
fn start_after_a_reset_of_a_cancelled_batch_writes_the_recovery_file() {
    let (manager, _dir, path) = recovered_manager("rm_1690_reset");
    for job in lock_or_recover(&manager.jobs).iter_mut() {
        job.status = "Cancelled".to_string();
    }
    end_batch(&manager, &path);
    let reset = manager.requeue_rows(&path, is_terminal).expect("requeued");
    assert_eq!(reset.len(), 2);
    start(&manager, &path).expect("starts");
    let on_disk = saved(&path);
    assert_eq!(status_of(&on_disk, "a"), AutosaveJobStatus::Pending);
    assert_eq!(status_of(&on_disk, "b"), AutosaveJobStatus::Pending);
}

#[test]
fn a_row_reset_into_a_running_batch_is_pending_in_the_file_again() {
    let (manager, _dir, path) = recovered_manager("rm_1690_running");
    start(&manager, &path).expect("starts");
    assert_eq!(status_of(&saved(&path), "a"), AutosaveJobStatus::Completed);
    manager
        .requeue_rows(&path, |j| j.clip.take_folder.ends_with('a'))
        .expect("requeued");
    assert_eq!(status_of(&saved(&path), "a"), AutosaveJobStatus::Pending);
}

#[test]
fn a_start_that_is_refused_writes_nothing_and_a_running_batch_is_not_claimed_twice() {
    let dir = crate::test_support::Scratch::new("rm_1690_refused");
    let path = dir.path().join(".render_autosave.json");
    let empty = RenderManager::new();
    assert!(start(&empty, &path).is_err());
    assert!(!path.exists());
    assert!(
        !empty.is_rendering.load(Ordering::SeqCst),
        "the claim is released"
    );

    let (manager, _dir2, path2) = recovered_manager("rm_1690_twice");
    start(&manager, &path2).expect("starts");
    std::fs::remove_file(&path2).unwrap();
    assert!(start(&manager, &path2).is_err());
    assert!(!path2.exists(), "a refused second Start writes nothing");
}

#[test]
fn a_recovered_batch_cancelled_before_start_is_not_offered_again() {
    let (manager, _dir, path) = recovered_manager("rm_1690_cancel_all");
    set_status(&manager, 'b', "Cancelled");
    manager.sync_idle_autosave_to(&path);
    assert!(!path.exists(), "nothing is left to render");
    assert!(lock_or_recover(&manager.render_session).is_none());
}

#[test]
fn a_recovered_batch_trimmed_before_start_keeps_only_the_rows_left() {
    let (manager, _dir, path) = recovered_manager_of(
        "rm_1690_trim",
        vec![
            autosave_job("a", AutosaveJobStatus::Completed, true),
            autosave_job("b", AutosaveJobStatus::Pending, true),
            autosave_job("c", AutosaveJobStatus::Pending, true),
        ],
    );
    lock_or_recover(&manager.jobs).retain(|j| !j.clip.take_folder.ends_with('b'));
    manager.sync_idle_autosave_to(&path);
    let on_disk = saved(&path);
    assert_eq!(on_disk.jobs.len(), 2);
    assert_eq!(status_of(&on_disk, "c"), AutosaveJobStatus::Pending);
}

#[test]
fn syncing_a_running_batch_leaves_the_file_to_the_scheduler() {
    let (manager, _dir, path) = recovered_manager("rm_1690_sync_running");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Cancelled");
    manager.sync_idle_autosave_to(&path);
    assert!(path.exists());
}

#[test]
fn a_finish_arriving_after_a_reset_leaves_the_row_pending_in_the_file() {
    let (manager, _dir, path) = recovered_manager("rm_1690_late_finish");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Finished");
    let b = id_of(&manager, 'b');
    manager
        .requeue_rows(&path, |j| j.id == b)
        .expect("requeued");
    mark_finished_in_autosave_to(&path, &manager.jobs, &manager.render_session, &b);
    assert_eq!(status_of(&saved(&path), "b"), AutosaveJobStatus::Pending);
}

#[test]
fn a_finish_of_a_row_still_finished_marks_it_completed_in_the_file() {
    let (manager, _dir, path) = recovered_manager("rm_1690_finish");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Finished");
    let b = id_of(&manager, 'b');
    mark_finished_in_autosave_to(&path, &manager.jobs, &manager.render_session, &b);
    assert_eq!(status_of(&saved(&path), "b"), AutosaveJobStatus::Completed);
}

#[test]
fn a_reset_after_the_batch_ended_writes_no_file() {
    let (manager, _dir, path) = recovered_manager("rm_1690_after_end");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Finished");
    end_batch(&manager, &path);
    assert!(!path.exists());
    assert!(!manager.is_rendering.load(Ordering::SeqCst));
    manager.requeue_rows(&path, is_terminal).expect("requeued");
    assert!(!path.exists(), "no batch runs, so Reset writes nothing");
}

#[test]
fn a_reset_before_the_end_check_keeps_the_batch_and_its_file() {
    let (manager, _dir, path) = recovered_manager("rm_1690_before_end");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Finished");
    manager
        .requeue_rows(&path, |j| j.clip.take_folder.ends_with('b'))
        .expect("requeued");
    assert!(
        !manager.handles().end_batch_if_idle(&path),
        "a Queued row keeps the loop"
    );
    assert!(manager.is_rendering.load(Ordering::SeqCst));
    assert_eq!(status_of(&saved(&path), "b"), AutosaveJobStatus::Pending);
}

#[test]
fn a_claim_alone_writes_no_file_so_a_start_refused_after_it_leaves_none() {
    let (manager, _dir, path) = recovered_manager("rm_1690_refused_after");
    std::fs::remove_file(&path).unwrap();
    manager.claim_start(false).expect("claims");
    assert!(
        !path.exists(),
        "the write is its own step, after the last refusal"
    );
    assert!(
        manager.claim_start(false).is_err(),
        "a second Start is refused while claimed"
    );
}

#[test]
fn a_stub_from_an_older_file_stays_a_stub_when_start_writes_the_file() {
    let (manager, _dir, path) = recovered_manager_of(
        "rm_1690_stub",
        vec![
            autosave_job("a", AutosaveJobStatus::Completed, false),
            autosave_job("b", AutosaveJobStatus::Pending, true),
        ],
    );
    start(&manager, &path).expect("starts");
    let on_disk = saved(&path);
    let stub = on_disk
        .jobs
        .iter()
        .find(|j| j.take_folder.ends_with('a'))
        .unwrap();
    assert!(stub.clip.is_none(), "a rewrite made the stub look scanned");
    let scanned = on_disk
        .jobs
        .iter()
        .find(|j| j.take_folder.ends_with('b'))
        .unwrap();
    assert!(scanned.clip.is_some());
}

// ── Rows Cancelled or Error when the batch started (#1730) ───────────────────
//
// The owner's call: after a crash they come back as they were, and only the
// rows that were really queued count as pending.

/// A batch of three that ended with `a` Finished, `b` Cancelled and `c`
/// failed, then a Retry of `a` and Start, as in the issue.
fn retried_after_a_mixed_batch(
    tag: &str,
) -> (RenderManager, crate::test_support::Scratch, PathBuf) {
    let (manager, dir, path) = three_row_manager(tag);
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Cancelled");
    fail(&manager, 'c', "boom");
    end_batch(&manager, &path);
    let a = id_of(&manager, 'a');
    manager
        .requeue_rows(&path, |j| j.id == a)
        .expect("requeued");
    start(&manager, &path).expect("starts");
    (manager, dir, path)
}

/// The row's render failed, with `log` as what View Log shows.
fn fail(manager: &RenderManager, folder_end: char, log: &str) {
    set_status(manager, folder_end, "Error");
    for j in lock_or_recover(&manager.jobs).iter_mut() {
        if j.clip.take_folder.ends_with(folder_end) {
            j.error_log = Some(log.to_string());
        }
    }
}

/// The rows the next start's Recover brings back.
fn next_start_recovers(path: &Path) -> RenderManager {
    let manager = RenderManager::new();
    manager.recover_from(path, &settings()).expect("recovers");
    manager
}

fn error_log_of(manager: &RenderManager, folder_end: char) -> Option<String> {
    let id = id_of(manager, folder_end);
    lock_or_recover(&manager.jobs)
        .iter()
        .find(|j| j.id == id)
        .and_then(|j| j.error_log.clone())
}

#[test]
fn start_after_a_retry_of_one_row_saves_the_cancelled_and_error_rows_as_they_were() {
    let (_manager, _dir, path) = retried_after_a_mixed_batch("rm_1730_mixed");
    let on_disk = saved(&path);
    assert_eq!(status_of(&on_disk, "a"), AutosaveJobStatus::Pending);
    assert_eq!(ended_of(&on_disk, "b"), Some(EndedRow::Cancelled));
    assert_eq!(
        ended_of(&on_disk, "c"),
        Some(EndedRow::Error {
            log: Some("boom".to_string())
        })
    );
    let offer = next_start_offer(&path).expect("a is still to render");
    assert_eq!((offer.pending_count, offer.completed_count), (1, 0));
}

#[test]
fn rows_cancelled_or_failed_before_the_batch_come_back_as_they_were() {
    let (_manager, _dir, path) = retried_after_a_mixed_batch("rm_1730_recovers");
    let next = next_start_recovers(&path);
    assert_eq!(status_of_row(&next, 'a'), "Queued");
    assert_eq!(status_of_row(&next, 'b'), "Cancelled");
    assert_eq!(status_of_row(&next, 'c'), "Error");
    assert_eq!(error_log_of(&next, 'c').as_deref(), Some("boom"));
    assert_eq!(start_config_of(&next).expect("a can start").1, 1);
}

/// A second crash, after the recovered batch started again, tells the same.
#[test]
fn a_recovered_error_row_is_still_one_after_a_second_crash() {
    let (_manager, _dir, path) = retried_after_a_mixed_batch("rm_1730_twice");
    let next = next_start_recovers(&path);
    start(&next, &path).expect("starts");
    let again = next_start_recovers(&path);
    assert_eq!(status_of_row(&again, 'b'), "Cancelled");
    assert_eq!(status_of_row(&again, 'c'), "Error");
}

/// The file is rewritten whole when a row is reset into a running batch: a
/// row that failed in this batch was left to render when it began (#1916).
#[test]
fn a_row_that_failed_in_this_batch_is_queued_again_after_a_rewrite_of_the_file() {
    let (manager, _dir, path) = three_row_manager("rm_1730_failed_now");
    start(&manager, &path).expect("starts");
    fail(&manager, 'b', "boom");
    manager
        .requeue_rows(&path, |j| j.clip.take_folder.ends_with('a'))
        .expect("requeued");
    assert_eq!(status_of(&saved(&path), "b"), AutosaveJobStatus::Pending);
    assert_eq!(status_of_row(&next_start_recovers(&path), 'b'), "Queued");
}

#[test]
fn a_failed_row_reset_before_the_recovered_batch_starts_is_queued_after_a_crash() {
    let (_manager, _dir, path) = retried_after_a_mixed_batch("rm_1730_reset_idle");
    let next = next_start_recovers(&path);
    next.requeue_rows(&path, |j| j.clip.take_folder.ends_with('c'))
        .expect("requeued");
    let on_disk = saved(&path);
    assert_eq!(status_of(&on_disk, "c"), AutosaveJobStatus::Pending);
    assert_eq!(ended_of(&on_disk, "b"), Some(EndedRow::Cancelled));
    assert_eq!(next_start_offer(&path).map(|o| o.pending_count), Some(2));
}

/// A scan into a recovered batch whose takes were all rendered before leaves a
/// file with nothing left to render, which the next start doesn't offer; no
/// render was started, so a Retry alone doesn't change that.
#[test]
fn a_retry_with_nothing_left_to_render_in_the_file_offers_no_recovery() {
    let (manager, _dir, path) = recovered_manager_of(
        "rm_1730_retry_after_scan",
        vec![
            autosave_job("a", AutosaveJobStatus::Completed, true),
            autosave_job("b", AutosaveJobStatus::Completed, true),
        ],
    );
    manager
        .requeue_rows(&path, |j| j.clip.take_folder.ends_with('a'))
        .expect("requeued");
    assert!(next_start_offer(&path).is_none());
    start(&manager, &path).expect("starts");
    assert_eq!(next_start_offer(&path).map(|o| o.pending_count), Some(1));
}

#[test]
fn a_reset_stub_row_asks_for_a_scan_before_start_while_it_waits() {
    let stub = |name| AutosaveJob {
        ended: Some(EndedRow::Cancelled),
        ..autosave_job(name, AutosaveJobStatus::Pending, false)
    };
    let (manager, _dir, path) = recovered_manager_of(
        "rm_1730_reset_stub",
        vec![
            stub("old"),
            stub("spare"),
            autosave_job("b", AutosaveJobStatus::Pending, true),
        ],
    );
    assert!(start_config_of(&manager).is_ok(), "b can start");
    manager
        .requeue_rows(&path, |j| j.status == "Cancelled")
        .expect("requeued");
    // The message names a row that still waits.
    manager.cancel_rows_to(&path, |j| j.clip.take_folder.ends_with("spare"));
    let err = start_config_of(&manager).unwrap_err();
    assert!(
        err.starts_with("recovered batch: scan again to set ") && err.contains("old"),
        "{err}"
    );
    // Cancelled again, it is no longer in the way.
    manager.cancel_rows_to(&path, |j| j.clip.take_folder.ends_with("old"));
    assert_eq!(start_config_of(&manager).expect("b can start").1, 1);
}

/// A cancelled row saved without its take renders nothing, so it is no
/// reason to ask for a scan before Start.
#[test]
fn a_cancelled_stub_does_not_hold_up_a_recovered_batch() {
    let mut stub = autosave_job("old", AutosaveJobStatus::Pending, false);
    stub.ended = Some(EndedRow::Cancelled);
    let manager = RenderManager::new();
    manager.install_recovered(
        session(vec![
            stub,
            autosave_job("b", AutosaveJobStatus::Pending, true),
        ]),
        &settings(),
    );
    assert_eq!(start_config_of(&manager).expect("b can start").1, 1);
}

#[test]
fn the_file_is_written_through_a_temp_file_that_does_not_stay() {
    let (manager, _dir, path) = recovered_manager("rm_1690_temp");
    start(&manager, &path).expect("starts");
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    assert!(!PathBuf::from(temp).exists());
    assert_eq!(saved(&path).jobs.len(), 2);
}

/// #1658: the batch's follower, from the manager's own handle (what
/// `save_settings` updates), puts a path picked mid-batch into the config of
/// each job that starts after it, a Retry'd one included.
#[tokio::test]
async fn a_job_started_after_the_ffmpeg_setting_changes_runs_the_new_one() {
    let manager = RenderManager::new();
    manager.ffmpeg().saved(&None);
    let jobs = recovered_jobs(&session(vec![autosave_job(
        "a",
        AutosaveJobStatus::Pending,
        true,
    )]));
    let queued = RenderConfig {
        ffmpeg_path: "ffmpeg".to_string(),
        ..RenderConfig::default()
    };
    let (config, ffmpeg, _) = manager.ffmpeg().start_blocking(queued);
    let started_now = async || {
        let per_job = PerJob {
            export_directories: Vec::new(),
            thread_share: 1,
            clip_tag: None,
            resumable: true,
            colours: RenderColours::Untagged,
            live_thread_share: Default::default(),
            segment_runners: Default::default(),
        };
        let mut started = job_config(&config, &jobs[0], per_job);
        let never = AtomicBool::new(false);
        assert!(ffmpeg.apply_logged(&|_| {}, &never, &mut started).await);
        started.ffmpeg_path
    };
    let before = started_now().await;
    assert_eq!(before, config.ffmpeg_path);
    let picked = std::env::current_exe()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    manager.ffmpeg().saved(&Some(picked.clone()));
    assert_eq!(started_now().await, picked);
}

/// A render cancelled while its FFmpeg is looked for ends as one cancelled
/// later does: the status first, then exactly one `Finished` (#2455).
#[test]
fn a_render_cancelled_before_it_begins_ends_cancelled() {
    let (tx, rx) = std::sync::mpsc::channel();
    send_cancelled(&tx, "7".to_string());
    drop(tx);
    let updates: Vec<RenderUpdate> = rx.iter().collect();
    assert!(
        matches!(
            &updates[..],
            [
                RenderUpdate::Status(status_of, status),
                RenderUpdate::Finished(ended, false, Some(_)),
            ] if status_of == "7" && status == "Cancelled" && ended == "7"
        ),
        "{updates:?}"
    );
}

/// #1658, #1689: the settings line looks at no file, so a save of a path on a
/// dead share is not held up behind it and cannot land after a newer save.
#[test]
fn the_ffmpeg_setting_line_names_the_value_and_looks_at_no_file() {
    let line =
        crate::messages::render::ffmpeg_setting_changed(Some("//10.255.255.9/share/ffmpeg.exe"));
    assert!(line.contains("ffmpeg.exe"), "{line}");
    let none = crate::messages::render::ffmpeg_setting_changed(None);
    assert!(none.contains("bundled or PATH"), "{none}");
}

/// #1689: saves are applied in the order they take the lock; the live value
/// follows the last one, whatever the paths cost to reach.
#[test]
fn the_newest_save_is_the_live_value() {
    let live = RenderManager::new().ffmpeg();
    live.saved(&None);
    let slow = Some("//10.255.255.9/share/ffmpeg.exe".to_string());
    // A file that exists, standing in for the real ffmpeg.exe.
    let good = std::env::current_exe()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let good = Some(good);
    assert!(live.saved(&slow));
    assert!(live.saved(&good));
    let (config, _, _) = live.start_blocking(RenderConfig::default());
    assert_eq!(Some(config.ffmpeg_path), good);
}

/// #1658: the once-per-batch line names the picked path and what runs instead,
/// or that nothing can.
#[test]
fn the_missing_ffmpeg_line_names_the_path_and_what_runs_instead() {
    let used = crate::messages::render::ffmpeg_pick_missing("Z:/a/ffmpeg.exe", Some("ffmpeg"));
    assert!(
        used.contains("Z:/a/ffmpeg.exe") && used.contains("use ffmpeg"),
        "{used}"
    );
    let none = crate::messages::render::ffmpeg_pick_missing("Z:/a/ffmpeg.exe", None);
    assert!(none.contains("will fail"), "{none}");
}

fn ended_job(frames: usize, take_fps: Option<u32>, video: bool) -> RenderJobRuntime {
    let mut clip = crate::render_manager::autosave::fixtures::clip("Z:/no-such-takes/a");
    clip.frame_count = frames;
    clip.video_file = video.then(|| "take.avi".to_string());
    RenderJobRuntime {
        id: "1".to_string(),
        clip,
        status: "Rendering".to_string(),
        speed: String::new(),
        progress: 0,
        error_log: None,
        output_path: String::new(),
        output_size_bytes: Some(7),
        cancel_flag: Arc::new(AtomicBool::new(false)),
        codec: RenderCodec::ProRes,
        custom_codec_args: String::new(),
        fps: 60,
        take_fps,
        history: Vec::new(),
        current_attempt: Some(2_000),
        attempt_clock: None,
        resumed: false,
    }
}

#[test]
fn a_finished_render_reads_footage_at_the_takes_rate_and_its_size() {
    let job = ended_job(3000, Some(300), false);
    let stats = ended_render_stats(&job, true, Some(107_000));
    assert_eq!(stats.footage_ms, Some(10_000));
    assert_eq!(stats.size_bytes, Some(7));
    assert_eq!(stats.took_ms, Some(107_000));
}

#[test]
fn a_failed_render_has_no_size_even_when_the_row_holds_an_old_one() {
    let job = ended_job(3000, Some(300), false);
    assert_eq!(ended_render_stats(&job, false, Some(5)).size_bytes, None);
}

#[test]
fn a_frame_take_without_a_recorded_rate_uses_render_settings_rate() {
    let job = ended_job(3000, None, false);
    assert_eq!(
        ended_render_stats(&job, true, None).footage_ms,
        Some(50_000)
    );
    assert_eq!(ended_render_stats(&job, true, None).took_ms, None);
}

#[test]
fn a_video_take_without_a_recorded_rate_has_no_footage() {
    assert_eq!(
        ended_render_stats(&ended_job(3000, None, true), true, Some(1)).footage_ms,
        None
    );
    assert_eq!(
        ended_render_stats(&ended_job(3000, Some(300), true), true, Some(1)).footage_ms,
        Some(10_000)
    );
}

#[test]
fn a_take_with_no_frame_count_has_no_footage() {
    assert_eq!(
        ended_render_stats(&ended_job(0, Some(300), false), true, Some(1)).footage_ms,
        None
    );
}

/// A take that grew after its scan logs the footage that was rendered.
#[test]
fn a_take_counted_again_logs_all_its_footage() {
    let jobs = Mutex::new(vec![ended_job(300, Some(300), false)]);
    note_frames(&jobs, "1", 3000);
    let stats = ended_render_stats(&lock_or_recover(&jobs)[0], true, Some(1));
    assert_eq!(stats.footage_ms, Some(10_000));
}

/// #2006: only the renderer knows it kept segments, so a render it reports
/// as resumed has no footage and any other keeps it, whatever the history
/// holds (queued at another rate, a switched FFmpeg that threw them away).
#[test]
fn a_render_the_renderer_reports_as_resumed_has_no_footage() {
    let mut job = ended_job(3000, Some(300), false);
    job.resumed = true;
    assert_eq!(ended_render_stats(&job, true, Some(1)).footage_ms, None);
    job.resumed = false;
    assert_eq!(
        ended_render_stats(&job, true, Some(1)).footage_ms,
        Some(10_000)
    );
}

#[test]
fn a_handoff_start_with_no_batch_running_claims_the_run() {
    let (manager, _dir, _path) = recovered_manager("rm_1868_handoff_idle");
    let claim = manager.claim_start(true).expect("claims");
    assert!(matches!(claim, StartClaim::Run(..)));
    assert!(manager.is_rendering.load(Ordering::SeqCst));
}

#[test]
fn a_handoff_start_with_a_batch_running_is_handed_off_and_leaves_it_running() {
    let (manager, _dir, path) = recovered_manager("rm_1868_handoff_running");
    start(&manager, &path).expect("starts");
    let claim = manager.claim_start(true).expect("handed off");
    assert!(matches!(claim, StartClaim::HandedOff));
    assert!(manager.is_rendering.load(Ordering::SeqCst));
}

#[test]
fn a_plain_start_with_a_batch_running_is_refused() {
    let (manager, _dir, _path) = recovered_manager("rm_1868_plain_refused");
    manager.claim_start(false).expect("claims");
    assert!(manager.claim_start(false).is_err());
}

// ── Clear Queue as a batch ends (#1885) ──────────────────────────────────────

fn row_count(manager: &RenderManager) -> usize {
    lock_or_recover(&manager.jobs).len()
}

fn status_of_row(manager: &RenderManager, folder_end: char) -> String {
    lock_or_recover(&manager.jobs)
        .iter()
        .find(|j| j.clip.take_folder.ends_with(folder_end))
        .expect("a row")
        .status
        .clone()
}

#[test]
fn a_clear_queue_after_the_batch_ended_clears_the_list_at_once() {
    let (manager, _dir, path) = recovered_manager("rm_1885_after_end");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Finished");
    end_batch(&manager, &path);
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Cleared(2));
    assert_eq!(row_count(&manager), 0);
    assert!(!manager.clearing.load(Ordering::SeqCst), "no mark is left");
}

#[test]
fn a_clear_queue_just_before_the_end_check_is_emptied_by_that_end() {
    let (manager, _dir, path) = recovered_manager("rm_1885_before_end");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Finished");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    end_batch(&manager, &path);
    assert_eq!(row_count(&manager), 0);
    assert!(!manager.clearing.load(Ordering::SeqCst));
}

#[test]
fn a_stale_clear_mark_does_not_empty_the_next_batch() {
    let (manager, _dir, path) = recovered_manager("rm_1885_stale_end");
    // What the old read-then-set left when the end check slipped in between.
    manager.clearing.store(true, Ordering::SeqCst);
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Finished");
    end_batch(&manager, &path);
    assert_eq!(row_count(&manager), 2, "the next batch kept its rows");
}

#[test]
fn a_stale_clear_mark_does_not_refuse_the_next_batchs_handoff() {
    let (manager, _dir, path) = recovered_manager("rm_1885_stale_handoff");
    manager.clearing.store(true, Ordering::SeqCst);
    start(&manager, &path).expect("starts");
    let claim = manager.claim_start(true).expect("handed off");
    assert!(matches!(claim, StartClaim::HandedOff));
}

#[test]
fn a_second_clear_queue_while_the_batch_stops_empties_the_list_once() {
    let (manager, _dir, path) = recovered_manager("rm_1885_twice");
    start(&manager, &path).expect("starts");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    cancel_pass(&manager);
    end_batch(&manager, &path);
    assert_eq!(row_count(&manager), 0);
    assert!(!manager.clearing.load(Ordering::SeqCst), "no mark is left");
}

#[test]
fn a_clear_queue_while_a_start_checks_ffmpeg_empties_the_list_when_that_start_is_refused() {
    let (manager, _dir, path) = recovered_manager("rm_1885_refused_start");
    manager.claim_start(false).expect("claims");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    assert_eq!(manager.release_start(), Some(2));
    assert_eq!(row_count(&manager), 0);
    assert!(!manager.is_rendering.load(Ordering::SeqCst));
    assert!(!manager.clearing.load(Ordering::SeqCst), "no mark is left");
}

/// No scheduler pass runs until the Start has committed and made room, so
/// nothing else would take the rows off Queued before that (#2273).
#[test]
fn a_clear_queue_while_a_start_gets_ready_cancels_its_queued_rows_at_once() {
    // Before the commit, and after it while the make-room cleanup runs.
    for (tag, committed) in [("checking", false), ("making_room", true)] {
        let (manager, _dir, path) = recovered_manager(&format!("rm_clear_at_once_{tag}"));
        manager.claim_start(false).expect("claims");
        if committed {
            assert_eq!(manager.commit_start(), None);
        }
        assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
        let statuses: Vec<String> = manager.views().into_iter().map(|row| row.status).collect();
        assert_eq!(statuses, ["Finished", "Cancelled"], "{tag}");
    }
}

#[test]
fn a_start_refused_with_no_clear_pending_keeps_the_list() {
    let (manager, _dir, _path) = recovered_manager("rm_1885_refused_keeps");
    manager.claim_start(false).expect("claims");
    assert_eq!(manager.release_start(), None);
    assert_eq!(row_count(&manager), 2);
    assert!(!manager.is_rendering.load(Ordering::SeqCst));
}

#[test]
fn a_clear_queue_while_a_start_checks_ffmpeg_is_honoured_at_the_commit_with_no_batch_started() {
    let (manager, _dir, path) = recovered_manager("rm_1885_committed_start");
    manager.claim_start(false).expect("claims");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    assert_eq!(manager.commit_start(), Some(2));
    assert_eq!(row_count(&manager), 0);
    assert!(
        !manager.is_rendering.load(Ordering::SeqCst),
        "the run is given back"
    );
    assert!(!manager.clearing.load(Ordering::SeqCst), "no mark is left");
}

/// A `send_list` for the guard that counts how often it sent the list.
fn counting_sender() -> (Arc<AtomicUsize>, impl Fn() + Send + Sync) {
    let sends = Arc::new(AtomicUsize::new(0));
    let counter = sends.clone();
    (sends, move || {
        counter.fetch_add(1, Ordering::SeqCst);
    })
}

#[tokio::test]
async fn a_committed_claim_with_a_clear_pending_says_the_list_was_emptied_and_closes_the_batch() {
    let (manager, _dir, path) = recovered_manager("rm_1885_guard_commit_clear");
    assert!(path.exists());
    let (sends, send_list) = counting_sender();
    let (claim, _, _) = manager
        .claim_start_settled(StartBy::Plain, &path, &send_list)
        .await
        .expect("claims")
        .expect("a run");
    manager.clear_or_defer(&path);
    assert_eq!(
        claim.commit().err().expect("refused"),
        crate::messages::RENDER_START_EMPTIED_BY_CLEAR
    );
    assert_eq!(row_count(&manager), 0);
    assert!(!manager.is_rendering.load(Ordering::SeqCst));
    assert_eq!(sends.load(Ordering::SeqCst), 1, "the empty list is sent");
    assert!(!path.exists(), "the recovery file goes with the list");
    assert!(lock_or_recover(&manager.last_config).is_none());
}

#[tokio::test]
async fn a_committed_claim_keeps_the_run() {
    let (manager, _dir, path) = recovered_manager("rm_1881_guard_commit");
    let (sends, send_list) = counting_sender();
    let (claim, _, _) = manager
        .claim_start_settled(StartBy::Plain, &path, &send_list)
        .await
        .expect("claims")
        .expect("a run");
    assert!(claim.commit().is_ok());
    assert!(manager.is_rendering.load(Ordering::SeqCst));
    assert_eq!(sends.load(Ordering::SeqCst), 0);
    assert!(lock_or_recover(&manager.last_config).is_some());
    let handoff = manager.claim_start(true).expect("handed off");
    assert!(matches!(handoff, StartClaim::HandedOff));
}

#[tokio::test]
async fn a_claim_dropped_without_a_commit_gives_the_run_back() {
    let (manager, _dir, path) = recovered_manager("rm_1881_guard_drop");
    let (sends, send_list) = counting_sender();
    let claimed = manager
        .claim_start_settled(StartBy::Plain, &path, &send_list)
        .await
        .expect("claims");
    assert!(manager.is_rendering.load(Ordering::SeqCst));
    // What an error or early return between the claim and the commit does.
    drop(claimed);
    assert!(!manager.is_rendering.load(Ordering::SeqCst));
    assert!(!manager.starting.load(Ordering::SeqCst));
    assert_eq!(row_count(&manager), 2, "no clear was pending");
    assert_eq!(sends.load(Ordering::SeqCst), 0, "the list did not change");
    assert!(lock_or_recover(&manager.last_config).is_some());
    let claim = manager.claim_start(true).expect("claims");
    assert!(
        matches!(claim, StartClaim::Run(..)),
        "a hand-off is not left waiting"
    );
}

#[tokio::test]
async fn a_claim_dropped_with_a_clear_pending_removes_its_recovery_file_and_config() {
    let (manager, _dir, path) = recovered_manager("rm_1885_guard_drop_clear");
    assert!(path.exists());
    let (sends, send_list) = counting_sender();
    let claimed = manager
        .claim_start_settled(StartBy::Plain, &path, &send_list)
        .await
        .expect("claims");
    manager.clear_or_defer(&path);
    drop(claimed);
    assert_eq!(row_count(&manager), 0);
    assert!(!manager.clearing.load(Ordering::SeqCst));
    assert_eq!(sends.load(Ordering::SeqCst), 1, "the empty list is sent");
    assert!(!path.exists(), "the recovery file goes with the list");
    assert!(lock_or_recover(&manager.last_config).is_none());
}

#[test]
fn a_waiting_handoff_carries_the_clear_count_read_under_the_lock() {
    let (manager, _dir, _path) = recovered_manager("rm_1905_clears_baseline");
    manager.claim_start(false).expect("claims");
    manager.clears.store(3, Ordering::SeqCst);
    let claim = manager.claim_start(true).expect("waits");
    assert!(matches!(claim, StartClaim::WaitForStart { clears: 3 }));
}

#[test]
fn the_cancel_pass_leaves_rows_alone_without_a_clear() {
    let (manager, _dir, path) = recovered_manager("rm_1885_no_clear_pass");
    start(&manager, &path).expect("starts");
    assert!(
        !manager.handles().cancel_rows_if_clearing(),
        "nothing changed, so nothing to send"
    );
    assert_eq!(status_of_row(&manager, 'b'), "Queued");
}

#[test]
fn the_cancel_pass_says_when_queued_rows_became_cancelled() {
    // #2317: the pass that cancels the Queued rows sends the page the list,
    // so they don't show as Queued while a slow render stops.
    // Clear Queue has cancelled its rows itself by then (#2273), so the mark
    // is set here without it.
    let (manager, _dir, path) = recovered_manager("rm_2317_cancel_sends");
    start(&manager, &path).expect("starts");
    manager.clearing.store(true, Ordering::SeqCst);
    assert!(
        manager.handles().cancel_rows_if_clearing(),
        "a Queued row became Cancelled: the list is sent"
    );
    assert_eq!(status_of_row(&manager, 'b'), "Cancelled");
}

#[test]
fn the_cancel_pass_after_the_cancelling_one_sends_nothing_again() {
    // #2317: the list goes once for the change, not on every pass while a
    // slow render stops.
    let (manager, _dir, path) = recovered_manager("rm_2317_cancel_sends_once");
    start(&manager, &path).expect("starts");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    cancel_pass(&manager);
    assert!(
        !manager.handles().cancel_rows_if_clearing(),
        "the next pass changes nothing, so the list is not sent again"
    );
    assert_eq!(status_of_row(&manager, 'b'), "Cancelled");
}

#[test]
fn the_cancel_pass_stops_a_rendering_row_and_the_batch_waits_for_it() {
    let (manager, _dir, path) = recovered_manager("rm_1885_rendering_pass");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Rendering");
    manager.clear_or_defer(&path);
    assert!(
        !manager.handles().cancel_rows_if_clearing(),
        "a render told to stop is still Rendering: no row changed"
    );
    let flag = lock_or_recover(&manager.jobs)
        .iter()
        .find(|j| j.clip.take_folder.ends_with('b'))
        .expect("a row")
        .cancel_flag
        .load(Ordering::SeqCst);
    assert!(flag, "its FFmpeg is told to stop");
    assert_eq!(status_of_row(&manager, 'b'), "Rendering");
    assert!(!manager.handles().end_batch_if_idle(&path));
    assert_eq!(row_count(&manager), 2, "not cleared under a live FFmpeg");
}

#[test]
fn a_reset_while_clear_queue_stops_the_batch_is_refused() {
    let (manager, _dir, path) = recovered_manager("rm_1885_reset_during");
    start(&manager, &path).expect("starts");
    manager.clear_or_defer(&path);
    cancel_pass(&manager);
    assert_eq!(
        manager
            .requeue_rows(&path, |j| j.clip.take_folder.ends_with('b'))
            .unwrap_err(),
        crate::messages::RENDER_QUEUE_CLEARING
    );
    assert_eq!(status_of_row(&manager, 'b'), "Cancelled", "left as it was");
    end_batch(&manager, &path);
    assert_eq!(row_count(&manager), 0);
}

#[test]
fn clear_queue_decides_under_the_jobs_lock() {
    let (manager, _dir, path) = recovered_manager("rm_1885_lock");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Finished");
    let manager = Arc::new(manager);
    let guard = lock_or_recover(&manager.jobs);
    let clearer = std::thread::spawn({
        let manager = manager.clone();
        move || manager.clear_or_defer(&path)
    });
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(
        !manager.clearing.load(Ordering::SeqCst),
        "the mark was set without the jobs lock"
    );
    // What the batch's end does under this lock.
    manager.is_rendering.store(false, Ordering::SeqCst);
    drop(guard);
    assert_eq!(clearer.join().expect("joins"), ClearOutcome::Cleared(2));
    assert!(!manager.clearing.load(Ordering::SeqCst), "no mark is left");
}

#[test]
fn settling_an_emptied_list_holds_the_list_while_it_resets_the_batch_state() {
    let (manager, _dir, path) = recovered_manager("rm_1905_settle_lock");
    lock_or_recover(&manager.jobs).clear();
    let manager = Arc::new(manager);
    let config = lock_or_recover(&manager.last_config);
    let settler = std::thread::spawn({
        let manager = manager.clone();
        let path = path.clone();
        move || settle_batch_state_to(&manager, &path)
    });
    // Wait for the settler to take the list (it then blocks on the config this
    // test holds), rather than a fixed sleep a loaded PC can outlast (#2053).
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while manager.jobs.try_lock().is_ok() {
        assert!(
            std::time::Instant::now() < deadline,
            "the settler never took the list"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    // A scan merging rows in waits for the list: it can't land between the
    // empty check and the resets. The settler is stuck on the config we hold,
    // so the list is still held now.
    assert!(
        manager.jobs.try_lock().is_err(),
        "the list was let go before the batch state was reset"
    );
    drop(config);
    settler.join().expect("joins");
    assert!(lock_or_recover(&manager.last_config).is_none());
    assert!(!path.exists());
}

#[test]
fn a_pass_starts_nothing_while_clear_queue_stops_the_batch() {
    let (manager, _dir, path) = recovered_manager("rm_1905_may_start");
    start(&manager, &path).expect("starts");
    let handles = manager.handles();
    assert!(handles.may_start_rows(0, 2, false));
    manager.clear_or_defer(&path);
    assert!(!handles.may_start_rows(0, 2, false));
}

#[test]
fn a_pass_starts_nothing_when_full_or_closing() {
    let manager = RenderManager::new();
    let handles = manager.handles();
    assert!(!handles.may_start_rows(2, 2, false));
    assert!(!handles.may_start_rows(0, 2, true));
}

#[test]
fn the_make_room_cleanup_is_skipped_for_a_batch_clear_queue_stops() {
    let (manager, _dir, path) = recovered_manager("rm_1905_room_skip");
    let exports = [PathBuf::from("E:/exports")];
    manager.claim_start(false).expect("claims");
    assert!(manager.makes_room_for_start(true, &exports));
    assert!(!manager.makes_room_for_start(false, &exports));
    assert!(!manager.makes_room_for_start(true, &[]));
    manager.clear_or_defer(&path);
    assert!(!manager.makes_room_for_start(true, &exports));
}

#[test]
fn a_clear_queue_while_the_make_room_cleanup_runs_stops_it() {
    let (manager, _dir, path) = recovered_manager("rm_1905_room_stop");
    start(&manager, &path).expect("starts");
    let stop = manager.make_room_stop();
    assert!(!stop.load(Ordering::SeqCst));
    manager.clear_or_defer(&path);
    assert!(stop.load(Ordering::SeqCst), "the cleanup sees the click");
}

#[test]
fn rows_cancelled_one_by_one_are_not_a_clear() {
    let (manager, _dir, path) = recovered_manager("rm_1885_cancel_rows");
    start(&manager, &path).expect("starts");
    // What cancel_render_jobs does to a Queued row.
    set_status(&manager, 'b', "Cancelled");
    let claim = manager.claim_start(true).expect("handed off");
    assert!(matches!(claim, StartClaim::HandedOff));
    end_batch(&manager, &path);
    assert_eq!(row_count(&manager), 2);
}

// ── Render While Capturing clips while Clear Queue stops a batch (#1881) ─────

fn new_take(folder: &str) -> ScannedTake {
    ScannedTake {
        clip: super::autosave::fixtures::clip(folder),
        history: Vec::new(),
        finished_output: None,
        take_fps: None,
        recorded_unix_ms: None,
        history_read_unix_ms: u64::MAX,
    }
}

fn merge_new_take(manager: &RenderManager, path: &Path) -> Result<ScanMergeSummary, String> {
    merge_take(manager, path, "Z:/new-take-c")
}

/// A scan that finds the take at `folder`, as `queue_render_batch` merges it.
fn merge_take(
    manager: &RenderManager,
    path: &Path,
    folder: &str,
) -> Result<ScanMergeSummary, String> {
    let settings = NewJobSettings {
        codec: RenderCodec::from_str_id("prores"),
        custom_codec_args: String::new(),
        fps: 60,
    };
    manager
        .merge_into_list(
            path,
            vec![new_take(folder)],
            &MissingFolders::default(),
            &crate::take_leaving::scan_window(),
            &settings,
            &RenderConfig::default(),
        )
        .map(|(summary, _)| summary)
}

// ── A scan with no batch writes no recovery file (#2356) ─────────────────────

/// A fresh manager with a recovery file path in a fresh folder, nothing on it.
fn fresh_manager(tag: &str) -> (RenderManager, crate::test_support::Scratch, PathBuf) {
    let dir = crate::test_support::Scratch::new(tag);
    let path = dir.path().join(".render_autosave.json");
    (RenderManager::new(), dir, path)
}

/// A scan merged in, and the config the scan command keeps for the next Start.
fn scan_as_the_command_does(manager: &RenderManager, path: &Path, folder: &str) {
    merge_take(manager, path, folder).expect("merged");
    *lock_or_recover(&manager.last_config) = Some(RenderConfig::default());
}

#[test]
fn closing_after_a_scan_with_no_batch_offers_no_recovery() {
    let (manager, _dir, path) = fresh_manager("rm_2356_scan_only");
    scan_as_the_command_does(&manager, &path, "Z:/new-take-c");
    assert!(
        !path.exists(),
        "no batch ran, so there is nothing to recover"
    );
    assert!(lock_or_recover(&manager.render_session).is_none());
    assert!(RenderManager::new().recovery_offer_in(&path).is_none());
}

#[test]
fn a_row_removed_after_a_scan_with_no_batch_makes_no_recovery_file() {
    let (manager, _dir, path) = fresh_manager("rm_2356_scan_then_remove");
    scan_as_the_command_does(&manager, &path, "Z:/new-take-c");
    scan_as_the_command_does(&manager, &path, "Z:/new-take-d");
    lock_or_recover(&manager.jobs).retain(|j| !j.clip.take_folder.ends_with('d'));
    manager.sync_idle_autosave_to(&path);
    assert!(!path.exists(), "a Queued row left by a scan is no batch");
}

/// A Reset while a Start checks FFmpeg wrote a recovery file that a Start
/// refused after it left behind (#2273).
#[test]
fn a_reset_during_a_start_that_is_refused_leaves_no_recovery_file() {
    let (manager, _dir, path) = fresh_manager("rm_reset_while_starting");
    scan_as_the_command_does(&manager, &path, "Z:/new-take-c");
    scan_as_the_command_does(&manager, &path, "Z:/new-take-d");
    set_status(&manager, 'c', "Error");
    manager.claim_start(false).expect("claims");
    let reset = manager.reset_ended_rows(&path, |_| true);
    assert_eq!(reset, Ok(vec!["Error".to_string()]));
    assert_eq!(manager.release_start(), None);
    assert!(!path.exists(), "no batch ran");
}

/// A batch a recovery brought back keeps its file through a refused Start, so
/// the row put back meanwhile is Queued in it (#1730).
#[test]
fn a_reset_during_a_refused_start_reaches_a_recovered_batchs_file() {
    let (manager, _dir, path) = recovered_manager("rm_reset_while_starting_recovered");
    let of_batch =
        |session: RenderSessionData| (session.source_folder, session.fps, session.target_codec);
    let recovered = of_batch(saved(&path));
    *lock_or_recover(&manager.last_config) = Some(RenderConfig::default());
    manager.claim_start(false).expect("claims");
    let reset = manager.reset_ended_rows(&path, |_| true);
    assert_eq!(reset, Ok(vec!["Finished".to_string()]));
    assert_eq!(manager.release_start(), None);
    let on_disk = saved(&path);
    assert_eq!(status_of(&on_disk, "a"), AutosaveJobStatus::Pending);
    assert_eq!(of_batch(on_disk), recovered, "its own settings stay");
}

/// The batch's own settings in the recovery file stay the ones it started
/// with, whatever a scan or a Reset during it goes by (#2273).
#[test]
fn a_scan_or_reset_during_a_batch_keeps_its_settings_in_the_recovery_file() {
    let (manager, _dir, path) = recovered_manager("rm_batch_settings_kept");
    start(&manager, &path).expect("starts");
    let of_batch =
        |session: RenderSessionData| (session.source_folder, session.fps, session.target_codec);
    let started = of_batch(saved(&path));

    scan_as_the_command_does(&manager, &path, "Z:/new-take-c");
    let after_scan = saved(&path);
    assert_eq!(after_scan.jobs.len(), 3);
    assert_eq!(of_batch(after_scan), started);

    manager
        .reset_ended_rows(&path, |j| j.clip.take_folder.ends_with('a'))
        .expect("requeued");
    let after_reset = saved(&path);
    assert_eq!(status_of(&after_reset, "a"), AutosaveJobStatus::Pending);
    assert_eq!(of_batch(after_reset), started);
}

/// A scan between a Start's commit and its own write of the file, while it
/// makes room, finds no session to keep the settings of: every row still goes
/// in (#2273).
#[test]
fn a_scan_while_a_start_makes_room_puts_every_row_in_the_recovery_file() {
    let (manager, _dir, path) = fresh_manager("rm_scan_while_making_room");
    scan_as_the_command_does(&manager, &path, "Z:/new-take-c");
    manager.claim_start(false).expect("claims");
    assert_eq!(manager.commit_start(), None);
    assert!(lock_or_recover(&manager.render_session).is_none());
    merge_take(&manager, &path, "Z:/new-take-d").expect("merged");
    let on_disk = saved(&path);
    for take in ["new-take-c", "new-take-d"] {
        assert_eq!(status_of(&on_disk, take), AutosaveJobStatus::Pending);
    }
}

#[test]
fn a_scan_during_a_batch_puts_its_new_row_in_the_recovery_file() {
    let (manager, _dir, path) = fresh_manager("rm_2356_scan_while_rendering");
    scan_as_the_command_does(&manager, &path, "Z:/new-take-c");
    start(&manager, &path).expect("starts");
    merge_take(&manager, &path, "Z:/new-take-d").expect("merged");
    let on_disk = saved(&path);
    assert_eq!(
        status_of(&on_disk, "new-take-c"),
        AutosaveJobStatus::Pending
    );
    assert_eq!(
        status_of(&on_disk, "new-take-d"),
        AutosaveJobStatus::Pending
    );
}

#[test]
fn a_recovered_batch_scanned_before_its_start_is_still_offered() {
    let (manager, _dir, path) = recovered_manager("rm_2356_recovered_then_scan");
    merge_new_take(&manager, &path).expect("merged");
    let offer = RenderManager::new()
        .recovery_offer_in(&path)
        .expect("the recovered batch is still offered");
    assert_eq!((offer.pending_count, offer.completed_count), (2, 1));
    assert_eq!(
        status_of(&saved(&path), "new-take-c"),
        AutosaveJobStatus::Pending
    );
}

/// A fresh manager beside the recovery file an earlier run left when it
/// crashed mid-batch: `a` rendered, `b` still to render. Nothing recovered.
fn crashed_run_manager(tag: &str) -> (RenderManager, crate::test_support::Scratch, PathBuf) {
    let (manager, dir, path) = fresh_manager(tag);
    let crashed = session(vec![
        autosave_job("a", AutosaveJobStatus::Completed, true),
        autosave_job("b", AutosaveJobStatus::Pending, true),
    ]);
    std::fs::write(&path, serde_json::to_string(&crashed).unwrap()).unwrap();
    (manager, dir, path)
}

/// What the next start offers, as (pending, completed).
fn offered_counts(path: &Path) -> Option<(usize, usize)> {
    next_start_offer(path).map(|o| (o.pending_count, o.completed_count))
}

#[test]
fn a_scan_with_no_batch_leaves_an_earlier_runs_recovery_file_as_it_was() {
    // Before #2356 the scan replaced a crashed batch's file with its own
    // rows, so that batch was never offered.
    let (manager, _dir, path) = crashed_run_manager("rm_2356_crashed_then_scan");
    let before = std::fs::read_to_string(&path).unwrap();
    scan_as_the_command_does(&manager, &path, "Z:/new-take-c");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    assert!(
        !saved(&path)
            .jobs
            .iter()
            .any(|j| j.take_folder.ends_with("new-take-c")),
        "the scanned row is no part of the crashed batch"
    );
    assert_eq!(offered_counts(&path), Some((1, 1)));
}

#[test]
fn cancelling_a_scans_only_row_keeps_an_earlier_runs_recovery_file() {
    // A scan before the start-up prompt showed, then a Cancel of its row:
    // the crashed batch's file isn't this process's to delete (#2356).
    let (manager, _dir, path) = crashed_run_manager("rm_2356_crashed_scan_cancel");
    scan_as_the_command_does(&manager, &path, "Z:/new-take-c");
    let (cancelled, _) = manager.cancel_rows_to(&path, |j| j.clip.take_folder.ends_with('c'));
    assert_eq!(cancelled, 1);
    assert_eq!(offered_counts(&path), Some((1, 1)));
}

#[test]
fn removing_a_scans_only_row_keeps_an_earlier_runs_recovery_file() {
    // As above with Remove, which empties the list: `remove_render_job`'s
    // own steps.
    let (manager, _dir, path) = crashed_run_manager("rm_2356_crashed_scan_remove");
    scan_as_the_command_does(&manager, &path, "Z:/new-take-c");
    {
        let mut jobs = lock_or_recover(&manager.jobs);
        assert_eq!(
            manager.remove_rows(&mut jobs, |j| j.clip.take_folder.ends_with('c')),
            1
        );
    }
    settle_batch_state_to(&manager, &path);
    assert!(lock_or_recover(&manager.jobs).is_empty());
    assert!(lock_or_recover(&manager.last_config).is_none());
    assert_eq!(offered_counts(&path), Some((1, 1)));
}

#[test]
fn removing_a_held_batchs_last_row_still_removes_its_file() {
    // The other side of the two tests above: the file of a batch this
    // process holds goes when its rows do.
    let (manager, _dir, path) = recovered_manager("rm_2356_recovered_remove_all");
    {
        let mut jobs = lock_or_recover(&manager.jobs);
        manager.remove_rows(&mut jobs, |_| true);
    }
    settle_batch_state_to(&manager, &path);
    assert!(!path.exists());
    assert!(lock_or_recover(&manager.render_session).is_none());
}

#[test]
fn a_scan_while_a_start_checks_ffmpeg_writes_no_file_if_that_start_is_refused() {
    // The claim holds the run before the FFmpeg check commits it. A scan
    // then isn't into a running batch: had it written the file, the refused
    // Start would leave a batch that never ran to be offered (#2356).
    let (manager, _dir, path) = fresh_manager("rm_2356_scan_during_check");
    scan_as_the_command_does(&manager, &path, "Z:/new-take-c");
    let StartClaim::Run(..) = manager.claim_start(false).expect("claims") else {
        unreachable!("a plain Start never hands off");
    };
    merge_take(&manager, &path, "Z:/new-take-d").expect("merged");
    assert!(!path.exists(), "the Start may still be refused");
    assert_eq!(manager.release_start(), None);
    assert!(!path.exists());
    assert_eq!(offered_counts(&path), None);
}

#[test]
fn a_scan_while_a_start_checks_ffmpeg_is_in_the_file_once_that_start_commits() {
    let (manager, _dir, path) = fresh_manager("rm_2356_scan_during_check_commit");
    scan_as_the_command_does(&manager, &path, "Z:/new-take-c");
    let StartClaim::Run(config, _) = manager.claim_start(false).expect("claims") else {
        unreachable!("a plain Start never hands off");
    };
    merge_take(&manager, &path, "Z:/new-take-d").expect("merged");
    assert_eq!(manager.commit_start(), None);
    manager.write_start_autosave_to(&path, &config);
    let on_disk = saved(&path);
    assert_eq!(
        status_of(&on_disk, "new-take-c"),
        AutosaveJobStatus::Pending
    );
    assert_eq!(
        status_of(&on_disk, "new-take-d"),
        AutosaveJobStatus::Pending
    );
}

#[test]
fn a_recovery_puts_back_its_rows_and_its_session_in_one_jobs_lock() {
    // A scan beside Recover (render_pane.js lets one run) takes the jobs
    // lock and reads the session: it must never find the recovered rows
    // without their session, or it leaves them out of the file (#2356).
    // With the session lock held here, a recovery stops at it; by then it
    // must hold the jobs lock, not have put the rows back without it.
    let dir = crate::test_support::Scratch::new("rm_2356_recover_one_lock");
    let path = dir.path().join(".render_autosave.json");
    let saved_batch = session(vec![autosave_job("a", AutosaveJobStatus::Pending, true)]);
    std::fs::write(&path, serde_json::to_string(&saved_batch).unwrap()).unwrap();
    let manager = RenderManager::new();
    std::thread::scope(|scope| {
        let session_held = lock_or_recover(&manager.render_session);
        let recovering = scope.spawn(|| manager.recover_from(&path, &settings()));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            match manager.jobs.try_lock() {
                Err(std::sync::TryLockError::WouldBlock) => break,
                Ok(jobs) => assert!(
                    jobs.is_empty(),
                    "the recovered rows are in the list while their session isn't held"
                ),
                Err(std::sync::TryLockError::Poisoned(_)) => panic!("jobs lock poisoned"),
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the recovery never took the jobs lock"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        drop(session_held);
        assert_eq!(recovering.join().unwrap().unwrap().len(), 1);
    });
    assert!(lock_or_recover(&manager.render_session).is_some());
}

#[test]
fn a_handoff_while_clear_queue_stops_the_batch_is_refused_with_a_message() {
    let (manager, _dir, path) = recovered_manager("rm_1881_handoff_clearing");
    start(&manager, &path).expect("starts");
    manager.clear_or_defer(&path);
    assert_eq!(
        manager.claim_start(true).unwrap_err(),
        crate::messages::RENDER_QUEUE_CLEARING
    );
}

/// #2011: Clear Queue with no batch running, between Render While
/// Capturing queueing its clip and its Start, empties the list at once. The
/// Start's refusal names the clear, not "scan for takes first".
#[test]
fn a_handoff_whose_clip_a_clear_took_before_its_start_is_refused_as_cleared() {
    let (manager, _dir, path) = recovered_manager("rm_2011_cleared_before_start");
    let queued = merge_new_take(&manager, &path).expect("queued");
    manager.clear_or_defer(&path);
    let refused = manager.claim_start(true).unwrap_err();
    assert_eq!(
        handoff_refusal(&manager, refused, Some(queued.clears)),
        crate::messages::RENDER_START_EMPTIED_BY_CLEAR
    );
}

/// An empty list with no Clear Queue since the clip was queued keeps its own
/// refusal: something else took the row.
#[test]
fn a_handoff_finding_nothing_queued_without_a_clear_keeps_its_refusal() {
    let manager = RenderManager::new();
    let nothing = crate::messages::NOTHING_QUEUED_TO_RENDER.to_string();
    let clears = manager.clears.load(Ordering::SeqCst);
    assert_eq!(
        handoff_refusal(&manager, nothing.clone(), Some(clears)),
        nothing
    );
    assert_eq!(handoff_refusal(&manager, nothing.clone(), None), nothing);
}

/// Another refusal after a clear (FFmpeg's check, say) is left as it is.
#[test]
fn a_handoff_refused_for_another_reason_after_a_clear_keeps_its_refusal() {
    let (manager, _dir, path) = recovered_manager("rm_2011_other_refusal");
    let queued = merge_new_take(&manager, &path).expect("queued");
    manager.clear_or_defer(&path);
    assert_eq!(
        handoff_refusal(&manager, "disk gone".to_string(), Some(queued.clears)),
        "disk gone"
    );
}

/// #2018 review: a queue made after a Clear Queue carries that clear, so a
/// later "nothing queued" for another reason keeps its own words.
#[test]
fn a_queue_after_a_clear_carries_its_count_and_keeps_a_later_refusal() {
    let (manager, _dir, path) = recovered_manager("rm_2011_clear_before_queue");
    manager.clear_or_defer(&path);
    let queued = merge_new_take(&manager, &path).expect("queued");
    assert_eq!(queued.clears, 1);
    let nothing = crate::messages::NOTHING_QUEUED_TO_RENDER.to_string();
    assert_eq!(
        handoff_refusal(&manager, nothing.clone(), Some(queued.clears)),
        nothing
    );
}

/// #2018 review: the clip's row went with a batch Clear Queue stopped, and
/// the clear was honoured at that batch's end, before the clip's Start.
#[test]
fn a_handoff_whose_clip_went_with_a_cleared_batch_is_refused_as_cleared() {
    let (manager, _dir, path) = recovered_manager("rm_2011_cleared_at_batch_end");
    start(&manager, &path).expect("starts");
    let queued = merge_new_take(&manager, &path).expect("queued");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    cancel_pass(&manager);
    end_batch(&manager, &path);
    let refused = manager.claim_start(true).unwrap_err();
    assert_eq!(
        handoff_refusal(&manager, refused, Some(queued.clears)),
        crate::messages::RENDER_START_EMPTIED_BY_CLEAR
    );
}

/// #2018 review: the Start the command runs words a hand-off's refusal, and
/// only a hand-off's.
#[tokio::test]
async fn a_settled_handoff_start_after_a_clear_is_refused_as_cleared_and_a_plain_one_is_not() {
    let (manager, _dir, path) = recovered_manager("rm_2011_settled");
    let queued = merge_new_take(&manager, &path).expect("queued");
    manager.clear_or_defer(&path);
    let handoff = StartBy::Handoff {
        clears_seen: Some(queued.clears),
        ends_seen: queued.batches_ended,
        cancels_seen: Some(queued.cancels),
    };
    assert_eq!(
        manager
            .claim_start_settled(handoff, &path, &|| {})
            .await
            .map(|claimed| claimed.is_some())
            .unwrap_err(),
        crate::messages::RENDER_START_EMPTIED_BY_CLEAR
    );
    assert_eq!(
        manager
            .claim_start_settled(StartBy::Plain, &path, &|| {})
            .await
            .map(|claimed| claimed.is_some())
            .unwrap_err(),
        crate::messages::NOTHING_QUEUED_TO_RENDER
    );
}

#[test]
fn only_a_hand_off_carries_the_counts_of_its_queue() {
    assert_eq!(
        StartBy::from_command(None, None, None, None),
        StartBy::Plain
    );
    assert_eq!(
        StartBy::from_command(Some(false), None, None, None),
        StartBy::Plain
    );
    assert_eq!(
        StartBy::from_command(Some(false), Some(3), Some(1), Some(2)),
        StartBy::Plain
    );
    assert_eq!(
        StartBy::from_command(Some(true), Some(3), Some(1), Some(2)),
        StartBy::Handoff {
            clears_seen: Some(3),
            ends_seen: Some(1),
            cancels_seen: Some(2),
        }
    );
}

#[test]
fn a_plain_start_while_clear_queue_stops_the_batch_is_refused_as_already_running() {
    let (manager, _dir, path) = recovered_manager("rm_1881_plain_clearing");
    start(&manager, &path).expect("starts");
    manager.clear_or_defer(&path);
    assert_eq!(
        manager.claim_start(false).unwrap_err(),
        crate::messages::RENDER_BATCH_ALREADY_IN_PROGRESS
    );
}

#[test]
fn a_handoff_with_a_clear_and_a_start_check_pending_is_refused() {
    let (manager, _dir, path) = recovered_manager("rm_1881_clear_and_check");
    manager.claim_start(false).expect("claims");
    manager.clear_or_defer(&path);
    assert_eq!(
        manager.claim_start(true).unwrap_err(),
        crate::messages::RENDER_QUEUE_CLEARING
    );
}

#[test]
fn a_scan_while_clear_queue_stops_the_batch_adds_nothing() {
    let (manager, _dir, path) = recovered_manager("rm_1881_scan_clearing");
    start(&manager, &path).expect("starts");
    manager.clear_or_defer(&path);
    assert_eq!(
        merge_new_take(&manager, &path).unwrap_err(),
        crate::messages::RENDER_QUEUE_CLEARING
    );
    assert_eq!(row_count(&manager), 2, "no row was added to be cleared");
}

#[test]
fn a_scan_after_the_cleared_batch_ended_is_merged() {
    let (manager, _dir, path) = recovered_manager("rm_1881_scan_after");
    start(&manager, &path).expect("starts");
    manager.clear_or_defer(&path);
    cancel_pass(&manager);
    end_batch(&manager, &path);
    let summary = merge_new_take(&manager, &path).expect("merged");
    assert_eq!(summary.added, 1);
    assert_eq!(status_of_row(&manager, 'c'), "Queued");
}

#[test]
fn a_handoff_while_another_start_checks_ffmpeg_waits() {
    let (manager, _dir, _path) = recovered_manager("rm_1881_handoff_waits");
    manager.claim_start(false).expect("claims");
    let claim = manager.claim_start(true).expect("waits");
    assert!(matches!(claim, StartClaim::WaitForStart { .. }));
}

#[test]
fn a_handoff_after_a_start_refused_mid_check_claims_the_run_and_its_row_stays_queued() {
    let (manager, _dir, _path) = recovered_manager("rm_1881_refused_mid_check");
    manager.claim_start(false).expect("claims");
    let claim = manager.claim_start(true).expect("waits");
    assert!(matches!(claim, StartClaim::WaitForStart { .. }));
    // The first Start is refused before its commit (today only a JoinError
    // in its FFmpeg step does that).
    manager.release_start();
    assert_eq!(status_of_row(&manager, 'b'), "Queued");
    let claim = manager.claim_start(true).expect("claims");
    assert!(matches!(claim, StartClaim::Run(..)));
}

#[test]
fn a_handoff_after_the_start_passed_its_check_is_handed_off() {
    let (manager, _dir, _path) = recovered_manager("rm_1881_after_check");
    manager.claim_start(false).expect("claims");
    manager.commit_start();
    let claim = manager.claim_start(true).expect("handed off");
    assert!(matches!(claim, StartClaim::HandedOff));
}

#[tokio::test]
async fn a_waiting_handoff_claims_the_run_itself_once_the_other_start_is_refused() {
    let (manager, _dir, path) = recovered_manager("rm_1881_settled_refused");
    let manager = Arc::new(manager);
    manager.claim_start(false).expect("claims");
    let waiter = tokio::spawn({
        let (manager, path) = (manager.clone(), path.clone());
        async move {
            manager
                .claim_start_settled(HANDOFF, &path, &|| {})
                .await
                .map(|claimed| claimed.is_some())
        }
    });
    tokio::task::yield_now().await;
    assert!(!waiter.is_finished(), "it waits for the other Start");
    manager.release_start();
    let claimed = waiter.await.expect("joins").expect("claims");
    assert!(claimed, "it runs its own Start");
}

#[tokio::test]
async fn a_waiting_handoff_is_handed_off_once_the_other_start_passes_its_check() {
    let (manager, _dir, path) = recovered_manager("rm_1881_settled_committed");
    let manager = Arc::new(manager);
    manager.claim_start(false).expect("claims");
    let waiter = tokio::spawn({
        let (manager, path) = (manager.clone(), path.clone());
        async move {
            manager
                .claim_start_settled(HANDOFF, &path, &|| {})
                .await
                .map(|claimed| claimed.is_some())
        }
    });
    tokio::task::yield_now().await;
    assert!(!waiter.is_finished(), "it waits for the other Start");
    manager.commit_start();
    let claimed = waiter.await.expect("joins").expect("handed off");
    assert!(!claimed, "the batch takes the clip");
}

#[tokio::test(start_paused = true)]
async fn a_handoff_stops_waiting_after_the_limit_and_says_so() {
    let (manager, _dir, path) = recovered_manager("rm_1905_wait_limit");
    manager.claim_start(false).expect("claims");
    // The paused clock jumps ahead whenever every task sleeps, so the 30 s
    // pass in no time.
    let began = tokio::time::Instant::now();
    // Bounded, so a wait that never gives up fails here instead of hanging.
    let refused = tokio::time::timeout(
        start::HANDOFF_WAIT_LIMIT * 2,
        manager.claim_start_settled(HANDOFF, &path, &|| {}),
    )
    .await
    .expect("gives up by itself")
    .map(|claimed| claimed.is_some())
    .unwrap_err();
    assert_eq!(
        refused,
        crate::messages::handoff_wait_timed_out(start::HANDOFF_WAIT_LIMIT.as_secs())
    );
    assert!(began.elapsed() >= start::HANDOFF_WAIT_LIMIT);
    assert!(
        manager.starting.load(Ordering::SeqCst),
        "the other Start keeps its run"
    );
}

#[tokio::test]
async fn a_waiting_handoff_gets_the_clear_queue_refusal_when_the_list_is_cleared_meanwhile() {
    let (manager, _dir, path) = recovered_manager("rm_1905_three_way");
    let manager = Arc::new(manager);
    manager.claim_start(false).expect("claims");
    let waiter = tokio::spawn({
        let (manager, path) = (manager.clone(), path.clone());
        async move {
            manager
                .claim_start_settled(HANDOFF, &path, &|| {})
                .await
                .map(|claimed| claimed.is_some())
        }
    });
    tokio::task::yield_now().await;
    assert!(!waiter.is_finished(), "it waits for the other Start");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    // The other Start is refused, which honours the clear.
    assert_eq!(manager.release_start(), Some(2));
    let refused = waiter.await.expect("joins").unwrap_err();
    assert_eq!(refused, crate::messages::RENDER_QUEUE_CLEARING);
}

#[tokio::test]
async fn a_waiting_handoff_whose_row_was_cleared_is_refused_though_a_scan_added_rows_since() {
    let (manager, _dir, path) = recovered_manager("rm_1905_three_way_scan");
    let manager = Arc::new(manager);
    manager.claim_start(false).expect("claims");
    let waiter = tokio::spawn({
        let (manager, path) = (manager.clone(), path.clone());
        async move {
            manager
                .claim_start_settled(HANDOFF, &path, &|| {})
                .await
                .map(|claimed| claimed.is_some())
        }
    });
    tokio::task::yield_now().await;
    assert!(!waiter.is_finished(), "it waits for the other Start");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    assert_eq!(manager.release_start(), Some(2));
    // A scan that was already running merges its take before the hand-off
    // looks again.
    merge_new_take(&manager, &path).expect("merged");
    let refused = waiter.await.expect("joins").unwrap_err();
    assert_eq!(refused, crate::messages::RENDER_QUEUE_CLEARING);
    assert!(
        !manager.is_rendering.load(Ordering::SeqCst),
        "the run it claimed is given back"
    );
    assert!(!manager.starting.load(Ordering::SeqCst));
    assert_eq!(
        status_of_row(&manager, 'c'),
        "Queued",
        "the scan's row waits"
    );
}

#[tokio::test]
async fn a_waiting_handoff_whose_row_was_cleared_is_refused_and_a_new_batch_keeps_its_run() {
    let (manager, _dir, path) = recovered_manager("rm_1905_three_way_new_start");
    let manager = Arc::new(manager);
    manager.claim_start(false).expect("claims");
    let waiter = tokio::spawn({
        let (manager, path) = (manager.clone(), path.clone());
        async move {
            manager
                .claim_start_settled(HANDOFF, &path, &|| {})
                .await
                .map(|claimed| claimed.is_some())
        }
    });
    tokio::task::yield_now().await;
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    assert_eq!(manager.release_start(), Some(2));
    merge_new_take(&manager, &path).expect("merged");
    start(&manager, &path).expect("the new Start runs");
    let refused = waiter.await.expect("joins").unwrap_err();
    assert_eq!(refused, crate::messages::RENDER_QUEUE_CLEARING);
    assert!(
        manager.is_rendering.load(Ordering::SeqCst),
        "the new batch keeps its run"
    );
    assert_eq!(status_of_row(&manager, 'c'), "Queued");
}

#[test]
fn a_cleared_handoffs_run_is_given_back_through_the_guard_closing_a_second_clear() {
    let (manager, _dir, path) = recovered_manager("rm_1905_handoff_give_back");
    let claim = manager.claim_start(true);
    assert!(matches!(claim, Ok(StartClaim::Run(..))));
    // A second Clear Queue lands between the claim and the give-back.
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    let (sends, send_list) = counting_sender();
    assert_eq!(
        manager.refuse_cleared_handoff(claim, &path, &send_list),
        crate::messages::RENDER_QUEUE_CLEARING
    );
    assert_eq!(row_count(&manager), 0);
    assert!(!manager.is_rendering.load(Ordering::SeqCst));
    assert!(!manager.clearing.load(Ordering::SeqCst));
    assert_eq!(sends.load(Ordering::SeqCst), 1, "the empty list is sent");
    assert!(!path.exists(), "the recovery file goes with the list");
    assert!(lock_or_recover(&manager.last_config).is_none());
}

#[test]
fn every_clear_queue_that_empties_the_list_is_counted() {
    let (manager, _dir, path) = recovered_manager("rm_1905_count_at_once");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Cleared(2));
    assert_eq!(
        manager.clears.load(Ordering::SeqCst),
        1,
        "a clear with no batch"
    );

    let (manager, _dir, path) = recovered_manager("rm_1905_count_at_end");
    start(&manager, &path).expect("starts");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    assert_eq!(
        manager.clears.load(Ordering::SeqCst),
        0,
        "not until the list goes"
    );
    cancel_pass(&manager);
    end_batch(&manager, &path);
    assert_eq!(
        manager.clears.load(Ordering::SeqCst),
        1,
        "a clear the batch's end honoured"
    );
}

// ── Closing Studio while Clear Queue stops a batch (#1904) ───────────────────
//
// Studio's way out leaves the recovery file as it is (#1439): the scheduler
// returns at once and nothing else touches it. So each test below stops at
// the in-between state Studio could close in and asks what the next start
// would offer from the file.

/// What the next start's recovery check offers: a fresh process, as after
/// Studio closed, reading the file the closed one left at `path`.
fn next_start_offer(path: &Path) -> Option<RenderAutosaveSummary> {
    RenderManager::new().recovery_offer_in(path)
}

/// A batch of three: `a` rendered before, `b` and `c` still to render.
fn three_row_manager(tag: &str) -> (RenderManager, crate::test_support::Scratch, PathBuf) {
    recovered_manager_of(
        tag,
        vec![
            autosave_job("a", AutosaveJobStatus::Completed, true),
            autosave_job("b", AutosaveJobStatus::Pending, true),
            autosave_job("c", AutosaveJobStatus::Pending, true),
        ],
    )
}

#[test]
fn closing_studio_mid_batch_without_a_clear_queue_still_offers_recovery() {
    let (manager, _dir, path) = three_row_manager("rm_1904_baseline");
    start(&manager, &path).expect("starts");
    let offer = next_start_offer(&path).expect("the batch is offered");
    assert_eq!(offer.pending_count, 2);
}

#[test]
fn closing_studio_while_clear_queue_stops_the_batch_offers_nothing_at_the_next_start() {
    let (manager, _dir, path) = three_row_manager("rm_1904_close_mid_clear");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Rendering");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    cancel_pass(&manager);
    assert!(
        !path.exists(),
        "the recovery file went with the Clear Queue"
    );
    assert!(
        lock_or_recover(&manager.render_session).is_none(),
        "no session is left for a finished render or a codec change to write back"
    );
    assert!(next_start_offer(&path).is_none());
}

#[test]
fn a_render_finishing_while_clear_queue_stops_the_batch_does_not_write_the_file_back() {
    let (manager, _dir, path) = three_row_manager("rm_1904_finish_mid_clear");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Rendering");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    // `b`'s FFmpeg finished before the cancel reached it; `c` is still to go.
    set_status(&manager, 'b', "Finished");
    mark_finished_in_autosave_to(
        &path,
        &manager.jobs,
        &manager.render_session,
        &id_of(&manager, 'b'),
    );
    assert!(!path.exists(), "the finished render wrote the file back");
    assert!(next_start_offer(&path).is_none());
}

#[test]
fn a_clear_queue_after_the_start_committed_leaves_no_file_for_that_start_to_write() {
    let (manager, _dir, path) = three_row_manager("rm_1904_after_commit");
    std::fs::remove_file(&path).unwrap();
    let StartClaim::Run(config, _) = manager.claim_start(false).expect("claims") else {
        unreachable!("a plain Start never hands off");
    };
    assert_eq!(
        manager.commit_start(),
        None,
        "nothing pending at the commit"
    );
    // Confirmed during the make-room cleanup, before the Start's own write.
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    manager.write_start_autosave_to(&path, &config);
    assert!(!path.exists(), "the Start wrote the cleared batch's file");
    assert!(next_start_offer(&path).is_none());
}

#[test]
fn closing_studio_while_a_cleared_start_still_checks_ffmpeg_offers_nothing() {
    let (manager, _dir, path) = three_row_manager("rm_1904_close_mid_check");
    assert!(path.exists(), "the recovered batch's file");
    manager.claim_start(false).expect("claims");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    // Studio closes here, before that Start's commit or refusal.
    assert!(next_start_offer(&path).is_none());
}

#[test]
fn a_cleared_batch_still_ends_with_its_list_emptied() {
    let (manager, _dir, path) = three_row_manager("rm_1904_ends");
    start(&manager, &path).expect("starts");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    cancel_pass(&manager);
    end_batch(&manager, &path);
    assert_eq!(row_count(&manager), 0);
    assert!(!manager.clearing.load(Ordering::SeqCst), "no mark is left");
    assert!(!manager.is_rendering.load(Ordering::SeqCst));
    assert!(next_start_offer(&path).is_none());
}

#[test]
fn a_clear_queue_with_no_batch_removes_the_recovery_file_before_it_returns() {
    let (manager, _dir, path) = three_row_manager("rm_1904_no_batch");
    assert!(path.exists(), "the recovered batch's file");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Cleared(3));
    // Studio ends here, before the command resets the batch state.
    assert!(!path.exists(), "the file outlived the list it describes");
    assert!(next_start_offer(&path).is_none());
}

#[test]
fn a_codec_change_writes_the_recovery_file_while_a_batch_runs() {
    let (manager, _dir, path) = three_row_manager("rm_1904_codec_baseline");
    start(&manager, &path).expect("starts");
    std::fs::remove_file(&path).unwrap();
    manager
        .set_job_codec(
            &path,
            &id_of(&manager, 'c'),
            RenderCodec::H264Software,
            String::new(),
        )
        .expect("a Queued row takes a codec");
    assert!(
        path.exists(),
        "the codec change is saved for a recovery (#85)"
    );
}

#[test]
fn a_codec_change_while_clear_queue_stops_the_batch_does_not_write_the_file_back() {
    let (manager, _dir, path) = three_row_manager("rm_1904_codec_mid_clear");
    start(&manager, &path).expect("starts");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    // `c` was cancelled with the rest, and a cancelled row takes no codec.
    let c = id_of(&manager, 'c');
    assert_eq!(
        manager.set_job_codec(&path, &c, RenderCodec::H264Software, String::new()),
        Err(crate::messages::job_not_queued(&c, "Cancelled"))
    );
    assert!(
        !path.exists(),
        "the codec change wrote the cleared batch back"
    );
    assert!(next_start_offer(&path).is_none());
}

#[cfg(windows)]
#[test]
fn a_recovery_file_held_open_by_another_program_is_reported_not_swallowed() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    let (manager, _dir, path) = three_row_manager("rm_1904_held_open");
    // Another program (a sync client, a virus scan) holding it without
    // delete sharing.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&path)
        .unwrap();
    assert!(
        manager.drop_recovery_file(&path).is_err(),
        "the failed removal must reach the caller to be logged"
    );
    assert!(lock_or_recover(&manager.render_session).is_none());
    drop(held);
    assert!(
        manager.drop_recovery_file(&path).is_ok(),
        "removed once let go"
    );
    assert!(
        manager.drop_recovery_file(&path).is_ok(),
        "a file already gone is not an error"
    );
}

/// #2010: a take with no rate of its own, rendered while its batch still
/// runs, logs its footage at the batch's capture rate.
#[test]
fn an_avi_take_with_the_batchs_rate_logs_its_footage() {
    let mut job = ended_job(3600, take_rate(None, Some(120)), true);
    job.fps = 300;
    assert_eq!(
        ended_render_stats(&job, true, Some(1)).footage_ms,
        Some(30_000)
    );
}

/// The attempt in progress says its video stops short, so the row and the
/// take's file do; an earlier render of the take stays as it was.
#[test]
fn a_video_that_stops_short_is_noted_on_the_render_in_progress() {
    let mut job = ended_job(120, Some(60), false);
    let mut now = entry("all", RenderOutcome::Started, "", false);
    now.attempt.started_unix_ms = 2;
    let mut before = entry("all", RenderOutcome::Finished, "E:/out/a.mov", true);
    before.attempt.started_unix_ms = 1;
    job.history = vec![before, now];
    job.current_attempt = Some(2);
    let id = job.id.clone();
    let jobs = Mutex::new(vec![job]);
    let short = native::hlcr::take_meta::StopsShort {
        frames: 70,
        of: 120,
    };
    note_stops_short(&jobs, "another row", short);
    note_stops_short(&jobs, &id, short);
    let noted: Vec<_> = jobs.lock().unwrap()[0]
        .history
        .iter()
        .map(|h| h.attempt.stops_short)
        .collect();
    assert_eq!(noted, [None, Some(short)]);
}

/// #2006: the renderer's report marks its own row only.
#[test]
fn a_resumed_report_marks_only_its_own_row() {
    let mut other = ended_job(3000, Some(300), false);
    other.id = "2".to_string();
    let jobs = Mutex::new(vec![ended_job(3000, Some(300), false), other]);
    note_resumed(&jobs, "1", true);
    assert!(jobs.lock().unwrap()[0].resumed);
    assert!(!jobs.lock().unwrap()[1].resumed);
    note_resumed(&jobs, "1", false);
    assert!(
        !jobs.lock().unwrap()[0].resumed,
        "a short segment clears it"
    );
}

/// #2006: a retry that renders in one piece sends no report, so it must
/// not inherit the last attempt's.
#[test]
fn a_new_attempt_forgets_the_last_ones_resume() {
    let mut job = ended_job(3000, Some(300), false);
    job.resumed = true;
    job.begin_attempt(5_000);
    assert!(!job.resumed);
    assert_eq!(job.current_attempt, Some(5_000));
    assert!(job.attempt_clock.is_some());
}

/// #2010: a recovered row keeps the batch's rate its autosave held.
#[test]
fn a_recovered_take_without_its_own_rate_keeps_the_batchs() {
    let mut saved = autosave_job("a", AutosaveJobStatus::Pending, true);
    saved.take_fps = Some(120);
    let jobs = recovered_jobs(&session(vec![saved]));
    assert_eq!(jobs[0].take_fps, Some(120));
}

/// #2010: a frame take queued with the batch's rate reads as captured.
#[test]
fn a_frame_take_queued_with_the_batchs_rate_reads_as_captured() {
    let mut job = ended_job(3000, take_rate(None, Some(120)), false);
    job.fps = 300;
    assert!(
        job.to_view()
            .settings_summary
            .ends_with("@ 120fps (as captured)"),
        "{}",
        job.to_view().settings_summary
    );
}

/// The row says it reads the frames as captured, so its render does: a take
/// whose file has no rate yet is not read at Render Settings' Source FPS. The
/// room made for it is worked out at the same rate.
#[test]
fn a_take_with_only_its_batchs_rate_renders_at_it() {
    let rate_of = |take_fps| {
        let mut job = ended_job(3000, take_fps, false);
        job.fps = 300;
        let manager = RenderManager::new();
        lock_or_recover(&manager.jobs).push(job.clone());
        let room_rate = manager.takes_in(&["Rendering"])[0].fps;
        let per_job = PerJob {
            export_directories: Vec::new(),
            thread_share: 1,
            clip_tag: None,
            resumable: true,
            colours: RenderColours::Untagged,
            live_thread_share: Default::default(),
            segment_runners: Default::default(),
        };
        let render_rate = job_config(&RenderConfig::default(), &job, per_job).fps;
        (render_rate, room_rate)
    };
    assert_eq!(rate_of(Some(120)), (120, 120));
    assert_eq!(rate_of(None), (300, 300));
}

/// #2010: the batch's rate goes into the recovery file and comes back out
/// of it, for a take whose own file has none yet.
#[test]
fn a_saved_row_keeps_its_batch_rate_through_a_recovery() {
    let dir = crate::test_support::Scratch::new("rm_2010_rate");
    let path = dir.path().join(".render_autosave.json");
    let mut row = ended_job(3600, Some(120), true);
    row.status = "Queued".to_string();
    super::autosave::write_autosave_to(
        &path,
        &Arc::new(Mutex::new(None)),
        &[row],
        &RenderConfig::default(),
    );
    let rows = recovered_jobs(&saved(&path));
    assert_eq!(rows[0].take_fps, Some(120));
}

// ── Rows cancelled while a batch runs (#1916) ────────────────────────────────
//
// The owner's call: a recovery offer leaves Cancelled rows out (they come back
// Cancelled, #1730) and offers the batch's Error rows again, and the file
// follows a cancel in the same jobs lock while a batch runs. Each test stops
// where Studio could close or crash and asks what the next start would offer.

/// A row's Cancel through `cancel_rows_to`, as the Cancel commands make it.
fn cancel(manager: &RenderManager, path: &Path, folder_end: char) {
    manager.cancel_rows_to(path, |j| j.clip.take_folder.ends_with(folder_end));
}

fn has_entry(session: &RenderSessionData, name: &str) -> bool {
    session.jobs.iter().any(|j| j.take_folder.ends_with(name))
}

#[test]
fn a_waiting_row_cancelled_during_a_batch_is_not_offered_after_a_crash() {
    let (manager, _dir, path) = three_row_manager("rm_1916_cancel_queued");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Rendering");
    cancel(&manager, &path, 'c');
    assert_eq!(status_of_row(&manager, 'c'), "Cancelled");
    let offer = next_start_offer(&path).expect("b is still to render");
    assert_eq!((offer.pending_count, offer.completed_count), (1, 1));
    assert_eq!(ended_of(&saved(&path), "c"), Some(EndedRow::Cancelled));
    assert_eq!(status_of_row(&next_start_recovers(&path), 'c'), "Cancelled");
}

#[test]
fn a_rendering_row_cancelled_during_a_batch_is_not_offered_after_a_crash() {
    let (manager, _dir, path) = three_row_manager("rm_1916_cancel_rendering");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Rendering");
    // Its FFmpeg has not stopped yet: the row still reads Rendering.
    cancel(&manager, &path, 'b');
    assert_eq!(status_of_row(&manager, 'b'), "Rendering");
    let offer = next_start_offer(&path).expect("c is still to render");
    assert_eq!(offer.pending_count, 1);
    assert_eq!(ended_of(&saved(&path), "b"), Some(EndedRow::Cancelled));
    assert_eq!(status_of(&saved(&path), "c"), AutosaveJobStatus::Pending);
}

#[test]
fn an_error_row_is_still_offered_after_a_crash_when_another_row_is_cancelled() {
    let (manager, _dir, path) = three_row_manager("rm_1916_error_kept");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Error");
    cancel(&manager, &path, 'c');
    let on_disk = saved(&path);
    assert_eq!(status_of(&on_disk, "b"), AutosaveJobStatus::Pending);
    assert_eq!(ended_of(&on_disk, "c"), Some(EndedRow::Cancelled));
    assert_eq!(next_start_offer(&path).map(|o| o.pending_count), Some(1));
}

#[test]
fn a_cancelled_row_is_not_offered_with_no_batch_running() {
    let (manager, _dir, path) = three_row_manager("rm_1916_cancel_idle");
    cancel(&manager, &path, 'c');
    let on_disk = saved(&path);
    assert_eq!(ended_of(&on_disk, "c"), Some(EndedRow::Cancelled));
    assert_eq!(status_of(&on_disk, "b"), AutosaveJobStatus::Pending);
    assert_eq!(next_start_offer(&path).map(|o| o.pending_count), Some(1));
}

#[test]
fn a_cancel_while_clear_queue_stops_the_batch_does_not_write_the_file_back() {
    let (manager, _dir, path) = three_row_manager("rm_1916_cancel_mid_clear");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Rendering");
    assert_eq!(manager.clear_or_defer(&path), ClearOutcome::Deferred);
    cancel(&manager, &path, 'b');
    assert!(!path.exists());
    assert!(next_start_offer(&path).is_none());
}

/// Cancel on one row, as `cancel_render_job` picks it by id.
#[test]
fn a_cancel_of_one_rendering_row_by_id_marks_its_entry_cancelled() {
    let (manager, _dir, path) = three_row_manager("rm_1916_cancel_one_id");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Rendering");
    let b = id_of(&manager, 'b');
    assert_eq!(manager.cancel_rows_to(&path, |j| j.id == b), (1, 0));
    assert_eq!(ended_of(&saved(&path), "b"), Some(EndedRow::Cancelled));
    assert_eq!(next_start_offer(&path).map(|o| o.pending_count), Some(1));
}

/// Cancel (N) on the ticked rows, as `cancel_render_jobs` picks them: the
/// Finished row is left alone and the Rendering one's entry reads Cancelled.
#[test]
fn a_cancel_of_ticked_rows_marks_a_rendering_rows_entry_cancelled() {
    let (manager, _dir, path) = three_row_manager("rm_1916_cancel_ticked");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Rendering");
    let ticked = [id_of(&manager, 'a'), id_of(&manager, 'b')];
    assert_eq!(
        manager.cancel_rows_to(&path, |j| ticked.contains(&j.id)),
        (1, 0)
    );
    let on_disk = saved(&path);
    assert_eq!(ended_of(&on_disk, "b"), Some(EndedRow::Cancelled));
    assert_eq!(status_of(&on_disk, "a"), AutosaveJobStatus::Completed);
}

/// FFmpeg ended Finished just as the Cancel reached the render, which had
/// marked the row's entry Cancelled already.
#[test]
fn a_rendering_row_that_finishes_as_it_is_cancelled_is_still_offered_as_finished() {
    let (manager, _dir, path) = three_row_manager("rm_1916_finish_as_cancelled");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Rendering");
    cancel(&manager, &path, 'b');
    set_status(&manager, 'b', "Finished");
    mark_finished_in_autosave_to(
        &path,
        &manager.jobs,
        &manager.render_session,
        &id_of(&manager, 'b'),
    );
    assert_eq!(status_of(&saved(&path), "b"), AutosaveJobStatus::Completed);
    let offer = next_start_offer(&path).expect("c is still to render");
    assert_eq!((offer.pending_count, offer.completed_count), (1, 2));
}

/// An older file's Completed stub matches a row on its folder alone, so the
/// cancel marks only the row's own Pending entry.
#[test]
fn a_cancel_during_a_batch_keeps_a_completed_stub_of_the_same_folder() {
    let (manager, _dir, path) = three_row_manager("rm_1916_stub_kept");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Rendering");
    lock_or_recover(&manager.render_session)
        .as_mut()
        .expect("the batch's session")
        .jobs
        .insert(0, autosave_job("c", AutosaveJobStatus::Completed, false));
    cancel(&manager, &path, 'c');
    let on_disk = saved(&path);
    let entries_for_c: Vec<_> = entries_for(&on_disk, "c")
        .into_iter()
        .map(|j| (j.status.clone(), j.ended.clone()))
        .collect();
    assert_eq!(
        entries_for_c,
        [
            (AutosaveJobStatus::Completed, None),
            (AutosaveJobStatus::Pending, Some(EndedRow::Cancelled)),
        ]
    );
}

// ── A row removed while a batch runs (#2248) ─────────────────────────────────

/// Remove on the row whose folder ends in `folder_end`, as
/// `remove_render_job`, `remove_render_jobs` and Delete Take's rows do it:
/// the rows go under the jobs lock, then the batch state settles.
fn remove(manager: &RenderManager, path: &Path, folder_end: char) {
    {
        let mut jobs = lock_or_recover(&manager.jobs);
        let removed = manager.remove_rows(&mut jobs, |j| j.clip.take_folder.ends_with(folder_end));
        assert_eq!(removed, 1);
    }
    settle_batch_state_to(manager, path);
}

#[test]
fn a_waiting_row_removed_during_a_batch_is_not_offered_after_a_crash() {
    let (manager, _dir, path) = three_row_manager("rm_2248_remove_queued");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Rendering");
    remove(&manager, &path, 'c');
    assert!(!has_entry(&saved(&path), "c"));
    let offer = next_start_offer(&path).expect("b is still to render");
    assert_eq!((offer.pending_count, offer.completed_count), (1, 1));
}

/// A Finished row removed mid-batch is not listed back as rendered either,
/// as the file written with no batch running leaves it out.
#[test]
fn a_finished_row_removed_during_a_batch_leaves_the_file_too() {
    let (manager, _dir, path) = three_row_manager("rm_2248_remove_finished");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Rendering");
    remove(&manager, &path, 'a');
    let on_disk = saved(&path);
    assert!(!has_entry(&on_disk, "a"));
    assert_eq!(status_of(&on_disk, "b"), AutosaveJobStatus::Pending);
    assert_eq!(status_of(&on_disk, "c"), AutosaveJobStatus::Pending);
    let offer = next_start_offer(&path).expect("b and c are still to render");
    assert_eq!((offer.pending_count, offer.completed_count), (2, 0));
}

/// A recovered take with a plain and a HUD entry, as a separate-HUD capture
/// leaves it, plus `q` to render. `with_clip: false` gives an older file's
/// stubs, which carry no stream.
fn hud_pair_manager(
    tag: &str,
    status: AutosaveJobStatus,
    with_clip: bool,
) -> (RenderManager, crate::test_support::Scratch, PathBuf) {
    let plain = autosave_job("p", status.clone(), with_clip);
    let mut hud = autosave_job("p", status, with_clip);
    if let Some(clip) = hud.clip.as_mut() {
        clip.clip_type = ClipType::HudOnly;
    }
    let q = autosave_job("q", AutosaveJobStatus::Pending, true);
    recovered_manager_of(tag, vec![plain, hud, q])
}

fn entries_for<'a>(session: &'a RenderSessionData, name: &str) -> Vec<&'a AutosaveJob> {
    session
        .jobs
        .iter()
        .filter(|j| j.take_folder.ends_with(name))
        .collect()
}

/// How the pair's two entries read: the plain one's, then the HUD one's.
fn hud_pair_ended(session: &RenderSessionData) -> (Option<EndedRow>, Option<EndedRow>) {
    let ended = |hud: bool| {
        let entry = entries_for(session, "p").into_iter().find(|j| {
            j.clip
                .as_ref()
                .is_some_and(|c| (c.clip_type == ClipType::HudOnly) == hud)
        });
        entry.expect("the pair's entry").ended.clone()
    };
    (ended(false), ended(true))
}

/// The plain row of the take is still to render, which says nothing about the
/// HUD row that failed before this batch (#1730).
#[test]
fn a_hud_row_that_failed_before_the_batch_stays_error_beside_its_queued_plain_row() {
    let (manager, _dir, path) =
        hud_pair_manager("rm_1730_hud_error", AutosaveJobStatus::Pending, true);
    start(&manager, &path).expect("starts");
    for j in lock_or_recover(&manager.jobs).iter_mut() {
        let hud = j.clip.clip_type == ClipType::HudOnly;
        j.status = if hud { "Error" } else { "Finished" }.to_string();
    }
    end_batch(&manager, &path);
    manager
        .requeue_rows(&path, |j| j.status == "Finished")
        .expect("requeued");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'q', "Finished");
    // Rewritten from the held file, as a Reset into a running batch does.
    manager
        .requeue_rows(&path, |j| j.clip.take_folder.ends_with('q'))
        .expect("requeued");
    let (plain, hud) = hud_pair_ended(&saved(&path));
    assert_eq!(plain, None);
    assert_eq!(hud, Some(EndedRow::Error { log: None }));
}

/// Each row in turn, so the order of the pair's entries can't hide a match on
/// the folder alone (#1730).
#[test]
fn a_cancelled_row_of_a_hud_pair_leaves_the_other_rows_entry_to_render() {
    for hud in [true, false] {
        let (manager, _dir, path) = hud_pair_manager(
            &format!("rm_1730_hud_cancel_{hud}"),
            AutosaveJobStatus::Pending,
            true,
        );
        start(&manager, &path).expect("starts");
        manager.cancel_rows_to(&path, |j| {
            j.clip.take_folder.ends_with('p') && (j.clip.clip_type == ClipType::HudOnly) == hud
        });
        let cancelled = |yes: bool| yes.then_some(EndedRow::Cancelled);
        assert_eq!(
            hud_pair_ended(&saved(&path)),
            (cancelled(!hud), cancelled(hud))
        );
    }
}

/// The two rows of a HUD pair share a take folder, so the match takes the
/// stream too: the removed HUD row's entry goes, the plain row's stays.
#[test]
fn a_removed_hud_row_takes_only_its_own_entry() {
    let (manager, _dir, path) =
        hud_pair_manager("rm_2248_hud_pair", AutosaveJobStatus::Pending, true);
    start(&manager, &path).expect("starts");
    set_status(&manager, 'q', "Rendering");
    {
        let mut jobs = lock_or_recover(&manager.jobs);
        let removed = manager.remove_rows(&mut jobs, |j| j.clip.clip_type == ClipType::HudOnly);
        assert_eq!(removed, 1);
    }
    settle_batch_state_to(&manager, &path);
    let on_disk = saved(&path);
    let p = entries_for(&on_disk, "p");
    assert_eq!(p.len(), 1);
    assert_eq!(
        p[0].clip.as_ref().expect("the plain row's clip").clip_type,
        ClipType::Single
    );
}

/// A scan's refresh changes a row's clip (its frames, its name) but not its
/// take or stream, so the row keeps its entry when another row is removed.
#[test]
fn a_row_a_scan_refreshed_keeps_its_entry_when_another_is_removed() {
    let (manager, _dir, path) = three_row_manager("rm_2248_refreshed");
    start(&manager, &path).expect("starts");
    set_status(&manager, 'b', "Rendering");
    for job in lock_or_recover(&manager.jobs).iter_mut() {
        if job.clip.take_folder.ends_with('a') || job.clip.take_folder.ends_with('b') {
            job.clip.frame_count += 7;
            job.clip.base_name = "renamed".into();
        }
    }
    remove(&manager, &path, 'c');
    let on_disk = saved(&path);
    assert!(has_entry(&on_disk, "a"));
    assert!(has_entry(&on_disk, "b"));
    assert!(!has_entry(&on_disk, "c"));
}

/// An older file's two Completed stubs for a HUD pair carry no stream, so
/// each matches either row: removing one row leaves both while the other is
/// listed. Kept on purpose: one entry per row would drop one of a row's two
/// entries (a stub and a Pending entry for one folder, as in
/// `a_cancel_during_a_batch_keeps_a_completed_stub_of_the_same_folder`) when
/// another row is removed.
#[test]
fn an_older_files_stub_pair_keeps_both_entries_while_one_row_stays() {
    let (manager, _dir, path) =
        hud_pair_manager("rm_2248_stub_pair", AutosaveJobStatus::Completed, false);
    start(&manager, &path).expect("starts");
    set_status(&manager, 'q', "Rendering");
    let first = lock_or_recover(&manager.jobs)
        .iter()
        .find(|j| j.clip.take_folder.ends_with('p'))
        .expect("a row of p")
        .id
        .clone();
    {
        let mut jobs = lock_or_recover(&manager.jobs);
        assert_eq!(manager.remove_rows(&mut jobs, |j| j.id == first), 1);
    }
    settle_batch_state_to(&manager, &path);
    assert_eq!(entries_for(&saved(&path), "p").len(), 2);
}

// ── A clip a running batch rendered before its hand-off arrived (#2024) ──────

/// Render While Capturing queues a clip while a batch runs; the batch renders
/// it (a plain copy takes milliseconds) and ends before the clip's own Start
/// comes. That Start finds nothing queued, which is no failure.
#[tokio::test]
async fn a_handoff_whose_clip_an_ended_batch_rendered_is_no_failure() {
    let (manager, _dir, path) = recovered_manager("rm_2024_ended_batch");
    start(&manager, &path).expect("starts");
    let queued = merge_new_take(&manager, &path).expect("queued");
    set_status(&manager, 'b', "Finished");
    set_status(&manager, 'c', "Finished");
    end_batch(&manager, &path);
    let handoff = StartBy::Handoff {
        clears_seen: Some(queued.clears),
        ends_seen: queued.batches_ended,
        cancels_seen: Some(queued.cancels),
    };
    let claimed = manager
        .claim_start_settled(handoff, &path, &|| {})
        .await
        .expect("not reported as a failure");
    assert!(claimed.is_none(), "nothing to start, nothing claimed");
    assert!(!manager.is_rendering.load(Ordering::SeqCst));
}

/// #2024: with no batch ended since its queue, a hand-off that finds nothing
/// queued keeps today's refusal, and a Clear Queue since its queue keeps
/// Clear Queue's, even when a batch ended too.
#[tokio::test]
async fn a_handoff_with_no_batch_ended_since_its_queue_keeps_its_refusal() {
    let (manager, _dir, path) = recovered_manager("rm_2024_not_ended");
    let queued = merge_new_take(&manager, &path).expect("queued");
    set_status(&manager, 'b', "Cancelled");
    set_status(&manager, 'c', "Cancelled");
    let handoff = StartBy::Handoff {
        clears_seen: Some(queued.clears),
        ends_seen: queued.batches_ended,
        cancels_seen: Some(queued.cancels),
    };
    assert_eq!(
        manager
            .claim_start_settled(handoff, &path, &|| {})
            .await
            .map(|claimed| claimed.is_some())
            .unwrap_err(),
        crate::messages::NOTHING_QUEUED_TO_RENDER
    );

    let (manager, _dir, path) = recovered_manager("rm_2024_cleared");
    start(&manager, &path).expect("starts");
    let queued = merge_new_take(&manager, &path).expect("queued");
    manager.clear_or_defer(&path);
    set_status(&manager, 'b', "Cancelled");
    set_status(&manager, 'c', "Cancelled");
    end_batch(&manager, &path);
    let handoff = StartBy::Handoff {
        clears_seen: Some(queued.clears),
        ends_seen: queued.batches_ended,
        cancels_seen: Some(queued.cancels),
    };
    assert_eq!(
        manager
            .claim_start_settled(handoff, &path, &|| {})
            .await
            .map(|claimed| claimed.is_some())
            .unwrap_err(),
        crate::messages::RENDER_START_EMPTIED_BY_CLEAR
    );
}

/// #2024 review: a hand-off whose queue left no row of its clip Queued (the
/// take's row was Finished from before) gets no batches-ended count, so a
/// batch that ends before its Start does not make "nothing queued" a success.
#[tokio::test]
async fn a_handoff_whose_queue_added_nothing_keeps_its_refusal_when_a_batch_ended() {
    let (manager, _dir, path) = recovered_manager("rm_2024_added_nothing");
    start(&manager, &path).expect("starts");
    merge_new_take(&manager, &path).expect("queued");
    set_status(&manager, 'c', "Finished");
    let queued = merge_new_take(&manager, &path).expect("queued again");
    assert_eq!((queued.pending, queued.batches_ended), (0, None));
    set_status(&manager, 'b', "Finished");
    end_batch(&manager, &path);
    let handoff = StartBy::Handoff {
        clears_seen: Some(queued.clears),
        ends_seen: queued.batches_ended,
        cancels_seen: Some(queued.cancels),
    };
    assert_eq!(
        manager
            .claim_start_settled(handoff, &path, &|| {})
            .await
            .map(|claimed| claimed.is_some())
            .unwrap_err(),
        crate::messages::NOTHING_QUEUED_TO_RENDER
    );
}

/// #2024 review: the user cancels the clip's row after its queue and the
/// batch then ends: no batch took the clip, so the refusal stays.
#[tokio::test]
async fn a_handoff_whose_clip_was_cancelled_since_its_queue_keeps_its_refusal() {
    let (manager, _dir, path) = recovered_manager("rm_2024_cancelled");
    start(&manager, &path).expect("starts");
    let queued = merge_new_take(&manager, &path).expect("queued");
    assert_eq!(queued.pending, 1);
    {
        let mut jobs = lock_or_recover(&manager.jobs);
        let clip = jobs
            .iter_mut()
            .find(|j| j.clip.take_folder.ends_with('c'))
            .expect("the clip's row");
        assert_eq!(manager.cancel_row(clip), Some(true));
    }
    set_status(&manager, 'b', "Finished");
    end_batch(&manager, &path);
    let handoff = StartBy::Handoff {
        clears_seen: Some(queued.clears),
        ends_seen: queued.batches_ended,
        cancels_seen: Some(queued.cancels),
    };
    assert_eq!(
        manager
            .claim_start_settled(handoff, &path, &|| {})
            .await
            .map(|claimed| claimed.is_some())
            .unwrap_err(),
        crate::messages::NOTHING_QUEUED_TO_RENDER
    );
}

/// #2024 review: every cancel command goes through `cancel_row`, which
/// counts a Queued or Rendering row it catches and leaves any other alone.
#[test]
fn cancel_row_counts_only_the_rows_it_catches() {
    let (manager, _dir, _path) = recovered_manager("rm_2024_cancel_row");
    let mut jobs = lock_or_recover(&manager.jobs);
    let before = manager.cancels.load(Ordering::SeqCst);
    let statuses = ["Queued", "Rendering", "Finished", "Error", "Cancelled"];
    let caught: Vec<Option<bool>> = statuses
        .iter()
        .map(|status| {
            jobs[0].status = status.to_string();
            manager.cancel_row(&mut jobs[0])
        })
        .collect();
    assert_eq!(
        caught,
        vec![Some(true), Some(false), None, None, None],
        "Queued becomes Cancelled, Rendering is told to stop"
    );
    assert_eq!(manager.cancels.load(Ordering::SeqCst), before + 2);
}

/// #2024 round 2: the clip's Queued row is taken out (Remove, Delete Take's
/// rows) after its queue and the batch then ends: no batch took the clip, so
/// the refusal stays.
#[tokio::test]
async fn a_handoff_whose_clip_was_removed_since_its_queue_keeps_its_refusal() {
    let (manager, _dir, path) = recovered_manager("rm_2024_removed");
    start(&manager, &path).expect("starts");
    let queued = merge_new_take(&manager, &path).expect("queued");
    {
        let mut jobs = lock_or_recover(&manager.jobs);
        let removed = manager.remove_rows(&mut jobs, |j| j.clip.take_folder.ends_with('c'));
        assert_eq!(removed, 1);
    }
    set_status(&manager, 'b', "Finished");
    end_batch(&manager, &path);
    let handoff = StartBy::Handoff {
        clears_seen: Some(queued.clears),
        ends_seen: queued.batches_ended,
        cancels_seen: Some(queued.cancels),
    };
    assert_eq!(
        manager
            .claim_start_settled(handoff, &path, &|| {})
            .await
            .map(|claimed| claimed.is_some())
            .unwrap_err(),
        crate::messages::NOTHING_QUEUED_TO_RENDER
    );
}

/// #2024 round 2: only a Queued row taken out counts; a Finished one does
/// not, and nor does a row left in.
#[test]
fn removing_rows_counts_only_the_queued_ones() {
    let (manager, _dir, _path) = recovered_manager("rm_2024_remove_rows");
    let mut jobs = lock_or_recover(&manager.jobs);
    let before = manager.cancels.load(Ordering::SeqCst);
    jobs[0].status = "Finished".to_string();
    jobs[1].status = "Queued".to_string();
    let first = jobs[0].id.clone();
    assert_eq!(manager.remove_rows(&mut jobs, |j| j.id == first), 1);
    assert_eq!(manager.cancels.load(Ordering::SeqCst), before);
    assert_eq!(manager.remove_rows(&mut jobs, |_| true), 1);
    assert_eq!(manager.cancels.load(Ordering::SeqCst), before + 1);
}

/// #2024 round 2: a scan that drops a Queued row whose take is gone counts
/// it, before the summary reads the count, so it does not count against the
/// scan's own clip.
#[test]
fn a_scan_that_drops_a_gone_queued_row_counts_it() {
    let (manager, _dir, path) = recovered_manager("rm_2024_gone_queued");
    let gone_folder = lock_or_recover(&manager.jobs)
        .iter()
        .find(|j| j.status == "Queued")
        .expect("a queued row")
        .clip
        .take_folder
        .clone();
    let before = manager.cancels.load(Ordering::SeqCst);
    let settings = NewJobSettings {
        codec: RenderCodec::from_str_id("prores"),
        custom_codec_args: String::new(),
        fps: 60,
    };
    let (summary, _) = manager
        .merge_into_list(
            &path,
            vec![new_take("Z:/new-take-c")],
            &MissingFolders {
                gone: HashSet::from([gone_folder]),
                ..Default::default()
            },
            &crate::take_leaving::scan_window(),
            &settings,
            &RenderConfig::default(),
        )
        .expect("merged");
    assert_eq!(summary.gone_queued, 1);
    assert_eq!(summary.cancels, before + 1);
    assert_eq!(manager.cancels.load(Ordering::SeqCst), before + 1);
}

/// #2022: a scan merged through its `ScanWindow`, as `scan_and_merge` does,
/// adds no row for a take that is leaving (its delete marked it before its rows
/// went), nor once its delete ended during the scan with the folder still
/// there (review 2, findings 8 and 9); a scan opened after the delete lists it.
#[test]
fn a_scan_adds_no_row_for_a_leaving_take_until_its_delete_is_over() {
    let (manager, dir, path) = recovered_manager("rm_2022_scan_leaving");
    let take = dir.path().join("leaving_take");
    std::fs::create_dir_all(&take).expect("make take");
    let folder = take.to_string_lossy().into_owned();
    let settings = NewJobSettings {
        codec: RenderCodec::from_str_id("prores"),
        custom_codec_args: String::new(),
        fps: 60,
    };
    let merge = |scan: &crate::take_leaving::ScanWindow| {
        manager
            .merge_into_list(
                &path,
                vec![new_take(&folder)],
                &MissingFolders::default(),
                scan,
                &settings,
                &RenderConfig::default(),
            )
            .map(|(summary, _)| summary)
            .expect("merged")
    };
    let scan = crate::take_leaving::scan_window();
    let leaving = crate::take_leaving::leaving(&take);
    let during = merge(&scan);
    assert_eq!((during.added, during.leaving), (0, 1));
    drop(leaving);
    let after = merge(&scan);
    assert_eq!(
        (after.added, after.leaving),
        (0, 1),
        "left during this scan"
    );
    drop(scan);
    assert_eq!(merge(&crate::take_leaving::scan_window()).added, 1);
}

/// #2022 (review 3, finding 16): Scan for Takes opens its window on the takes
/// leaving before its walk starts, so a delete that ends during the walk is
/// left out of the merge. `scan_and_merge` needs an `AppHandle`, so its order
/// is checked in the source.
#[test]
fn scan_window_opens_before_the_walk() {
    let source = include_str!("render_manager.rs");
    let body = &source[source
        .find("async fn scan_and_merge(")
        .expect("scan_and_merge")..];
    let window = body.find("take_leaving::scan_window()").expect("window");
    let walk = body.find("spawn_blocking").expect("walk");
    assert!(window < walk, "the window must open before the walk");
    assert!(body.find("read_scanned(").expect("read") > walk);
}

// ── Two Studios open at once, one recovery file ──────────────────────────────

/// Another open Studio whose batch is in the recovery file at `path`: its
/// lock, held through a file of its own, until dropped.
fn another_studio_has(path: &Path) -> std::fs::File {
    let lock = lock_file_of(path);
    lock.try_lock().expect("the recovery file is free");
    lock
}

fn lock_file_of(path: &Path) -> std::fs::File {
    std::fs::File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(native::hlcr::autosave_lock::lock_path(path))
        .unwrap()
}

/// The recovery file another Studio wrote for its batch of `x` and `y`.
fn another_studios_batch(tag: &str) -> (crate::test_support::Scratch, PathBuf, String) {
    let dir = crate::test_support::Scratch::new(tag);
    let path = dir.path().join(".render_autosave.json");
    let saved = serde_json::to_string(&session(vec![
        autosave_job("x", AutosaveJobStatus::Completed, true),
        autosave_job("y", AutosaveJobStatus::Pending, true),
    ]))
    .unwrap();
    std::fs::write(&path, &saved).unwrap();
    (dir, path, saved)
}

/// PC test of #2536: with a batch rendering in one Studio, a second one
/// offered to recover it, and would have rendered the same clips again.
#[test]
fn a_batch_another_open_studio_has_is_not_offered_or_recovered_here() {
    let (_dir, path, saved) = another_studios_batch("rm_two_studios_offer");
    let other = another_studio_has(&path);
    assert!(next_start_offer(&path).is_none());
    let second = RenderManager::new();
    let refused = second.recover_from(&path, &settings());
    assert_eq!(
        refused.err().as_deref(),
        Some(crate::messages::render::RECOVERED_ELSEWHERE)
    );
    assert!(!second.holds_batch());
    discard_autosave_at(&path).expect("a Discard leaves it alone");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);

    drop(other); // That Studio closed or crashed mid-batch.
    let offer = next_start_offer(&path).expect("offered again");
    assert_eq!((offer.completed_count, offer.pending_count), (1, 1));
    discard_autosave_at(&path).expect("discards");
    assert!(!path.exists());
}

/// Two windows with the dialog up for one old batch: the other one's Discard,
/// or its Recover and a finished batch, removed the file.
#[test]
fn a_recover_after_another_studio_was_done_with_the_batch_says_so() {
    let (_dir, path, _) = another_studios_batch("rm_two_studios_gone");
    std::fs::remove_file(&path).unwrap();
    let refused = RenderManager::new().recover_from(&path, &settings());
    assert_eq!(
        refused.err().as_deref(),
        Some(crate::messages::render::RECOVERY_GONE)
    );
    drop(another_studio_has(&path)); // The refusal let go of the file.
}

/// Every step of this Studio's own batch that writes or removes the recovery
/// file, against another Studio's at `theirs`.
fn a_whole_batch_and_an_idle_list(theirs: &Path, tag: &str) {
    let unchanged = std::fs::read_to_string(theirs).unwrap();
    let still = |step: &str| {
        assert_eq!(
            std::fs::read_to_string(theirs).unwrap(),
            unchanged,
            "{step}"
        );
    };
    let (manager, _own_dir, _) = recovered_manager(&format!("{tag}_batch"));
    start(&manager, theirs).expect("starts");
    still("Start");
    let b = id_of(&manager, 'b');
    set_status(&manager, 'b', "Finished");
    mark_finished_in_autosave_to(theirs, &manager.jobs, &manager.render_session, &b);
    still("a finished row");
    end_batch(&manager, theirs);
    still("the batch's end");
    manager.clear_or_defer(theirs);
    still("Clear Queue");

    let (manager, _own_dir, _) = recovered_manager(&format!("{tag}_cancel"));
    manager.cancel_rows_to(theirs, |j| j.status == "Queued");
    still("the last queued row cancelled");

    let (manager, _own_dir, _) = recovered_manager(&format!("{tag}_emptied"));
    lock_or_recover(&manager.jobs).clear();
    settle_batch_state_to(&manager, theirs);
    still("an emptied list");
}

/// The other Studio's batch stays its own while it runs, and after it closed
/// or crashed until someone recovers or discards it.
#[test]
fn a_batch_here_never_touches_another_studios_recovery_file() {
    let (_dir, theirs, _) = another_studios_batch("rm_two_studios_batch");
    let other = another_studio_has(&theirs);
    a_whole_batch_and_an_idle_list(&theirs, "rm_two_studios_open");
    drop(other);
    a_whole_batch_and_an_idle_list(&theirs, "rm_two_studios_crashed");
    let offer = next_start_offer(&theirs).expect("still offered");
    assert_eq!((offer.completed_count, offer.pending_count), (1, 1));
}

/// Once the other Studio's batch has ended, this one's next write is saved.
#[test]
fn a_batch_here_is_saved_again_once_the_other_studios_has_ended() {
    let (_dir, path, _) = another_studios_batch("rm_two_studios_after");
    let other = another_studio_has(&path);
    let (manager, _own_dir, _) = recovered_manager("rm_two_studios_after_own");
    start(&manager, &path).expect("starts");
    std::fs::remove_file(&path).unwrap(); // Its batch's end.
    drop(other);
    set_status(&manager, 'b', "Finished");
    let b = id_of(&manager, 'b');
    mark_finished_in_autosave_to(&path, &manager.jobs, &manager.render_session, &b);
    assert!(path.exists());
}

/// The Studio with the batch keeps the file locked from Start until the
/// batch ends, or an idle list has nothing left to render.
#[test]
fn a_batch_holds_the_recovery_file_until_it_ends() {
    let (manager, _dir, path) = recovered_manager("rm_two_studios_hold");
    start(&manager, &path).expect("starts");
    let look = lock_file_of(&path);
    assert!(look.try_lock().is_err(), "held while the batch runs");
    set_status(&manager, 'b', "Finished");
    end_batch(&manager, &path);
    look.try_lock().expect("free once the batch has ended");

    let (manager, _dir, path) = recovered_manager("rm_two_studios_hold_idle");
    let look = lock_file_of(&path);
    assert!(look.try_lock().is_err(), "held by the recovered batch");
    manager.cancel_rows_to(&path, |j| j.status == "Queued");
    look.try_lock().expect("free with nothing left to render");
}

/// A scan with no batch has nothing to save (#2356), so it doesn't keep
/// another Studio's batch out of the recovery file either.
#[test]
fn a_scan_with_no_batch_leaves_the_recovery_file_free() {
    let (manager, _dir, path) = fresh_manager("rm_two_studios_scan");
    scan_as_the_command_does(&manager, &path, "Z:/new-take-c");
    drop(another_studio_has(&path));
}

/// Start makes room on the export folders the renders will go to, not on an
/// unplugged one. It needs an `AppHandle`, so the source is checked.
#[test]
fn a_start_makes_room_on_connected_export_folders_only() {
    let source = include_str!("render_manager.rs");
    let (_, making_room) = source.split_once("state.makes_room_for_start(").unwrap();
    let (making_room, _) = making_room.split_once("make_room_at_batch_start(").unwrap();
    assert!(
        making_room.contains("let targets = native::hlcr::renderer::connected_export_folders(")
    );
    assert!(making_room.contains(" targets,"));
}
