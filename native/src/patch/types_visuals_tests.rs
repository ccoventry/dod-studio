//! `CaptureStreak::update_visuals` on the table Studio's
//! `updateStreakVisuals` is tested on too (`studio/src/streak_visuals.test.js`),
//! so the label the highlight table shows after a scan and after an edit
//! can't drift apart (#2173).

use super::*;

fn streak(kills: Vec<(i32, f32, String)>, start_index: usize, end_index: usize) -> CaptureStreak {
    CaptureStreak {
        start_tick: 0,
        end_tick: 0,
        source_demo: String::new(),
        target_player: None,
        kill_count: 0,
        timeline_string: String::new(),
        duration_string: String::new(),
        player_index: 0,
        kills,
        start_index,
        end_index,
        total_demo_frames: 0,
        demo_fps: 0.0,
        viewdemo_times: Vec::new(),
        frame_times: Arc::new(Vec::new()),
        status: HighlightStatus::None,
        match_start_tick: None,
        source_key: None,
        spectated: false,
        steam_id: None,
        recorded_this_demo: false,
        headshots: Vec::new(),
    }
}

#[test]
fn update_visuals_gives_the_shared_tables_fields() {
    let table: serde_json::Value =
        serde_json::from_str(include_str!("../../../test-fixtures/streak_visuals.json")).unwrap();
    let cases = table.as_array().unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let name = case["case"].as_str().unwrap();
        let kills: Vec<(i32, f32, String)> = serde_json::from_value(case["kills"].clone()).unwrap();
        let index = |key: &str| case[key].as_u64().unwrap() as usize;
        let mut s = streak(kills, index("start_index"), index("end_index"));
        s.update_visuals();
        assert_eq!(
            i64::from(s.start_tick),
            case["start_tick"].as_i64().unwrap(),
            "{name}"
        );
        assert_eq!(
            i64::from(s.end_tick),
            case["end_tick"].as_i64().unwrap(),
            "{name}"
        );
        assert_eq!(s.kill_count, index("kill_count"), "{name}");
        assert_eq!(
            s.duration_string,
            case["duration_string"].as_str().unwrap(),
            "{name}"
        );
        assert_eq!(
            s.timeline_string,
            case["timeline_string"].as_str().unwrap(),
            "{name}"
        );
    }
}
