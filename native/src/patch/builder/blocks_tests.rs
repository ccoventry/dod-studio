//! `cut_blocks` and `group_highlights`: where a merged take starts and stops
//! when one highlight sits inside another (#1395), and that close clips stay
//! apart on the clock a Seek Between Clips batch runs on.

use super::blocks::{Blocks, cut_blocks, group_highlights};
use super::golden_tests::{FPS, build_golden_batch, config, highlight};
use super::tests::streak_with_kills;
use super::*;
use crate::patch::types::CaptureMode;
use crate::test_support::Scratch;

/// Groups and cuts `highlights` the way `plan_batch` does, at the test
/// streaks' 100 fps, with the default config (no start lead or stop trail,
/// HLAE's 0.5 s take separation: highlights 50 ticks apart or closer merge).
fn cut(highlights: &[CaptureStreak]) -> Blocks {
    let groups = group_highlights(highlights);
    assert_eq!(
        groups.len(),
        1,
        "the test highlights share a demo and player"
    );
    cut_blocks(
        &groups[0].highlights,
        &PatcherConfig::default(),
        100.0,
        None,
    )
}

/// `(first kill, last kill)` of each block: where its record start and stop
/// marks key off.
fn record_marks(blocks: &Blocks) -> Vec<(i32, i32)> {
    blocks
        .streaks
        .iter()
        .map(|s| (first_kill_frame(s), last_kill_frame(s)))
        .collect()
}

#[test]
fn a_highlight_nested_in_a_longer_one_keeps_the_longer_ones_stop() {
    let outer = streak_with_kills(1000, 1400, &[1000, 1200, 1400]);
    let inner = streak_with_kills(1100, 1150, &[1100, 1150]);

    let blocks = cut(&[outer, inner]);

    assert_eq!(blocks.sources, vec![vec![0, 1]], "one take for both");
    assert_eq!(
        record_marks(&blocks),
        vec![(1000, 1400)],
        "the take must run to the outer highlight's last kill"
    );
    assert_eq!(blocks.kill_frames, vec![vec![1000, 1100, 1150, 1200, 1400]]);
}

#[test]
fn a_highlight_after_a_nested_merge_is_measured_from_the_blocks_real_stop() {
    let outer = streak_with_kills(1000, 1400, &[1000, 1200, 1400]);
    let inner = streak_with_kills(1100, 1150, &[1100, 1150]);
    // 40 ticks after the outer highlight's last kill: inside the take
    // separation of that stop, far outside it of the inner one's (1150).
    let next = streak_with_kills(1440, 1600, &[1440, 1600]);
    // Beyond the separation from 1600, so it gets its own take.
    let apart = streak_with_kills(1700, 1800, &[1700, 1800]);

    let blocks = cut(&[outer, inner, next, apart]);

    assert_eq!(blocks.sources, vec![vec![0, 1, 2], vec![3]]);
    assert_eq!(record_marks(&blocks), vec![(1000, 1600), (1700, 1800)]);
}

#[test]
fn an_ordinary_overlapping_merge_is_unchanged() {
    let first = streak_with_kills(1000, 1200, &[1000, 1200]);
    let second = streak_with_kills(1240, 1500, &[1240, 1500]);

    let blocks = cut(&[first, second]);

    assert_eq!(blocks.sources, vec![vec![0, 1]]);
    assert_eq!(record_marks(&blocks), vec![(1000, 1500)]);
    // The block keeps the first highlight's kills plus the absorbed one's
    // last kill, which its stop mark points at: the shape before #1395.
    let block = &blocks.streaks[0];
    let kill_ticks: Vec<i32> = block.kills.iter().map(|k| k.0).collect();
    assert_eq!(kill_ticks, vec![1000, 1200, 1500]);
    assert_eq!((block.start_index, block.end_index), (0, 2));
    assert_eq!((block.start_tick, block.end_tick), (1000, 1500));
    assert_eq!(blocks.kill_frames, vec![vec![1000, 1200, 1240, 1500]]);
}

#[test]
fn a_highlight_whose_range_starts_late_is_not_the_takes_start() {
    // A Kill Range edit in the game's Review moves `start_index` but leaves
    // `start_tick` at the whole highlight's first kill. Sorted by
    // `start_tick`, this one would open the block, and the other, whose
    // kills all come before its range, would merge in and never be recorded.
    let mut edited = streak_with_kills(500, 2200, &[500, 2000, 2200]);
    edited.start_index = 1;
    let earlier = streak_with_kills(1000, 1100, &[1000, 1100]);

    let blocks = cut(&[edited, earlier]);

    assert_eq!(blocks.sources, vec![vec![1], vec![0]]);
    assert_eq!(record_marks(&blocks), vec![(1000, 1100), (2000, 2200)]);
}

#[test]
fn highlights_sharing_a_first_kill_are_ordered_by_their_last_kill_not_batch_order() {
    let long = streak_with_kills(1000, 1400, &[1000, 1200, 1400]);
    let short = streak_with_kills(1000, 1150, &[1000, 1150]);

    let order = |highlights: &[CaptureStreak]| -> Vec<Vec<i32>> {
        group_highlights(highlights)[0]
            .highlights
            .iter()
            .map(|(_, s)| s.kills.iter().map(|k| k.0).collect())
            .collect()
    };

    let sent_long_first = order(&[long.clone(), short.clone()]);
    let sent_short_first = order(&[short, long]);

    assert_eq!(sent_long_first, sent_short_first);
    assert_eq!(
        sent_long_first[0],
        vec![1000, 1150],
        "the shorter one is #1"
    );
}

// ── Demos that don't record at an even rate ──────────────────────────────────

/// Lead, trail, pre-roll and post-roll, in seconds.
type Rolls = (f32, f32, f32, f32);

const DEFAULT_ROLLS: Rolls = (5.0, 5.0, 5.0, 1.0);

/// Two one-kill highlights of one POV demo, `gap` seconds apart on the
/// `viewdemo` clock, in a stretch that recorded `rate` times the demo's
/// average frames a second. No frame times: a real scan's stop at the demo's
/// loading segment.
fn uneven_pair(gap: f32, rate: f32) -> Vec<CaptureStreak> {
    let first_tick = 20_000;
    let second_tick = first_tick + (gap * rate * FPS).round() as i32;
    [(first_tick, 500.0), (second_tick, 500.0 + gap)]
        .map(|(tick, viewdemo)| CaptureStreak {
            viewdemo_times: vec![viewdemo],
            ..highlight(
                "D:/demos/uneven_pov.dem",
                ("m00cat", 3),
                &[tick],
                false,
                &Arc::new(Vec::new()),
            )
        })
        .to_vec()
}

/// The golden config under `root` with `rolls`, and no Scheduled Commands.
fn rolls_config(root: &std::path::Path, mode: CaptureMode, rolls: Rolls) -> PatcherConfig {
    let (lead, trail, pre_roll, post_roll) = rolls;
    PatcherConfig {
        record_start_lead: lead,
        record_stop_trail: trail,
        pre_roll_seconds: pre_roll,
        post_roll_seconds: post_roll,
        custom_commands: Vec::new(),
        ..config(root, mode)
    }
}

/// The hook's batch file for `highlights` as `(seconds, command)`, in the
/// order the hook runs it: by time, stably (goldsrc-hooks `sort_passes`).
fn timed_commands(highlights: &[CaptureStreak], config: &PatcherConfig) -> Vec<(f64, String)> {
    let (jobs, _) = build_golden_batch(highlights, config);
    let text = crate::patch::runtime_batch::batch_file(&jobs, highlights, false).unwrap();
    let mut commands: Vec<(f64, String)> = text
        .lines()
        .filter_map(|line| line.strip_prefix("at\t")?.split_once('\t'))
        .map(|(at, command)| (at.parse().unwrap(), command.to_string()))
        .collect();
    commands.sort_by(|a, b| a.0.total_cmp(&b.0));
    commands
}

/// What is wrong with the takes `commands` records: one that starts before
/// the last has stopped and had `separation` seconds to finish, or one with
/// fast-forward on in it.
fn take_faults(commands: &[(f64, String)], separation: f64) -> Vec<String> {
    let mut faults = Vec::new();
    let (mut recording, mut fast) = (false, false);
    let mut last_stop = f64::NEG_INFINITY;
    for (at, command) in commands {
        match command.as_str() {
            "sys_fast_forward" => fast = true,
            "sys_normal_speed" => fast = false,
            "sys_record_start" => {
                if recording {
                    faults.push(format!("a take starts at {at} inside another"));
                } else if at - last_stop < separation - 0.002 {
                    faults.push(format!(
                        "a take starts at {at}, the last stopped {last_stop}"
                    ));
                }
                recording = true;
            }
            "sys_record_stop" => {
                recording = false;
                last_stop = *at;
            }
            _ => {}
        }
        if recording && fast {
            faults.push(format!("fast-forward inside a take at {at}"));
        }
    }
    faults
}

#[test]
fn clips_that_overlap_on_the_hooks_clock_share_a_take() {
    // 9.5 s apart, which the demo's average rate reads as 10.9 s: over the
    // 10.5 s two takes need.
    let highlights = uneven_pair(9.5, 1.15);
    let root = Scratch::new("uneven_overlap");
    let config = rolls_config(&root, CaptureMode::FrameSequence, DEFAULT_ROLLS);

    let commands = timed_commands(&highlights, &config);

    assert_eq!(take_faults(&commands, 0.5), Vec::<String>::new());
    let (jobs, _) = build_golden_batch(&highlights, &config);
    assert_eq!(jobs[0].blocks[0].source_streak_indices, vec![0, 1]);
}

/// When the batch file has `command` run, in order.
fn times_of(commands: &[(f64, String)], command: &str) -> Vec<f64> {
    let of_command = commands.iter().filter(|(_, c)| c == command);
    of_command.map(|(at, _)| *at).collect()
}

/// A clip is timed from the kills it records: one 9 s before it that another
/// player's clip records, or that its own Kill Range leaves out, takes
/// nothing off its lead-in.
#[test]
fn a_kill_no_clip_records_does_not_shorten_a_clips_lead() {
    let root = Scratch::new("unrecorded_neighbour");
    let config = rolls_config(&root, CaptureMode::FrameSequence, DEFAULT_ROLLS);
    let pair = uneven_pair(9.0, 1.15);

    let mut two_players = pair.clone();
    for streak in &mut two_players {
        streak.spectated = true;
    }
    two_players[0].target_player = Some("Nifty".to_string());
    two_players[0].player_index = 7;
    let commands = timed_commands(&two_players, &config);
    assert_eq!(times_of(&commands, "sys_record_start"), [495.0, 504.0]);
    assert_eq!(times_of(&commands, "sys_record_stop"), [505.0, 514.0]);

    let kill_range = CaptureStreak {
        kills: vec![pair[0].kills[0].clone(), pair[1].kills[0].clone()],
        kill_count: 2,
        viewdemo_times: vec![500.0, 509.0],
        start_index: 1,
        end_index: 1,
        ..pair[0].clone()
    };
    let commands = timed_commands(&[kill_range], &config);
    assert_eq!(times_of(&commands, "sys_record_start"), [504.0]);
}

/// Nor does the clip before it, when that one is over in time; and the take's
/// plan has the same lead-in as the batch file.
#[test]
fn a_short_trail_before_a_clip_leaves_it_its_whole_lead() {
    let root = Scratch::new("short_trail_before");
    let config = rolls_config(&root, CaptureMode::FrameSequence, (5.0, 1.0, 5.0, 1.0));
    let highlights = uneven_pair(8.0, 1.15);

    let commands = timed_commands(&highlights, &config);

    assert_eq!(times_of(&commands, "sys_record_start"), [495.0, 503.0]);
    let (jobs, _) = build_golden_batch(&highlights, &config);
    let plan = jobs[0].blocks[1].plan.as_ref().unwrap();
    assert_eq!(plan.kill_offsets_secs, [5.0]);
    assert_eq!(plan.length_secs, 6.0);
}

/// 19 s apart, the rolls (10 s each side) overlap by a second on the clock,
/// though not by frames.
#[test]
fn a_fast_forward_with_no_room_on_the_clock_is_left_out() {
    let root = Scratch::new("no_room_to_fast_forward");
    let config = rolls_config(&root, CaptureMode::FrameSequence, (5.0, 5.0, 5.0, 5.0));

    let commands = timed_commands(&uneven_pair(19.0, 1.15), &config);

    let stop = commands
        .iter()
        .position(|(_, c)| c == "sys_record_stop")
        .unwrap();
    let start = commands
        .iter()
        .rposition(|(_, c)| c == "sys_record_start")
        .unwrap();
    assert!(stop < start, "two takes");
    let between: Vec<&str> = commands[stop..start]
        .iter()
        .map(|(_, c)| c.as_str())
        .collect();
    assert!(!between.contains(&"sys_fast_forward"), "{between:?}");
}

#[test]
fn a_patched_batch_is_cut_by_ticks_which_it_plays_by() {
    let highlights = uneven_pair(9.5, 1.15);
    let root = Scratch::new("uneven_patched");
    let config = PatcherConfig {
        hook_runs_batch: false,
        ..rolls_config(&root, CaptureMode::FrameSequence, DEFAULT_ROLLS)
    };

    let (jobs, _) = build_golden_batch(&highlights, &config);

    assert_eq!(jobs[0].blocks.len(), 2);
}

/// Whatever the rate between two kills, the takes the hook runs neither
/// overlap nor hold any fast-forward, and have the whole lead and trail.
#[test]
fn takes_stay_apart_and_at_normal_speed_at_any_frame_rate() {
    let root = Scratch::new("uneven_sweep");
    let mut faults = Vec::new();
    for mode in [CaptureMode::FrameSequence, CaptureMode::Obs] {
        for rolls in [
            DEFAULT_ROLLS,
            (2.0, 5.0, 2.0, 1.0),
            (5.0, 1.0, 1.0, 0.5),
            (1.0, 1.0, 5.0, 1.0),
        ] {
            let config = rolls_config(&root, mode, rolls);
            let separation = f64::from(take_separation_seconds(&config));
            for rate in [0.24, 0.8, 1.0, 1.15, 1.3] {
                for tenths in (10..240).step_by(3) {
                    let gap = tenths as f32 / 10.0;
                    let commands = timed_commands(&uneven_pair(gap, rate), &config);
                    let mut found = take_faults(&commands, separation);
                    let starts = times_of(&commands, "sys_record_start");
                    let stops = times_of(&commands, "sys_record_stop");
                    let second_kill = 500.0 + f64::from(gap);
                    let lead = if starts.len() == 2 {
                        second_kill
                    } else {
                        500.0
                    } - starts[starts.len() - 1];
                    let trail = stops[stops.len() - 1] - second_kill;
                    for (name, got, asked) in [("lead", lead, rolls.0), ("trail", trail, rolls.1)] {
                        if (got - f64::from(asked)).abs() > 0.02 {
                            found.push(format!("the last take's {name} is {got} s"));
                        }
                    }
                    faults.extend(found.into_iter().map(|f| {
                        format!("{mode:?}, rolls {rolls:?}, rate {rate}, {gap} s apart: {f}")
                    }));
                }
            }
        }
    }
    assert!(
        faults.is_empty(),
        "{} faults, first:\n{}",
        faults.len(),
        faults[..faults.len().min(12)].join("\n")
    );
}

/// A highlight from an old project has its take planned from the times the
/// batch reads again for it (`viewdemo_refresh`), like any other.
#[test]
fn a_highlight_given_its_times_by_a_fresh_read_has_a_planned_take() {
    let fresh = uneven_pair(9.5, 1.15);
    let mut old = fresh.clone();
    for streak in &mut old {
        streak.viewdemo_times.clear();
    }
    let demo = old[0].source_demo.clone();
    let root = Scratch::new("refreshed_plan");
    let config = rolls_config(&root, CaptureMode::FrameSequence, DEFAULT_ROLLS);

    crate::patch::viewdemo_refresh::fill_times(&mut old, &demo, &fresh);
    let (jobs, _) = build_golden_batch(&old, &config);

    assert_eq!(jobs[0].blocks.len(), 1, "one take, cut on the clock");
    assert!(jobs[0].blocks[0].plan.is_some());
}

/// The clock starts again at a map change, so it can't say the clips on
/// either side of one are close.
#[test]
fn clips_either_side_of_a_map_change_stay_separate_takes() {
    let mut highlights = uneven_pair(60.0, 1.0);
    highlights[1].viewdemo_times = vec![20.0];
    let root = Scratch::new("map_change");
    let config = rolls_config(&root, CaptureMode::FrameSequence, DEFAULT_ROLLS);

    let (jobs, _) = build_golden_batch(&highlights, &config);

    assert_eq!(jobs[0].blocks.len(), 2);
}
