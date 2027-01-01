use super::*;
use crate::hlcr::take_meta;
use crate::test_support::{Scratch, test_ffmpeg};
use std::sync::atomic::Ordering;

/// Trimmed from a real run over a 19.33 s, 300 fps HLAE take.
const REAL_REPORT: &str = "\
[freezedetect @ 000002186fda3380] lavfi.freezedetect.freeze_start: 7.426667
[freezedetect @ 000002186fda3380] lavfi.freezedetect.freeze_duration: 0.34
[freezedetect @ 000002186fda3380] lavfi.freezedetect.freeze_end: 7.766667
[freezedetect @ 000002186fda3380] lavfi.freezedetect.freeze_start: 12.74
[freezedetect @ 000002186fda3380] lavfi.freezedetect.freeze_duration: 0.273333
[freezedetect @ 000002186fda3380] lavfi.freezedetect.freeze_end: 13.016667
[Parsed_astats_0 @ 000002186fda14c0] Overall
[Parsed_astats_0 @ 000002186fda14c0] DC offset: 0.000804
[Parsed_astats_0 @ 000002186fda14c0] Peak level dB: -5.542792
[Parsed_astats_0 @ 000002186fda14c0] RMS level dB: -25.064306
[Parsed_astats_0 @ 000002186fda14c0] RMS peak dB: -15.215879
[Parsed_astats_0 @ 000002186fda14c0] Peak count: 2.000000
[Parsed_astats_0 @ 000002186fda14c0] Abs Peak count: 1.000000
[Parsed_astats_0 @ 000002186fda14c0] Number of samples: 426302
";

#[test]
fn a_good_take_has_only_the_demos_brief_holds() {
    let report = parse_report(REAL_REPORT, Some(19.33));
    assert_eq!(report.frozen.len(), 2);
    let sound = report.sound.unwrap();
    assert_eq!(sound.peak_db, Some(-5.542792));
    assert_eq!(sound.rms_db, Some(-25.064306));
    assert_eq!(sound.peak_count, Some(2.0));
    assert_eq!(sound.samples, Some(426302.0));
    let found = findings(&report);
    assert_eq!(found.len(), 1, "{found:?}");
    let holds = &found[0];
    assert_eq!(holds.check, Check::Holds);
    assert_eq!(holds.cause, Cause::Demo);
    assert!(!holds.warn);
    assert_eq!(holds.count, Some(2));
    assert_eq!(holds.at_secs, Some(7.426667));
    assert_eq!(holds.secs, Some(0.34));
}

#[test]
fn a_black_stretch_is_a_capture_problem() {
    let report = parse_report(
        "[blackdetect @ 0000] black_start:2 black_end:5.5 black_duration:3.5\n\
             [blackdetect @ 0000] black_start:9 black_end:9.2 black_duration:0.2\n\
             [Parsed_astats_0 @ 0] Overall\n[Parsed_astats_0 @ 0] Peak level dB: -6\n",
        Some(10.0),
    );
    assert_eq!(report.black.len(), 2);
    let found = findings(&report);
    assert_eq!(
        found.len(),
        1,
        "a 0.2 s flash isn't a black take: {found:?}"
    );
    assert_eq!(found[0].check, Check::Black);
    assert_eq!(found[0].cause, Cause::Capture);
    assert_eq!((found[0].at_secs, found[0].secs), (Some(2.0), Some(3.5)));
}

#[test]
fn a_black_stretch_is_not_also_reported_frozen() {
    // A black picture never moves either: one finding, as black.
    let report = parse_report(
        "[blackdetect @ 0] black_start:2 black_end:5.5 black_duration:3.5\n\
             [freezedetect @ 0] lavfi.freezedetect.freeze_start: 2\n\
             [freezedetect @ 0] lavfi.freezedetect.freeze_duration: 3.5\n\
             [freezedetect @ 0] lavfi.freezedetect.freeze_start: 7\n\
             [freezedetect @ 0] lavfi.freezedetect.freeze_duration: 2.5\n\
             [Parsed_astats_0 @ 0] Overall\n[Parsed_astats_0 @ 0] Peak level dB: -6\n",
        Some(10.0),
    );
    let found: Vec<(Check, Option<f64>)> = findings(&report)
        .iter()
        .map(|f| (f.check, f.at_secs))
        .collect();
    assert_eq!(
        found,
        vec![(Check::Black, Some(2.0)), (Check::Frozen, Some(7.0))]
    );
}

#[test]
fn a_freeze_still_going_at_the_end_runs_to_the_end() {
    let report = parse_report(
        "[freezedetect @ 0] lavfi.freezedetect.freeze_start: 4\n\
             [Parsed_astats_0 @ 0] Overall\n[Parsed_astats_0 @ 0] Peak level dB: -6\n",
        Some(10.0),
    );
    assert_eq!(
        report.frozen,
        vec![Run {
            start: 4.0,
            secs: 6.0
        }]
    );
    let found = findings(&report);
    assert_eq!(found[0].check, Check::Frozen);
    assert_eq!(found[0].cause, Cause::Demo);
    assert!(found[0].warn);
    // A short hold counts once only, as a hold, never as frozen too.
    assert!(found.iter().all(|f| f.check != Check::Holds));
}

/// #2388: OBS records a frozen game as a still picture. Only a stretch about
/// as long as the freeze is put down to it.
#[test]
fn a_still_picture_in_a_take_with_a_game_freeze_is_the_captures() {
    let still_for = |secs| Finding {
        at_secs: Some(4.0),
        secs: Some(secs),
        ..Finding::new(Check::Frozen, Cause::Demo, true)
    };
    let cause = |secs, frozen_ms| {
        let mut found = [still_for(secs)];
        blame_game_freeze(&mut found, frozen_ms);
        found[0].cause
    };
    assert_eq!(cause(21.0, None), Cause::Demo);
    assert_eq!(cause(21.0, Some(20_600)), Cause::Capture);
    assert_eq!(cause(60.0, Some(20_600)), Cause::Demo, "still far longer");
    assert_eq!(
        cause(3.0, Some(20_600)),
        Cause::Demo,
        "no freeze is so short"
    );
    // Freezes of 25 s and 40 s in one clip: only the longest is kept.
    assert_eq!(cause(25.0, Some(40_000)), Cause::Capture);
    assert_eq!(cause(40.0, Some(40_000)), Cause::Capture);
    // The watchdog set to 5 s.
    assert_eq!(cause(5.0, Some(5_600)), Cause::Capture);
    // The demo's own brief holds stay the demo's.
    let mut holds = [Finding::new(Check::Holds, Cause::Demo, false)];
    blame_game_freeze(&mut holds, Some(20_600));
    assert_eq!(holds[0].cause, Cause::Demo);
}

/// The checks read the freeze from the state the batch's end left beside the
/// take.
#[test]
fn a_takes_findings_are_made_with_its_saved_game_freeze() {
    let dir = Scratch::new("take_checks_game_freeze");
    let report = Report {
        frozen: vec![Run {
            start: 4.0,
            secs: 21.0,
        }],
        ..Report::default()
    };
    let cause = || {
        let (found, frozen_ms) = findings_for(dir.path(), &report);
        let still = found.iter().find(|f| f.check == Check::Frozen);
        (still.unwrap().cause, frozen_ms)
    };
    assert_eq!(cause(), (Cause::Demo, None));
    crate::obs::take_state::note_frozen(dir.path(), Duration::from_secs(20));
    assert_eq!(cause(), (Cause::Capture, Some(20_000)));
}

/// A keyframe a little into the freeze cuts its still picture in two; both
/// parts are the one freeze's, and a still picture elsewhere is not.
#[test]
fn a_freeze_cut_in_two_by_a_keyframe_is_one_still_picture() {
    let dir = Scratch::new("take_checks_split_freeze");
    let run = |start, secs| Run { start, secs };
    let report = Report {
        frozen: vec![run(2.0, 2.5), run(6.1, 2.2), run(8.3, 22.8), run(40.0, 3.0)],
        ..Report::default()
    };
    let stills = || -> Vec<(f64, f64, Cause)> {
        let (found, _) = findings_for(dir.path(), &report);
        let still = found.iter().filter(|f| f.check == Check::Frozen);
        still
            .map(|f| (f.at_secs.unwrap(), f.secs.unwrap().round(), f.cause))
            .collect()
    };
    assert_eq!(stills().len(), 4, "no freeze is known: each as it was read");
    crate::obs::take_state::note_frozen(dir.path(), Duration::from_millis(24_799));
    assert_eq!(
        stills(),
        [
            (2.0, 3.0, Cause::Demo),
            (6.1, 25.0, Cause::Capture),
            (40.0, 3.0, Cause::Demo)
        ]
    );
}

/// Slow drift reads as short runs that touch. They stay as they are, in a take
/// with a freeze too, and a black stretch isn't made part of a still one.
#[test]
fn only_a_freezes_two_halves_are_put_together() {
    let run = |start, secs| Run { start, secs };
    let joined_at = |frozen_ms, frozen: Vec<Run>, black: Vec<Run>| {
        let mut report = Report {
            frozen,
            black,
            ..Report::default()
        };
        join_split_freeze(&mut report, frozen_ms);
        report.frozen
    };
    let joined = |frozen, black| joined_at(24_799, frozen, black);
    let drift: Vec<Run> = (0..12).map(|n| run(f64::from(n) * 1.97, 1.97)).collect();
    assert_eq!(joined(drift.clone(), vec![]), drift);
    assert_eq!(
        joined_at(5_600, drift.clone(), vec![]),
        drift,
        "a short freeze"
    );
    let long = vec![run(0.0, 20.0), run(20.0, 40.0)];
    assert_eq!(joined(long.clone(), vec![]), long, "far longer together");
    let dark = vec![run(0.0, 3.0), run(3.0, 22.8)];
    assert_eq!(joined(dark.clone(), vec![run(0.0, 3.0)]), dark);
}

#[test]
fn sound_missing_silent_or_clipping_is_a_warning() {
    let none = findings(&parse_report("", Some(5.0)));
    assert_eq!(none[0].check, Check::NoSound);

    let silent = parse_report(
        "[Parsed_astats_0 @ 0] Overall\n[Parsed_astats_0 @ 0] Peak level dB: -inf\n",
        None,
    );
    assert_eq!(findings(&silent)[0].check, Check::Silent);

    let clip = |count: &str| {
        findings(&parse_report(
            &format!(
                "[Parsed_astats_0 @ 0] Overall\n[Parsed_astats_0 @ 0] Peak level dB: 0.000000\n\
                     [Parsed_astats_0 @ 0] Peak count: {count}\n[Parsed_astats_0 @ 0] Abs Peak count: 9\n\
                     [Parsed_astats_0 @ 0] Number of samples: 100000\n"
            ),
            None,
        ))
    };
    let hard = clip("29000");
    assert_eq!(hard[0].check, Check::Clipping);
    assert!((hard[0].share.unwrap() - 0.29).abs() < 1e-9);
    // One loud shot touching full scale is not clipping.
    assert!(clip("3").is_empty());
}

#[test]
fn per_channel_lines_before_overall_are_ignored() {
    let report = parse_report(
        "[Parsed_astats_0 @ 0] Channel: 1\n[Parsed_astats_0 @ 0] Peak level dB: -70\n\
             [Parsed_astats_0 @ 0] Overall\n[Parsed_astats_0 @ 0] Peak level dB: -3\n",
        None,
    );
    assert_eq!(report.sound.unwrap().peak_db, Some(-3.0));
}

#[test]
fn a_sequence_input_follows_hlaes_numbering() {
    let files = vec![
        PathBuf::from("D:/t/all/00000.bmp"),
        PathBuf::from("D:/t/all/00001.bmp"),
    ];
    assert_eq!(
        sequence_input(&files, 300.0),
        Some(PictureInput::Sequence {
            pattern: PathBuf::from("D:/t/all/%05d.bmp"),
            start: 0,
            fps: 300.0
        })
    );
    assert_eq!(
        sequence_input(&[PathBuf::from("D:/t/shot_1.tga")], 300.0),
        None
    );
    assert_eq!(sequence_input(&files, 0.0), None);
    assert_eq!(sequence_input(&[], 300.0), None);
}

/// FFmpeg reads a `%` anywhere in the path as part of the number pattern.
/// Skipped (passes) where no FFmpeg runs.
#[test]
fn a_sequence_in_a_folder_with_a_percent_sign_is_read() {
    let Some(ffmpeg) = test_ffmpeg() else {
        eprintln!("no FFmpeg: set DODSTUDIO_TEST_FFMPEG to run this test");
        return;
    };
    let root = Scratch::new("take_checks_percent");
    for name in ["100% frags", "100%done"] {
        let folder = root.join(name).join("all");
        std::fs::create_dir_all(&folder).unwrap();
        let made = std::process::Command::new(&ffmpeg)
            .current_dir(&folder)
            .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
            .args(["testsrc2=size=64x48:rate=30", "-frames:v", "5"])
            .args(["-start_number", "0", "%05d.bmp"])
            .status()
            .unwrap();
        assert!(made.success());
        let picture = sequence_input(&[folder.join("00000.bmp")], 30.0).unwrap();
        let pass = std::process::Command::new(&ffmpeg)
            .args(pass_args(&picture, None))
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&pass.stderr);
        assert!(pass.status.success(), "{name}: {log}");
    }
}

#[test]
fn the_pass_reads_hlaes_wav_or_the_videos_own_sound() {
    let video = PictureInput::Video(PathBuf::from("v.avi"));
    let hlae = pass_args(&video, Some(Path::new("sound.wav")));
    assert!(hlae.windows(2).any(|w| w == ["-map", "1:a:0"]));
    assert!(hlae.windows(2).any(|w| w == ["-i", "sound.wav"]));
    let obs = pass_args(&video, None);
    assert!(obs.windows(2).any(|w| w == ["-map", "0:a:0?"]));
    assert_eq!(obs.iter().filter(|a| *a == "-i").count(), 1);
    assert!(obs.iter().any(|a| a.starts_with("blackdetect=d=0.5")));
    assert_eq!(obs.last().unwrap(), "-");
    // The video decodes on a few cores, not all of them.
    assert!(obs.windows(2).any(|w| w == ["-threads", "4"]));
}

/// #2300: an HLAE take with its sound off (a frame sequence, no wav) is
/// checked like any other, and the pass says it has no sound rather than
/// failing on the missing track. Skipped (passes) where no FFmpeg runs.
#[test]
fn a_take_with_no_sound_is_reported_as_no_sound_by_a_real_pass() {
    let Some(ffmpeg) = test_ffmpeg() else {
        eprintln!("no FFmpeg: set DODSTUDIO_TEST_FFMPEG to run this test");
        return;
    };
    let take = Scratch::new("take_checks_no_sound");
    let made = std::process::Command::new(&ffmpeg)
        .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
        .args(["testsrc2=size=64x48:rate=30", "-frames:v", "30"])
        .args(["-start_number", "0"])
        .arg(take.join("%05d.bmp"))
        .status()
        .unwrap();
    assert!(made.success());
    let mut files: Vec<PathBuf> = std::fs::read_dir(take.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    let picture = sequence_input(&files, 30.0).expect("HLAE's numbering");
    let pass = std::process::Command::new(&ffmpeg)
        .args(pass_args(&picture, None))
        .output()
        .unwrap();
    assert!(
        pass.status.success(),
        "{}",
        String::from_utf8_lossy(&pass.stderr)
    );
    let report = parse_report(&String::from_utf8_lossy(&pass.stderr), Some(1.0));
    let found = findings(&report);
    assert!(found.iter().any(|f| f.check == Check::NoSound), "{found:?}");
}

#[test]
fn a_video_is_counted_at_its_own_rate_not_the_capture_rate() {
    // An OBS take: the batch captured "at 300", OBS recorded at 60.
    let video = PictureInput::Video(PathBuf::from("video.mp4"));
    assert_eq!(frame_rate(&video, Some(60.0), Some(300.0)), Some(60.0));
    assert_eq!(frame_rate(&video, None, Some(300.0)), Some(300.0));
    assert_eq!(frame_rate(&video, Some(f64::NAN), Some(300.0)), Some(300.0));
    let found = plan_findings(
        Some(&plan(19.0, &[5.0, 14.0])),
        frame_rate(&video, Some(60.0), Some(300.0)),
        Some(1140),
        Some(19.0),
    );
    assert!(found.is_empty(), "{found:?}");
    let sequence = PictureInput::Sequence {
        pattern: PathBuf::from("%05d.bmp"),
        start: 0,
        fps: 120.0,
    };
    assert_eq!(frame_rate(&sequence, None, Some(300.0)), Some(120.0));
}

#[test]
fn progress_lines_give_frames_done() {
    assert_eq!(progress_frames("frame=1500"), Some(1500));
    assert_eq!(progress_frames("frame=N/A"), None);
    assert_eq!(progress_frames("out_time_us=5"), None);
}

fn plan(length_secs: f64, kills: &[f64]) -> TakePlan {
    TakePlan {
        length_secs,
        kill_offsets_secs: kills.to_vec(),
        sped_up: Vec::new(),
        lead_secs: None,
        kills: Vec::new(),
    }
}

fn kinds(found: &[Finding]) -> Vec<Check> {
    found.iter().map(|f| f.check).collect()
}

#[test]
fn a_take_matching_its_plan_has_no_plan_findings() {
    let found = plan_findings(
        Some(&plan(19.0, &[5.0, 12.0])),
        Some(300.0),
        Some(5700),
        None,
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_take_far_short_of_its_plan_is_a_capture_warning_with_both_counts() {
    let found = plan_findings(Some(&plan(19.0, &[5.0])), Some(300.0), Some(1500), None);
    let length = found.iter().find(|f| f.check == Check::Length).unwrap();
    assert_eq!(
        (length.frames, length.planned_frames),
        (Some(1500), Some(5700))
    );
    assert_eq!((length.cause, length.warn), (Cause::Capture, true));
}

#[test]
fn a_kill_past_the_video_is_one_warning_counting_them_all() {
    let found = plan_findings(
        Some(&plan(19.0, &[2.0, 12.0, 15.0])),
        Some(300.0),
        Some(2400),
        None,
    );
    let kill = found
        .iter()
        .find(|f| f.check == Check::KillOutside)
        .unwrap();
    assert_eq!((kill.count, kill.at_secs), (Some(2), Some(12.0)));
    assert_eq!(kill.secs, Some(8.0));
    assert!(kill.warn);
}

#[test]
fn without_a_frame_count_kills_are_held_to_the_decoded_length() {
    let found = plan_findings(Some(&plan(19.0, &[12.0])), None, None, Some(8.0));
    assert_eq!(kinds(&found), vec![Check::KillOutside]);
}

#[test]
fn a_take_without_a_plan_gets_one_unknown_note_never_a_warning() {
    let found = plan_findings(None, Some(300.0), Some(5700), Some(19.0));
    assert_eq!(kinds(&found), vec![Check::NoPlan]);
    assert_eq!((found[0].warn, found[0].cause), (false, Cause::Unknown));
}

/// The last kill at the plan's very end, after three fast-forwarded gaps: HLAE
/// records each a little shorter, which is no kill missed.
#[test]
fn a_kill_at_the_end_of_a_take_with_sped_up_gaps_is_inside_it() {
    let mut planned = plan(70.0, &[70.0]);
    planned.sped_up = [5.0, 25.0, 45.0]
        .map(|from_secs| take_plan::SpedUp {
            from_secs,
            to_secs: from_secs + 12.0,
            speed: 4.0,
        })
        .to_vec();
    // 43 s planned, 42.84 s recorded.
    let found = plan_findings(Some(&planned), Some(60.0), Some(2570), None);
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn nothing_measured_means_no_plan_findings() {
    assert!(plan_findings(Some(&plan(19.0, &[30.0])), None, None, None).is_empty());
}

/// An OBS take whose stop came 6 s late, after a dropped connection: longer
/// than planned, with the game waiting on the next clip at its end.
#[test]
fn a_take_that_ran_on_past_its_clip_is_not_a_bad_one() {
    let block = Scratch::new("take_ran_on");
    let plan = plan(20.0, &[5.0]);
    let still_at = |at_secs| Finding {
        at_secs: Some(at_secs),
        secs: Some(3.0),
        ..Finding::new(Check::Frozen, Cause::Demo, true)
    };
    let left = |frames, still| {
        let mut found = plan_findings(Some(&plan), Some(60.0), Some(frames), None);
        found.push(still);
        kinds(&without_ran_on(found, Some(&plan), block.path()))
    };
    let long = [Check::Length, Check::Frozen];
    assert_eq!(left(26 * 60, still_at(22.0)), long, "no reason known");
    let state = take_state::ObsTakeState {
        ran_on_ms: Some(6000),
        ..Default::default()
    };
    take_state::save(block.path(), state);
    assert_eq!(left(26 * 60, still_at(22.0)), []);
    assert_eq!(
        left(26 * 60, still_at(10.0)),
        [Check::Frozen],
        "in the clip"
    );
    assert_eq!(
        left(30 * 60, still_at(22.0)),
        [Check::Length],
        "longer still"
    );
    assert_eq!(left(15 * 60, still_at(22.0)), [Check::Length], "too short");
}

#[test]
fn results_made_for_another_plan_are_not_reused() {
    let take = Scratch::new("take_checks_plan_cache");
    let take = take.path();
    std::fs::create_dir_all(take.join("all")).unwrap();
    std::fs::write(take.join("all").join("video.avi"), b"video").unwrap();
    let media = take_frames::stream_media(&take.join("all")).unwrap();
    let checks = TakeChecks {
        version: CHECKS_VERSION,
        stream: "all".to_string(),
        source: take_frames::source_stamp(&media),
        sound: None,
        duration_secs: Some(1.0),
        frames: Some(30),
        plan: None,
        frozen_ms: None,
        peak_db: None,
        rms_db: None,
        findings: Vec::new(),
    };
    let dir = take_frames::cache_dir(take, "all");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(CHECKS_FILE),
        serde_json::to_string(&checks).unwrap(),
    )
    .unwrap();
    assert_eq!(read_cached(take, "all"), Some(checks.clone()));
    // Nor are ones made before the batch said that the game froze.
    let state_file = take.join(crate::obs::take_state::FILE);
    crate::obs::take_state::note_frozen(take, Duration::from_secs(20));
    assert_eq!(read_cached(take, "all"), None);
    std::fs::remove_file(state_file).unwrap();
    assert_eq!(read_cached(take, "all"), Some(checks));
    let meta = take_meta::SessionMeta {
        plan: Some(plan(1.0, &[])),
        ..take_meta::SessionMeta::new("s", 30)
    };
    take_meta::write(take, &meta).unwrap();
    assert_eq!(read_cached(take, "all"), None);
}

/// #2357: a take captured before plans held OBS's lead-in, its file beside
/// it holding a 10 s plan without one, the capture's mode and a 4 s
/// pre-roll, at 120 fps.
fn old_take(name: &str, mode: &str) -> Scratch {
    let take = Scratch::new(name);
    let meta = take_meta::SessionMeta {
        plan: Some(plan(10.0, &[2.0, 8.0])),
        settings: Some(crate::hlcr::take_settings::CaptureSettings {
            mode: mode.to_string(),
            fps: 120,
            before: 4.0,
            ..Default::default()
        }),
        ..take_meta::SessionMeta::new("s", 120)
    };
    take_meta::write(take.path(), &meta).unwrap();
    take
}

/// The plan findings for the take in `folder` with `frames` frames at 120 fps.
fn old_take_findings(folder: &Path, frames: u64) -> Vec<Finding> {
    let (plan, _) = recorded_plan(folder);
    plan_findings(plan.as_ref(), Some(120.0), Some(frames), None)
}

#[test]
fn an_old_obs_take_holding_the_usual_lead_in_reads_ok() {
    let take = old_take("take_checks_old_obs_ok", "obs");
    // 10 s of record window and the second from AUDIO_SYNC: 1323 frames, as
    // the PC run's takes had. Against the plan as written it was a warning.
    let (plan, fps) = recorded_plan(take.path());
    assert_eq!(fps, Some(120.0));
    assert!((plan.unwrap().lead_secs.unwrap() - 1.0).abs() < 1e-9);
    assert!(old_take_findings(take.path(), 1323).is_empty());
    assert_eq!(
        kinds(&plan_findings(
            Some(&plan_as_written()),
            Some(120.0),
            Some(1323),
            None
        )),
        vec![Check::Length]
    );
}

#[test]
fn a_truly_short_old_obs_take_is_still_flagged() {
    let take = old_take("take_checks_old_obs_short", "obs");
    // Step 6's take: cut to 7.7 s, which also loses the kill at 8 s (9 s
    // into the video).
    let found = old_take_findings(take.path(), 924);
    assert_eq!(
        kinds(&found),
        vec![Check::Length, Check::KillOutside],
        "{found:?}"
    );
    assert_eq!(found[0].planned_frames, Some(1320));
    assert_eq!(found[0].frames, Some(924));
    assert!(found[0].warn);
}

#[test]
fn an_old_take_of_another_mode_is_unchanged() {
    for mode in ["frame_sequence", "direct_to_video"] {
        let take = old_take(&format!("take_checks_old_{mode}"), mode);
        assert_eq!(recorded_plan(take.path()).0, Some(plan_as_written()));
        assert!(old_take_findings(take.path(), 1200).is_empty());
        let found = old_take_findings(take.path(), 1323);
        assert_eq!(kinds(&found), vec![Check::Length], "{mode}: {found:?}");
        assert_eq!(found[0].planned_frames, Some(1200));
    }
}

#[test]
fn an_old_take_without_saved_settings_keeps_its_plan() {
    let take = Scratch::new("take_checks_old_no_settings");
    let meta = take_meta::SessionMeta {
        plan: Some(plan_as_written()),
        ..take_meta::SessionMeta::new("s", 120)
    };
    take_meta::write(take.path(), &meta).unwrap();
    assert_eq!(recorded_plan(take.path()).0, Some(plan_as_written()));
}

#[test]
fn an_old_obs_takes_results_cached_before_the_lead_in_are_made_again() {
    let take = old_take("take_checks_old_obs_cache", "obs");
    let take = take.path();
    std::fs::create_dir_all(take.join("all")).unwrap();
    std::fs::write(take.join("all").join("video.mp4"), b"video").unwrap();
    let media = take_frames::stream_media(&take.join("all")).unwrap();
    // What an earlier build cached: the plan as written and its warning.
    let checks = TakeChecks {
        version: CHECKS_VERSION,
        stream: "all".to_string(),
        source: take_frames::source_stamp(&media),
        sound: None,
        duration_secs: Some(11.025),
        frames: Some(1323),
        plan: Some(plan_as_written()),
        frozen_ms: None,
        peak_db: None,
        rms_db: None,
        findings: plan_findings(Some(&plan_as_written()), Some(120.0), Some(1323), None),
    };
    let dir = take_frames::cache_dir(take, "all");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(CHECKS_FILE),
        serde_json::to_string(&checks).unwrap(),
    )
    .unwrap();
    assert_eq!(read_cached(take, "all"), None);
}

/// The plan `old_take` writes, as it is on disk.
fn plan_as_written() -> TakePlan {
    plan(10.0, &[2.0, 8.0])
}

#[test]
fn progress_lines_give_seconds_done() {
    assert_eq!(progress_secs("out_time_us=1500000"), Some(1.5));
    assert_eq!(progress_secs("out_time_us=N/A"), None);
    assert_eq!(progress_secs("out_time_us=-9223372036854775807"), None);
    assert_eq!(progress_secs("frame=10"), None);
}

/// A take made with FFmpeg: 6 s of moving test picture with 2 s of black
/// in it and a 2.5 s still at the end, and a silent `sound.wav`. Skipped
/// (passes) where no FFmpeg runs.
#[tokio::test]
async fn checks_a_real_take_and_caches_the_result() {
    let Some(ffmpeg) = test_ffmpeg() else {
        eprintln!("no FFmpeg: set DODSTUDIO_TEST_FFMPEG to run this test");
        return;
    };
    let take = Scratch::new("take_checks_real");
    let take = take.path();
    std::fs::create_dir_all(take.join("all")).unwrap();
    let make = |args: &[&str]| {
        let ok = std::process::Command::new(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(args)
            .status()
            .unwrap()
            .success();
        assert!(ok, "{args:?}");
    };
    let video = take.join("all").join("video.avi");
    make(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=320x180:rate=30:duration=6",
        "-vf",
        "drawbox=enable='between(t,1,3)':color=black:t=fill,\
             trim=end=3.5,tpad=stop_mode=clone:stop_duration=2.5",
        "-c:v",
        "mjpeg",
        "-q:v",
        "2",
        video.to_str().unwrap(),
    ]);
    make(&[
        "-f",
        "lavfi",
        "-i",
        "anullsrc=r=22050:cl=stereo",
        "-t",
        "6",
        take.join("sound.wav").to_str().unwrap(),
    ]);

    let cancel = Arc::new(AtomicBool::new(false));
    let mut ticks = Vec::new();
    let (checks, cached) = make_checks(&ffmpeg, take, "all", None, cancel.clone(), |d, t| {
        ticks.push((d, t))
    })
    .await
    .unwrap();
    assert!(!cached);
    assert!(!ticks.is_empty());
    let kinds: Vec<Check> = checks.findings.iter().map(|f| f.check).collect();
    assert!(kinds.contains(&Check::Black), "{checks:?}");
    assert!(kinds.contains(&Check::Frozen), "{checks:?}");
    assert!(kinds.contains(&Check::Silent), "{checks:?}");
    let black = checks
        .findings
        .iter()
        .find(|f| f.check == Check::Black)
        .unwrap();
    assert!((black.at_secs.unwrap() - 1.0).abs() < 0.1, "{black:?}");
    // The black stretch doesn't move either; it is reported once, as black.
    let frozen: Vec<_> = checks
        .findings
        .iter()
        .filter(|f| f.check == Check::Frozen)
        .collect();
    assert_eq!(frozen.len(), 1, "{checks:?}");
    assert!((frozen[0].at_secs.unwrap() - 3.5).abs() < 0.2, "{frozen:?}");

    let (again, cached) = make_checks(&ffmpeg, take, "all", None, cancel.clone(), |_, _| {})
        .await
        .unwrap();
    assert!(cached);
    assert_eq!(again, checks);

    // Without a plan the length and kills are unknown, and say so.
    assert!(kinds.contains(&Check::NoPlan), "{checks:?}");
    assert_eq!(checks.frames, Some(180), "{checks:?}");

    // A take that gets a plan is checked again against it: 6 s of video
    // against 20 planned, and one of two kills past its end.
    let plan = TakePlan {
        length_secs: 20.0,
        kill_offsets_secs: vec![2.0, 9.0],
        sped_up: Vec::new(),
        lead_secs: None,
        kills: Vec::new(),
    };
    let meta = take_meta::SessionMeta {
        plan: Some(plan),
        ..take_meta::SessionMeta::new("s", 30)
    };
    take_meta::write(take, &meta).unwrap();
    assert_eq!(read_cached(take, "all"), None);
    let (planned, cached) = make_checks(&ffmpeg, take, "all", None, cancel.clone(), |_, _| {})
        .await
        .unwrap();
    assert!(!cached);
    let length = planned
        .findings
        .iter()
        .find(|f| f.check == Check::Length)
        .unwrap_or_else(|| panic!("{planned:?}"));
    assert_eq!(
        (length.frames, length.planned_frames),
        (Some(180), Some(600))
    );
    let kills = planned
        .findings
        .iter()
        .find(|f| f.check == Check::KillOutside)
        .unwrap_or_else(|| panic!("{planned:?}"));
    assert_eq!((kills.count, kills.at_secs), (Some(1), Some(9.0)));
    assert!(!planned.findings.iter().any(|f| f.check == Check::NoPlan));

    // A new sound.wav makes the results stale.
    make(&[
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=22050",
        "-t",
        "6",
        take.join("sound.wav").to_str().unwrap(),
    ]);
    assert_eq!(read_cached(take, "all"), None);

    cancel.store(true, Ordering::SeqCst);
    let err = make_checks(&ffmpeg, take, "all", None, cancel, |_, _| {})
        .await
        .unwrap_err();
    assert!(take_frames::is_cancelled(&err), "{err}");
}

/// The live check: `DS_TAKE_CHECKS_TAKES` lists take folders (HLAE's
/// `take0000`, `;`-separated) to check, each printed with its findings
/// and how long the pass took. Needs FFmpeg (`DODSTUDIO_TEST_FFMPEG`, or
/// `ffmpeg` on PATH).
#[tokio::test]
#[ignore = "needs real takes and FFmpeg: set DS_TAKE_CHECKS_TAKES, and DODSTUDIO_TEST_FFMPEG unless ffmpeg is on PATH"]
async fn real_takes() {
    let ffmpeg = test_ffmpeg().expect("no FFmpeg: set DODSTUDIO_TEST_FFMPEG");
    let list = std::env::var("DS_TAKE_CHECKS_TAKES").expect("DS_TAKE_CHECKS_TAKES is not set");
    for take in list.split(';').filter(|s| !s.is_empty()) {
        let started = std::time::Instant::now();
        let result = make_checks(
            &ffmpeg,
            Path::new(take),
            "all",
            None,
            Arc::new(AtomicBool::new(false)),
            |_, _| {},
        )
        .await;
        println!("{take} ({:.1} s):", started.elapsed().as_secs_f64());
        match result {
            Ok((checks, cached)) => {
                println!(
                    "  cached {cached}, {:?} s, peak {:?} dB, rms {:?} dB",
                    checks.duration_secs, checks.peak_db, checks.rms_db
                );
                for f in &checks.findings {
                    println!("  {f:?}");
                }
            }
            Err(e) => println!("  error: {e}"),
        }
    }
}

#[test]
fn check_timeout_keeps_the_floor_for_a_short_take() {
    assert_eq!(check_timeout(0), CHECK_TIMEOUT_FLOOR);
    // Fewer frames than one second of the allowance add nothing.
    assert_eq!(check_timeout(1), CHECK_TIMEOUT_FLOOR);
}

#[test]
fn check_timeout_grows_with_a_long_take() {
    // 27,000 frames (90 s at 300 fps) at the 2 fps allowance: 3 h 45 min more.
    assert_eq!(
        check_timeout(27_000),
        CHECK_TIMEOUT_FLOOR + Duration::from_secs(13_500)
    );
    assert!(check_timeout(60_000) > check_timeout(27_000));
}

#[test]
fn expected_frames_counts_a_sequence_and_a_video() {
    let seq = StreamMedia::Sequence(vec![PathBuf::from("0.bmp"), PathBuf::from("1.bmp")]);
    assert_eq!(expected_frames(&seq, Some(99.0), Some(300.0)), 2);
    let video = StreamMedia::Video(PathBuf::from("v.avi"));
    assert_eq!(expected_frames(&video, Some(90.0), Some(300.0)), 27_000);
    // Rate not reported: assume the usual capture rate.
    assert_eq!(expected_frames(&video, Some(10.0), None), 3_000);
    assert_eq!(expected_frames(&video, Some(10.0), Some(f64::NAN)), 3_000);
    assert_eq!(expected_frames(&video, None, Some(60.0)), 0);
}

#[test]
fn check_timeout_has_a_ceiling() {
    assert_eq!(check_timeout(u64::MAX), CHECK_TIMEOUT_CEILING);
    // A broken probe length: a huge product saturates, never panics.
    let video = StreamMedia::Video(PathBuf::from("v.avi"));
    let frames = expected_frames(&video, Some(f64::MAX), Some(300.0));
    assert_eq!(check_timeout(frames), CHECK_TIMEOUT_CEILING);
}

#[test]
fn pass_timeout_uses_the_frames_of_the_media() {
    let video = StreamMedia::Video(PathBuf::from("v.avi"));
    assert_eq!(
        pass_timeout(&video, Some(90.0), Some(300.0)),
        check_timeout(27_000)
    );
    // The video's own rate, not an assumed one.
    assert_eq!(
        pass_timeout(&video, Some(90.0), Some(1000.0)),
        check_timeout(90_000)
    );
    let seq = StreamMedia::Sequence(vec![PathBuf::from("0.bmp"); 1]);
    assert_eq!(
        pass_timeout(&seq, Some(999.0), Some(1000.0)),
        CHECK_TIMEOUT_FLOOR
    );
}
