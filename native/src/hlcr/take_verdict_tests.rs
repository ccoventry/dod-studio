use super::*;
use crate::hlcr::take_plan::SpedUp;

const FPS: u32 = 100;

/// The hook's summary of a clip that started and stopped: `start`..`stop` on
/// the demo clock, `frames` written.
fn summary(frames: u32, start: f64, stop: f64) -> ClipSummary {
    ClipSummary {
        number: Some(1),
        demo: Some((1, 1)),
        demo_clip: Some((1, 1)),
        start: Some(start),
        stop: Some(stop),
        frames: Some(frames),
        markers: vec!["START_RECORD".to_string(), "STOP_RECORD".to_string()],
    }
}

/// A plan `length_secs` long with no kills, and every other field at its
/// default: read from JSON rather than written as a literal, so it holds no
/// lead-in (#2357) whether or not plans have that field yet.
fn plan(length_secs: f64) -> TakePlan {
    serde_json::from_value(serde_json::json!({
        "length_secs": length_secs,
        "kill_offsets_secs": [],
    }))
    .expect("a plan")
}

/// A whole 10 s movie take at 100 fps: 1000 frames, the hook's 1000, 10 s
/// of finished sound, planned 10 s.
fn movie(video: Measure<u64>, sound: Sound) -> TakeEvidence {
    TakeEvidence {
        reach: Reach::Reached,
        cut_short: None,
        game: Some(summary(1000, 5.0, 15.0)),
        plan: Some(plan(10.0)),
        files: TakeFiles::FrameSequence(MovieFiles {
            video,
            sound,
            capture_fps: FPS,
        }),
    }
}

fn whole_movie() -> TakeEvidence {
    movie(Measure::Known(1000), Sound::Finished(Some(10.0)))
}

/// A whole OBS take of the game's 10 s span, with audio. Its plan holds no
/// lead-in, so the video is held to the span alone.
fn obs(video_secs: f64) -> (TakeEvidence, ObsFiles) {
    let files = ObsFiles {
        start: ObsStart::OnTime,
        salvaged: false,
        stopped: true,
        video: Measure::Known(video_secs),
        has_audio: true,
    };
    let evidence = TakeEvidence {
        files: TakeFiles::Obs(files),
        ..whole_movie()
    };
    (evidence, files)
}

fn with_obs(change: impl FnOnce(&mut ObsFiles)) -> TakeEvidence {
    let (evidence, mut files) = obs(10.0);
    change(&mut files);
    TakeEvidence {
        files: TakeFiles::Obs(files),
        ..evidence
    }
}

fn agr(agr: AgrFile, sound: Sound) -> TakeEvidence {
    TakeEvidence {
        files: TakeFiles::Agr(AgrFiles { agr, sound }),
        ..whole_movie()
    }
}

fn refusal(evidence: &TakeEvidence) -> Option<Refusal> {
    match judge(evidence).outcome {
        Outcome::NotCaptured(refusal) => Some(refusal),
        Outcome::Captured(_) => None,
    }
}

fn notes(evidence: &TakeEvidence) -> Vec<Note> {
    match judge(evidence).outcome {
        Outcome::Captured(notes) => notes,
        Outcome::NotCaptured(refusal) => panic!("not captured: {refusal:?}"),
    }
}

#[test]
fn a_whole_frame_sequence_take_is_captured_with_nothing_to_say() {
    let verdict = judge(&whole_movie());
    assert_eq!(verdict.outcome, Outcome::Captured(vec![]));
    assert_eq!(verdict.plan_short, None);
}

#[test]
fn a_whole_direct_to_video_take_is_captured() {
    let mut evidence = whole_movie();
    let TakeFiles::FrameSequence(files) = evidence.files else {
        unreachable!()
    };
    evidence.files = TakeFiles::DirectToVideo(files);
    assert!(judge(&evidence).is_captured());
}

#[test]
fn a_video_exactly_the_frame_slack_short_of_the_hook_is_captured() {
    let evidence = movie(Measure::Known(998), Sound::Finished(Some(10.0)));
    assert_eq!(notes(&evidence), vec![]);
}

#[test]
fn a_video_one_frame_past_the_slack_is_not_captured() {
    let evidence = movie(Measure::Known(997), Sound::Finished(Some(10.0)));
    assert_eq!(
        refusal(&evidence),
        Some(Refusal::FewerFrames {
            file_frames: 997,
            game_frames: 1000
        })
    );
    assert_eq!(
        refusal(&evidence).map(Refusal::kind),
        Some(RefusalKind::Partial)
    );
}

#[test]
fn a_video_longer_than_the_game_recorded_is_captured_with_a_note() {
    let evidence = movie(Measure::Known(1003), Sound::Finished(Some(10.0)));
    assert_eq!(notes(&evidence), vec![Note::LongerThanGame]);
}

#[test]
fn a_sound_exactly_the_time_slack_short_is_captured() {
    let evidence = movie(Measure::Known(1000), Sound::Finished(Some(9.75)));
    assert!(judge(&evidence).is_captured());
}

#[test]
fn a_sound_past_the_time_slack_is_not_captured() {
    let evidence = movie(Measure::Known(1000), Sound::Finished(Some(9.74)));
    assert_eq!(
        refusal(&evidence),
        Some(Refusal::SoundShort {
            sound_secs: 9.74,
            game_secs: 10.0
        })
    );
}

#[test]
fn sound_is_measured_on_the_video_clock_when_gaps_were_sped_up() {
    // 14 s of demo time with 8 s played at 2x: 10 s of video. No frame
    // count, so the span is what the sound is held to.
    let mut evidence = whole_movie();
    evidence.game = Some(ClipSummary {
        frames: None,
        ..summary(1000, 5.0, 19.0)
    });
    evidence.plan = Some(TakePlan {
        sped_up: vec![SpedUp {
            from_secs: 2.0,
            to_secs: 10.0,
            speed: 2.0,
        }],
        ..plan(14.0)
    });
    assert_eq!(notes(&evidence), vec![]);
}

#[test]
fn no_sound_because_export_was_off_is_captured_with_a_note() {
    let evidence = movie(Measure::Known(1000), Sound::Off);
    assert_eq!(notes(&evidence), vec![Note::NoSound]);
}

#[test]
fn an_unfinished_sound_is_not_captured() {
    let evidence = movie(Measure::Known(1000), Sound::Unfinished);
    assert_eq!(refusal(&evidence), Some(Refusal::SoundUnfinished));
}

#[test]
fn sound_with_no_video_is_a_failed_take() {
    let evidence = movie(Measure::Missing, Sound::Finished(Some(10.0)));
    assert_eq!(refusal(&evidence), Some(Refusal::NoVideo));
    assert_eq!(
        refusal(&evidence).map(Refusal::kind),
        Some(RefusalKind::Failed)
    );
}

#[test]
fn a_take_with_nothing_on_disk_is_missing() {
    let evidence = movie(Measure::Missing, Sound::Off);
    assert_eq!(refusal(&evidence), Some(Refusal::NothingOnDisk));
    assert_eq!(
        refusal(&evidence).map(Refusal::kind),
        Some(RefusalKind::Missing)
    );
}

#[test]
fn an_unread_video_is_not_held_to_the_hooks_frames() {
    let evidence = movie(Measure::Unread, Sound::Finished(Some(10.0)));
    assert!(judge(&evidence).is_captured());
}

#[test]
fn a_clip_the_game_never_started_or_stopped_is_failed_whatever_the_folder_holds() {
    for (marker_left, failure) in [
        ("STOP_RECORD", ClipFailure::NoStart),
        ("START_RECORD", ClipFailure::NoStop),
    ] {
        let mut evidence = whole_movie();
        if let Some(game) = evidence.game.as_mut() {
            game.markers = vec![marker_left.to_string()];
        }
        assert_eq!(refusal(&evidence), Some(Refusal::GameFailed(failure)));
    }
}

#[test]
fn a_clip_with_no_frames_is_failed() {
    let mut evidence = whole_movie();
    evidence.game = Some(summary(0, 5.0, 5.0));
    assert_eq!(
        refusal(&evidence),
        Some(Refusal::GameFailed(ClipFailure::NoFrames))
    );
}

#[test]
fn a_clip_the_game_recorded_shorter_than_planned_stays_captured_with_the_warning() {
    let mut evidence = whole_movie();
    evidence.plan = Some(plan(12.0));
    let verdict = judge(&evidence);
    assert!(verdict.is_captured());
    let short = verdict.plan_short.expect("the warning");
    assert_eq!((short.recorded_secs, short.planned_secs), (10.0, 12.0));
}

#[test]
fn without_the_hooks_summary_a_video_short_of_its_sound_is_not_captured() {
    let mut evidence = movie(Measure::Known(500), Sound::Finished(Some(10.0)));
    evidence.game = None;
    let Some(Refusal::VideoStopsEarly(short)) = refusal(&evidence) else {
        panic!("expected the video to stop early");
    };
    assert_eq!(short.against, MeasuredAgainst::Sound);
}

#[test]
fn without_the_hooks_summary_or_sound_the_video_is_held_to_the_plan() {
    let mut evidence = movie(Measure::Known(500), Sound::Off);
    evidence.game = None;
    let Some(Refusal::VideoStopsEarly(short)) = refusal(&evidence) else {
        panic!("expected the video to stop early");
    };
    assert_eq!(short.against, MeasuredAgainst::Plan);
}

#[test]
fn console_markers_alone_use_the_sound_check() {
    let mut evidence = movie(Measure::Known(960), Sound::Finished(Some(10.0)));
    evidence.game = Some(ClipSummary {
        markers: vec!["START_RECORD".to_string(), "STOP_RECORD".to_string()],
        ..ClipSummary::default()
    });
    // 0.4 s short of its sound is within take_length's slack (a tenth).
    assert!(judge(&evidence).is_captured());
}

#[test]
fn a_take_cut_short_is_never_captured_however_whole_it_looks() {
    for by in [
        CutShortBy::Cancel,
        CutShortBy::GameClosed,
        CutShortBy::DriveGone,
    ] {
        let mut evidence = whole_movie();
        evidence.cut_short = Some(by);
        assert_eq!(refusal(&evidence), Some(Refusal::CutShort(by)));
    }
}

#[test]
fn a_cut_clip_with_nothing_on_disk_is_missing() {
    let mut evidence = movie(Measure::Missing, Sound::Off);
    evidence.cut_short = Some(CutShortBy::Cancel);
    assert_eq!(refusal(&evidence), Some(Refusal::NothingOnDisk));
}

/// Nothing on disk and nothing from the game: no sign the batch got to it.
fn nothing_shows_it_was_reached() -> TakeEvidence {
    TakeEvidence {
        game: None,
        ..movie(Measure::Missing, Sound::Off)
    }
}

#[test]
fn clips_the_batch_never_reached_or_the_game_skipped_say_so() {
    let mut evidence = nothing_shows_it_was_reached();
    evidence.reach = Reach::NotReached;
    assert_eq!(
        refusal(&evidence).map(Refusal::kind),
        Some(RefusalKind::NotReached)
    );
    evidence.reach = Reach::SkippedByGame;
    assert_eq!(
        refusal(&evidence).map(Refusal::kind),
        Some(RefusalKind::Skipped)
    );
}

#[test]
fn a_whole_obs_take_is_captured() {
    assert_eq!(notes(&obs(10.0).0), vec![]);
}

/// An OBS take of a `span_secs` clip (from 5 s on the demo clock), planned
/// as long, with a `video_secs` video.
fn obs_of(span_secs: f64, video_secs: f64) -> TakeEvidence {
    let (mut evidence, _) = obs(video_secs);
    evidence.game = Some(summary(1000, 5.0, 5.0 + span_secs));
    evidence.plan = Some(plan(span_secs));
    evidence
}

#[test]
fn an_obs_take_exactly_the_slack_short_is_captured() {
    // A tenth of the length, and never less than half a second.
    for (span, video) in [(10.0, 9.0), (30.0, 27.0), (3.0, 2.5)] {
        assert_eq!(notes(&obs_of(span, video)), vec![], "{video} s of {span} s");
    }
}

#[test]
fn an_obs_take_past_the_slack_is_not_captured() {
    for (span, video) in [(10.0, 8.99), (30.0, 26.99), (3.0, 2.49)] {
        assert_eq!(
            refusal(&obs_of(span, video)),
            Some(Refusal::ObsVideoShort {
                video_secs: video,
                expected_secs: span
            }),
            "{video} s of {span} s"
        );
    }
    assert_eq!(
        refusal(&obs_of(10.0, 8.99)).map(Refusal::kind),
        Some(RefusalKind::Partial)
    );
}

#[test]
fn an_obs_take_longer_than_the_slack_is_captured_with_a_note() {
    assert_eq!(notes(&obs_of(10.0, 11.0)), vec![]);
    assert_eq!(notes(&obs_of(10.0, 11.01)), vec![Note::LongerThanGame]);
}

#[test]
fn an_obs_take_is_held_to_the_plans_video_seconds_of_the_span() {
    // 14 s of demo time with 8 s played at 2x: 10 s of video, the plan's
    // `video_secs`, which is also where a plan's lead-in comes from (#2357):
    // nothing is added on top of it.
    let sped_up = |video_secs: f64| {
        let mut evidence = obs_of(14.0, video_secs);
        evidence.plan = Some(TakePlan {
            sped_up: vec![SpedUp {
                from_secs: 2.0,
                to_secs: 10.0,
                speed: 2.0,
            }],
            ..plan(14.0)
        });
        evidence
    };
    assert_eq!(notes(&sped_up(10.0)), vec![]);
    assert_eq!(
        refusal(&sped_up(8.99)),
        Some(Refusal::ObsVideoShort {
            video_secs: 8.99,
            expected_secs: 10.0
        })
    );
}

#[test]
fn an_obs_take_with_no_plan_is_held_to_the_span_alone() {
    let mut evidence = obs_of(10.0, 10.0);
    evidence.plan = None;
    assert_eq!(notes(&evidence), vec![]);
    evidence.files = obs_of(10.0, 8.99).files;
    assert_eq!(
        refusal(&evidence),
        Some(Refusal::ObsVideoShort {
            video_secs: 8.99,
            expected_secs: 10.0
        })
    );
}

#[test]
fn an_obs_take_with_no_span_to_measure_by_is_not_judged_on_length() {
    let (mut evidence, _) = obs(3.0);
    evidence.game = Some(ClipSummary {
        start: None,
        stop: None,
        ..summary(1000, 0.0, 0.0)
    });
    assert!(judge(&evidence).is_captured());
}

#[test]
fn obs_takes_started_late_salvaged_unstopped_or_silent_are_not_captured() {
    let cases: [(fn(&mut ObsFiles), Refusal); 4] = [
        (
            |f| f.start = ObsStart::Late { ms: 120 },
            Refusal::ObsStartedLate { ms: 120 },
        ),
        (|f| f.salvaged = true, Refusal::ObsSalvaged),
        (|f| f.stopped = false, Refusal::ObsNotStopped),
        (|f| f.has_audio = false, Refusal::ObsNoAudio),
    ];
    for (change, expected) in cases {
        assert_eq!(refusal(&with_obs(change)), Some(expected));
    }
}

#[test]
fn an_obs_clip_that_never_started_recording_is_missing_even_when_cut_short() {
    let mut evidence = with_obs(|files| files.start = ObsStart::NotRecorded);
    evidence.cut_short = Some(CutShortBy::Cancel);
    assert_eq!(refusal(&evidence), Some(Refusal::ObsNotRecorded));
    assert_eq!(
        refusal(&evidence).map(Refusal::kind),
        Some(RefusalKind::Missing)
    );
}

#[test]
fn an_agr_take_with_frames_and_finished_sound_is_captured() {
    assert_eq!(
        notes(&agr(AgrFile::HasFrames, Sound::Finished(None))),
        vec![]
    );
}

#[test]
fn an_empty_agr_is_a_failed_take() {
    let evidence = agr(AgrFile::HeaderOnly, Sound::Finished(None));
    assert_eq!(refusal(&evidence), Some(Refusal::AgrEmpty));
    assert_eq!(
        refusal(&evidence).map(Refusal::kind),
        Some(RefusalKind::Failed)
    );
}

#[test]
fn an_agr_take_with_nothing_on_disk_is_missing() {
    assert_eq!(
        refusal(&agr(AgrFile::Missing, Sound::Off)),
        Some(Refusal::NothingOnDisk)
    );
}

#[test]
fn an_agr_take_with_unfinished_sound_is_not_captured() {
    assert_eq!(
        refusal(&agr(AgrFile::HasFrames, Sound::Unfinished)),
        Some(Refusal::SoundUnfinished)
    );
}

#[test]
fn an_agr_take_with_no_sound_is_captured_with_a_note() {
    assert_eq!(
        notes(&agr(AgrFile::HasFrames, Sound::Off)),
        vec![Note::NoSound]
    );
}

/// A whole take's summary with its times but no frame count: a hook from
/// before the count, or a `frames=` that didn't parse.
fn without_frames(mut evidence: TakeEvidence) -> TakeEvidence {
    evidence.game = Some(ClipSummary {
        frames: None,
        ..summary(1000, 5.0, 15.0)
    });
    evidence
}

#[test]
fn without_the_hooks_frames_a_video_short_of_its_sound_is_not_captured() {
    let evidence = without_frames(movie(Measure::Known(500), Sound::Finished(Some(10.0))));
    let Some(Refusal::VideoStopsEarly(short)) = refusal(&evidence) else {
        panic!("expected the video to stop early");
    };
    assert_eq!(short.against, MeasuredAgainst::Sound);
}

#[test]
fn without_the_hooks_frames_or_sound_the_video_is_held_to_the_plan() {
    let evidence = without_frames(movie(Measure::Known(500), Sound::Off));
    let Some(Refusal::VideoStopsEarly(short)) = refusal(&evidence) else {
        panic!("expected the video to stop early");
    };
    assert_eq!(short.against, MeasuredAgainst::Plan);
}

#[test]
fn a_skipped_demos_clip_cut_short_keeps_its_partial_take() {
    let mut evidence = whole_movie();
    evidence.reach = Reach::SkippedByGame;
    evidence.cut_short = Some(CutShortBy::Stopped);
    assert_eq!(
        refusal(&evidence),
        Some(Refusal::CutShort(CutShortBy::Stopped))
    );
}

#[test]
fn a_clip_marked_not_reached_with_a_take_on_disk_is_judged_on_it() {
    let mut evidence = whole_movie();
    evidence.reach = Reach::NotReached;
    assert_eq!(notes(&evidence), vec![]);
    evidence.files = movie(Measure::Known(997), Sound::Finished(Some(10.0))).files;
    assert_eq!(
        refusal(&evidence),
        Some(Refusal::FewerFrames {
            file_frames: 997,
            game_frames: 1000
        })
    );
}

#[test]
fn an_obs_clip_that_never_started_recording_is_missing_even_when_marked_not_reached() {
    let mut evidence = with_obs(|files| {
        files.start = ObsStart::NotRecorded;
        files.video = Measure::Missing;
    });
    evidence.game = None;
    evidence.reach = Reach::NotReached;
    assert_eq!(refusal(&evidence), Some(Refusal::ObsNotRecorded));
}

#[test]
fn an_obs_take_that_started_late_then_was_cut_short_reads_late() {
    let mut evidence = with_obs(|files| files.start = ObsStart::Late { ms: 300 });
    evidence.cut_short = Some(CutShortBy::Cancel);
    assert_eq!(
        refusal(&evidence),
        Some(Refusal::ObsStartedLate { ms: 300 })
    );
}

#[test]
fn a_salvaged_obs_take_the_game_never_stopped_reads_salvaged() {
    let mut evidence = with_obs(|files| files.salvaged = true);
    if let Some(game) = evidence.game.as_mut() {
        game.markers = vec!["START_RECORD".to_string()];
    }
    assert_eq!(refusal(&evidence), Some(Refusal::ObsSalvaged));
    assert_eq!(
        refusal(&evidence).map(Refusal::kind),
        Some(RefusalKind::Partial)
    );
}

#[test]
fn a_salvaged_obs_take_cut_short_reads_cut_short() {
    let mut evidence = with_obs(|files| files.salvaged = true);
    evidence.cut_short = Some(CutShortBy::Cancel);
    assert_eq!(
        refusal(&evidence),
        Some(Refusal::CutShort(CutShortBy::Cancel))
    );
}

fn refusal_with(evidence: &TakeEvidence, choices: Choices) -> Option<Refusal> {
    match judge_with(evidence, &choices).outcome {
        Outcome::NotCaptured(refusal) => Some(refusal),
        Outcome::Captured(_) => None,
    }
}

#[test]
fn judge_uses_the_owners_picks() {
    let mut shorter = whole_movie();
    shorter.plan = Some(plan(12.0));
    for evidence in [
        whole_movie(),
        shorter,
        movie(Measure::Known(1000), Sound::Off),
        movie(Measure::Known(1003), Sound::Finished(Some(10.0))),
    ] {
        assert_eq!(judge(&evidence), judge_with(&evidence, &CHOICES));
    }
}

#[test]
fn refusing_a_take_shorter_than_planned_refuses_it_as_partial() {
    let mut evidence = whole_movie();
    evidence.plan = Some(plan(12.0));
    let choices = Choices {
        plan_short: Pick::NotCaptured,
        ..CHOICES
    };
    let Some(Refusal::ShorterThanPlanned(short)) = refusal_with(&evidence, choices) else {
        panic!("expected the plan-short refusal");
    };
    assert_eq!((short.recorded_secs, short.planned_secs), (10.0, 12.0));
    assert_eq!(
        Refusal::ShorterThanPlanned(short).kind(),
        RefusalKind::Partial
    );
    assert_eq!(judge_with(&evidence, &choices).plan_short, None);
}

#[test]
fn refusing_a_take_with_no_sound_refuses_it_as_partial() {
    let choices = Choices {
        no_sound: Pick::NotCaptured,
        ..CHOICES
    };
    for evidence in [
        movie(Measure::Known(1000), Sound::Off),
        agr(AgrFile::HasFrames, Sound::Off),
    ] {
        assert_eq!(refusal_with(&evidence, choices), Some(Refusal::NoSound));
    }
    assert_eq!(Refusal::NoSound.kind(), RefusalKind::Partial);
}

#[test]
fn refusing_a_longer_file_refuses_it_as_partial() {
    let choices = Choices {
        longer_file: Pick::NotCaptured,
        ..CHOICES
    };
    for evidence in [
        movie(Measure::Known(1003), Sound::Finished(Some(10.0))),
        movie(Measure::Known(1000), Sound::Finished(Some(10.26))),
        obs_of(10.0, 11.01),
    ] {
        assert_eq!(
            refusal_with(&evidence, choices),
            Some(Refusal::LongerThanGame)
        );
    }
    assert_eq!(Refusal::LongerThanGame.kind(), RefusalKind::Partial);
}
