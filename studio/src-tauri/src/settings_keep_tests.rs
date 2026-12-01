use super::*;
use serde_json::json;

/// A file a newer Studio wrote: fields and values this build doesn't have,
/// at the top level and in the tables a newer build extends. Made-up values.
fn newer_file() -> Value {
    json!({
        "hlae_path": "C:/Tools/HLAE/HLAE.exe",
        "hl_path": "C:/Games/Half-Life/hl.exe",
        "pinned_folders": ["D:/Demos"],
        "language": "en",
        "pre_roll_seconds": 5.0,
        "post_roll_seconds": 1.0,
        "render_codec": "prores_422",
        "pick_folders": { "config.obs": "C:/Tools/OBS", "players.nameplate": "D:/Art" },
        "future_top_level": { "a": 1 },
        "future_list": ["x", "y"],
        "players": {
            "use_in_game": true,
            "future_table_field": 7,
            "players": [
                { "steam_id": "76561197960265729", "name": "alpha", "png": "a.png", "future_row_field": "kept" },
                { "name": "bravo", "future_row_field": "also kept" }
            ]
        },
        "kill_gaps": { "mode": "keep", "over_seconds": 8.0, "speed": 4.0, "future_gap_field": true },
        "command_profiles": [
            { "name": "Clean", "init_commands": ["r_decals 256"], "future_profile_field": 3 }
        ]
    })
}

/// What `save_settings` does: the frontend sends back only the fields it
/// knows (nested rows rebuilt from scratch), and the loaded `kept` is
/// carried over.
fn through_the_frontend(loaded: &AppSettings) -> AppSettings {
    let sent = serde_json::to_value(loaded).unwrap();
    let mut back: AppSettings = serde_json::from_value(sent).unwrap();
    back.kept = loaded.kept.clone();
    back
}

fn saved(settings: &AppSettings) -> Value {
    to_value(settings, "").unwrap()
}

#[test]
fn fields_this_build_does_not_have_survive_a_save() {
    let loaded = read(&newer_file().to_string()).expect("loads");
    let out = saved(&through_the_frontend(&loaded));
    assert_eq!(out["future_top_level"], json!({ "a": 1 }));
    assert_eq!(out["future_list"], json!(["x", "y"]));
    assert_eq!(out["players"]["future_table_field"], json!(7));
    assert_eq!(
        out["players"]["players"][0]["future_row_field"],
        json!("kept")
    );
    assert_eq!(
        out["players"]["players"][1]["future_row_field"],
        json!("also kept")
    );
    assert_eq!(out["kill_gaps"]["future_gap_field"], json!(true));
    assert_eq!(out["command_profiles"][0]["future_profile_field"], json!(3));
    // What this build knows is still its own.
    assert_eq!(out["render_codec"], json!("prores_422"));
    assert_eq!(out["players"]["players"][0]["png"], json!("a.png"));
}

#[test]
fn a_row_keeps_only_its_own_saved_fields() {
    let mut loaded = read(&newer_file().to_string()).expect("loads");
    // The user removed alpha and added charlie since the load.
    loaded.players.players.remove(0);
    loaded
        .players
        .players
        .push(native::player_overrides::PlayerRow {
            name: "charlie".into(),
            ..Default::default()
        });
    let out = saved(&through_the_frontend(&loaded));
    let rows = out["players"]["players"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["name"], json!("bravo"));
    assert_eq!(rows[0]["future_row_field"], json!("also kept"));
    assert_eq!(rows[1]["name"], json!("charlie"));
    assert!(rows[1].get("future_row_field").is_none());
}

#[test]
fn a_key_removed_from_a_data_map_stays_removed() {
    let mut loaded = read(&newer_file().to_string()).expect("loads");
    loaded.pick_folders.remove("config.obs");
    let out = saved(&through_the_frontend(&loaded));
    assert_eq!(
        out["pick_folders"],
        json!({ "players.nameplate": "D:/Art" })
    );
}

/// A newer build's enum values: before #1580 either one failed the whole
/// file, and every setting came back as the default.
fn file_with_unknown_values() -> String {
    let mut file = newer_file();
    file["players"]["pov_fallback"] = json!("sticker");
    file["kill_gaps"]["mode"] = json!("slow_motion");
    file.to_string()
}

#[test]
fn a_value_this_build_cannot_parse_loads_the_rest_and_is_written_back() {
    let loaded = read(&file_with_unknown_values()).expect("the rest still loads");
    assert_eq!(loaded.hlae_path, "C:/Tools/HLAE/HLAE.exe");
    assert_eq!(loaded.players.players.len(), 2);
    assert_eq!(loaded.kill_gaps.over_seconds, 8.0);
    assert_eq!(
        loaded.players.pov_fallback,
        native::player_overrides::SprayFallback::default()
    );
    let mut unread = loaded.kept.unread_paths();
    unread.sort();
    assert_eq!(unread, ["/kill_gaps/mode", "/players/pov_fallback"]);

    let out = saved(&through_the_frontend(&loaded));
    assert_eq!(out["players"]["pov_fallback"], json!("sticker"));
    assert_eq!(out["kill_gaps"]["mode"], json!("slow_motion"));
    assert_eq!(
        out["players"]["players"][0]["future_row_field"],
        json!("kept")
    );
}

#[test]
fn an_unparsed_value_the_user_changed_is_saved_as_changed() {
    let mut loaded = read(&file_with_unknown_values()).expect("loads");
    loaded.players.pov_fallback = native::player_overrides::SprayFallback::None;
    let out = saved(&through_the_frontend(&loaded));
    assert_eq!(out["players"]["pov_fallback"], json!("none"));
    // The other one wasn't touched.
    assert_eq!(out["kill_gaps"]["mode"], json!("slow_motion"));
}

#[test]
fn a_file_that_is_not_settings_still_reads_as_none() {
    assert!(read("not json").is_none());
    assert!(read("[1, 2]").is_none());
}

#[test]
fn a_missing_or_unreadable_required_field_no_longer_resets_the_rest() {
    let loaded = read(r#"{"hlae_path": 5, "capture_fps": 60}"#).expect("loads");
    assert_eq!(loaded.capture_fps, 60);
    assert_eq!(loaded.hlae_path, "");
    assert_eq!(loaded.kept.unread_paths(), ["/hlae_path"]);
    assert_eq!(saved(&loaded)["hlae_path"], json!(5));
}

#[test]
fn save_to_keeps_the_fields_and_stamps_and_copies_another_versions_file() {
    let dir = crate::test_support::Scratch::new("settings_keep_save_to");
    let path = dir.path().join("settings.json");
    let mut newer = newer_file();
    crate::settings_backup::stamp(&mut newer, "0.3.0");
    std::fs::write(&path, newer.to_string()).unwrap();

    let loaded = read(&std::fs::read_to_string(&path).unwrap()).unwrap();
    through_the_frontend(&loaded)
        .save_to(&path, "0.2.0")
        .unwrap();

    let out: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(out["future_top_level"], json!({ "a": 1 }));
    assert_eq!(out[crate::settings_backup::SAVED_BY], json!("0.2.0"));
    let copy: Value = serde_json::from_str(
        &std::fs::read_to_string(dir.path().join("settings.0.3.0.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(copy, newer);
}

#[test]
fn fields_another_copy_wrote_since_the_load_are_kept_too() {
    let loaded = read(&newer_file().to_string()).expect("loads");
    // A newer copy open at the same time added a field after this load; an
    // older one (before #1580) dropped `future_list` meanwhile.
    let mut now = newer_file();
    now["written_meanwhile"] = json!("yes");
    now.as_object_mut().unwrap().remove("future_list");
    let out = to_value(&through_the_frontend(&loaded), &now.to_string()).unwrap();
    assert_eq!(out["written_meanwhile"], json!("yes"));
    assert_eq!(out["future_list"], json!(["x", "y"]));
}
