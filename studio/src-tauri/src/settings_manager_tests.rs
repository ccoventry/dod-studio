use super::*;

/// A settings.json saved by a pre-2026-08-18 build still has an
/// `allocation_strategy` key on disk (the field was removed from
/// `AppSettings` when the Chronological drive-allocation strategy was
/// deleted). Since `AppSettings` doesn't set `#[serde(deny_unknown_fields)]`,
/// serde must silently ignore the stale key rather than fail deserialization
/// — otherwise every existing user's settings would revert to defaults on
/// their next launch after upgrading. The same goes for
/// `auto_clear_previews`, dropped with Launch Preview's patched copies (#2269),
/// and `show_test_demos`, which only builds from dev ever saved (#2135).
#[test]
fn test_deserialize_ignores_legacy_allocation_strategy_field() {
    let legacy_json = r#"{
        "hlae_path": "C:/hlae/hlae.exe",
        "hl_path": "C:/dod/hl.exe",
        "ffmpeg_path": null,
        "pinned_folders": [],
        "language": "en",
        "capture_fps": 300,
        "pre_roll_seconds": 2.0,
        "post_roll_seconds": 0.6,
        "allocation_strategy": "Chronological",
        "auto_clear_previews": true,
        "show_test_demos": true
    }"#;

    let settings: AppSettings = serde_json::from_str(legacy_json)
        .expect("legacy allocation_strategy field must not break deserialization");

    assert_eq!(settings.hlae_path, "C:/hlae/hlae.exe");
    assert_eq!(settings.capture_fps, 300);
    // Settings saved before #402 drive the `dod` folder, as they always did.
    assert_eq!(settings.game_folder, "dod");
    // Settings saved before #440 do not start finishing clips on their own.
    assert!(!settings.finish_clips_after_batch);
    // Unanswered, so the form follows the update check's own box (#1492).
    assert_eq!(settings.auto_check_hlae, None);
    assert_eq!(settings.finish_codec_obs, "source_copy");
    assert_eq!(settings.finish_codec_video, "render_tab");
    assert_eq!(settings.finish_codec_frames, "render_tab");
    // Settings saved before #644 keep every take.
    assert_eq!(settings.take_after_finish, "keep");
    assert!(!settings.take_delete_only_when_space_needed);
    // Settings saved before #861 don't render while capturing.
    assert!(!settings.render_while_capturing);
    assert_eq!(settings.renders_while_capturing, 1);
    // Settings saved before #1430 keep 50 GB free on the Windows drive.
    assert_eq!(settings.windows_drive_keep_free_gb, 50);
    // Settings saved before #831 keep the gaps between kills.
    assert_eq!(
        settings.kill_gaps.mode,
        native::patch::types::KillGapMode::Keep
    );
    assert_eq!(settings.kill_gaps.over_seconds, 8.0);
    // No render_codec saved: today's default, ProRes 422.
    assert_eq!(settings.render_codec, "prores_422");
    // Settings saved before #246 get today's worker count.
    assert_eq!(
        settings.scan_workers,
        crate::scan_manager::SCAN_CONCURRENCY as i32
    );
    // Settings saved before #599 still open Setup when a path is missing.
    assert!(!settings.setup_dismissed);
    // Settings saved before #533 get the pinned-folder look once.
    assert!(!settings.pinned_folders_reviewed);
    // Settings saved before #531 keep walking into subfolders.
    assert!(settings.scan_include_subfolders);
}

#[test]
fn the_pinned_folder_look_reads_as_run_only_when_the_file_says_so() {
    assert!(pinned_review_done_in(
        r#"{"pinned_folders_reviewed": true, "hl_path": "x"}"#
    ));
    assert!(!pinned_review_done_in(
        r#"{"pinned_folders_reviewed": false}"#
    ));
    // A file from before #533, or one that doesn't parse, hasn't had it.
    assert!(!pinned_review_done_in(r#"{"hl_path": "x"}"#));
    assert!(!pinned_review_done_in("not json"));
}

#[test]
fn test_setup_dismissed_roundtrip() {
    let original = AppSettings {
        setup_dismissed: true,
        ..AppSettings::default()
    };
    let json = serde_json::to_string(&original).expect("settings must serialize");
    let restored: AppSettings = serde_json::from_str(&json).expect("settings must deserialize");
    assert!(restored.setup_dismissed);
}

/// The PC id survives a save, and a file from before it has none (#1085).
#[test]
fn pc_id_roundtrip_and_default() {
    let original = AppSettings {
        pc_id: "3f2a".into(),
        ..AppSettings::default()
    };
    let json = serde_json::to_string(&original).expect("settings must serialize");
    let restored: AppSettings = serde_json::from_str(&json).expect("settings must deserialize");
    assert_eq!(restored.pc_id, "3f2a");
    let mut before = serde_json::to_value(AppSettings::default()).expect("settings must serialize");
    before
        .as_object_mut()
        .expect("settings are an object")
        .remove("pc_id");
    let old: AppSettings =
        serde_json::from_value(before).expect("a file without pc_id must deserialize");
    assert!(old.pc_id.is_empty());
}

/// A PC with no settings file waits with the snapshot older projects start
/// from; one with a file, whatever its age, doesn't (#1085).
#[test]
fn only_a_pc_without_a_settings_file_waits_with_the_snapshot() {
    let dir = crate::test_support::Scratch::new("settings_new_pc");
    let path = dir.path().join("settings.json");
    assert!(matches!(
        crate::settings_load::read_file(&path),
        crate::settings_load::Loaded::Missing
    ));
    let mut fresh = crate::settings_load::fresh_install();
    assert!(fresh.snapshot_waits_for_project);
    // Still at the next start: the first save wrote the defaults.
    fresh.save_to(&path, "0.0.0-test").expect("saves");
    let crate::settings_load::Loaded::Read(next) = crate::settings_load::read_file(&path) else {
        panic!("the saved file reads");
    };
    assert!(next.snapshot_waits_for_project);
    let old: AppSettings = crate::settings_keep::read("{}").expect("an older file reads");
    assert!(!old.snapshot_waits_for_project);
}

/// The defaults that stand in for a file that couldn't be read are nobody's
/// either: once saved, the next start still waits with the snapshot.
#[test]
fn a_pc_whose_settings_file_was_unreadable_waits_with_the_snapshot() {
    let dir = crate::test_support::Scratch::new("settings_unreadable_snapshot");
    let path = dir.path().join("settings.json");
    let mut standing_in = crate::settings_load::fresh_after_unreadable();
    standing_in.save_to(&path, "0.0.0-test").expect("saves");
    let crate::settings_load::Loaded::Read(next) = crate::settings_load::read_file(&path) else {
        panic!("the saved file reads");
    };
    assert!(next.snapshot_waits_for_project);
}

/// Open Recent's list survives a save, and a file from before it has none (#935).
#[test]
fn recent_projects_roundtrip_and_default() {
    let original = AppSettings {
        recent_projects: vec!["D:/projects/a.json".into(), "D:/projects/b.json".into()],
        ..AppSettings::default()
    };
    let json = serde_json::to_string(&original).expect("settings must serialize");
    let restored: AppSettings = serde_json::from_str(&json).expect("settings must deserialize");
    assert_eq!(restored.recent_projects, original.recent_projects);

    let older: AppSettings = serde_json::from_str(
        r#"{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
            "language": "en", "pre_roll_seconds": 2.0, "post_roll_seconds": 0.6}"#,
    )
    .expect("a settings file");
    assert!(older.recent_projects.is_empty());
}

/// A `.dem` opened from Explorer goes to the Demo Analyzer unless the
/// user picked the queue, including for a file from before #528.
#[test]
fn dem_open_target_defaults_to_the_analyzer() {
    let older: AppSettings = serde_json::from_str(
        r#"{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
            "language": "en", "pre_roll_seconds": 2.0, "post_roll_seconds": 0.6}"#,
    )
    .expect("a settings file");
    assert_eq!(older.dem_open_target, "analyzer");
    assert!(older.kept_json_projects.is_empty());
    let queue = AppSettings {
        dem_open_target: "queue".into(),
        kept_json_projects: vec!["D:/projects/old.json".into()],
        ..AppSettings::default()
    };
    let json = serde_json::to_string(&queue).expect("settings must serialize");
    let restored: AppSettings = serde_json::from_str(&json).expect("settings must deserialize");
    assert_eq!(restored.dem_open_target, "queue");
    assert_eq!(restored.kept_json_projects, ["D:/projects/old.json"]);
}

/// A file saved while Seek Between Clips was experimental (off by default)
/// gets the new default once; a later choice sticks (#434).
#[test]
fn seek_between_clips_turns_on_once_for_an_older_settings_file() {
    let file = |extra: &str| -> AppSettings {
        serde_json::from_str(&format!(
            r#"{{"hlae_path": "C:/hlae/hlae.exe", "hl_path": "C:/dod/hl.exe", "ffmpeg_path": null,
                "pinned_folders": [], "language": "en", "capture_fps": 300,
                "pre_roll_seconds": 2.0, "post_roll_seconds": 0.6{extra}}}"#
        ))
        .expect("a settings file")
    };
    let mut saved_off = file(r#", "hook_runs_batch": false"#);
    let _ = saved_off.migrate();
    assert!(saved_off.hook_runs_batch);
    assert_eq!(saved_off.settings_migrations, MIGRATIONS);

    let mut turned_off_again = file(r#", "hook_runs_batch": false, "settings_migrations": 1"#);
    let _ = turned_off_again.migrate();
    assert!(!turned_off_again.hook_runs_batch);

    // A file from before the setting existed has the new default.
    let mut older = file("");
    let _ = older.migrate();
    assert!(older.hook_runs_batch);
}

/// Hidden installs (#931) round-trip; a file from before them hides none.
#[test]
fn hidden_installs_roundtrip() {
    let legacy: AppSettings = serde_json::from_str(
        r#"{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
            "language": "en", "capture_fps": 300, "pre_roll_seconds": 2.0,
            "post_roll_seconds": 0.6}"#,
    )
    .expect("a settings file");
    assert!(legacy.hidden_installs.is_empty());
    let original = AppSettings {
        hidden_installs: vec!["D:/Steam/steamapps/common/Half-Life".to_string()],
        ..AppSettings::default()
    };
    let json = serde_json::to_string(&original).expect("settings must serialize");
    let restored: AppSettings = serde_json::from_str(&json).expect("settings must deserialize");
    assert_eq!(restored.hidden_installs, original.hidden_installs);
}

#[test]
fn test_scan_workers_roundtrip() {
    let original = AppSettings {
        scan_workers: 5,
        ..AppSettings::default()
    };
    let json = serde_json::to_string(&original).expect("settings must serialize");
    let restored: AppSettings = serde_json::from_str(&json).expect("settings must deserialize");
    assert_eq!(restored.scan_workers, 5);
}

/// Settings saved before #442 load with no profiles; saved ones round-trip.
#[test]
fn test_command_profiles_roundtrip() {
    let legacy_json = r#"{
        "hlae_path": "C:/hlae/hlae.exe",
        "hl_path": "C:/dod/hl.exe",
        "ffmpeg_path": null,
        "pinned_folders": [],
        "language": "en",
        "capture_fps": 300,
        "pre_roll_seconds": 2.0,
        "post_roll_seconds": 0.6
    }"#;
    let legacy: AppSettings =
        serde_json::from_str(legacy_json).expect("settings without profiles must deserialize");
    assert!(legacy.command_profiles.is_empty());
    assert_eq!(legacy.command_profile_active, "");

    let original = AppSettings {
        command_profiles: vec![CommandProfile {
            name: "FOTW".to_string(),
            init_commands: vec!["mirv_fov 90".to_string()],
            custom_commands: vec![CustomCommandPayload {
                command: "host_timescale 0.5".to_string(),
                relation: "Before".to_string(),
                offset_seconds: 1.5,
            }],
        }],
        command_profile_active: "FOTW".to_string(),
        ..AppSettings::default()
    };
    let json = serde_json::to_string(&original).expect("settings must serialize");
    let restored: AppSettings = serde_json::from_str(&json).expect("settings must deserialize");
    assert_eq!(restored.command_profile_active, "FOTW");
    assert_eq!(restored.command_profiles.len(), 1);
    assert_eq!(restored.command_profiles[0].init_commands, ["mirv_fov 90"]);
    assert_eq!(
        restored.command_profiles[0].custom_commands[0].offset_seconds,
        1.5
    );
}

/// #555: Initial Commands, Scheduled Commands and every profile move from
/// the old `dodstudio_` hook names to the names that replaced them;
/// anything else is kept as is.
#[test]
fn test_old_console_names_migrate_on_load() {
    let scheduled = |command: &str| CustomCommandPayload {
        command: command.to_string(),
        relation: "Before".to_string(),
        offset_seconds: 1.0,
    };
    let mut settings = AppSettings {
        init_commands: vec![
            "dodstudio_hide_scoreboard 1".to_string(),
            "mirv_fov 90".to_string(),
            "dodstudio_deathmsg block !76561197962734863".to_string(),
        ],
        custom_commands: vec![
            scheduled("dodstudio_spec_lock 1"),
            scheduled("host_timescale 0.5"),
        ],
        command_profiles: vec![CommandProfile {
            name: "Old".to_string(),
            init_commands: vec!["dodstudio_clear_decals".to_string()],
            custom_commands: vec![scheduled("dodstudio_seek_by -10;dodstudio_spec_target 3")],
        }],
        ..AppSettings::default()
    };

    assert!(settings.migrate_console_names());
    assert_eq!(
        settings.init_commands,
        [
            "ds_hud_hide_scoreboard 1",
            "mirv_fov 90",
            "ds_hud_deathmsg block !76561197962734863"
        ]
    );
    assert_eq!(settings.custom_commands[0].command, "ds_spec_lock 1");
    assert_eq!(settings.custom_commands[1].command, "host_timescale 0.5");
    assert_eq!(
        settings.command_profiles[0].init_commands,
        ["ds_map_clear_decals"]
    );
    assert_eq!(
        settings.command_profiles[0].custom_commands[0].command,
        "ds_demo_seek_by -10;ds_spec_target 3"
    );

    // Already moved: nothing to do, so nothing is saved again.
    assert!(!settings.migrate_console_names());
    assert!(!AppSettings::default().migrate_console_names());
}

/// #1847: `ds_view_use_cl_bob` (shipped in 0.2.0 and 0.2.1) moves to
/// `ds_view_follow_cl_bob` in every list at load, in any case, and the
/// pre-#555 name goes straight to the newest one. Clean clips applied to
/// Initial Commands before the rename matches the built-in one after it.
#[test]
fn the_old_bob_name_moves_to_follow_cl_bob_on_load() {
    let scheduled = |command: &str| CustomCommandPayload {
        command: command.to_string(),
        relation: "After".to_string(),
        offset_seconds: 0.5,
    };
    let clean_clips = crate::builtin_profiles::builtin_command_profiles()
        .into_iter()
        .find(|p| p.name == crate::builtin_profiles::CLEAN_CLIPS_PROFILE)
        .expect("Clean clips")
        .init_commands;
    let applied_before: Vec<String> = clean_clips
        .iter()
        .map(|l| l.replace("ds_view_follow_cl_bob", "ds_view_use_cl_bob"))
        .collect();
    assert_ne!(applied_before, clean_clips);
    let mut settings = AppSettings {
        init_commands: applied_before,
        custom_commands: vec![scheduled("DS_View_Use_Cl_Bob 0")],
        command_profiles: vec![CommandProfile {
            name: "Mine".to_string(),
            init_commands: vec!["dodstudio_pov_live_bob 1".to_string()],
            custom_commands: vec![scheduled("ds_view_use_cl_bob 1;cl_bob 0.02")],
        }],
        ..AppSettings::default()
    };

    assert!(settings.migrate_and_log(|_| {}));
    assert_eq!(settings.init_commands, clean_clips);
    assert_eq!(
        settings.custom_commands[0].command,
        "ds_view_follow_cl_bob 0"
    );
    assert_eq!(
        settings.command_profiles[0].init_commands,
        ["ds_view_follow_cl_bob 1"]
    );
    assert_eq!(
        settings.command_profiles[0].custom_commands[0].command,
        "ds_view_follow_cl_bob 1;cl_bob 0.02"
    );
    assert!(!settings.migrate_console_names());
}

/// `ds_hud_hide_voice_menus` (shipped in 0.2.0 and 0.2.1) moves to
/// `ds_hud_hide_command_menus` in every list at load, and so does the
/// pre-#555 name. Clean clips applied before the rename still matches.
#[test]
fn the_old_voice_menus_name_moves_to_command_menus_on_load() {
    let clean_clips = crate::builtin_profiles::builtin_command_profiles()
        .into_iter()
        .find(|p| p.name == crate::builtin_profiles::CLEAN_CLIPS_PROFILE)
        .expect("Clean clips")
        .init_commands;
    let applied_before: Vec<String> = clean_clips
        .iter()
        .map(|l| l.replace("ds_hud_hide_command_menus", "ds_hud_hide_voice_menus"))
        .collect();
    assert_ne!(applied_before, clean_clips);
    let mut settings = AppSettings {
        init_commands: applied_before,
        custom_commands: vec![CustomCommandPayload {
            command: "DS_Hud_Hide_Voice_Menus 0".to_string(),
            relation: "After".to_string(),
            offset_seconds: 0.5,
        }],
        command_profiles: vec![CommandProfile {
            name: "Mine".to_string(),
            init_commands: vec!["dodstudio_hide_voice_menus 1".to_string()],
            custom_commands: Vec::new(),
        }],
        ..AppSettings::default()
    };

    assert!(settings.migrate_and_log(|_| {}));
    assert_eq!(settings.init_commands, clean_clips);
    assert_eq!(
        settings.custom_commands[0].command,
        "ds_hud_hide_command_menus 0"
    );
    assert_eq!(
        settings.command_profiles[0].init_commands,
        ["ds_hud_hide_command_menus 1"]
    );
    assert!(!settings.migrate_console_names());
}

#[test]
fn test_default_settings_serialize_and_deserialize_roundtrip() {
    let original = AppSettings::default();
    let json = serde_json::to_string(&original).expect("default settings must serialize");
    let restored: AppSettings =
        serde_json::from_str(&json).expect("serialized default settings must deserialize");

    assert_eq!(restored.language, original.language);
    assert_eq!(restored.capture_fps, original.capture_fps);
    assert_eq!(restored.fast_forward_speed, original.fast_forward_speed);
    assert_eq!(restored.render_codec, original.render_codec);
    assert_eq!(
        restored.render_custom_codec_args,
        original.render_custom_codec_args
    );
}

/// The 0.2.0 fresh-install defaults, which a file missing the field gets
/// too; a value someone saved is kept.
#[test]
fn fresh_install_defaults_and_missing_fields_match() {
    let fresh = AppSettings::default();
    let minimal: AppSettings = serde_json::from_str(
        r#"{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
            "language": "en", "pre_roll_seconds": 2.0, "post_roll_seconds": 0.6}"#,
    )
    .expect("a settings file missing the changed fields");
    let screen =
        native::sys::screen::default_capture_resolution(native::sys::screen::primary_screen_size());
    for s in [&fresh, &minimal] {
        assert_eq!((s.resolution_width, s.resolution_height), screen);
        assert_eq!(s.capture_fps, 120);
        assert_eq!(s.capture_mode, "frame_sequence");
        assert_eq!(s.record_start_lead, 5.0);
        assert_eq!(s.record_stop_trail, 5.0);
        assert!(s.auto_clear_temp_demos);
        assert!(!s.notify_patching);
        assert!(!s.notify_demo_loading);
        assert!(!s.notify_between_clips);
        assert!(s.notify_captures_done && s.notify_renders_done && s.notify_error);
        assert!(s.notify_updates);
        assert_eq!(s.review_covers, "all");
        assert_eq!(s.review_order, "time");
        assert!(s.review_tick_yes);
        assert!(s.review_fast_forward);
        assert_eq!(s.review_fast_forward_gap, 8);
        assert_eq!(s.review_likely_kinds, ["kills", "melee", "noscope"]);
        assert_eq!(s.review_likely_min_kills, 3);
        assert_eq!(s.review_likely_weapon, "BAR");
        assert!(s.pick_folders.is_empty());
        assert_eq!(s.local_copy_folder, "");
    }

    let saved: AppSettings = serde_json::from_str(
        r#"{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
            "language": "en", "capture_fps": 300, "capture_mode": "frame_sequence",
            "resolution_width": 2560, "resolution_height": 1440,
            "pre_roll_seconds": 2.0, "post_roll_seconds": 0.6,
            "record_start_lead": 0.0, "record_stop_trail": 0.0,
            "auto_clear_temp_demos": false, "notify_patching": true,
            "notify_demo_loading": true, "notify_between_clips": true,
            "review_tick_yes": false, "review_fast_forward_gap": 20}"#,
    )
    .expect("a settings file with the old values saved");
    assert_eq!(saved.capture_fps, 300);
    assert_eq!(
        (saved.resolution_width, saved.resolution_height),
        (2560, 1440)
    );
    assert_eq!(saved.capture_mode, "frame_sequence");
    assert_eq!(saved.record_start_lead, 0.0);
    assert_eq!(saved.record_stop_trail, 0.0);
    assert!(!saved.auto_clear_temp_demos);
    assert!(saved.notify_patching && saved.notify_demo_loading && saved.notify_between_clips);
    assert!(!saved.review_tick_yes);
    assert_eq!(saved.review_fast_forward_gap, 20);
    // Saved before #937: no read rate measured yet.
    assert_eq!(saved.scan_read_bytes_per_sec, 0.0);
}

#[test]
fn the_scan_read_rate_roundtrips() {
    let original = AppSettings {
        scan_read_bytes_per_sec: 140e6,
        ..AppSettings::default()
    };
    let json = serde_json::to_string(&original).unwrap();
    let restored: AppSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.scan_read_bytes_per_sec, 140e6);
}

/// A fresh install renders ProRes 422; a saved codec, HQ's `"prores"`
/// included, is kept as it is.
#[test]
fn a_fresh_install_renders_prores_422_and_a_saved_codec_stays() {
    assert_eq!(AppSettings::default().render_codec, "prores_422");
    for saved in ["prores", "prores_lt", "dnxhr"] {
        let original = AppSettings {
            render_codec: saved.to_string(),
            ..AppSettings::default()
        };
        let json = serde_json::to_string(&original).unwrap();
        let restored: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.render_codec, saved);
    }
}

#[test]
fn the_rescan_offer_stamp_roundtrips_and_an_older_file_has_none() {
    let original = AppSettings {
        rescan_offered_for: "0.2.1+h1".into(),
        ..AppSettings::default()
    };
    let json = serde_json::to_string(&original).unwrap();
    let restored: AppSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.rescan_offered_for, "0.2.1+h1");
    let older: AppSettings = serde_json::from_str(
        r#"{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
            "language": "en", "pre_roll_seconds": 2.0, "post_roll_seconds": 0.6}"#,
    )
    .expect("a settings file");
    assert_eq!(older.rescan_offered_for, "");
}

#[test]
fn the_new_look_roundtrips_and_an_older_file_has_it_off() {
    let original = AppSettings {
        new_ui: true,
        ..AppSettings::default()
    };
    let json = serde_json::to_string(&original).unwrap();
    let restored: AppSettings = serde_json::from_str(&json).unwrap();
    assert!(restored.new_ui);
    let older: AppSettings = serde_json::from_str(
        r#"{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
            "language": "en", "pre_roll_seconds": 2.0, "post_roll_seconds": 0.6}"#,
    )
    .expect("a settings file");
    assert!(!older.new_ui);
}

#[test]
fn only_a_fresh_install_is_asked_what_studio_is_for() {
    assert_eq!(AppSettings::default().setup_use, "");
    assert_eq!(
        crate::settings_load::defaults_for_existing_install().setup_use,
        "capture"
    );
    let older: AppSettings = serde_json::from_str(
        r#"{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
            "language": "en", "pre_roll_seconds": 2.0, "post_roll_seconds": 0.6}"#,
    )
    .expect("a settings file");
    assert_eq!(older.setup_use, "capture");
    // The question still open, or answered, is kept over a restart.
    for answer in ["", "commands"] {
        let original = AppSettings {
            setup_use: answer.into(),
            setup_closed: true,
            ..AppSettings::default()
        };
        let json = serde_json::to_string(&original).unwrap();
        let restored: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.setup_use, answer);
        assert!(restored.setup_closed);
    }
}

/// A settings file from before migration 3, with this Players table.
fn file_with_players(players: &str) -> AppSettings {
    serde_json::from_str(&format!(
        r#"{{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
            "language": "en", "pre_roll_seconds": 2.0, "post_roll_seconds": 0.6,
            "settings_migrations": 2, "players": {players}}}"#
    ))
    .expect("a settings file")
}

#[test]
fn migration_3_turns_a_used_tables_own_fallback_into_no_spray_with_a_notice() {
    let mut settings = file_with_players(
        r#"{"pov_fallback": "own", "players": [{"name": "m00cat", "png": "a.png"}]}"#,
    );
    let _ = settings.migrate();
    assert_eq!(
        settings.players.pov_fallback,
        native::player_overrides::SprayFallback::None
    );
    assert!(settings.pov_own_spray_notice);
    assert_eq!(settings.settings_migrations, MIGRATIONS);
}

#[test]
fn migration_3_says_nothing_to_someone_who_never_used_the_table() {
    let mut settings = file_with_players(r#"{"pov_fallback": "own"}"#);
    let _ = settings.migrate();
    assert_eq!(
        settings.players.pov_fallback,
        native::player_overrides::SprayFallback::Png
    );
    assert!(!settings.pov_own_spray_notice);
}

#[test]
fn a_fresh_install_saves_no_profiles() {
    // Clean clips is built in (#911): the Commands tab lists it from
    // `builtin_profiles`, never from the settings file.
    let fresh = AppSettings::default();
    assert!(fresh.command_profiles.is_empty());
    let mut again = fresh.clone();
    let _ = again.migrate();
    assert!(again.command_profiles.is_empty());
    assert!(again.builtin_profile_notice.is_empty());
}

/// #1820: a fresh install plays demos as the stock game does, so it starts
/// with no Initial Commands and the decal flush off, migrations included.
#[test]
fn a_fresh_install_starts_with_no_initial_commands_and_the_flush_off() {
    let mut fresh = AppSettings::default();
    let _ = fresh.migrate();
    assert!(fresh.init_commands.is_empty());
    assert!(!fresh.decal_flush);
    // Saved and read back, it stays that way.
    let json = serde_json::to_string(&fresh).unwrap();
    let restored = crate::settings_keep::read(&json).expect("a fresh install's file");
    assert!(restored.init_commands.is_empty());
    assert!(!restored.decal_flush);
}

/// A fresh install finishes its clips by itself, and keeps the choice once
/// saved. A settings file from an install that already exists has it on only
/// if someone turned it on: not when it was saved off, not when it is from
/// before the setting (#440), and not when this value or another in it can't
/// be read.
#[test]
fn only_a_fresh_install_starts_with_finish_clips_on() {
    let mut fresh = AppSettings::default();
    let _ = fresh.migrate();
    assert!(fresh.finish_clips_after_batch);
    let json = serde_json::to_string(&fresh).unwrap();
    let restored = crate::settings_keep::read(&json).expect("a fresh install's file");
    assert!(restored.finish_clips_after_batch);

    let saved = |extra: &str| -> bool {
        let mut file = crate::settings_keep::read(&format!(
            r#"{{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
                "language": "en", "pre_roll_seconds": 5.0, "post_roll_seconds": 1.0{extra}}}"#
        ))
        .expect("a settings file");
        let _ = file.migrate();
        file.finish_clips_after_batch
    };
    assert!(!saved(""));
    assert!(!saved(r#", "finish_clips_after_batch": false"#));
    assert!(!saved(r#", "capture_fps": "a newer build's value""#));
    assert!(!saved(
        r#", "finish_clips_after_batch": "a newer build's value""#
    ));
    assert!(!saved(r#", "finish_clips_after_batch": null"#));
    assert!(saved(r#", "finish_clips_after_batch": true"#));
}

/// A fresh install renders BT.709 (#2128). An install that already exists
/// keeps the old output until its user switches: a file from before the
/// setting, one whose value can't be read, and one that can't be read at all.
#[test]
fn only_a_fresh_install_starts_on_bt709_render_colours() {
    let mut fresh = AppSettings::default();
    let _ = fresh.migrate();
    assert_eq!(fresh.render_colours, "bt709");
    let json = serde_json::to_string(&fresh).unwrap();
    let restored = crate::settings_keep::read(&json).expect("a fresh install's file");
    assert_eq!(restored.render_colours, "bt709");

    let saved = |extra: &str| -> String {
        let mut file = crate::settings_keep::read(&format!(
            r#"{{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
                "language": "en", "pre_roll_seconds": 5.0, "post_roll_seconds": 1.0{extra}}}"#
        ))
        .expect("a settings file");
        let _ = file.migrate();
        file.render_colours
    };
    assert_eq!(saved(""), "untagged");
    assert_eq!(saved(r#", "render_colours": 7"#), "untagged");
    assert_eq!(saved(r#", "render_colours": null"#), "untagged");
    assert_eq!(saved(r#", "render_colours": "bt709""#), "bt709");
    let unreadable = crate::settings_load::fresh_after_unreadable();
    assert_eq!(unreadable.render_colours, "untagged");
}

/// #1820 changes fresh installs only: a file saved with the old first-run
/// lines and the flush on keeps them, and a file from before the flush
/// setting existed keeps the flush on it captured with.
#[test]
fn saved_initial_commands_and_flush_survive_the_new_defaults() {
    let mut old: AppSettings = crate::settings_keep::read(
        r#"{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
            "language": "en", "pre_roll_seconds": 5.0, "post_roll_seconds": 1.0,
            "decal_flush": true, "init_commands": ["r_decals 256", "mirv_fov 90"]}"#,
    )
    .expect("a file saved by an older build");
    let _ = old.migrate();
    assert_eq!(old.init_commands, ["r_decals 256", "mirv_fov 90"]);
    assert!(old.decal_flush);

    let before_the_flush: AppSettings = crate::settings_keep::read(
        r#"{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
            "language": "en", "pre_roll_seconds": 5.0, "post_roll_seconds": 1.0}"#,
    )
    .expect("a file from before decal_flush existed");
    assert!(before_the_flush.decal_flush);

    let turned_off: AppSettings = crate::settings_keep::read(
        r#"{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
            "language": "en", "pre_roll_seconds": 5.0, "post_roll_seconds": 1.0,
            "decal_flush": false, "init_commands": []}"#,
    )
    .expect("a file that emptied the list and turned the flush off");
    assert!(!turned_off.decal_flush);
    assert!(turned_off.init_commands.is_empty());
}

/// #1820 review: a settings file that exists but isn't JSON loads a fresh
/// install's settings, names the file and the copy the next save makes in
/// the log line, raises the reset toast once, and the save does keep a copy.
#[test]
fn an_unreadable_settings_file_resets_says_so_and_is_copied_on_save() {
    use crate::settings_load::{Loaded, fresh_after_unreadable, read_file};
    let dir = crate::test_support::Scratch::new("settings_unreadable_reset");
    let path = dir.path().join("settings.json");
    assert!(matches!(read_file(&path), Loaded::Missing));

    std::fs::write(&path, b"this is not json").unwrap();
    let Loaded::Unreadable(line) = read_file(&path) else {
        panic!("a non-JSON file must read as unreadable");
    };
    assert!(line.contains(&path.display().to_string()), "{line}");
    assert!(line.contains("settings.unreadable.json"), "{line}");

    let mut fresh = fresh_after_unreadable();
    assert!(fresh.init_commands.is_empty());
    assert!(!fresh.decal_flush);
    // This install already existed, so it doesn't get the fresh default (#440).
    assert!(!fresh.finish_clips_after_batch);
    assert!(fresh.kept.take_reset_notice(), "the toast is raised once");
    assert!(!fresh.kept.take_reset_notice(), "and only once");
    assert!(
        fresh.kept.was_reset(),
        "still known, for the snapshot (#1085)"
    );

    fresh.save_to(&path, "0.0.0-test").unwrap();
    assert_eq!(
        std::fs::read(dir.path().join("settings.unreadable.json")).unwrap(),
        b"this is not json"
    );
    assert!(matches!(read_file(&path), Loaded::Read(_)));
}

/// A blank file has nothing to copy, so the line says the next save
/// replaces it rather than naming a copy that never appears.
#[test]
fn a_blank_settings_file_names_no_copy() {
    use crate::settings_load::{Loaded, read_file};
    let dir = crate::test_support::Scratch::new("settings_blank_reset");
    let path = dir.path().join("settings.json");
    std::fs::write(&path, b"  \n").unwrap();
    let Loaded::Unreadable(line) = read_file(&path) else {
        panic!("a blank file must read as unreadable");
    };
    assert!(!line.contains("settings.unreadable.json"), "{line}");
}

/// #911: settings migration 2 copied Clean clips into the file as an
/// editable profile. An unchanged copy goes (the built-in one replaces
/// it); a changed one stays as "Clean clips (mine)", with the notice.
#[test]
fn a_clean_clips_copy_from_migration_2_is_dropped_or_kept_as_mine() {
    let file = |extra: &str| -> AppSettings {
        serde_json::from_str(&format!(
            r#"{{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
                "language": "en", "pre_roll_seconds": 2.0, "post_roll_seconds": 0.6{extra}}}"#
        ))
        .expect("a settings file")
    };
    // Clean clips as #898 first added it (dbfcaa64), before 0.2.0 changed it.
    let shipped = r#"["r_decals 256", "mirv_fov 90", "ds_spec_match_pov 1",
        "ds_spec_hide_hltv_messages 1", "ds_spec_hide_bars 1", "ds_spec_deathcam 0",
        "ds_hud_hide_scoreboard 1", "ds_hud_hide_voice_menus 1", "ds_hud_hide_crosshair 0",
        "ds_hud_hide_map_text 0", "ds_hud_hide_clan_text 1", "ds_hud_show_scope 1",
        "ds_hud_overview_players 0", "ds_hud_overview_team_marker 0", "ds_view_use_cl_bob 0",
        "ds_view_hide_headshot_red_screen 0", "ds_view_hide_screen_shake 0",
        "ds_player_hide_hand_signals 0", "ds_sound_mute_voice_commands 0",
        "ds_map_allow_shaders 0"]"#;

    // Unchanged: dropped, silently, and the active name stays on it.
    let mut unchanged = file(&format!(
        r#", "settings_migrations": 2, "command_profile_active": "Clean clips",
           "command_profiles": [{{"name": "FOTW", "init_commands": ["mirv_fov 100"]}},
                                {{"name": "Clean clips", "init_commands": {shipped}}}]"#
    ));
    let _ = unchanged.migrate();
    let names: Vec<_> = unchanged
        .command_profiles
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(names, ["FOTW"]);
    assert_eq!(unchanged.command_profile_active, "Clean clips");
    assert!(unchanged.builtin_profile_notice.is_empty());

    // Changed (one line added): kept under its new name, which the
    // active name follows, and the notice is due.
    let changed_lines = shipped.replacen('[', r#"["host_framerate 60", "#, 1);
    let mut changed = file(&format!(
        r#", "settings_migrations": 2, "command_profile_active": "Clean clips",
           "command_profiles": [{{"name": "Clean clips", "init_commands": {changed_lines}}}]"#
    ));
    let _ = changed.migrate();
    assert_eq!(changed.command_profiles.len(), 1);
    assert_eq!(changed.command_profiles[0].name, "Clean clips (mine)");
    assert_eq!(
        changed.command_profiles[0].init_commands[0],
        "host_framerate 60"
    );
    assert_eq!(changed.command_profile_active, "Clean clips (mine)");
    assert_eq!(changed.builtin_profile_notice, ["Clean clips (mine)"]);

    // The notice is not added twice, and survives a save until the
    // frontend empties it.
    let _ = changed.migrate();
    assert_eq!(changed.builtin_profile_notice, ["Clean clips (mine)"]);
    let json = serde_json::to_string(&changed).unwrap();
    let restored: AppSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.builtin_profile_notice, ["Clean clips (mine)"]);

    // From before migration 2: nothing is added any more.
    let mut older = file(
        r#", "settings_migrations": 1,
           "command_profiles": [{"name": "FOTW", "init_commands": ["mirv_fov 100"]}]"#,
    );
    let _ = older.migrate();
    assert_eq!(older.command_profiles.len(), 1);
    assert_eq!(older.settings_migrations, MIGRATIONS);
}

/// A file a newer build saved has run more one-time changes than this build
/// knows: loading it here never lowers the count, or the newer build would
/// run its own again after going back up (#1580).
#[test]
fn an_older_build_never_lowers_the_migration_count() {
    let mut settings = AppSettings {
        settings_migrations: MIGRATIONS + 6,
        ..AppSettings::default()
    };
    let _ = settings.migrate();
    assert_eq!(settings.settings_migrations, MIGRATIONS + 6);
}

/// A settings file at `migrations` whose Initial Commands and one saved
/// profile hold `init` (a JSON array).
fn file_with_init_commands(migrations: u32, init: &str) -> AppSettings {
    serde_json::from_str(&format!(
        r#"{{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
            "language": "en", "pre_roll_seconds": 2.0, "post_roll_seconds": 0.6,
            "settings_migrations": {migrations}, "init_commands": {init},
            "command_profiles": [{{"name": "Mine", "init_commands": {init}}}]}}"#
    ))
    .expect("a settings file")
}

/// Clean clips as #898 first added it (dbfcaa64).
const FIRST_CLEAN_CLIPS: &str = r#"["r_decals 256", "mirv_fov 90", "ds_spec_match_pov 1",
    "ds_spec_hide_hltv_messages 1", "ds_spec_hide_bars 1", "ds_spec_deathcam 0",
    "ds_hud_hide_scoreboard 1", "ds_hud_hide_voice_menus 1", "ds_hud_hide_crosshair 0",
    "ds_hud_hide_map_text 0", "ds_hud_hide_clan_text 1", "ds_hud_show_scope 1",
    "ds_hud_overview_players 0", "ds_hud_overview_team_marker 0", "ds_view_use_cl_bob 0",
    "ds_view_hide_headshot_red_screen 0", "ds_view_hide_screen_shake 0",
    "ds_player_hide_hand_signals 0", "ds_sound_mute_voice_commands 0",
    "ds_map_allow_shaders 0"]"#;

/// #1819: a file from before migration 5 gets the one-time hints notice,
/// asks for a save, and keeps its lists: no list is rewritten (migration 4, #1770's hint line, is gone)
/// but for the renamed names (`ds_view_use_cl_bob`, #1847).
#[test]
fn migration_5_sets_the_hints_notice_and_rewrites_no_list() {
    for migrations in [3, 4] {
        let mut settings = file_with_init_commands(migrations, FIRST_CLEAN_CLIPS);
        let before: Vec<String> = settings
            .init_commands
            .iter()
            .map(|c| native::game_config::console_prefix::migrated(c).unwrap_or_else(|| c.clone()))
            .collect();
        let mut logged = Vec::new();
        assert!(settings.migrate_and_log(|line| logged.push(line.to_owned())));
        assert!(settings.hints_follow_ah_notice, "from {migrations}");
        assert!(logged.is_empty(), "{logged:?}");
        assert_eq!(settings.init_commands, before);
        assert_eq!(settings.command_profiles[0].init_commands, before);
        assert_eq!(settings.settings_migrations, MIGRATIONS);

        // A later load: nothing more to save.
        assert!(!settings.migrate_and_log(|_| {}));
    }
}

/// Clean clips as it last shipped with `ds_hud_hide_hints 1`, before #1819
/// (the current version with both names renamed since).
const LAST_HIDE_HINTS_CLEAN_CLIPS: &str = r#"["r_decals 256", "mirv_fov 90",
    "ds_spec_match_pov 1", "ds_spec_hide_hltv_messages 1", "ds_spec_hide_bars 1",
    "ds_spec_deathcam 0", "ds_spec_hide_text 1", "ds_hud_hide_scoreboard 1",
    "ds_hud_hide_voice_menus 1", "ds_hud_hide_hints 1", "ds_hud_hide_crosshair 0",
    "ds_hud_hide_map_text 1", "ds_hud_hide_clan_text 1", "ds_hud_hide_center_text 1",
    "ds_hud_show_scope 1", "ds_hud_overview_players 0", "ds_hud_overview_team_marker 0",
    "ds_hud_overview_hide_speaker 0", "ds_view_use_cl_bob 1",
    "ds_view_hide_headshot_red_screen 1", "ds_view_hide_screen_shake 1",
    "ds_player_hide_hand_signals 0", "ds_sound_mute_voice_commands 0",
    "ds_sound_mute_victory_music 0", "ds_sound_mute_flag_capture 0",
    "ds_map_allow_shaders 0"]"#;

/// An unchanged "Clean clips" copy of a version with `ds_hud_hide_hints 1` is
/// dropped through the whole load, with no "(mine)" notice (#1819). Copies
/// and shipped versions are compared after renames (#1847), so this holds
/// whether the built-in copies are sorted out before `migrate_console_names`
/// renames the lines or after.
#[test]
fn an_unchanged_hide_hints_clean_clips_copy_is_dropped_on_load() {
    for bob in ["ds_view_use_cl_bob 1", "ds_view_use_cl_bob 0"] {
        let lines = LAST_HIDE_HINTS_CLEAN_CLIPS.replace("ds_view_use_cl_bob 1", bob);
        let mut settings: AppSettings = serde_json::from_str(&format!(
            r#"{{"hlae_path": "", "hl_path": "", "ffmpeg_path": null, "pinned_folders": [],
            "language": "en", "pre_roll_seconds": 2.0, "post_roll_seconds": 0.6,
            "settings_migrations": 4, "command_profile_active": "Clean clips",
            "command_profiles": [{{"name": "FOTW", "init_commands": ["mirv_fov 100"]}},
                {{"name": "Clean clips", "init_commands": {lines}}}]}}"#
        ))
        .expect("a settings file");
        assert!(settings.migrate_and_log(|_| {}));
        let names: Vec<_> = settings
            .command_profiles
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(names, ["FOTW"], "{bob}");
        assert!(settings.builtin_profile_notice.is_empty(), "{bob}");
    }
}

/// A file that already had migration 5, and a fresh install, get no notice.
#[test]
fn the_hints_notice_is_not_for_a_new_or_current_file() {
    let mut current = file_with_init_commands(MIGRATIONS, FIRST_CLEAN_CLIPS);
    let _ = current.migrate();
    assert!(!current.hints_follow_ah_notice);
    let mut fresh = AppSettings::default();
    let _ = fresh.migrate();
    assert!(!fresh.hints_follow_ah_notice);
}

/// #1819: every file from before migration 5 gets the hints notice, whether
/// or not a list held the old name; `lists_hold_old_hints_name` (in any case)
/// only picks the activity-log line, and another rename is not the old name.
#[test]
fn every_file_before_migration_5_gets_the_hints_notice() {
    let held = file_with_init_commands(4, r#"["DS_HUD_HIDE_HINTS 1"]"#);
    assert!(held.lists_hold_old_hints_name());
    let other_rename = file_with_init_commands(4, r#"["dodstudio_hide_scoreboard 1"]"#);
    assert!(!other_rename.lists_hold_old_hints_name());
    let clean = file_with_init_commands(4, FIRST_CLEAN_CLIPS);
    assert!(!clean.lists_hold_old_hints_name());
    for mut settings in [held, other_rename, clean] {
        let _ = settings.migrate_and_log(|_| {});
        assert!(settings.hints_follow_ah_notice);
    }
}

/// #1819: an old Initial Commands line `ds_hud_hide_hints 1` moves to the
/// setting that kept the name's other half, the MG prompt's.
#[test]
fn the_old_hint_name_moves_to_the_mg_prompt_setting() {
    let mut settings = file_with_init_commands(MIGRATIONS, r#"["ds_hud_hide_hints 1"]"#);
    assert!(settings.migrate_console_names());
    assert_eq!(settings.init_commands, ["ds_hud_hide_mg_hint 1"]);
    assert_eq!(
        settings.command_profiles[0].init_commands,
        ["ds_hud_hide_mg_hint 1"]
    );
}
