use super::autosave::fixtures::{autosave_job, session, settings};
use super::*;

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

fn attempt(stream: &str, outcome: RenderOutcome, path: &str) -> RenderAttempt {
    RenderAttempt {
        started_unix_ms: 1,
        stream: stream.to_string(),
        codec: "prores".to_string(),
        custom_codec_args: String::new(),
        fps: 300,
        outcome,
        output_path: path.to_string(),
        output_size_bytes: Some(7),
        error: None,
    }
}

fn entry(stream: &str, outcome: RenderOutcome, path: &str, exists: bool) -> HistoryEntry {
    HistoryEntry {
        attempt: attempt(stream, outcome, path),
        output_exists: exists,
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
    let (config, starting) = manager.start_config().expect("a recovered batch starts");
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
        clip_type: "single".to_string(),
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
    };
    let queued: Vec<QueuedTake> = [100, 300]
        .into_iter()
        .map(|frames| QueuedTake {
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

/// A job started after "Resumable renders" was changed mid-batch renders
/// with the new value, like the export folders (#1430).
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
        live_thread_share: Default::default(),
        segment_runners: Default::default(),
    };
    let config = RenderConfig::default();
    assert!(job_config(&config, &jobs[0], per_job(&handles)).resumable_renders);
    manager.resumable().saved(false);
    assert!(!job_config(&config, &jobs[0], per_job(&handles)).resumable_renders);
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
        manager.start_config().unwrap_err(),
        crate::messages::NOTHING_QUEUED_TO_RENDER
    );
    for job in manager.jobs.lock().unwrap().iter_mut() {
        requeue(job);
    }
    assert!(manager.start_config().is_ok());
}

#[test]
fn a_queued_job_saved_without_its_take_asks_for_a_scan() {
    let manager = RenderManager::new();
    manager.install_recovered(
        session(vec![autosave_job("old", AutosaveJobStatus::Pending, false)]),
        &settings(),
    );
    let err = manager.start_config().unwrap_err();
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

/// #1658: the scheduler's follower, from the manager's own handle (what
/// `save_settings` updates), puts a path picked mid-batch into the config
/// every job of the next pass is built from, and a Retry'd job runs it.
#[test]
fn a_job_started_after_the_ffmpeg_setting_changes_runs_the_new_one() {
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
    let (mut config, mut follower, _) = manager.ffmpeg().start_blocking(queued);
    let per_job = || PerJob {
        export_directories: Vec::new(),
        thread_share: 1,
        clip_tag: None,
        resumable: true,
        live_thread_share: Default::default(),
        segment_runners: Default::default(),
    };
    assert!(follower.apply(&mut config).is_none());
    assert_eq!(
        job_config(&config, &jobs[0], per_job()).ffmpeg_path,
        "ffmpeg"
    );
    let picked = std::env::current_exe()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    manager.ffmpeg().saved(&Some(picked.clone()));
    assert!(follower.apply(&mut config).is_some());
    assert_eq!(job_config(&config, &jobs[0], per_job()).ffmpeg_path, picked);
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
