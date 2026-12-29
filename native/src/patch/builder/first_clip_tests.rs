//! A demo's first clip, wherever its kill is: it records whole on both
//! routes, with one clip in the demo or two, in every capture mode.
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

/// One demo's batch: its first kill, and the seconds to a second clip's.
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

fn highlight_at(case: Case, kill: f32) -> CaptureStreak {
    let tick = (kill * FPS) as i32;
    let mut streak = streak_with_kills(tick, tick, &[tick]);
    streak.total_demo_frames = FRAMES;
    streak.viewdemo_times = vec![case.server_clock_start + kill];
    streak
}

/// `case`'s highlights and its demo's job, in `game`'s folder (one a test:
/// each batch clears the one before it).
fn build(game: &PatcherConfig, case: Case) -> (Vec<CaptureStreak>, PatchJob) {
    let mut config = game.clone();
    config.capture_mode = case.mode;
    config.initial_delay = case.initial_delay;
    config.pre_roll_seconds = case.pre_roll;
    config.post_roll_seconds = 1.0;
    config.record_start_lead = 5.0;
    config.record_stop_trail = 5.0;
    config.custom_commands.clear();
    let mut streaks = vec![highlight_at(case, case.first_kill)];
    if let Some(gap) = case.to_second_kill {
        streaks.push(highlight_at(case, case.first_kill + gap));
    }
    let (jobs, _) =
        build_batch_queue(streaks.clone(), &config, &std::collections::HashMap::new()).unwrap();
    let job = jobs.into_iter().find(|j| !j.blocks.is_empty()).unwrap();
    assert_eq!(job.blocks.len(), streaks.len(), "a take each: {case:?}");
    (streaks, job)
}

/// What the game did with one clip.
#[derive(Debug, Default)]
struct Played {
    started_at: f64,
    stopped_at: f64,
}

/// Follows `commands`, each with the time the game runs it, and returns the
/// clips recorded. Fails on one that records while playback fast-forwards
/// (undrawn), or before the demo announced itself: the hook closes the clip
/// recording at a `DEMO_START` as one that never stopped (goldsrc-hooks
/// `clip_log.rs`).
fn follow<'a>(commands: impl Iterator<Item = (f64, &'a str)>) -> Result<Vec<Played>, String> {
    let mut clips: Vec<Played> = Vec::new();
    let (mut fast, mut recording, mut announced) = (false, false, false);
    for (at, command) in commands {
        match command {
            "sys_fast_forward" if recording => {
                return Err(format!("fast-forwards at {at:.3} while recording"));
            }
            "sys_fast_forward" => fast = true,
            "sys_normal_speed" => fast = false,
            "sys_record_start" if fast => {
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

/// Plays `file`'s one demo as the hook does (goldsrc-hooks `batch.rs`): its
/// lines by time, those at one time in the file's order, each at the clock
/// it comes due, a seek once the lines due with it have run. Fails on a time
/// the hook refuses the whole file for.
fn play_batch_file(file: &str, demo_starts: f64) -> Result<Vec<(f64, String)>, String> {
    let mut lines: Vec<(f64, &str, &str)> = Vec::new();
    for line in file.lines() {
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

#[test]
fn every_clip_records_its_own_window_when_the_batch_seeks() {
    let game = mock_config();
    assert_none(&faults(|case| {
        let (streaks, job) = build(&game, case);
        let file =
            crate::patch::runtime_batch::batch_file(std::slice::from_ref(&job), &streaks, false)?;
        let starts = f64::from(case.server_clock_start);
        let ran = play_batch_file(&file, starts)?;
        let clips = follow(ran.iter().map(|(at, c)| (*at, c.as_str())))?;
        if clips.len() != job.blocks.len() {
            return Err(format!("{} clips started", clips.len()));
        }
        for (clip, block) in clips.iter().zip(&job.blocks) {
            let seconds = |tick: i32| starts + f64::from(tick) / f64::from(FPS);
            let planned = (
                seconds(block.record_start_tick),
                seconds(block.record_stop_tick),
            );
            if (clip.started_at - planned.0).abs() > 0.02
                || (clip.stopped_at - planned.1).abs() > 0.02
            {
                return Err(format!("recorded {clip:?}, planned {planned:?}"));
            }
        }
        Ok(())
    }));
}

#[test]
fn no_clip_records_in_fast_forward_when_the_demo_is_patched() {
    let game = mock_config();
    assert_none(&faults(|case| {
        // A patched demo runs by its frames, whatever the server's clock says.
        if case.server_clock_start != SERVER_CLOCK_STARTS[0] {
            return Ok(());
        }
        let (_, job) = build(&game, case);
        let clips = follow(
            job.scheduled_commands
                .iter()
                .map(|(tick, c)| (f64::from(*tick), c.as_str())),
        )?;
        for (clip, block) in clips.iter().zip(&job.blocks) {
            let planned = (
                f64::from(block.record_start_tick),
                f64::from(block.record_stop_tick),
            );
            if (clip.started_at, clip.stopped_at) != planned {
                return Err(format!("recorded {clip:?}, planned {planned:?}"));
            }
        }
        Ok(())
    }));
}

/// The opening keeps its fast-forward whenever clip 1 leaves room for one.
#[test]
fn a_first_clip_past_the_initial_delay_is_still_fast_forwarded_to() {
    let game = mock_config();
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
    let (_, job) = build(&game, case);
    assert_eq!(opening(&job), Some((300, "sys_fast_forward".to_string())));
    let (_, near) = build(
        &game,
        Case {
            first_kill: 13.0,
            ..case
        },
    );
    assert_eq!(opening(&near), Some((300, "sys_normal_speed".to_string())));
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
        first_kill: 11.0,
        to_second_kill: Some(190.0),
        server_clock_start: 300.0,
    };
    let (streaks, job) = build(&game, case);
    let file = batch_file(std::slice::from_ref(&job), &streaks, true).unwrap();
    for pre_roll_start in ["301.000", "491.000"] {
        assert!(
            file.contains(&format!("at\t{pre_roll_start}\t{CLEAR_DECALS}\n")),
            "no clear at {pre_roll_start}: {file}"
        );
    }
    assert_eq!(file.matches(CLEAR_DECALS).count(), 2, "{file}");
}
