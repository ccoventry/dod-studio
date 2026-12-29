//! A demo's first clip, wherever its kill is: it records whole on both
//! routes, with one clip in the demo or two, in every capture mode, in the
//! batch's first demo and in a later one.
//!
//! The opening fast-forward is timed by the Initial Delay, clip 1 by its own
//! kill, so a kill in a recording's first seconds puts clip 1's lines ahead
//! of it. The checks here play the schedule as the game would, rather than
//! compare its lines.

use super::golden_tests::{FPS, FRAMES};
use super::tests::{mock_config, streak_with_kills};
use super::*;
use crate::patch::types::CaptureMode;

/// Where the fixture demos start on the server's clock: at the map's start,
/// and well into the map.
const SERVER_CLOCK_STARTS: [f32; 2] = [0.0, 300.0];

/// A batch of two demos alike: the first kill, and the seconds to a second
/// clip's.
#[derive(Debug, Clone, Copy)]
struct Case {
    mode: CaptureMode,
    initial_delay: f32,
    pre_roll: f32,
    first_kill: f32,
    to_second_kill: Option<f32>,
    server_clock_start: f32,
}

fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for mode in [
        CaptureMode::FrameSequence,
        CaptureMode::Obs,
        CaptureMode::Agr,
    ] {
        for initial_delay in [0.0, 3.0] {
            for pre_roll in [0.0, 5.0] {
                // Clamped to the first frame, inside the Initial Delay, just
                // inside and just past its reach, and past the settle.
                for first_kill in [2.0, 6.0, 9.0, 12.9, 13.1, 30.0, 60.0] {
                    // Chained to clip 1, a short gap, and a gap that seeks.
                    for to_second_kill in [None, Some(12.5), Some(20.0), Some(190.0)] {
                        for server_clock_start in SERVER_CLOCK_STARTS {
                            cases.push(Case {
                                mode,
                                initial_delay,
                                pre_roll,
                                first_kill,
                                to_second_kill,
                                server_clock_start,
                            });
                        }
                    }
                }
            }
        }
    }
    cases
}

fn highlight_at(case: Case, demo: &str, kill: f32) -> CaptureStreak {
    let tick = (kill * FPS) as i32;
    let mut streak = streak_with_kills(tick, tick, &[tick]);
    streak.source_demo = demo.to_string();
    // As a scan leaves them: they stop where the demo's loading does.
    streak.frame_times = Arc::new((0..40).map(|i| i as f32 / FPS).collect());
    streak.total_demo_frames = FRAMES;
    streak.viewdemo_times = vec![case.server_clock_start + kill];
    streak
}

/// `case`'s highlights and its demos' jobs, in `game`'s folder (one a test:
/// each batch clears the one before it).
fn build(game: &PatcherConfig, case: Case) -> (Vec<CaptureStreak>, Vec<PatchJob>) {
    let mut config = game.clone();
    config.capture_mode = case.mode;
    config.initial_delay = case.initial_delay;
    config.pre_roll_seconds = case.pre_roll;
    config.post_roll_seconds = 1.0;
    config.record_start_lead = 5.0;
    config.record_stop_trail = 5.0;
    config.custom_commands = [
        ("echo early", 6.0, CommandRelation::Before),
        ("echo late", 2.0, CommandRelation::After),
    ]
    .map(|(command, offset, relation)| crate::patch::CustomCommand {
        command: command.to_string(),
        offset,
        relation,
    })
    .to_vec();
    let kills = [
        Some(case.first_kill),
        case.to_second_kill.map(|gap| case.first_kill + gap),
    ];
    let streaks: Vec<CaptureStreak> = ["demo1.dem", "demo2.dem"]
        .into_iter()
        .flat_map(|demo| {
            let kills = kills.into_iter().flatten();
            kills.map(move |kill| highlight_at(case, demo, kill))
        })
        .collect();
    let (mut jobs, _) =
        build_batch_queue(streaks.clone(), &config, &std::collections::HashMap::new()).unwrap();
    jobs.retain(|job| !job.blocks.is_empty());
    assert_eq!(jobs.len(), 2, "a job a demo: {case:?}");
    for job in &jobs {
        assert_eq!(job.blocks.len() * 2, streaks.len(), "a take each: {case:?}");
    }
    (streaks, jobs)
}

/// What the game did with one clip.
#[derive(Debug, Default)]
struct Played {
    started_at: f64,
    stopped_at: f64,
}

/// Follows one demo's `commands`, each with the time the game runs it, and
/// returns the clips recorded. `fast` is whether the demo before left playback
/// in fast-forward, and then whether this one does. Fails on one that records while playback fast-forwards
/// (undrawn), or before the demo announced itself: the hook closes the clip
/// recording at a `DEMO_START` as one that never stopped (goldsrc-hooks
/// `clip_log.rs`).
fn follow<'a>(
    commands: impl Iterator<Item = (f64, &'a str)>,
    fast: &mut bool,
) -> Result<Vec<Played>, String> {
    let mut clips: Vec<Played> = Vec::new();
    let (mut recording, mut announced) = (false, false);
    for (at, command) in commands {
        match command {
            "sys_fast_forward" if recording => {
                return Err(format!("fast-forwards at {at:.3} while recording"));
            }
            "sys_fast_forward" => *fast = true,
            "sys_normal_speed" => *fast = false,
            "sys_record_start" if *fast => {
                return Err(format!("starts recording at {at:.3} in fast-forward"));
            }
            "sys_record_start" if !announced => {
                return Err(format!("records at {at:.3} before its DEMO_START"));
            }
            "sys_record_start" => {
                recording = true;
                clips.push(Played {
                    started_at: at,
                    stopped_at: f64::NAN,
                });
            }
            "sys_record_stop" => {
                recording = false;
                if let Some(clip) = clips.last_mut() {
                    clip.stopped_at = at;
                }
            }
            c if c.contains("DEMO_START") => announced = true,
            _ => {}
        }
    }
    Ok(clips)
}

/// Plays one demo's part of a batch file as the hook does (goldsrc-hooks `batch.rs`): its
/// lines by time, those at one time in the file's order, each at the clock
/// it comes due, a seek once the lines due with it have run. Fails on a time
/// the hook refuses the whole file for.
fn play_demo(part: &str, demo_starts: f64) -> Result<Vec<(f64, String)>, String> {
    let mut lines: Vec<(f64, &str, &str)> = Vec::new();
    for line in part.lines() {
        let fields: Vec<&str> = line.splitn(3, '\t').collect();
        if !matches!(fields[0], "at" | "seek" | "next") {
            continue;
        }
        let what = fields.get(2).copied().unwrap_or("");
        let at: f64 = fields[1].parse().unwrap();
        let to: f64 = match fields[0] {
            "seek" => what.parse().unwrap(),
            _ => 0.0,
        };
        if at < 0.0 || to < 0.0 {
            return Err(format!("the hook refuses `{line}`: a time below 0"));
        }
        lines.push((at, fields[0], what));
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut ran = Vec::new();
    let mut now = demo_starts;
    let mut lines = lines.into_iter().peekable();
    while let Some(&(due, _, _)) = lines.peek() {
        now = now.max(due);
        let mut lands = now;
        while let Some((_, kind, what)) = lines.next_if(|&(at, _, _)| at <= now) {
            match kind {
                "seek" => lands = lands.max(what.parse().unwrap()),
                "next" => return Ok(ran),
                _ => ran.push((now, what.to_string())),
            }
        }
        now = lands;
    }
    Ok(ran)
}

/// Every case whose clips `play` finds a fault with.
fn faults(play: impl Fn(Case) -> Result<(), String>) -> Vec<String> {
    cases()
        .into_iter()
        .filter_map(|case| play(case).err().map(|why| format!("{case:?}: {why}")))
        .collect()
}

fn assert_none(faults: &[String]) {
    assert!(
        faults.is_empty(),
        "{} of {} cases, the first: {}",
        faults.len(),
        cases().len(),
        faults[0]
    );
}

/// Whether `clips` are `job`'s, each over its planned window to within
/// `tolerance`; `at` gives a tick's time on the clock they were played on.
fn check_windows(
    clips: &[Played],
    job: &PatchJob,
    at: impl Fn(i32) -> f64,
    tolerance: f64,
) -> Result<(), String> {
    if clips.len() != job.blocks.len() {
        return Err(format!("{} clips started", clips.len()));
    }
    for (clip, block) in clips.iter().zip(&job.blocks) {
        let planned = (at(block.record_start_tick), at(block.record_stop_tick));
        let whole = (clip.started_at - planned.0).abs() <= tolerance
            && (clip.stopped_at - planned.1).abs() <= tolerance;
        if !whole {
            return Err(format!("recorded {clip:?}, planned {planned:?}"));
        }
    }
    Ok(())
}

#[test]
fn every_clip_records_its_own_window_when_the_batch_seeks() {
    let game = mock_config();
    assert_none(&faults(|case| {
        let (streaks, jobs) = build(&game, case);
        let starts = f64::from(case.server_clock_start);
        for clear_decals in [false, true] {
            let file = crate::patch::runtime_batch::batch_file(&jobs, &streaks, clear_decals)?;
            let demos: Vec<&str> = file.split("\ndemo\t").skip(1).collect();
            assert_eq!(demos.len(), jobs.len());
            let mut fast = false;
            for (part, job) in demos.into_iter().zip(&jobs) {
                let ran = play_demo(part, starts)?;
                let clips = follow(ran.iter().map(|(at, c)| (*at, c.as_str())), &mut fast)?;
                let at = |tick: i32| starts + f64::from(tick) / f64::from(FPS);
                check_windows(&clips, job, at, 0.02)?;
            }
        }
        Ok(())
    }));
}

#[test]
fn no_clip_records_in_fast_forward_when_the_demo_is_patched() {
    let mut game = mock_config();
    game.hook_runs_batch = false;
    assert_none(&faults(|case| {
        // A patched demo runs by its frames, whatever the server's clock says.
        if case.server_clock_start != SERVER_CLOCK_STARTS[0] {
            return Ok(());
        }
        let (_, jobs) = build(&game, case);
        let mut fast = false;
        for job in &jobs {
            let commands = job.scheduled_commands.iter();
            let clips = follow(
                commands.map(|(tick, c)| (f64::from(*tick), c.as_str())),
                &mut fast,
            )?;
            check_windows(&clips, job, f64::from, 0.0)?;
        }
        Ok(())
    }));
}

/// The opening keeps its fast-forward whenever clip 1 leaves room for one.
#[test]
fn a_first_clip_past_the_initial_delay_is_still_fast_forwarded_to() {
    let mut game = mock_config();
    game.hook_runs_batch = false;
    let case = Case {
        mode: CaptureMode::FrameSequence,
        initial_delay: 3.0,
        pre_roll: 5.0,
        first_kill: 13.1,
        to_second_kill: None,
        server_clock_start: 300.0,
    };
    let opening = |job: &PatchJob| {
        job.scheduled_commands
            .iter()
            .find(|(_, c)| c == "sys_fast_forward" || c == "sys_normal_speed")
            .cloned()
    };
    let (_, jobs) = build(&game, case);
    assert_eq!(
        opening(&jobs[0]),
        Some((300, "sys_fast_forward".to_string()))
    );
    let (_, near) = build(
        &game,
        Case {
            first_kill: 13.0,
            ..case
        },
    );
    assert_eq!(
        opening(&near[0]),
        Some((300, "sys_normal_speed".to_string()))
    );
}

/// With the decal flush on, a first clip too near the start to be seeked to
/// starts with clean walls like every other.
#[test]
fn a_first_clip_nothing_seeks_to_still_gets_its_decal_clear() {
    use crate::patch::runtime_batch::{CLEAR_DECALS, batch_file};
    let game = mock_config();
    let case = Case {
        mode: CaptureMode::FrameSequence,
        initial_delay: 3.0,
        pre_roll: 5.0,
        first_kill: 9.0,
        to_second_kill: Some(190.0),
        server_clock_start: 300.0,
    };
    let (streaks, jobs) = build(&game, case);
    let file = batch_file(&jobs[..1], &streaks, true).unwrap();
    for pre_roll_start in ["300.000", "489.000"] {
        assert!(
            file.contains(&format!("at\t{pre_roll_start}\t{CLEAR_DECALS}\n")),
            "no clear at {pre_roll_start}: {file}"
        );
    }
    assert_eq!(file.matches(CLEAR_DECALS).count(), 2, "{file}");
}

/// The Initial Delay is hidden with Seek Between Clips on, so one set for
/// patched batches never leaves the hook playing up to clip 1 in real time.
#[test]
fn a_long_initial_delay_does_not_stop_the_hook_seeking_to_clip_1() {
    let game = mock_config();
    let case = Case {
        mode: CaptureMode::FrameSequence,
        initial_delay: 30.0,
        pre_roll: 5.0,
        first_kill: 28.0,
        to_second_kill: None,
        server_clock_start: 300.0,
    };
    let (streaks, jobs) = build(&game, case);
    let file = crate::patch::runtime_batch::batch_file(&jobs[..1], &streaks, false).unwrap();
    // The pre-roll starts at 318 s.
    assert!(file.contains("\nseek\t0.000\t288.000\n"), "{file}");
    assert!(file.contains("\nat\t318.000\tsys_normal_speed\n"), "{file}");
}

/// When a patched HLTV demo's schedule puts the camera on the player, for a
/// first and only kill `first_kill` seconds in.
fn camera_ticks(game: &PatcherConfig, first_kill: f32, initial_delay: f32) -> Vec<i32> {
    let mut config = game.clone();
    config.initial_delay = initial_delay;
    config.pre_roll_seconds = 5.0;
    config.record_start_lead = 5.0;
    config.record_stop_trail = 5.0;
    let tick = (first_kill * FPS) as i32;
    let mut streak = streak_with_kills(tick, tick, &[tick]);
    streak.spectated = true;
    streak.player_index = 3;
    let (jobs, _) =
        build_batch_queue(vec![streak], &config, &std::collections::HashMap::new()).unwrap();
    let job = jobs.iter().find(|j| !j.blocks.is_empty()).unwrap();
    let mut ticks: Vec<i32> = job
        .scheduled_commands
        .iter()
        .filter(|(_, c)| c == "ds_spec_target 4")
        .map(|(tick, _)| *tick)
        .collect();
    ticks.dedup();
    ticks
}

/// A demo's first frame can be too early for the camera to take a player, and
/// a patched demo has no load to wait for.
#[test]
fn a_patched_hltv_demos_near_first_clip_gets_its_camera_again_past_the_first_frame() {
    let mut game = mock_config();
    game.hook_runs_batch = false;
    // Recording from the first frame, with the kill ahead of the Initial
    // Delay: halfway to the kill.
    assert_eq!(camera_ticks(&game, 2.0, 3.0), [0, 100, 300]);
    assert_eq!(camera_ticks(&game, 2.0, 0.0), [0, 100]);
    assert_eq!(camera_ticks(&game, 2.0, 20.0), [0, 100]);
    // With the Initial Delay before the kill, that is soon enough.
    assert_eq!(camera_ticks(&game, 4.0, 3.0), [0, 300]);
    // From 1 s in, ahead of the Initial Delay.
    assert_eq!(camera_ticks(&game, 6.0, 3.0), [0, 100, 300]);
    // From 4 s in: the Initial Delay is soon enough.
    assert_eq!(camera_ticks(&game, 9.0, 3.0), [0, 300]);
    // With no Initial Delay, as the recording starts.
    assert_eq!(camera_ticks(&game, 9.0, 0.0), [0, 400]);
    // A clip with a run-up has its opening and its speed drop.
    assert_eq!(camera_ticks(&game, 30.0, 3.0), [300, 2000]);
    // A batch planned for the hook falls back to patching without a new plan,
    // so it has them too, but for the Initial Delay's, a setting hidden there.
    game.hook_runs_batch = true;
    assert_eq!(camera_ticks(&game, 9.0, 3.0), [0, 400]);
    assert_eq!(camera_ticks(&game, 2.0, 3.0), [0, 100]);
}
