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
