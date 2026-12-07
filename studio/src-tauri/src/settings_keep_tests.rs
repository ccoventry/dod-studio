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
fn an_unreadable_required_field_loads_the_rest() {
    let loaded = read(r#"{"hlae_path": 5, "capture_fps": 60}"#).expect("loads");
    assert_eq!(loaded.capture_fps, 60);
    assert_eq!(loaded.hlae_path, "");
    assert_eq!(loaded.kept.unread_paths(), ["/hlae_path"]);
    assert_eq!(saved(&loaded)["hlae_path"], json!(5));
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

/// A scratch folder with `file` as its settings.json, loaded.
fn on_disk(
    tag: &str,
    file: &Value,
) -> (
    crate::test_support::Scratch,
    std::path::PathBuf,
    AppSettings,
) {
    let dir = crate::test_support::Scratch::new(tag);
    let path = dir.path().join("settings.json");
    std::fs::write(&path, file.to_string()).unwrap();
    let loaded = read(&std::fs::read_to_string(&path).unwrap()).unwrap();
    (dir, path, loaded)
}

fn file_at(path: &std::path::Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn save_to_writes_the_fields_this_build_does_not_have() {
    let (_dir, path, loaded) = on_disk("settings_keep_save_to", &newer_file());
    through_the_frontend(&loaded)
        .save_to(&path, "0.2.0")
        .unwrap();
    assert_eq!(file_at(&path)["future_top_level"], json!({ "a": 1 }));
}

#[test]
fn save_to_stamps_the_version_that_saved() {
    let (_dir, path, loaded) = on_disk("settings_keep_stamp", &newer_file());
    through_the_frontend(&loaded)
        .save_to(&path, "0.2.0")
        .unwrap();
    assert_eq!(
        file_at(&path)[crate::settings_backup::SAVED_BY],
        json!("0.2.0")
    );
}

/// Each save as `save_settings` makes it: the frontend's payload, with the
/// manager's `kept` carried over and the saved settings becoming the
/// manager's.
fn save_from_frontend(
    manager: &mut AppSettings,
    edit: impl FnOnce(&mut AppSettings),
    path: &std::path::Path,
) {
    let mut next = through_the_frontend(manager);
    edit(&mut next);
    next.save_to(path, "0.2.0").unwrap();
    *manager = next;
}

#[test]
fn an_unread_value_the_user_replaced_does_not_come_back() {
    use native::patch::types::KillGapMode;
    let mut file = newer_file();
    file["kill_gaps"]["mode"] = json!("slow_motion");
    let (_dir, path, mut manager) = on_disk("settings_keep_replaced", &file);
    save_from_frontend(
        &mut manager,
        |s| s.kill_gaps.mode = KillGapMode::FastForward,
        &path,
    );
    assert_eq!(file_at(&path)["kill_gaps"]["mode"], json!("fast_forward"));
    save_from_frontend(
        &mut manager,
        |s| s.kill_gaps.mode = KillGapMode::Keep,
        &path,
    );
    assert_eq!(file_at(&path)["kill_gaps"]["mode"], json!("keep"));
}

#[test]
fn players_rows_the_user_replaced_do_not_come_back() {
    let mut file = newer_file();
    // One row this build can't read makes the whole list unread.
    file["players"]["players"][0]["crosshair_tile"] = json!(300);
    let (_dir, path, mut manager) = on_disk("settings_keep_rows_replaced", &file);
    assert!(manager.players.players.is_empty());
    save_from_frontend(
        &mut manager,
        |s| {
            s.players.players.push(native::player_overrides::PlayerRow {
                name: "delta".into(),
                ..Default::default()
            })
        },
        &path,
    );
    save_from_frontend(&mut manager, |s| s.players.players.clear(), &path);
    assert_eq!(file_at(&path)["players"]["players"], json!([]));
}

#[test]
fn a_removed_rows_fields_do_not_pass_to_a_new_row_with_its_key() {
    let (_dir, path, mut manager) = on_disk("settings_keep_rows_removed", &newer_file());
    save_from_frontend(
        &mut manager,
        |s| {
            s.players.players.remove(0);
        },
        &path,
    );
    save_from_frontend(
        &mut manager,
        |s| {
            s.players.players.push(native::player_overrides::PlayerRow {
                steam_id: "76561197960265729".into(),
                name: "alpha".into(),
                ..Default::default()
            })
        },
        &path,
    );
    let rows = file_at(&path)["players"]["players"].clone();
    assert!(rows[1].get("future_row_field").is_none(), "{rows}");
}

#[test]
fn rows_with_the_same_key_keep_their_own_fields() {
    let mut file = newer_file();
    file["players"]["players"] = json!([
        { "name": "bot", "future_row_field": "B1" },
        { "name": "bot", "future_row_field": "B2" }
    ]);
    let loaded = read(&file.to_string()).unwrap();
    let out = saved(&through_the_frontend(&loaded));
    assert_eq!(
        out["players"]["players"][0]["future_row_field"],
        json!("B1")
    );
    assert_eq!(
        out["players"]["players"][1]["future_row_field"],
        json!("B2")
    );
}

#[test]
fn an_unreadable_entry_of_a_map_is_kept_and_listed() {
    let mut file = newer_file();
    file["pick_folders"]["players.nameplate"] = json!(5);
    let loaded = read(&file.to_string()).unwrap();
    assert_eq!(
        loaded.kept.unread_paths(),
        ["/pick_folders/players.nameplate"]
    );
    let out = saved(&through_the_frontend(&loaded));
    assert_eq!(out["pick_folders"]["players.nameplate"], json!(5));
    assert_eq!(out["pick_folders"]["config.obs"], json!("C:/Tools/OBS"));
}

#[test]
fn a_lenient_load_gives_missing_fields_their_serde_defaults() {
    // No init_commands and no settings_migrations, and one value that
    // fails the strict parse.
    let mut file = newer_file();
    file["kill_gaps"]["mode"] = json!("slow_motion");
    let loaded = read(&file.to_string()).unwrap();
    assert!(
        loaded.init_commands.is_empty(),
        "{:?}",
        loaded.init_commands
    );
    assert_eq!(loaded.settings_migrations, 0);
    // A file from before the decal flush setting captured with it on; a
    // fresh install's `Default` has it off (#1820).
    assert!(loaded.decal_flush);
}

/// #1820 review: a garbled `decal_flush` loads as a fresh install's (off),
/// is listed as unread for the log and the toast, and the save puts the
/// saved value back while the player hasn't changed it.
#[test]
fn a_garbled_decal_flush_loads_off_is_unread_and_survives_a_save() {
    let mut file = newer_file();
    file["decal_flush"] = json!("yes");
    let mut loaded = read(&file.to_string()).unwrap();
    assert!(!loaded.decal_flush);
    assert_eq!(loaded.kept.unread_paths(), ["/decal_flush"]);
    assert_eq!(loaded.kept.take_unread_notice(), ["/decal_flush"]);
    let out = saved(&through_the_frontend(&loaded));
    assert_eq!(out["decal_flush"], json!("yes"));
}

#[test]
fn floats_keep_their_short_text() {
    let mut file = newer_file();
    file["fast_forward_speed"] = json!(0.05);
    file["pre_roll_seconds"] = json!(2.3);
    let loaded = read(&file.to_string()).unwrap();
    let text = serde_json::to_string(&saved(&through_the_frontend(&loaded))).unwrap();
    assert!(text.contains("\"fast_forward_speed\":0.05,"), "{text}");
    assert!(text.contains("\"pre_roll_seconds\":2.3,"), "{text}");
}

/// `copy_missing` takes a key absent from this build's output for one it
/// doesn't have: a field skipped when empty would come back after the user
/// cleared it.
#[test]
fn every_field_of_the_kept_tables_is_written_even_when_empty() {
    let row = serde_json::to_value(native::player_overrides::PlayerRow::default()).unwrap();
    assert_eq!(row.as_object().unwrap().len(), 7, "{row}");
    let settings = serde_json::to_value(AppSettings::default()).unwrap();
    assert_eq!(settings["players"].as_object().unwrap().len(), 10);
    assert_eq!(settings["kill_gaps"].as_object().unwrap().len(), 3);
    let profile = serde_json::to_value(crate::settings_manager::CommandProfile {
        name: String::new(),
        init_commands: Vec::new(),
        custom_commands: Vec::new(),
    })
    .unwrap();
    assert_eq!(profile.as_object().unwrap().len(), 3);
}

#[test]
fn removing_one_of_two_rows_with_the_same_key_gives_the_other_no_fields() {
    let mut file = newer_file();
    file["players"]["players"] = json!([
        { "name": "bot", "future_row_field": "B1" },
        { "name": "bot", "future_row_field": "B2" }
    ]);
    let loaded = read(&file.to_string()).unwrap();
    let mut back = through_the_frontend(&loaded);
    back.players.players.remove(0);
    let out = saved(&back);
    assert_eq!(out["players"]["players"].as_array().unwrap().len(), 1);
    assert!(
        out["players"]["players"][0]
            .get("future_row_field")
            .is_none(),
        "{out}"
    );
}

#[test]
fn the_player_is_told_once_which_values_were_kept_unread() {
    let mut loaded = read(&file_with_unknown_values()).unwrap();
    let first = loaded.kept.take_unread_notice();
    assert!(!first.is_empty());
    assert!(loaded.kept.take_unread_notice().is_empty());
    let mut clean = read(&newer_file().to_string()).unwrap();
    assert!(clean.kept.take_unread_notice().is_empty());
}

/// A typo in a kept table's name would silently keep nothing.
#[test]
fn every_kept_table_and_row_list_exists_in_the_settings() {
    let settings = as_written(&AppSettings::default()).unwrap();
    for path in KEPT_OBJECTS {
        assert!(
            settings.pointer(path).is_some_and(Value::is_object),
            "{path}"
        );
    }
    for (path, _) in KEPT_ROW_LISTS {
        assert!(
            settings.pointer(path).is_some_and(Value::is_array),
            "{path}"
        );
    }
}

#[test]
fn adding_a_row_with_the_same_key_keeps_the_first_rows_fields() {
    let mut file = newer_file();
    file["players"]["players"] = json!([{ "name": "bot", "future_row_field": "B1" }]);
    let loaded = read(&file.to_string()).unwrap();
    let mut back = through_the_frontend(&loaded);
    back.players
        .players
        .push(native::player_overrides::PlayerRow {
            name: "bot".into(),
            ..Default::default()
        });
    let out = saved(&back);
    let rows = &out["players"]["players"];
    assert_eq!(rows[0]["future_row_field"], json!("B1"), "{rows}");
    assert!(rows[1].get("future_row_field").is_none(), "{rows}");
}
