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
        lead_ms: None,
        lead_prompt: false,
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

/// With or without anything to hold it to.
#[test]
fn a_video_with_no_frames_is_never_captured() {
    for sound in [
        Sound::Finished(Some(10.0)),
        Sound::Off,
        Sound::Finished(None),
    ] {
        let mut evidence = movie(Measure::Known(0), sound);
        assert_eq!(refusal(&evidence), Some(Refusal::EmptyVideo));
        evidence.game = None;
        evidence.plan = None;
        assert_eq!(refusal(&evidence), Some(Refusal::EmptyVideo));
    }
    assert_eq!(Refusal::EmptyVideo.kind(), RefusalKind::Failed);
    assert_eq!(Refusal::EmptyVideo.reason(), "The video holds no frames");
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

/// A 60 fps direct-to-video take of a 60 s clip with six 4 s gaps at 4x, and
/// no frame count from the hook, so its sound is held to the span. Returned
/// with the length HLAE records it at, 0.34 s under the plan's 42 s.
fn six_gaps_at_60_fps(sound_under_secs: f64) -> (TakeEvidence, f64) {
    let gapped = TakePlan {
        sped_up: (0..6u8)
            .map(|gap| f64::from(gap) * 10.0 + 4.0)
            .map(|from_secs| SpedUp {
                from_secs,
                to_secs: from_secs + 4.0,
                speed: 4.0,
            })
            .collect(),
        ..plan(60.0)
    };
    let recorded_secs = gapped.as_recorded_at(60.0).video_length_secs();
    let sound_secs = recorded_secs - sound_under_secs;
    let evidence = TakeEvidence {
        game: Some(ClipSummary {
            frames: None,
            ..summary(0, 5.0, 65.0)
        }),
        plan: Some(gapped),
        files: TakeFiles::DirectToVideo(MovieFiles {
            video: Measure::Known((sound_secs * 60.0).round() as u64),
            sound: Sound::Finished(Some(sound_secs)),
            capture_fps: 60,
        }),
        ..whole_movie()
    };
    (evidence, recorded_secs)
}

#[test]
fn a_whole_take_with_many_sped_up_gaps_is_held_to_the_length_hlae_records() {
    let (evidence, recorded_secs) = six_gaps_at_60_fps(0.0);
    assert!(42.0 - recorded_secs > TIME_SLACK_SECS, "{recorded_secs}");
    assert_eq!(notes(&evidence), vec![]);
}

#[test]
fn a_sound_past_the_slack_of_the_length_hlae_records_is_not_captured() {
    let (evidence, recorded_secs) = six_gaps_at_60_fps(TIME_SLACK_SECS + 0.01);
    let Some(Refusal::SoundShort { game_secs, .. }) = refusal(&evidence) else {
        panic!("not refused for its sound: {:?}", judge(&evidence));
    };
    assert!((game_secs - recorded_secs).abs() < 1e-9);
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
    // A flat half second, whatever the clip's length (the owner, Dec 25).
    for (span, video) in [(10.0, 9.5), (30.0, 29.5), (3.0, 2.5)] {
        assert_eq!(notes(&obs_of(span, video)), vec![], "{video} s of {span} s");
    }
}

#[test]
fn an_obs_take_past_the_slack_is_not_captured() {
    // A long clip gets no more room than a short one: 30 s less 0.51 s was
    // within a tenth of it.
    for (span, video) in [(10.0, 9.49), (30.0, 29.49), (3.0, 2.49)] {
        assert_eq!(
            refusal(&obs_of(span, video)),
            Some(Refusal::ObsVideoShort {
                video_secs: video,
                expected_secs: span,
                lead_secs: 0.0
            }),
            "{video} s of {span} s"
        );
    }
    assert_eq!(
        refusal(&obs_of(10.0, 9.49)).map(Refusal::kind),
        Some(RefusalKind::Partial)
    );
}

#[test]
fn an_obs_take_up_to_two_seconds_longer_is_captured_with_nothing_to_say() {
    // The PC run's longest good take ran 0.977 s over (the owner, Dec 25).
    for (span, video) in [(10.0, 10.977), (10.0, 12.0), (30.0, 32.0)] {
        assert_eq!(notes(&obs_of(span, video)), vec![], "{video} s of {span} s");
    }
}

#[test]
fn an_obs_take_more_than_two_seconds_longer_is_captured_with_a_note() {
    for (span, video) in [(10.0, 12.01), (30.0, 32.01), (3.0, 5.01)] {
        assert_eq!(
            notes(&obs_of(span, video)),
            vec![Note::LongerThanGame],
            "{video} s of {span} s"
        );
    }
}

#[test]
fn an_obs_take_at_a_slack_is_judged_as_at_it_whatever_the_demo_times_subtract_to() {
    // Demo times rarely subtract to the decimal they look like: 116.46 less
    // 105.43 is 11.029999.. and 6.03 less 5.0 is 1.0300..02. To the
    // millisecond, each of these is exactly at its slack.
    let (mut evidence, _) = obs(10.53);
    evidence.game = Some(summary(1000, 105.43, 116.46));
    evidence.plan = Some(plan(11.03));
    assert_eq!(notes(&evidence), vec![], "0.5 s short of 105.43..116.46");
    assert_eq!(notes(&obs_of(1.03, 0.53)), vec![], "0.5 s short of 1.03 s");
    assert_eq!(notes(&obs_of(1.02, 3.02)), vec![], "2 s over 1.02 s");
    assert!(
        matches!(
            refusal(&obs_of(1.03, 0.529)),
            Some(Refusal::ObsVideoShort {
                video_secs,
                ..
            }) if video_secs == 0.529
        ),
        "0.501 s short of 1.03 s"
    );
}

#[test]
fn a_sound_at_the_time_slack_is_judged_as_at_it_whatever_the_frames_divide_to() {
    // 107 frames at 100 fps less 0.82 s is 0.2500..01: exactly the slack.
    let mut evidence = movie(Measure::Known(107), Sound::Finished(Some(0.82)));
    evidence.game = Some(summary(107, 5.0, 6.07));
    evidence.plan = Some(plan(1.07));
    assert_eq!(notes(&evidence), vec![]);
    evidence.files = movie(Measure::Known(107), Sound::Finished(Some(0.819))).files;
    assert_eq!(
        refusal(&evidence),
        Some(Refusal::SoundShort {
            sound_secs: 0.819,
            game_secs: 1.07
        })
    );
}

/// An OBS take of a 10 s span whose plan holds `lead_secs` of OBS's
/// lead-in (#2357), read from JSON as the plan file holds it.
fn obs_led_in(lead_secs: Option<f64>, video_secs: f64) -> TakeEvidence {
    let mut evidence = obs_of(10.0, video_secs);
    evidence.plan = Some(
        serde_json::from_value(serde_json::json!({
            "length_secs": 10.0,
            "kill_offsets_secs": [],
            "lead_secs": lead_secs,
        }))
        .expect("a plan"),
    );
    evidence
}

#[test]
fn an_obs_take_is_held_to_the_clip_and_its_lead_in() {
    // A 1 s lead on a 10 s span: the file should run 11 s, the lead counted
    // once, from the plan.
    assert_eq!(notes(&obs_led_in(Some(1.0), 11.0)), vec![]);
    assert_eq!(notes(&obs_led_in(Some(1.0), 10.5)), vec![], "at the slack");
    assert_eq!(
        refusal(&obs_led_in(Some(1.0), 10.49)),
        Some(Refusal::ObsVideoShort {
            video_secs: 10.49,
            expected_secs: 11.0,
            lead_secs: 1.0
        })
    );
    assert_eq!(notes(&obs_led_in(Some(1.0), 13.0)), vec![]);
    assert_eq!(
        notes(&obs_led_in(Some(1.0), 13.01)),
        vec![Note::LongerThanGame]
    );
    assert_eq!(notes(&obs_led_in(Some(0.0), 10.0)), vec![]);
    assert_eq!(notes(&obs_led_in(None, 10.0)), vec![]);
}

/// [`obs_led_in`] with a 1 s lead planned, OBS's start kept as at most
/// `lead_ms` ahead of the clip's first frame.
fn obs_started_inside_lead(lead_ms: Option<u64>, video_secs: f64) -> TakeEvidence {
    let mut evidence = obs_led_in(Some(1.0), video_secs);
    if let TakeFiles::Obs(files) = &mut evidence.files {
        files.lead_ms = lead_ms;
    }
    evidence
}

/// [`obs_started_inside_lead`] with OBS's word that it records prompt or
/// not ([`ObsFiles::lead_prompt`]).
fn obs_led_by_record(lead_ms: u64, prompt: bool, video_secs: f64) -> TakeEvidence {
    let mut evidence = obs_started_inside_lead(Some(lead_ms), video_secs);
    if let TakeFiles::Obs(files) = &mut evidence.files {
        files.lead_prompt = prompt;
    }
    evidence
}

/// The lead an OBS file is held to with `lead_ms` kept: that and the ms it
/// is truncated by, plus the most OBS's word that it records can trail its
/// start.
fn lead_allowed(lead_ms: u64) -> f64 {
    (lead_ms + 1) as f64 / 1000.0 + crate::obs::client::RECORD_START_PROMPT.as_secs_f64()
}

#[test]
fn an_obs_take_that_lost_part_of_its_lead_in_at_the_start_is_captured() {
    // OBS started late, inside the 1 s lead-in, and the file ran 0.522 s
    // short of the clip and its lead. Its record says OBS can have been at
    // most 478 ms ahead of the clip's first frame, so the clip is whole
    // (the owner, Dec 26).
    assert_eq!(
        notes(&obs_started_inside_lead(Some(478), 10.478)),
        vec![Note::ShortLeadIn { lead_ms: 478 }]
    );
}

#[test]
fn the_same_shortfall_with_an_ordinary_start_is_at_the_end_and_refused() {
    // Nothing shows OBS started inside the lead-in: the 0.522 s may be the
    // clip's end, so the file is held to the plan's lead, as before.
    assert_eq!(
        refusal(&obs_started_inside_lead(None, 10.478)),
        Some(Refusal::ObsVideoShort {
            video_secs: 10.478,
            expected_secs: 11.0,
            lead_secs: 1.0
        })
    );
}

#[test]
fn a_take_that_lost_part_of_its_lead_in_is_held_to_the_clip_to_the_slack() {
    // At most 478 ms ahead: the file must run the clip's 10 s and that lead
    // (and the 150 ms OBS's word can trail its start), less the 0.5 s slack.
    let lead = lead_allowed(478);
    let at_slack = ((10.0 + lead - 0.5) * 1000.0).round() / 1000.0;
    assert_eq!(
        notes(&obs_started_inside_lead(Some(478), at_slack)),
        vec![Note::ShortLeadIn { lead_ms: 478 }],
        "{at_slack} s"
    );
    let past_it = at_slack - 0.001;
    match refusal(&obs_started_inside_lead(Some(478), past_it)) {
        Some(Refusal::ObsVideoShort {
            video_secs,
            expected_secs,
            lead_secs,
        }) => {
            assert_eq!(video_secs, past_it);
            assert!(
                (expected_secs - (10.0 + lead)).abs() < 1e-9,
                "{expected_secs}"
            );
            assert!((lead_secs - lead).abs() < 1e-9, "{lead_secs}");
        }
        other => panic!("{past_it} s: {other:?}"),
    }
}

#[test]
fn a_shortfall_past_the_lead_in_and_the_slack_is_refused_whatever_the_start() {
    // 1.501 s short of 11 s: past the whole lead-in and the slack, so part
    // of the clip itself is gone however OBS started.
    for lead_ms in [None, Some(0), Some(100), Some(478), Some(749), Some(1600)] {
        assert!(
            matches!(
                refusal(&obs_started_inside_lead(lead_ms, 9.499)),
                Some(Refusal::ObsVideoShort { .. })
            ),
            "{lead_ms:?}"
        );
    }
}

#[test]
fn a_shortened_lead_never_holds_the_file_to_less_than_the_clip() {
    // The 0.5 s slack is for the lead-in's spread, which a measured lead
    // takes away: with any record of a short lead, the file must hold the
    // clip's whole 10 s span.
    for lead_ms in [0, 100, 349] {
        assert!(
            matches!(
                refusal(&obs_started_inside_lead(Some(lead_ms), 9.999)),
                Some(Refusal::ObsVideoShort { .. })
            ),
            "{lead_ms} ms"
        );
    }
    assert!(matches!(
        refusal(&obs_started_inside_lead(Some(100), 9.75)),
        Some(Refusal::ObsVideoShort {
            expected_secs: 10.5,
            lead_secs: 0.5,
            ..
        })
    ));
    assert_eq!(
        notes(&obs_started_inside_lead(Some(0), 10.0)),
        vec![Note::ShortLeadIn { lead_ms: 0 }]
    );
    assert_eq!(
        notes(&obs_started_inside_lead(Some(349), 10.0)),
        vec![Note::ShortLeadIn { lead_ms: 349 }]
    );
    // From 350 ms the lead it can have held is past the slack: the file is
    // held to the clip and that lead, less the slack (the truncated ms is
    // counted, so 10.001 s).
    assert!(refusal(&obs_started_inside_lead(Some(350), 10.0)).is_some());
    assert_eq!(
        notes(&obs_started_inside_lead(Some(350), 10.001)),
        vec![Note::ShortLeadIn { lead_ms: 350 }]
    );
}

#[test]
fn a_plan_lead_under_the_slack_with_a_record_still_holds_the_whole_clip() {
    // A clip near its demo's start, planned with a lead under the 0.5 s
    // slack: with a record of the start, the file must still hold the clip's
    // whole 10 s span, whatever the record says.
    let led = |plan_lead, lead_ms, prompt, video_secs| {
        let mut evidence = obs_led_in(Some(plan_lead), video_secs);
        if let TakeFiles::Obs(files) = &mut evidence.files {
            files.lead_ms = Some(lead_ms);
            files.lead_prompt = prompt;
        }
        evidence
    };
    let short =
        |evidence: &TakeEvidence| matches!(refusal(evidence), Some(Refusal::ObsVideoShort { .. }));
    // A record of none on a 0.3 s plan: not 9.8 s, the plan less the slack.
    assert!(short(&led(0.3, 0, false, 9.999)));
    assert_eq!(notes(&led(0.3, 0, false, 10.0)), vec![]);
    // A 0.1 s plan with a prompt record of none: no less than the span.
    assert!(short(&led(0.1, 0, true, 9.999)));
    // A longer record that wasn't prompt keeps the plan's lead, lifted to the
    // slack.
    assert!(short(&led(0.3, 1600, false, 9.999)));
    assert_eq!(notes(&led(0.3, 1600, false, 10.0)), vec![]);
    // That plan's ordinary take: a prompt record about its own lead.
    assert_eq!(notes(&led(0.3, 300, true, 10.3)), vec![]);
}

#[test]
fn a_prompt_record_of_a_longer_lead_in_holds_the_file_to_it() {
    // The game waited on a late go-ahead while OBS recorded, and OBS's word
    // came promptly: the file holds about 1.6 s ahead of the clip, so one
    // that runs only the plan's 11 s less the slack has lost the clip's end.
    let lead = lead_allowed(1600);
    match refusal(&obs_led_by_record(1600, true, 10.5)) {
        Some(Refusal::ObsVideoShort {
            expected_secs,
            lead_secs,
            ..
        }) => {
            assert!((lead_secs - lead).abs() < 1e-9, "{lead_secs}");
            assert!(
                (expected_secs - (10.0 + lead)).abs() < 1e-9,
                "{expected_secs}"
            );
        }
        other => panic!("{other:?}"),
    }
    // Held to the clip, that lead and the ms it is truncated by, less the
    // slack: 11.251 s.
    assert!(refusal(&obs_led_by_record(1600, true, 11.25)).is_some());
    assert_eq!(notes(&obs_led_by_record(1600, true, 11.251)), vec![]);
    // A longer lead is no short lead-in.
    assert_eq!(notes(&obs_led_by_record(1600, true, 11.75)), vec![]);
}

#[test]
fn a_record_of_a_longer_lead_in_that_was_not_prompt_keeps_the_plans_lead() {
    // OBS's word came late (a retried start), or the record is from before
    // that was kept: `lead_ms` counts from the ask and can overstate the
    // lead, so the plan's lead stands, as before.
    assert_eq!(notes(&obs_led_by_record(1600, false, 10.5)), vec![]);
    assert_eq!(notes(&obs_started_inside_lead(Some(1600), 10.5)), vec![]);
    assert!(matches!(
        refusal(&obs_started_inside_lead(Some(1600), 10.49)),
        Some(Refusal::ObsVideoShort {
            expected_secs: 11.0,
            lead_secs: 1.0,
            ..
        })
    ));
}

#[test]
fn a_record_seconds_over_the_lead_in_neither_forgives_nor_asks_for_more() {
    // A take of 2026-12-25: 10,985 ms kept, not known to be prompt, in a file
    // 0.522 s short of the clip and its 1 s lead. The file can't hold 11 s
    // of lead, so the record most likely counts from the ask, ten seconds
    // before OBS recorded. It can't show that what is missing was at the
    // start, and no 11 s of lead is asked for either.
    assert_eq!(
        refusal(&obs_started_inside_lead(Some(10_985), 10.478)),
        Some(Refusal::ObsVideoShort {
            video_secs: 10.478,
            expected_secs: 11.0,
            lead_secs: 1.0
        })
    );
    assert_eq!(notes(&obs_started_inside_lead(Some(10_985), 10.5)), vec![]);
}

#[test]
fn a_record_of_the_start_means_nothing_without_a_planned_lead_in() {
    let mut evidence = obs_led_in(Some(0.0), 9.49);
    if let TakeFiles::Obs(files) = &mut evidence.files {
        files.lead_ms = Some(300);
    }
    assert!(matches!(
        refusal(&evidence),
        Some(Refusal::ObsVideoShort {
            expected_secs: 10.0,
            lead_secs: 0.0,
            ..
        })
    ));
    // Nor a prompt one: with no lead planned, none is asked for.
    if let TakeFiles::Obs(files) = &mut evidence.files {
        files.lead_prompt = true;
    }
    assert!(matches!(
        refusal(&evidence),
        Some(Refusal::ObsVideoShort {
            expected_secs: 10.0,
            lead_secs: 0.0,
            ..
        })
    ));
}

#[test]
fn a_start_after_the_clips_first_frame_is_refused_whatever_the_lead_record() {
    let mut evidence = obs_started_inside_lead(Some(0), 11.0);
    if let TakeFiles::Obs(files) = &mut evidence.files {
        files.start = ObsStart::Late { ms: 120 };
    }
    assert_eq!(
        refusal(&evidence),
        Some(Refusal::ObsStartedLate { ms: 120 })
    );
}

#[test]
fn a_refused_take_that_lost_part_of_its_lead_in_says_what_it_should_run() {
    // Held to 10.63 s (the clip and the 0.63 s of lead OBS can have
    // recorded), the file is 0.51 s short.
    assert_eq!(
        judge(&obs_started_inside_lead(Some(478), 10.119))
            .not_captured_reason()
            .as_deref(),
        Some(
            "The OBS file is 0.51 s shorter than it should be: 10.12 s of 10.63 s \
             (the clip and OBS's lead-in)"
        )
    );
}

#[test]
fn a_refused_obs_take_with_a_lead_in_says_what_it_should_run() {
    assert_eq!(
        judge(&obs_led_in(Some(1.0), 10.49))
            .not_captured_reason()
            .as_deref(),
        Some(
            "The OBS file is 0.51 s shorter than it should be: 10.49 s of 11.00 s \
             (the clip and OBS's lead-in)"
        )
    );
    // No lead-in (none planned, or a lead clamped to 0 at the demo's
    // start, #2357): the line names none.
    assert_eq!(
        judge(&obs_led_in(Some(0.0), 9.49))
            .not_captured_reason()
            .as_deref(),
        Some("The OBS file is 0.51 s shorter than it should be: 9.49 s of 10.00 s")
    );
}

#[test]
fn a_refused_obs_take_says_why_with_both_lengths() {
    let verdict = judge(&obs_of(11.04, 8.56));
    assert_eq!(
        verdict.not_captured_reason().as_deref(),
        Some("The OBS file is 2.48 s shorter than it should be: 8.56 s of 11.04 s")
    );
}

#[test]
fn a_captured_take_has_no_not_captured_reason() {
    assert_eq!(judge(&obs_of(10.0, 9.5)).not_captured_reason(), None);
    assert_eq!(judge(&whole_movie()).not_captured_reason(), None);
}

#[test]
fn every_refusal_the_judge_gives_has_a_reason_line() {
    // One take per refusal `judge` can reach with the owner's picks; each
    // says why in words of its own.
    let mut cut = whole_movie();
    cut.cut_short = Some(CutShortBy::GameClosed);
    let mut failed = whole_movie();
    failed.game = Some(summary(0, 5.0, 5.0));
    let mut not_reached = nothing_shows_it_was_reached();
    not_reached.reach = Reach::NotReached;
    let mut skipped = nothing_shows_it_was_reached();
    skipped.reach = Reach::SkippedByGame;
    let mut stops_early = movie(Measure::Known(500), Sound::Finished(Some(10.0)));
    stops_early.game = None;
    let takes = [
        not_reached,
        skipped,
        movie(Measure::Missing, Sound::Off),
        cut,
        failed,
        movie(Measure::Missing, Sound::Finished(Some(10.0))),
        movie(Measure::Known(997), Sound::Finished(Some(10.0))),
        movie(Measure::Known(1000), Sound::Unfinished),
        movie(Measure::Known(1000), Sound::Finished(Some(9.74))),
        stops_early,
        with_obs(|f| f.start = ObsStart::NotRecorded),
        with_obs(|f| f.start = ObsStart::Late { ms: 120 }),
        with_obs(|f| f.salvaged = true),
        with_obs(|f| f.stopped = false),
        with_obs(|f| f.has_audio = false),
        obs_of(10.0, 9.49),
        agr(AgrFile::HeaderOnly, Sound::Finished(None)),
    ];
    let mut lines = Vec::new();
    for take in &takes {
        let verdict = judge(take);
        let line = verdict
            .not_captured_reason()
            .unwrap_or_else(|| panic!("captured: {take:?}"));
        assert!(!line.is_empty());
        lines.push(line);
    }
    let mut unique = lines.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), lines.len(), "{lines:#?}");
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
    assert_eq!(notes(&sped_up(9.5)), vec![]);
    assert_eq!(
        refusal(&sped_up(9.49)),
        Some(Refusal::ObsVideoShort {
            video_secs: 9.49,
            expected_secs: 10.0,
            lead_secs: 0.0
        })
    );
}

#[test]
fn an_obs_take_with_no_plan_is_held_to_the_span_alone() {
    let mut evidence = obs_of(10.0, 10.0);
    evidence.plan = None;
    assert_eq!(notes(&evidence), vec![]);
    evidence.files = obs_of(10.0, 9.49).files;
    assert_eq!(
        refusal(&evidence),
        Some(Refusal::ObsVideoShort {
            video_secs: 9.49,
            expected_secs: 10.0,
            lead_secs: 0.0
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
    for (evidence, longer) in [
        (
            movie(Measure::Known(1003), Sound::Finished(Some(10.0))),
            Longer::Frames {
                file_frames: 1003,
                game_frames: 1000,
            },
        ),
        (
            movie(Measure::Known(1000), Sound::Finished(Some(10.26))),
            Longer::Sound {
                sound_secs: 10.26,
                game_secs: 10.0,
            },
        ),
        (
            obs_of(10.0, 12.01),
            Longer::ObsVideo {
                video_secs: 12.01,
                expected_secs: 10.0,
                lead_secs: 0.0,
            },
        ),
    ] {
        assert_eq!(
            refusal_with(&evidence, choices),
            Some(Refusal::LongerThanGame(longer))
        );
    }
    assert_eq!(refusal_with(&obs_of(10.0, 12.0), choices), None);
    let longer = Longer::Frames {
        file_frames: 1003,
        game_frames: 1000,
    };
    assert_eq!(Refusal::LongerThanGame(longer).kind(), RefusalKind::Partial);
}
