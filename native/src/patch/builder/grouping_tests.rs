use super::*;
use crate::test_support::Scratch;
use std::collections::HashMap;

#[test]
fn test_build_batch_queue_grouping() {
    let mut config = PatcherConfig::default();
    let temp_game_path = Scratch::new("test_mock_grouping");
    std::fs::create_dir_all(temp_game_path.join("dod")).expect("Failed to create dummy dod dir");
    config.game_path = temp_game_path.to_string_lossy().to_string();
    config.primary_media_dir = Some(temp_game_path.to_path_buf());

    let streak1 = CaptureStreak {
        start_tick: 100,
        end_tick: 200,
        source_demo: "demo_A.dem".to_string(),
        target_player: Some("Player1".to_string()),
        kill_count: 2,
        timeline_string: String::new(),
        duration_string: String::new(),
        player_index: 1,
        kills: vec![],
        start_index: 0,
        end_index: 0,
        total_demo_frames: 1000,
        demo_fps: 100.0,
        viewdemo_times: vec![],
        frame_times: Arc::new(vec![]),
        status: crate::patch::types::HighlightStatus::None,
        match_start_tick: None,
        source_key: None,
        spectated: false,
        steam_id: None,
        recorded_this_demo: false,
        headshots: Vec::new(),
    };

    let streak2 = CaptureStreak {
        start_tick: 300,
        end_tick: 400,
        source_demo: "demo_A.dem".to_string(),
        target_player: Some("Player1".to_string()),
        kill_count: 2,
        timeline_string: String::new(),
        duration_string: String::new(),
        player_index: 1,
        kills: vec![],
        start_index: 0,
        end_index: 0,
        total_demo_frames: 1000,
        demo_fps: 100.0,
        viewdemo_times: vec![],
        frame_times: Arc::new(vec![]),
        status: crate::patch::types::HighlightStatus::None,
        match_start_tick: None,
        source_key: None,
        spectated: false,
        steam_id: None,
        recorded_this_demo: false,
        headshots: Vec::new(),
    };

    let streak3 = CaptureStreak {
        start_tick: 100,
        end_tick: 200,
        source_demo: "demo_B.dem".to_string(),
        target_player: Some("Player2".to_string()),
        kill_count: 2,
        timeline_string: String::new(),
        duration_string: String::new(),
        player_index: 2,
        kills: vec![],
        start_index: 0,
        end_index: 0,
        total_demo_frames: 1000,
        demo_fps: 100.0,
        viewdemo_times: vec![],
        frame_times: Arc::new(vec![]),
        status: crate::patch::types::HighlightStatus::None,
        match_start_tick: None,
        source_key: None,
        spectated: false,
        steam_id: None,
        recorded_this_demo: false,
        headshots: Vec::new(),
    };

    let raw_streaks = vec![streak1, streak2, streak3];
    let global_arrays = HashMap::new();

    let (jobs, _) = build_batch_queue(raw_streaks, &config, &global_arrays).unwrap();

    assert_eq!(
        jobs.len(),
        3,
        "Expected exactly 3 patch jobs (1 primer + 2 grouped chains) after grouping by source demo and player"
    );
}

fn streak_at(demo: &str, player: &str, start_tick: i32) -> CaptureStreak {
    CaptureStreak {
        start_tick,
        end_tick: start_tick + 100,
        source_demo: demo.to_string(),
        target_player: Some(player.to_string()),
        kill_count: 2,
        timeline_string: String::new(),
        duration_string: String::new(),
        player_index: 1,
        kills: vec![],
        start_index: 0,
        end_index: 0,
        total_demo_frames: 1000,
        demo_fps: 100.0,
        viewdemo_times: vec![],
        frame_times: Arc::new(vec![]),
        status: crate::patch::types::HighlightStatus::None,
        match_start_tick: None,
        source_key: None,
        spectated: false,
        steam_id: None,
        recorded_this_demo: false,
        headshots: Vec::new(),
    }
}

/// Groups whose first highlights share a tick come out in demo-then-player
/// order whatever order the highlights arrive in (#1191).
#[test]
fn test_group_order_is_the_same_when_first_ticks_tie() {
    let all = [
        streak_at("b.dem", "Zed", 100),
        streak_at("a.dem", "Yan", 100),
        streak_at("a.dem", "Xia", 100),
        streak_at("c.dem", "Win", 50),
    ];
    let expected = [
        ("c.dem", "Win"),
        ("a.dem", "Xia"),
        ("a.dem", "Yan"),
        ("b.dem", "Zed"),
    ];
    for run in 0..50 {
        let mut input = all.to_vec();
        input.rotate_left(run % 4);
        if run % 2 == 1 {
            input.reverse();
        }
        let order: Vec<(&str, &str)> = super::blocks::group_highlights(&input)
            .iter()
            .map(|g| (g.source_demo, g.target_player.unwrap()))
            .collect();
        // Borrowed from `input`, so compare before it drops.
        assert_eq!(order, expected, "run {run}");
    }
}

/// `streak_at`, scored from `slot`: on an HLTV demo when `spectated`.
fn streak_in_slot(slot: usize, start_tick: i32, spectated: bool) -> CaptureStreak {
    CaptureStreak {
        player_index: slot,
        spectated,
        total_demo_frames: 30_000,
        ..streak_at("hltv.dem", "Player", start_tick)
    }
}

/// On an HLTV demo each clip's camera is on the slot its own kills were
/// scored from: a player who came back in another slot, and a second player
/// of the same name, are each followed in theirs.
#[test]
fn each_hltv_clip_follows_the_slot_its_kills_came_from() {
    let root = Scratch::new("hltv_slots");
    std::fs::create_dir_all(root.join("dod")).unwrap();
    let config = PatcherConfig {
        game_path: root.join("hl.exe").to_string_lossy().to_string(),
        primary_media_dir: Some(root.to_path_buf()),
        ..PatcherConfig::default()
    };
    let highlights = vec![
        streak_in_slot(3, 5_000, true),
        // At the same moment as the first: another player of that name.
        streak_in_slot(9, 5_050, true),
        streak_in_slot(7, 20_000, true),
        streak_in_slot(3, 12_000, true),
    ];

    let (jobs, _) = build_batch_queue(highlights.clone(), &config, &HashMap::new()).unwrap();

    let mut followed = Vec::new();
    for job in &jobs {
        for block in &job.blocks {
            let target = job
                .scheduled_commands
                .iter()
                .rfind(|(tick, c)| *tick <= block.record_start_tick && c.starts_with(SPEC_TARGET))
                .map(|(_, c)| c.clone())
                .unwrap();
            for &i in &block.source_streak_indices {
                followed.push((i, target.clone()));
            }
        }
    }
    followed.sort();
    let expected: Vec<(usize, String)> = highlights
        .iter()
        .enumerate()
        .map(|(i, h)| (i, format!("{SPEC_TARGET} {}", h.player_index + 1)))
        .collect();
    assert_eq!(followed, expected);
}

/// A POV demo shows its recorder whatever the slot, so the slot splits
/// nothing there: one load of the demo records every clip.
#[test]
fn a_pov_demo_is_loaded_once_whatever_the_slot() {
    let highlights = [
        streak_in_slot(3, 5_000, false),
        streak_in_slot(7, 20_000, false),
    ];
    assert_eq!(super::blocks::group_highlights(&highlights).len(), 1);
}
