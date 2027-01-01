#[cfg(windows)]
use super::route_links::capture_link_name;
use super::*;
#[cfg(windows)]
use crate::sys::folder_link::link_junction;
use crate::test_support::Scratch;

#[test]
fn playdemo_safe_stem_leaves_short_alphanumeric_names_alone() {
    assert_eq!(playdemo_safe_stem("demo1"), "demo1");
}

#[test]
fn playdemo_safe_stem_replaces_hyphens_that_truncate_the_goldsrc_cmdline() {
    // Confirmed live: GoldSrc's startup command-line tokenizer treats an
    // embedded "-" as the start of a new launch parm, so this exact stem
    // loaded as bare "wsod25" via +viewdemo instead of the real demo.
    let stem = playdemo_safe_stem("wsod25-po_r3_sf-warchyld_ih_m2_thunder_h1");
    assert!(
        !stem.contains('-'),
        "sanitized stem must not contain a hyphen: {stem}"
    );
    assert!(stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
}

#[test]
fn playdemo_safe_stem_stays_under_the_documented_length_limit() {
    // docs/goldsrc_dod_quirks.md: playdemo/viewdemo targets must stay
    // under ~40 characters. This name alone is 41, and the stem keeps
    // `NAME_ROOM` characters of room below the budget.
    let stem = playdemo_safe_stem("wsod25-po_r3_sf-warchyld_ih_m2_thunder_h1");
    assert!(
        stem.len() + NAME_ROOM < 40,
        "the stem and its room must stay under the limit: {stem}"
    );
}

#[test]
fn playdemo_safe_stem_disambiguates_names_sharing_a_long_prefix() {
    let a = playdemo_safe_stem("a_very_long_shared_prefix_that_overflows_team1");
    let b = playdemo_safe_stem("a_very_long_shared_prefix_that_overflows_team2");
    assert_ne!(
        a, b,
        "two different overflowing names must not collide: {a} vs {b}"
    );
}

#[test]
fn test_build_batch_queue_merging() {
    let mut config = PatcherConfig::default(); // pre = 200, post = 60
    let temp_game_path = Scratch::new("test_mock_merging");
    std::fs::create_dir_all(temp_game_path.join("dod")).expect("Failed to create dummy dod dir");
    config.game_path = temp_game_path.to_string_lossy().to_string();
    config.primary_media_dir = Some(temp_game_path.to_path_buf());
    let raw_streaks = vec![
        CaptureStreak {
            start_tick: 1000,
            end_tick: 1200,
            source_demo: "demo1.dem".to_string(),
            target_player: None,
            kill_count: 3,
            timeline_string: String::new(),
            duration_string: String::new(),
            player_index: 0,
            kills: Vec::new(),
            start_index: 0,
            end_index: 2,
            total_demo_frames: 3000,
            demo_fps: 100.0,
            viewdemo_times: Vec::new(),
            frame_times: std::sync::Arc::new(Vec::new()),
            match_start_tick: None,
            source_key: None,
            spectated: false,
            steam_id: None,
            recorded_this_demo: false,
            status: Default::default(),
            headshots: Vec::new(),
        },
        CaptureStreak {
            // 0.4s after the first ends: inside the 0.5s take separation.
            start_tick: 1240,
            end_tick: 1500,
            source_demo: "demo1.dem".to_string(),
            target_player: None,
            kill_count: 3,
            timeline_string: String::new(),
            duration_string: String::new(),
            player_index: 0,
            kills: Vec::new(),
            start_index: 0,
            end_index: 2,
            total_demo_frames: 3000,
            demo_fps: 100.0,
            viewdemo_times: Vec::new(),
            frame_times: std::sync::Arc::new(Vec::new()),
            match_start_tick: None,
            source_key: None,
            spectated: false,
            steam_id: None,
            recorded_this_demo: false,
            status: Default::default(),
            headshots: Vec::new(),
        },
        CaptureStreak {
            start_tick: 2000,
            end_tick: 2200,
            source_demo: "demo1.dem".to_string(),
            target_player: None,
            kill_count: 3,
            timeline_string: String::new(),
            duration_string: String::new(),
            player_index: 0,
            kills: Vec::new(),
            start_index: 0,
            end_index: 2,
            total_demo_frames: 3000,
            demo_fps: 100.0,
            viewdemo_times: Vec::new(),
            frame_times: std::sync::Arc::new(Vec::new()),
            match_start_tick: None,
            source_key: None,
            spectated: false,
            steam_id: None,
            recorded_this_demo: false,
            status: Default::default(),
            headshots: Vec::new(),
        },
    ];

    let (jobs, _) =
        build_batch_queue(raw_streaks, &config, &std::collections::HashMap::new()).unwrap();
    assert_eq!(jobs.len(), 2);

    // Every patched demo lands directly in dod/ now -- see issue #8.
    let expected_dod_dir = std::path::Path::new(&config.game_path)
        .parent()
        .unwrap()
        .join("dod");

    let primer = &jobs[0];
    assert_eq!(
        primer.output_demo,
        expected_dod_dir.join("dodstudio_primer.dem")
    );
    assert_eq!(primer.streaks.len(), 0);

    let job = &jobs[1];
    assert_eq!(job.source_demo, "demo1.dem");
    assert_eq!(
        job.output_demo,
        expected_dod_dir.join("dodstudio_chain_01.dem")
    );
    assert_eq!(job.streaks.len(), 2);
    assert_eq!(job.streaks[0].start_tick, 1000);
    assert_eq!(job.streaks[0].end_tick, 1500); // Merged 1000-1200 and 1240-1500
    assert_eq!(job.streaks[1].start_tick, 2000);
    assert_eq!(job.streaks[1].end_tick, 2200);

    // The merge above collapsed raw streaks 0 and 1 into one recording
    // block — the manifest has to say so, or a finished take can't be
    // traced back to every highlight it actually covers.
    assert_eq!(job.blocks.len(), 2, "one block per merged recording");
    assert_eq!(job.blocks[0].block_index, 0);
    assert_eq!(job.blocks[0].source_streak_indices, vec![0, 1]);
    assert_eq!(job.blocks[1].block_index, 1);
    assert_eq!(job.blocks[1].source_streak_indices, vec![2]);

    // Block bounds mirror the merged streak, and the take folder/key follow
    // the naming the helper cfg's _route_N alias writes to.
    assert_eq!(job.blocks[0].start_tick, 1000);
    assert_eq!(job.blocks[0].end_tick, 1500);
    assert_eq!(job.blocks[0].demo_name, "dodstudio_chain_01");
    assert!(
        job.blocks[0].take_folder.ends_with("dodstudio_chain_01_b0"),
        "expected take folder to end with dodstudio_chain_01_b0, got {:?}",
        job.blocks[0].take_folder
    );
    assert!(
        job.blocks[0].take_key.ends_with("/dodstudio_chain_01_b0"),
        "expected take key to end with /dodstudio_chain_01_b0, got {:?}",
        job.blocks[0].take_key
    );

    // The primer never records anything, so it must carry no blocks.
    assert!(primer.blocks.is_empty());
}

#[test]
fn the_primer_is_played_only_without_the_hook_dll() {
    assert!(plays_primer(false));
    assert!(!plays_primer(true));
}

/// Two demos, one clip each, with `init_commands` set; `hook_dll` points the
/// config at a stand-in DLL file, which is all `goldsrc_hooks_dll()` checks.
fn primer_case(hook_dll: bool) -> (PatcherConfig, Vec<PatchJob>, String) {
    let mut config = mock_config();
    let root = config.primary_media_dir.clone().unwrap();
    let dll = root.join("dodstudio_goldsrc_hooks.dll");
    if hook_dll {
        std::fs::write(&dll, b"x").unwrap();
        config.goldsrc_hooks_dll_path = Some(dll.to_string_lossy().to_string());
    }
    config.init_commands = vec!["brightness 2".to_string()];
    let mut second_demo = streak_with_kills(1000, 1200, &[1000, 1200]);
    second_demo.source_demo = "demo2.dem".to_string();
    let raw_streaks = vec![streak_with_kills(1000, 1200, &[1000, 1200]), second_demo];
    let (jobs, _) =
        build_batch_queue(raw_streaks, &config, &std::collections::HashMap::new()).unwrap();
    let cfg = std::fs::read_to_string(root.join("dod").join("dodstudio_helper.cfg")).unwrap();
    (config, jobs, cfg)
}

/// With the hook DLL the game starts on dodstudio_chain_01 directly (#365),
/// which carries the init commands and `sys_autodir` the primer used to.
#[test]
fn with_the_hook_dll_the_batch_has_no_primer_and_chain_01_comes_first() {
    let (config, jobs, cfg) = primer_case(true);
    assert!(config.goldsrc_hooks_dll().is_some());
    assert_eq!(jobs.len(), 2, "one job per demo, no primer");
    assert!(jobs.iter().all(|j| !j.blocks.is_empty()));
    assert!(
        jobs[0].output_demo.ends_with("dodstudio_chain_01.dem"),
        "{:?}",
        jobs[0].output_demo
    );
    assert!(jobs[1].output_demo.ends_with("dodstudio_chain_02.dem"));
    for wanted in ["brightness 2", "sys_autodir"] {
        assert!(
            jobs[0].init_commands.iter().any(|c| c == wanted),
            "{wanted} missing from {:?}",
            jobs[0].init_commands
        );
    }
    assert!(
        jobs[0]
            .scheduled_commands
            .iter()
            .any(|(_, c)| c.contains("DEMO_START 1 2 1"))
    );
    assert!(!cfg.contains("primer"), "{cfg}");
    assert!(
        cfg.contains("alias dodstudio_chain_01_next \"playdemo dodstudio_chain_02\""),
        "{cfg}"
    );
}

/// Without the hook DLL the batch is as before: the primer first, chaining to
/// dodstudio_chain_01 after `PRIMER_DELAY_TICKS`.
#[test]
fn without_the_hook_dll_the_primer_comes_first() {
    let (config, jobs, cfg) = primer_case(false);
    assert!(config.goldsrc_hooks_dll().is_none());
    assert_eq!(jobs.len(), 3, "primer + one job per demo");
    assert!(jobs[0].output_demo.ends_with("dodstudio_primer.dem"));
    assert!(jobs[0].blocks.is_empty());
    assert_eq!(
        jobs[0].init_commands,
        ["brightness 2".to_string(), "sys_autodir".to_string()]
    );
    assert_eq!(
        jobs[0].scheduled_commands,
        [(
            crate::patch::PRIMER_DELAY_TICKS,
            "dodstudio_primer_next".to_string()
        )]
    );
    assert!(jobs[1].output_demo.ends_with("dodstudio_chain_01.dem"));
    assert!(
        cfg.contains("alias dodstudio_primer_next \"playdemo dodstudio_chain_01\""),
        "{cfg}"
    );
}

#[test]
fn the_helper_cfg_fast_forwards_at_the_configured_speed() {
    let mut config = PatcherConfig::default();
    let folder = Scratch::new("test_ff_speed_helper_cfg");
    let game = folder.to_path_buf();
    std::fs::create_dir_all(game.join("dod")).expect("dummy dod dir");
    // game_path is hl.exe; the helper cfg lands in the dod/ beside it.
    config.game_path = game.join("hl.exe").to_string_lossy().to_string();
    config.primary_media_dir = Some(game.clone());
    config.fast_forward_speed = 0.1;

    let streak = CaptureStreak {
        start_tick: 1000,
        end_tick: 1200,
        source_demo: "demo1.dem".to_string(),
        target_player: None,
        kill_count: 3,
        timeline_string: String::new(),
        duration_string: String::new(),
        player_index: 0,
        kills: Vec::new(),
        start_index: 0,
        end_index: 2,
        total_demo_frames: 3000,
        demo_fps: 100.0,
        viewdemo_times: Vec::new(),
        frame_times: std::sync::Arc::new(Vec::new()),
        match_start_tick: None,
        source_key: None,
        spectated: false,
        steam_id: None,
        recorded_this_demo: false,
        status: Default::default(),
        headshots: Vec::new(),
    };
    build_batch_queue(vec![streak], &config, &std::collections::HashMap::new()).unwrap();

    let cfg = std::fs::read_to_string(game.join("dod").join("dodstudio_helper.cfg"))
        .expect("helper cfg written");
    // Uncapped and undrawn between clips (#724); the exact bodies are
    // `speed.rs`'s own tests' business, this pins that the cfg carries them.
    assert!(
        cfg.contains(
            "alias sys_fast_forward \"host_framerate 0.1; fps_override 1; fps_max 1000; gl_vsync 0; r_norefresh 1\""
        ),
        "{cfg}"
    );
    assert!(
        cfg.contains(
            "alias sys_normal_speed \"sys_autodir; clear; r_norefresh 0; host_framerate 0; "
        ),
        "{cfg}"
    );
}

#[test]
fn the_helper_cfgs_normal_speed_puts_back_the_configs_and_initial_commands_values() {
    // The game's own config.cfg sets fps_max and gl_vsync (both archived, so
    // every real one does); Initial Commands set fps_override on top. The
    // pre-roll has to put exactly those back, not the engine defaults.
    let mut config = mock_config_with_game_cfg("ff_restore", "fps_max \"250\"\ngl_vsync \"0\"\n");
    config.init_commands = vec!["fps_override 1".to_string()];

    build_batch_queue(
        vec![streak_with_kills(1000, 1200, &[1000, 1200])],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();

    let cfg = std::fs::read_to_string(
        std::path::Path::new(&config.game_path)
            .parent()
            .unwrap()
            .join("dod")
            .join("dodstudio_helper.cfg"),
    )
    .expect("helper cfg written");
    assert!(
        cfg.contains(
            "alias sys_normal_speed \"sys_autodir; clear; r_norefresh 0; host_framerate 0; fps_override 1; fps_max 250; gl_vsync 0\""
        ),
        "{cfg}"
    );
}

#[test]
fn in_obs_mode_normal_speed_puts_back_the_pinned_fps() {
    // OBS mode pins fps_override/fps_max in the init commands
    // (`final_init_commands`); the fast-forward lifts them and every clip has
    // to get the pin back, or OBS records at whatever the fast-forward left.
    let mut config = mock_config_with_game_cfg("ff_restore_obs", "fps_max \"250\"\n");
    config.capture_mode = crate::patch::CaptureMode::Obs;
    config.obs_capture_fps = 120;

    build_batch_queue(
        vec![streak_with_kills(1000, 1200, &[1000, 1200])],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();

    let cfg = std::fs::read_to_string(
        std::path::Path::new(&config.game_path)
            .parent()
            .unwrap()
            .join("dod")
            .join("dodstudio_helper.cfg"),
    )
    .expect("helper cfg written");
    assert!(
        cfg.contains("; fps_override 1; fps_max 240; gl_vsync 0\""),
        "{cfg}"
    );
}

/// Every scheduled command `build_batch_queue` emits is an alias name built
/// from `demo_name`, and `engine.rs` refuses anything longer than
/// `MAX_CONSOLE_CMD_SAFE_LEN` when it writes the ConsoleCommand frame (#454)
/// -- a too-long name would fail the whole patch. The
/// `dodstudio_` prefix (#197) made all of these 9 bytes longer, so pin it.
/// Each also has to get past the engine's demo command filter (#679), or it
/// is dropped without a word: an alias name containing `_set` or `kill`
/// would never run.
#[test]
fn every_injected_command_fits_a_console_command_frame_and_passes_the_demo_filter() {
    let mut config = PatcherConfig::default();
    let temp_game_path = Scratch::new("test_cbuf_len");
    std::fs::create_dir_all(temp_game_path.join("dod")).expect("dummy dod dir");
    config.game_path = temp_game_path.to_string_lossy().to_string();
    config.primary_media_dir = Some(temp_game_path.to_path_buf());

    let raw_streaks = vec![CaptureStreak {
        start_tick: 1000,
        end_tick: 1200,
        source_demo: "demo1.dem".to_string(),
        target_player: None,
        kill_count: 3,
        timeline_string: String::new(),
        duration_string: String::new(),
        player_index: 0,
        kills: Vec::new(),
        start_index: 0,
        end_index: 2,
        total_demo_frames: 3000,
        demo_fps: 100.0,
        viewdemo_times: Vec::new(),
        frame_times: std::sync::Arc::new(Vec::new()),
        match_start_tick: None,
        source_key: None,
        spectated: false,
        steam_id: None,
        recorded_this_demo: false,
        status: Default::default(),
        headshots: Vec::new(),
    }];

    let (jobs, _) =
        build_batch_queue(raw_streaks, &config, &std::collections::HashMap::new()).unwrap();

    let total_commands: usize = jobs.iter().map(|j| j.scheduled_commands.len()).sum();
    assert!(
        total_commands > 0,
        "nothing to check -- the fixture produced no scheduled commands at all"
    );

    for job in &jobs {
        for cmd in &job.init_commands {
            assert_eq!(
                crate::game_config::cfg_scan::demo_filter_rule(cmd),
                None,
                "init command {cmd:?} is dropped by the demo filter"
            );
        }
        for (tick, cmd) in &job.scheduled_commands {
            assert_eq!(
                crate::game_config::cfg_scan::demo_filter_rule(cmd),
                None,
                "scheduled command {cmd:?} at tick {tick} is dropped by the demo filter"
            );
            assert!(
                cmd.len() < crate::patch::MAX_CONSOLE_CMD_SAFE_LEN,
                "scheduled command {cmd:?} at tick {tick} is {} bytes, at or over the {}-byte command field a ConsoleCommand frame holds",
                cmd.len(),
                crate::patch::MAX_CONSOLE_CMD_SAFE_LEN
            );
        }
    }
}

#[test]
fn test_drive_headroom_omits_drive_0_when_no_block_is_routed_there() {
    // Patched demo files land directly in dod/ now (see issue #8), not
    // on any capture_directories entry, so drive 0 no longer needs a
    // special unconditional include -- it should be omitted from
    // drive_headroom exactly like any other drive that received no
    // real recording block.
    let mut config = mock_config();
    let temp_drive = Scratch::new("test_headroom_drive0_no_block");
    std::fs::create_dir_all(&temp_drive).expect("failed to create dummy capture drive");
    config.capture_directories = vec![temp_drive.to_path_buf()];

    let (jobs, drive_headroom) =
        build_batch_queue(Vec::new(), &config, &std::collections::HashMap::new()).unwrap();

    assert!(jobs.is_empty(), "no streaks should produce no jobs");
    assert!(
        drive_headroom.is_empty(),
        "no block was ever routed to drive 0, so it shouldn't be reported at all, got {:?}",
        drive_headroom
    );
}

/// [`build_batch_queue`] with `free` bytes on every capture drive, so a test
/// passes with the machine's own disk nearly full.
pub(super) fn build_with_room(
    streaks: Vec<CaptureStreak>,
    config: &PatcherConfig,
    free: u64,
) -> std::io::Result<(Vec<PatchJob>, Vec<crate::patch::types::DriveHeadroom>)> {
    build_batch_queue_with(
        streaks,
        config,
        &std::collections::HashMap::new(),
        |_| Some(free),
        RouteLinks::Make(OtherBatches::now()),
    )
}

#[test]
fn test_drive_headroom_includes_drive_0_when_a_block_actually_lands_there() {
    let mut config = mock_config();
    let temp_drive = Scratch::new("test_headroom_drive0_with_block");
    std::fs::create_dir_all(&temp_drive).expect("failed to create dummy capture drive");
    config.capture_directories = vec![temp_drive.to_path_buf()];
    let raw_streaks = vec![streak_with_kills(1000, 1200, &[1000, 1200])];

    let (_jobs, drive_headroom) = build_with_room(raw_streaks, &config, 1 << 40).unwrap();

    assert_eq!(
        drive_headroom.len(),
        1,
        "the one real block routes to drive 0, so it should be reported"
    );
    assert_eq!(drive_headroom[0].path, *temp_drive);
    assert!(
        drive_headroom[0].free_bytes > 0 && drive_headroom[0].free_bytes < 1 << 40,
        "expected the drive's free bytes less the clip's, got {}",
        drive_headroom[0].free_bytes
    );
}

#[test]
fn clips_that_fit_one_at_a_time_are_planned_when_renders_free_space_while_capturing() {
    // #861: Render While Capturing holds the batch between clips until
    // renders have freed the room, so two clips that only fit the drive one
    // at a time are planned rather than refused.
    let mut config = mock_config();
    let temp_drive = Scratch::new("test_render_while_capturing_fits");
    std::fs::create_dir_all(&temp_drive).expect("failed to create dummy capture drive");
    config.capture_directories = vec![temp_drive.to_path_buf()];
    let room = 100_000_000_000;
    let free = room + crate::sys::disk::MIN_DRIVE_HEADROOM_BYTES;
    // Two clips far apart in one demo, each about 60% of the room.
    let streaks = || {
        vec![
            streak_with_kills(1000, 3000, &[1000, 3000]),
            streak_with_kills(60_000, 62_000, &[60_000, 62_000]),
        ]
    };
    config.capture_fps = 1;
    let per_fps = estimate_batch_capture_blocks(&streaks()[..1], &config)
        .iter()
        .sum::<u64>()
        .max(1);
    config.capture_fps = ((room as f64 * 0.6) / per_fps as f64).ceil() as i32;

    let refused = build_with_room(streaks(), &config, free);
    assert!(refused.is_err(), "both clips at once don't fit the drive");

    config.render_while_capturing = true;
    let (jobs, headroom) = build_with_room(streaks(), &config, free).unwrap();
    let blocks: usize = jobs.iter().map(|j| j.blocks.len()).sum();
    assert_eq!(blocks, 2);
    assert_eq!(headroom.len(), 1);
    assert_eq!(headroom[0].path, *temp_drive);
    assert!(
        headroom[0].free_bytes >= crate::sys::disk::MIN_DRIVE_HEADROOM_BYTES,
        "the room beside one clip passes the pre-launch check"
    );
}

#[test]
fn a_clip_bigger_than_the_drive_is_refused_even_when_renders_free_space_while_capturing() {
    // #861: deleting takes can't give a drive more room than it had, so a
    // clip that can't fit on its own would start a batch that can't finish.
    let mut config = mock_config();
    let temp_drive = Scratch::new("test_render_while_capturing_refused");
    std::fs::create_dir_all(&temp_drive).expect("failed to create dummy capture drive");
    config.capture_directories = vec![temp_drive.to_path_buf()];
    // Petabytes per second of footage: more than any drive has free.
    config.resolution_width = 20_000;
    config.resolution_height = 20_000;
    config.capture_fps = 100_000;
    config.render_while_capturing = true;
    let refused = build_with_room(
        vec![streak_with_kills(1000, 3000, &[1000, 3000])],
        &config,
        1 << 40,
    );
    assert!(refused.is_err(), "the clip can't fit the drive on its own");
}

#[test]
fn test_patched_demos_land_directly_in_dod_not_on_a_capture_directory() {
    // See issue #8: capture_directories is only about where recorded
    // video blocks land now, never these small demo files -- both the
    // primer and every chained job's output_demo must resolve under
    // the game's own dod/ folder (derived from game_path), regardless
    // of what capture_directories is configured to.
    let mut config = mock_config();
    let unused = Scratch::new("test_unused_capture_dir");
    config.capture_directories = vec![unused.to_path_buf()];
    let raw_streaks = vec![streak_with_kills(1000, 1200, &[1000, 1200])];

    let (jobs, _drive_headroom) = build_with_room(raw_streaks, &config, 1 << 40).unwrap();

    let expected_dod_dir = std::path::Path::new(&config.game_path)
        .parent()
        .unwrap()
        .join("dod");
    for job in &jobs {
        assert_eq!(
            job.output_demo.parent(),
            Some(expected_dod_dir.as_path()),
            "expected {:?} to land in dod/, not a capture_directories entry",
            job.output_demo
        );
    }
}

#[test]
fn test_drive_headroom_omits_unconfigured_drives_when_capture_directories_is_empty() {
    // No capture directories configured at all -> allocate_blocks_first_fit_decreasing
    // runs against the single u64::MAX sentinel drive (index 0), but
    // there's no real path at config.capture_directories[0] to report a
    // headroom entry for, so the returned vector must come back empty
    // rather than panicking on the out-of-bounds lookup.
    let config = mock_config(); // capture_directories left at its Vec::new() default
    let raw_streaks = vec![streak_with_kills(1000, 1200, &[1000, 1200])];

    let (jobs, drive_headroom) =
        build_batch_queue(raw_streaks, &config, &std::collections::HashMap::new()).unwrap();

    assert_eq!(jobs.len(), 2, "primer + one chained job");
    assert!(
        drive_headroom.is_empty(),
        "no configured capture directories means nothing to report headroom for, got {:?}",
        drive_headroom
    );
}

#[test]
fn workspace_guard_drop_actually_removes_chain_demos_when_auto_clear_is_on() {
    // Verifies the fix for issue #12: the cleanup filter and the
    // output-demo naming in `build_batch_queue` disagreed, so the
    // filter never matched and these files were never cleaned up
    // regardless of the auto_clear_temp_demos setting. Both sides now
    // go through `CHAIN_DEMO_PREFIX`/`is_chain_demo_filename` (#197),
    // which is what keeps them from drifting apart again.
    // `WorkspaceGuard` looks for the chain demos in `dod/` beside the exit
    // trigger, so both live in a folder of this test's own (#1625).
    let root = Scratch::new("test_workspace_guard");
    let exit_trigger = root.join("exit_trigger");
    let dod_dir = root.join("dod");
    std::fs::create_dir_all(&dod_dir).unwrap();
    std::fs::create_dir_all(&exit_trigger).unwrap();
    let chain_demo = dod_dir.join("dodstudio_chain_01.dem");
    std::fs::write(&chain_demo, b"fake demo bytes").unwrap();

    {
        let _guard = WorkspaceGuard {
            session_junction: root.join("session_junction_nonexistent"),
            exit_trigger: exit_trigger.clone(),
            pool_junctions: Vec::new(),
            route_junctions: Vec::new(),
            scratch: crate::shared::paths::ScratchClear {
                auto_clear_temp_demos: true,
                ..Default::default()
            },
        };
    }

    assert!(
        !chain_demo.exists(),
        "dodstudio_chain_01.dem should have been removed by WorkspaceGuard::drop with auto_clear_temp_demos on"
    );
}

pub(super) fn streak_with_kills(
    start_tick: i32,
    end_tick: i32,
    kill_frames: &[i32],
) -> CaptureStreak {
    CaptureStreak {
        start_tick,
        end_tick,
        source_demo: "demo1.dem".to_string(),
        target_player: None,
        kill_count: kill_frames.len(),
        timeline_string: String::new(),
        duration_string: String::new(),
        player_index: 0,
        kills: kill_frames
            .iter()
            .map(|&f| (f, f as f32 / 100.0, "k98".to_string()))
            .collect(),
        start_index: 0,
        end_index: kill_frames.len().saturating_sub(1),
        total_demo_frames: 30000,
        demo_fps: 100.0,
        viewdemo_times: Vec::new(),
        frame_times: std::sync::Arc::new(Vec::new()),
        match_start_tick: None,
        source_key: None,
        spectated: false,
        steam_id: None,
        recorded_this_demo: false,
        status: Default::default(),
        headshots: Vec::new(),
    }
}

/// A game folder of this test's own.
///
/// One folder per call, because `build_batch_queue` writes its helper and
/// chain `.cfg` files into the game folder and deletes the previous run's
/// on the way in. A shared path meant tests running in parallel deleted
/// each other's files mid-write, which surfaces as a sharing violation on
/// Windows and an `Err` out of a call every test `unwrap`s.
///
/// `game_path` names the executable, not the folder — the engine's content
/// sits beside `hl.exe` and every caller reads `game_path.parent()`. Naming
/// the folder here put `dod_dir` one level too high, at the temp root, so
/// the tests were writing to a single shared `%TEMP%/dod` regardless.
/// Named after the running test, which the harness puts on the thread. That
/// is unique per test, so folders are isolated; `mock_config_in` removes
/// each one when the test ends (#1595).
pub(super) fn mock_config() -> PatcherConfig {
    let tag = std::thread::current()
        .name()
        .map(|n| n.replace(|c: char| !c.is_ascii_alphanumeric(), "_"))
        .unwrap_or_else(|| "mock".to_string());
    mock_config_in(&tag)
}

thread_local! {
    /// The game folders `mock_config_in` made on this test's thread, removed
    /// when the harness ends the thread, failed test included (#1595). The
    /// config only carries paths, so the guards can't travel with it.
    ///
    /// This relies on libtest running each test on a thread of its own, which
    /// ends (and drops these) with the test; `every_test_runs_on_a_thread_of_its_own`
    /// fails when that stops being true (#1625).
    static GAME_FOLDERS: std::cell::RefCell<Vec<Scratch>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The thread-local guards above are dropped only when their thread ends.
/// libtest names each test's thread after the test, so a test on any other
/// thread (the main thread, which libtest uses when spawning fails, or a
/// reused worker in a future libtest) would never drop them and the game
/// folders would leak again without a failing test; this is the failing test
/// (#1625).
#[test]
fn every_test_runs_on_a_thread_of_its_own() {
    let thread = std::thread::current();
    assert!(
        thread
            .name()
            .is_some_and(|name| name.ends_with("every_test_runs_on_a_thread_of_its_own")),
        "this test ran on thread {:?}, not one named after it: `GAME_FOLDERS` guards never drop there, so `mock_config` folders would be left in the temp folder",
        thread.name()
    );
}

pub(super) fn mock_config_in(tag: &str) -> PatcherConfig {
    let folder = Scratch::new(format_args!("test_{tag}"));
    let root = folder.to_path_buf();
    GAME_FOLDERS.with(|kept| kept.borrow_mut().push(folder));
    std::fs::create_dir_all(root.join("dod")).expect("Failed to create dummy dod dir");
    let mut config = PatcherConfig::default();
    config.game_path = root.join("hl.exe").to_string_lossy().to_string();
    config.primary_media_dir = Some(root);
    config
}

// ── AGR capture (#450) ───────────────────────────────────────────────────

fn config_in_mode(mode: crate::patch::CaptureMode) -> PatcherConfig {
    PatcherConfig {
        capture_mode: mode,
        ..PatcherConfig::default()
    }
}

#[test]
fn the_movie_modes_record_aliases_are_unchanged_by_agr_mode() {
    // Pinned to the exact bytes the helper cfg carried before AGR mode
    // existed: adding a mode must not move anything the other three emit.
    for mode in [
        crate::patch::CaptureMode::FrameSequence,
        crate::patch::CaptureMode::DirectToVideo,
    ] {
        assert_eq!(
            record_alias_lines(&config_in_mode(mode)),
            "alias sys_record_start \"mirv_recordmovie_start; stopsound\"\n\
             alias sys_record_stop \"mirv_recordmovie_stop\"\n",
            "{mode:?}"
        );
    }
    assert_eq!(
        record_alias_lines(&config_in_mode(crate::patch::CaptureMode::Obs)),
        "alias sys_record_start \"echo [dod-studio] OBS_MODE_NO_HLAE_START\"\n\
         alias sys_record_stop \"echo [dod-studio] OBS_MODE_NO_HLAE_STOP\"\n"
    );
    for mode in [
        crate::patch::CaptureMode::FrameSequence,
        crate::patch::CaptureMode::DirectToVideo,
        crate::patch::CaptureMode::Obs,
    ] {
        assert_eq!(
            route_alias_line(
                &config_in_mode(mode),
                "dodstudio_chain_01",
                4,
                &drive_route(1)
            ),
            "alias dodstudio_chain_01_route_4 \"mirv_movie_filename _dodstudio_capture_link_1/dodstudio_chain_01_b4\"\n",
            "{mode:?}"
        );
    }
}

#[test]
fn agr_mode_starts_the_agr_and_its_sound_on_one_frame_at_the_agr_fps() {
    let mut config = config_in_mode(crate::patch::CaptureMode::Agr);
    config.capture_fps = 300;
    config.agr_fps = 30;
    // The timestep first, then both recordings on the same command line.
    assert_eq!(
        route_alias_line(&config, "dodstudio_chain_01", 4, &drive_route(1)),
        format!(
            "alias dodstudio_chain_01_route_4 \"host_framerate {}; mirv_movie_filename \
             _dodstudio_capture_link_1/dodstudio_chain_01_b4; mirv_agr start {}; mirv_recordmovie_start\"\n",
            1.0f32 / 30.0,
            agr_route_path(&drive_route(1), "dodstudio_chain_01", 4)
        )
    );
    assert_eq!(
        record_alias_lines(&config),
        "alias sys_record_start \"stopsound\"\n\
         alias sys_record_stop \"mirv_agr stop; mirv_recordmovie_stop; host_framerate 0\"\n"
    );
    // The movie recorder pins the timestep to 1 / mirv_movie_fps.
    assert!(final_init_commands(&config).contains(&"mirv_movie_fps 30".to_string()));
}

#[test]
fn agr_mode_sends_the_picture_to_ffmpegs_null_muxer_and_keeps_the_sound() {
    let dir = Scratch::absent("test_agr_sound_lines");
    let agr = helper_cfg_preamble(&config_in_mode(crate::patch::CaptureMode::Agr), &dir);
    assert!(agr.contains("mirv_movie_ffmpeg all enabled 1\n"), "{agr}");
    assert!(
        agr.contains("mirv_movie_ffmpeg all options \"-c:v rawvideo -f null NUL\"\n"),
        "{agr}"
    );
    let frames = helper_cfg_preamble(
        &config_in_mode(crate::patch::CaptureMode::FrameSequence),
        &dir,
    );
    assert!(!frames.contains("enabled 1"), "{frames}");
}

/// The hook tells a capture's lines from a Watch in Game's, and what is left
/// of a clip as its demo ends, by these aliases' names.
#[test]
fn the_aliases_the_hook_reads_a_clip_by_are_the_helper_cfgs() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../goldsrc-hooks/src/batch/demo_end.rs"),
    )
    .expect("the hook's demo_end.rs");
    let names: Vec<&str> = source
        .lines()
        .filter_map(|l| l.split_once("_LINE: &str = \"")?.1.strip_suffix("\";"))
        .collect();
    assert_eq!(names.len(), 3, "{names:?}");
    let dir = Scratch::absent("test_hook_alias_names");
    use crate::patch::CaptureMode::*;
    for mode in [FrameSequence, DirectToVideo, Obs, Agr] {
        let cfg = helper_cfg_preamble(&config_in_mode(mode), &dir);
        for name in &names {
            assert!(
                cfg.contains(&format!("\nalias {name} \"")),
                "{mode:?}: {name}"
            );
        }
    }
}

/// A batch in a game already open (#725) inherits the batch before it's
/// `mirv_movie_ffmpeg`: after AGR's null muxer, a frame-sequence batch
/// would write no frame. Every mode says what it wants, last.
#[test]
fn every_mode_sets_hlaes_ffmpeg_pipe_so_an_earlier_batch_leaves_none_behind() {
    let dir = Scratch::absent("test_ffmpeg_pipe_per_mode");
    let pipe = |mode| {
        let cfg = helper_cfg_preamble(&config_in_mode(mode), &dir);
        cfg.lines()
            .rfind(|l| l.starts_with("mirv_movie_ffmpeg all enabled "))
            .map(str::to_string)
    };
    use crate::patch::CaptureMode::*;
    for mode in [FrameSequence, Obs] {
        assert_eq!(
            pipe(mode).as_deref(),
            Some("mirv_movie_ffmpeg all enabled 0"),
            "{mode:?}"
        );
    }
    for mode in [DirectToVideo, Agr] {
        assert_eq!(
            pipe(mode).as_deref(),
            Some("mirv_movie_ffmpeg all enabled 1"),
            "{mode:?}"
        );
    }
}

#[test]
fn agr_fps_is_30_until_it_is_set_whatever_the_capture_fps() {
    let mut config = config_in_mode(crate::patch::CaptureMode::Agr);
    config.capture_fps = 300;
    config.agr_fps = 0;
    assert_eq!(crate::patch::DEFAULT_AGR_FPS, 30);
    assert_eq!(config.effective_agr_fps(), 30);
    assert_eq!(agr_host_framerate(&config), 1.0 / 30.0);
    config.agr_fps = 120;
    assert_eq!(config.effective_agr_fps(), 120);
    // Never a division by zero, whatever the settings say.
    config.agr_fps = -5;
    config.capture_fps = 0;
    assert_eq!(config.effective_agr_fps(), 30);
}

#[test]
fn agr_fps_absent_from_saved_settings_reads_as_30() {
    let mut value = serde_json::to_value(config_in_mode(crate::patch::CaptureMode::Agr)).unwrap();
    value.as_object_mut().unwrap().remove("agr_fps");
    value["capture_fps"] = serde_json::json!(300);
    let config: crate::patch::PatcherConfig = serde_json::from_value(value).unwrap();
    assert_eq!(config.agr_fps, 0);
    assert_eq!(config.effective_agr_fps(), 30);
}

#[test]
fn the_agr_path_survives_goldsrcs_tokenizer_as_one_argument() {
    // The alias body cannot carry quotes, so the path has to be one bare
    // word: nothing COM_Parse breaks a word at, no whitespace, no quote,
    // and no `//` (a comment to the tokenizer).
    let config = config_in_mode(crate::patch::CaptureMode::Agr);
    for (drive, block) in [(0, 0), (3, 17), (12, 250)] {
        let line = route_alias_line(&config, "dodstudio_chain_12", block, &drive_route(drive));
        let path = agr_route_path(&drive_route(drive), "dodstudio_chain_12", block);
        assert!(
            line.contains(&format!("; mirv_agr start {path}; ")),
            "{line}"
        );
        assert!(
            !path
                .chars()
                .any(|c| "{}()',:\"".contains(c) || c.is_whitespace()),
            "{path}"
        );
        assert!(!path.contains("//"), "{path}");
        assert!(
            path.starts_with(&format!("{}/", drive_route(drive))),
            "{path}"
        );
        assert!(path.ends_with(".agr"), "{path}");
    }
}

/// A one-drive AGR batch in a folder of the test's own, returning the jobs,
/// the helper cfg and the capture drive.
fn build_agr_batch(
    tag: &str,
    mode: crate::patch::CaptureMode,
) -> (Vec<PatchJob>, String, std::path::PathBuf) {
    let mut config = mock_config_in(tag);
    let game = std::path::PathBuf::from(&config.game_path)
        .parent()
        .unwrap()
        .to_path_buf();
    let drive = game.join("capture");
    std::fs::create_dir_all(&drive).unwrap();
    config.capture_directories = vec![drive.clone()];
    config.session_id = "session_agr".to_string();
    config.capture_mode = mode;
    config.agr_fps = 60;
    let streaks = vec![
        streak_with_kills(1000, 1200, &[1000, 1200]),
        streak_with_kills(9000, 9300, &[9000, 9300]),
    ];
    let (jobs, _) = build_with_room(streaks, &config, 1 << 40).unwrap();
    let cfg = std::fs::read_to_string(game.join("dod").join("dodstudio_helper.cfg")).unwrap();
    // `mock_config_in`'s guard removes the folder when the test ends. The
    // route junction `build_batch_queue` made beside hl.exe goes with it:
    // removing a tree drops a junction without following it (test_support's
    // junction test).
    (jobs, cfg, drive)
}

#[test]
fn an_agr_batch_patches_the_same_demos_as_a_frame_sequence_batch() {
    // AGR mode changes only what the alias names do, in the helper cfg. The
    // commands injected into the demos -- and so every frame ordinal, and
    // the 64-byte budget -- are the frame-sequence batch's, byte for byte.
    let (agr_jobs, ..) = build_agr_batch("agr_same_demos_agr", crate::patch::CaptureMode::Agr);
    let (seq_jobs, ..) = build_agr_batch(
        "agr_same_demos_seq",
        crate::patch::CaptureMode::FrameSequence,
    );

    assert_eq!(agr_jobs.len(), seq_jobs.len());
    for (a, s) in agr_jobs.iter().zip(&seq_jobs) {
        assert_eq!(a.scheduled_commands, s.scheduled_commands);
        // All but the movie rate, which AGR mode's sound runs at (#450).
        let others = |commands: &[String]| -> Vec<String> {
            commands
                .iter()
                .filter(|c| !c.starts_with("mirv_movie_fps "))
                .cloned()
                .collect()
        };
        assert_eq!(others(&a.init_commands), others(&s.init_commands));
        // The primer job sets no movie rate at all.
        assert!(
            a.init_commands
                .iter()
                .all(|c| !c.starts_with("mirv_movie_fps ") || c == "mirv_movie_fps 60"),
            "{:?}",
            a.init_commands
        );
        for (tick, cmd) in &a.scheduled_commands {
            assert!(
                cmd.len() < crate::patch::MAX_CONSOLE_CMD_SAFE_LEN,
                "{cmd:?} at tick {tick} does not fit a ConsoleCommand frame"
            );
        }
    }
    assert!(
        agr_jobs
            .iter()
            .any(|j| j.init_commands.contains(&"mirv_movie_fps 60".to_string()))
    );
}

#[test]
fn an_agr_batch_routes_each_block_into_its_own_take_folder_and_makes_it() {
    let (jobs, cfg, drive) = build_agr_batch("agr_routes_blocks", crate::patch::CaptureMode::Agr);
    let blocks: Vec<&crate::patch::types::CaptureBlock> =
        jobs.iter().flat_map(|j| j.blocks.iter()).collect();
    let made: Vec<bool> = blocks.iter().map(|b| b.take_folder.is_dir()).collect();

    assert_eq!(blocks.len(), 2, "two separate highlights, two takes");
    assert_eq!(
        made,
        vec![true, true],
        "mirv_agr cannot make its own folder"
    );
    for block in &blocks {
        // The alias's relative path, resolved through the junction, is
        // exactly the planned take folder: drive 0's capture link points at
        // `<drive>/<session_id>`.
        let rel = agr_route_path(
            &drive_route(block.drive_index),
            &block.demo_name,
            block.block_index,
        );
        let via_junction = rel
            .strip_prefix(&format!("{}/", drive_route(0)))
            .expect("drive 0");
        assert_eq!(
            drive.join("session_agr").join(via_junction),
            block
                .take_folder
                .join(agr_file_name(&block.demo_name, block.block_index)),
        );
        assert!(
            cfg.contains(&format!(
                "; mirv_agr start {rel}; mirv_recordmovie_start\"\n"
            )),
            "{cfg}"
        );
    }
}

#[test]
fn a_frame_sequence_batch_makes_no_take_folders_of_its_own() {
    // HLAE's movie recorder makes them; an empty one made in advance would
    // only sit there looking like a take that captured nothing.
    let (jobs, ..) = build_agr_batch(
        "agr_seq_no_folders",
        crate::patch::CaptureMode::FrameSequence,
    );
    let made = jobs
        .iter()
        .flat_map(|j| j.blocks.iter())
        .any(|b| b.take_folder.exists());
    assert!(!made);
}

#[test]
fn an_agr_block_is_sized_as_an_agr_file_not_a_frame_sequence() {
    // 30 s at 300 fps: ~74 MB of AGR, against ~25 GB of 720p bitmaps. Sizing
    // an AGR batch like a frame sequence would refuse drives it fits on.
    let agr = crate::sys::disk::calculate_agr_bytes(300, 30.0);
    assert_eq!(agr, 8 * 1024 * 300 * 30);
    assert!(agr < 100 * 1024 * 1024);
    assert!(crate::sys::disk::calculate_raw_sequence_bytes(1280, 720, 300, 30.0) > 300 * agr);
}

#[test]
fn keep_game_behind_sets_stay_behind_and_never_the_speed() {
    let mut config = PatcherConfig::default();
    let commands = final_init_commands(&config);
    assert!(
        commands.contains(&format!("{STAY_BEHIND} 1")),
        "{commands:?}"
    );
    assert!(commands.contains(&format!("{RUN_IN_BACKGROUND} 1")));
    config.keep_game_behind = false;
    let commands = final_init_commands(&config);
    assert!(
        commands.contains(&format!("{STAY_BEHIND} 2")),
        "{commands:?}"
    );
    assert!(commands.contains(&format!("{RUN_IN_BACKGROUND} 1")));
}

#[test]
fn obs_mode_has_the_game_draw_at_twice_obs_capture_fps_with_vsync_off() {
    let mut config = PatcherConfig::default();
    config.capture_mode = crate::patch::CaptureMode::Obs;
    config.capture_fps = 300; // must not leak into fps_max — see below
    config.obs_capture_fps = 120;
    let commands = final_init_commands(&config);
    assert!(
        commands.iter().any(|c| c == "fps_override 1"),
        "expected fps_override 1, got: {commands:?}"
    );
    assert!(
        commands.iter().any(|c| c == "fps_max 240"),
        "expected fps_max 240 (twice obs_capture_fps, not capture_fps), got: {commands:?}"
    );
    assert!(
        commands.iter().any(|c| c == "gl_vsync 0"),
        "expected gl_vsync 0, got: {commands:?}"
    );
}

#[test]
fn obs_game_fps_max_stays_inside_the_engine_cap() {
    let mut config = PatcherConfig::default();
    config.obs_capture_fps = 60;
    assert_eq!(obs_game_fps_max(&config), 120);
    config.obs_capture_fps = 600;
    assert_eq!(obs_game_fps_max(&config), 1000);
    config.obs_capture_fps = 0;
    assert_eq!(obs_game_fps_max(&config), 120);
}

#[test]
fn frame_sequence_and_direct_to_video_never_touch_fps_max() {
    for mode in [
        crate::patch::CaptureMode::FrameSequence,
        crate::patch::CaptureMode::DirectToVideo,
    ] {
        let mut config = PatcherConfig::default();
        config.capture_mode = mode;
        config.capture_fps = 120;
        config.obs_capture_fps = 120;
        let commands = final_init_commands(&config);
        assert!(
            !commands
                .iter()
                .any(|c| c.starts_with("fps_override") || c.starts_with("fps_max")),
            "{mode:?} should not touch fps_override/fps_max, got: {commands:?}"
        );
    }
}

#[test]
fn the_pre_roll_floor_names_whichever_requirement_is_binding() {
    // With nothing else configured the audio resync sets the bar, since it
    // is the longest of the fixed terms.
    let mut config = mock_config();
    config.custom_commands.clear();
    let f = roll_floors(&config);
    assert_eq!(f.pre_roll, AUDIO_RESYNC_SECONDS);
    assert!(
        f.pre_roll_binding.contains("audio"),
        "{}",
        f.pre_roll_binding
    );
    assert_eq!(f.post_roll, 0.0, "nothing needs post-roll on its own");

    // A Scheduled Command further out than that takes over, because
    // anything beyond the real-time window fires during fast-forward.
    config.custom_commands = vec![crate::patch::CustomCommand {
        command: "mirv_movie_fps 500".to_string(),
        offset: 8.0,
        relation: CommandRelation::Before,
    }];
    let f = roll_floors(&config);
    assert_eq!(f.pre_roll, 8.0);
    assert!(
        f.pre_roll_binding.contains("Scheduled"),
        "{}",
        f.pre_roll_binding
    );

    // The start lead covers part of that distance, because the offset
    // anchors to the kill and recording starts a lead before it. The real
    // configuration this got wrong: a 10s command with a 5s start lead
    // needs only 5s of pre-roll, and warning at 10 was a false alarm.
    config.record_start_lead = 5.0;
    config.custom_commands[0].offset = 10.0;
    let f = roll_floors(&config);
    assert_eq!(
        f.scheduled_before, 5.0,
        "10s out, 5s of it covered by the lead"
    );
    assert_eq!(f.pre_roll, AUDIO_RESYNC_SECONDS.max(5.0));

    // And a lead longer than the offset leaves nothing for the pre-roll.
    config.record_start_lead = 12.0;
    let f = roll_floors(&config);
    assert_eq!(f.scheduled_before, 0.0, "never negative");

    // And an "After" command is the only thing that asks for post-roll.
    config.custom_commands = vec![crate::patch::CustomCommand {
        command: "echo done".to_string(),
        offset: 3.0,
        relation: CommandRelation::After,
    }];
    let f = roll_floors(&config);
    assert_eq!(f.post_roll, 3.0);
    assert_eq!(
        f.pre_roll, AUDIO_RESYNC_SECONDS,
        "an After command asks nothing of pre-roll"
    );
}

#[test]
fn turning_the_flush_off_drops_its_term_from_the_floor() {
    let mut config = mock_config();
    config.custom_commands.clear();

    config.decal_flush = true;
    assert_eq!(
        roll_floors(&config).flush_lead,
        crate::decals::DEFAULT_LEAD_SECONDS
    );

    config.decal_flush = false;
    assert_eq!(roll_floors(&config).flush_lead, 0.0);
}

#[test]
fn a_command_outside_the_real_time_window_is_flagged() {
    // Real time runs from the speed drop (pre-roll) to the end of the
    // post-roll. Either side of that the engine is at host_framerate 0.05.
    let (speed_drop, post_roll_end) = (1000, 2000);

    assert!(
        runs_during_fast_forward(999, speed_drop, post_roll_end),
        "before the speed drop"
    );
    assert!(
        runs_during_fast_forward(2001, speed_drop, post_roll_end),
        "after the post-roll"
    );
    assert!(
        !runs_during_fast_forward(1000, speed_drop, post_roll_end),
        "the drop itself"
    );
    assert!(
        !runs_during_fast_forward(1500, speed_drop, post_roll_end),
        "mid-clip"
    );
    assert!(
        !runs_during_fast_forward(2000, speed_drop, post_roll_end),
        "the last post-roll tick"
    );
}

#[test]
fn test_merged_block_records_through_the_absorbed_highlights_last_kill() {
    // Two highlights close enough to merge into one continuous recording.
    // The merge keeps the first streak's fields and only extends end_tick —
    // but the record-stop mark is derived from kills[end_index], so unless
    // the absorbed streak's final kill is carried over, recording stops at
    // the FIRST highlight's last kill and the merged-in one never lands in
    // the take at all (while still being reported as one captured block).
    let config = mock_config();
    let raw_streaks = vec![
        streak_with_kills(1000, 1200, &[1000, 1200]),
        streak_with_kills(1240, 1500, &[1240, 1500]),
    ];

    let (jobs, _) =
        build_batch_queue(raw_streaks, &config, &std::collections::HashMap::new()).unwrap();
    let job = &jobs[1];

    assert_eq!(
        job.streaks.len(),
        1,
        "the two highlights should merge into one block"
    );
    assert_eq!(job.blocks[0].source_streak_indices, vec![0, 1]);

    let record_stop = job
        .scheduled_commands
        .iter()
        .find(|(_, cmd)| cmd == "sys_record_stop")
        .map(|(tick, _)| *tick)
        .expect("merged block must schedule a record stop");

    assert!(
        record_stop >= 1500,
        "recording stopped at tick {} — before the merged-in highlight's last kill at 1500, \
         so that highlight was never actually captured",
        record_stop
    );
}

#[test]
fn test_demo_start_marker_carries_job_idx_total_and_clip_count() {
    // Two demos, one block each -> two real jobs (plus the primer at
    // jobs[0], which carries no DEMO_START of its own — see issue #98).
    let config = mock_config();
    let mut raw_streaks = vec![streak_with_kills(1000, 1200, &[1000, 1200])];
    let mut second_demo = streak_with_kills(1000, 1200, &[1000, 1200]);
    second_demo.source_demo = "demo2.dem".to_string();
    raw_streaks.push(second_demo);

    let (jobs, _) =
        build_batch_queue(raw_streaks, &config, &std::collections::HashMap::new()).unwrap();
    assert_eq!(jobs.len(), 3, "primer + one job per demo");
    assert!(
        jobs[0]
            .scheduled_commands
            .iter()
            .all(|(_, c)| !c.contains("DEMO_START")),
        "the primer plays no real demo and must not announce one"
    );

    for (job, expected_idx) in [(&jobs[1], 1), (&jobs[2], 2)] {
        let echo = job
            .scheduled_commands
            .iter()
            .find(|(_, c)| c.contains("DEMO_START"))
            .map(|(_, c)| c.clone())
            .unwrap_or_else(|| panic!("job {:?} has no DEMO_START echo", job.output_demo));
        assert!(
            echo.contains(&format!("DEMO_START {} 2 1", expected_idx)),
            "expected job idx {} of 2, 1 clip in {:?}",
            expected_idx,
            echo
        );
    }
}

#[test]
fn test_next_clip_marker_announces_clip_1_and_each_later_non_chained_clip() {
    // Two demos, two non-overlapping (non-chained) clips each -> NEXT_CLIP
    // for clip 1 alongside DEMO_START, NEXT_CLIP for clip 2 alongside the
    // Stage-4 FAST_FORWARD, and nothing after the last clip in the demo.
    let config = mock_config();
    let mut raw_streaks = vec![
        streak_with_kills(1000, 1200, &[1000, 1200]),
        streak_with_kills(5000, 5200, &[5000, 5200]),
    ];
    let mut second_demo = streak_with_kills(1000, 1200, &[1000, 1200]);
    second_demo.source_demo = "demo2.dem".to_string();
    let mut second_demo_b = streak_with_kills(5000, 5200, &[5000, 5200]);
    second_demo_b.source_demo = "demo2.dem".to_string();
    raw_streaks.push(second_demo);
    raw_streaks.push(second_demo_b);

    let (jobs, _) =
        build_batch_queue(raw_streaks, &config, &std::collections::HashMap::new()).unwrap();
    assert_eq!(jobs.len(), 3, "primer + one job per demo");

    for (job, expected_job_idx) in [(&jobs[1], 1), (&jobs[2], 2)] {
        let next_clip_echoes: Vec<&String> = job
            .scheduled_commands
            .iter()
            .filter(|(_, c)| c.contains("NEXT_CLIP"))
            .map(|(_, c)| c)
            .collect();
        assert_eq!(
            next_clip_echoes.len(),
            2,
            "expected one NEXT_CLIP for clip 1 and one for clip 2, got {:?}",
            next_clip_echoes
        );
        assert!(
            next_clip_echoes
                .iter()
                .any(|c| c.contains(&format!("NEXT_CLIP {} 2 1 2", expected_job_idx))),
            "missing clip-1-of-2 NEXT_CLIP for job {} in {:?}",
            expected_job_idx,
            next_clip_echoes
        );
        assert!(
            next_clip_echoes
                .iter()
                .any(|c| c.contains(&format!("NEXT_CLIP {} 2 2 2", expected_job_idx))),
            "missing clip-2-of-2 NEXT_CLIP for job {} in {:?}",
            expected_job_idx,
            next_clip_echoes
        );
    }
}

/// Ticks at which a given command is scheduled, in order.
fn ticks_for(job: &PatchJob, cmd: &str) -> Vec<i32> {
    job.scheduled_commands
        .iter()
        .filter(|(_, c)| c == cmd)
        .map(|(t, _)| *t)
        .collect()
}

#[test]
fn test_non_overlapping_recordings_stay_separate_takes() {
    // 40s apart at 100fps — far outside every window. Two independent
    // takes, each with its own fast-forward round trip.
    let config = mock_config();
    let raw_streaks = vec![
        streak_with_kills(1000, 1200, &[1000, 1200]),
        streak_with_kills(5000, 5200, &[5000, 5200]),
    ];

    let (jobs, _) =
        build_batch_queue(raw_streaks, &config, &std::collections::HashMap::new()).unwrap();
    let job = &jobs[1];

    assert_eq!(job.streaks.len(), 2, "should not merge");
    assert_eq!(job.blocks.len(), 2);
    assert_eq!(ticks_for(job, "sys_record_start").len(), 2);
    assert_eq!(ticks_for(job, "sys_record_stop").len(), 2);
    // Each block drops out of fast-forward for itself, and the first block
    // resumes it afterwards.
    assert_eq!(
        ticks_for(job, "sys_normal_speed").len(),
        6,
        "3-frame redundancy per block"
    );
    assert_eq!(ticks_for(job, "sys_sound").len(), 2);
}

#[test]
fn test_blocks_carry_the_record_bounds_the_decal_flush_keys_off() {
    // A block's start_tick/end_tick are the highlight's own bounds — not
    // the frames HLAE records between, which are computed separately in the
    // scheduling loop. The decal flush strips every decal outside a block's
    // recorded frames, so bounds that came back wrong (or as 0) would scrub
    // the very clip the pass exists to protect.
    let config = mock_config();
    let raw_streaks = vec![
        streak_with_kills(1000, 1200, &[1000, 1200]),
        streak_with_kills(5000, 5200, &[5000, 5200]),
    ];

    let (jobs, _) =
        build_batch_queue(raw_streaks, &config, &std::collections::HashMap::new()).unwrap();
    let job = &jobs[1];

    assert_eq!(job.blocks.len(), 2);

    // scheduled_commands is tick-sorted and the blocks don't overlap, so
    // the Nth start pairs with the Nth stop.
    let mut expected: Vec<(i32, i32)> = ticks_for(job, "sys_record_start")
        .into_iter()
        .zip(ticks_for(job, "sys_record_stop"))
        .collect();
    expected.sort_unstable();

    let mut reported: Vec<(i32, i32)> = job
        .blocks
        .iter()
        .map(|b| (b.record_start_tick, b.record_stop_tick))
        .collect();
    reported.sort_unstable();

    assert_eq!(
        reported, expected,
        "blocks must report the same frames the capture actually records between"
    );
    for b in &job.blocks {
        assert!(
            b.record_start_tick > 0 && b.record_stop_tick >= b.record_start_tick,
            "block {} has an unusable record window {}..{}",
            b.block_index,
            b.record_start_tick,
            b.record_stop_tick
        );
    }
}

/// A highlight as a real scan hands it over: `frame_times` stop at the end of
/// the demo's loading segment (31 frames here), the kills sit ~100k frames
/// in at ~468 frames a second, and each kill has its `viewdemo` time.
/// Numbers from `wsod25_grp5_h1_m00cat.dem`'s 3k on dod_harrington.
fn scanned_streak() -> CaptureStreak {
    let mut streak = streak_with_kills(104_320, 108_292, &[104_320, 108_292]);
    streak.total_demo_frames = 586_462;
    streak.demo_fps = 468.2;
    streak.viewdemo_times = vec![760.0, 769.33];
    streak.frame_times = std::sync::Arc::new((0..31).map(|i| 38.0 + i as f32 / 15.0).collect());
    streak
}

#[test]
fn test_blocks_carry_a_plan_of_the_recording_and_its_kills() {
    // The take checks (#1084) hold a captured video to this: how long the
    // recording should be, and where each kill falls in it, in seconds on
    // the clock the hook records on. A take of this block measured 19.33 s
    // (5799 frames at 300 fps): 5 s lead + 9.33 s of kills + 5 s trail.
    let mut config = mock_config();
    config.record_start_lead = 5.0;
    config.record_stop_trail = 5.0;
    let streak = scanned_streak();
    let mut arrays = std::collections::HashMap::new();
    arrays.insert(
        std::path::PathBuf::from("demo1.dem"),
        streak.frame_times.clone(),
    );

    let (jobs, _) = build_batch_queue(vec![streak], &config, &arrays).unwrap();
    let block = &jobs[1].blocks[0];
    let plan = block
        .plan
        .as_ref()
        .expect("a highlight with viewdemo times has a plan");

    assert!((plan.length_secs - 19.33).abs() < 0.01, "{plan:?}");
    assert_eq!(plan.kill_offsets_secs.len(), 2, "{plan:?}");
    assert!((plan.kill_offsets_secs[0] - 5.0).abs() < 0.01, "{plan:?}");
    assert!((plan.kill_offsets_secs[1] - 14.33).abs() < 0.01, "{plan:?}");
}

#[test]
fn test_a_plan_is_the_window_the_hook_batch_records() {
    // The plan and the hook's batch file read one clock, so the plan's
    // length is the time between the batch's own record start and stop.
    let mut config = mock_config();
    config.record_start_lead = 5.0;
    config.record_stop_trail = 5.0;
    let streak = scanned_streak();
    let streaks = vec![streak.clone()];
    let (jobs, _) =
        build_batch_queue(streaks.clone(), &config, &std::collections::HashMap::new()).unwrap();
    let plan = jobs[1].blocks[0].plan.clone().expect("a plan");
    let text = crate::patch::runtime_batch::batch_file(&jobs, &streaks, false).unwrap();
    let at = |command: &str| -> f64 {
        text.lines()
            .find(|l| l.ends_with(command))
            .and_then(|l| l.split('\t').nth(1))
            .and_then(|t| t.parse().ok())
            .unwrap_or_else(|| panic!("no {command} in {text}"))
    };
    let scheduled = at("sys_record_stop") - at("sys_record_start");
    assert!(
        (plan.length_secs - scheduled).abs() < 0.002,
        "plan {plan:?}, batch {scheduled}"
    );
}

/// The seconds between the hook batch's `AUDIO_SYNC` echo and its
/// `sys_record_start`: the lead-in an OBS recording holds (#2357).
fn batch_lead_in_secs(jobs: &[PatchJob], streaks: &[CaptureStreak]) -> f64 {
    let text = crate::patch::runtime_batch::batch_file(jobs, streaks, false).unwrap();
    let at = |found: &dyn Fn(&str) -> bool| -> f64 {
        text.lines()
            .find(|l| found(l))
            .and_then(|l| l.split('\t').nth(1))
            .and_then(|t| t.parse().ok())
            .unwrap_or_else(|| panic!("not found in {text}"))
    };
    at(&|l| l.ends_with("sys_record_start")) - at(&|l| l.contains("AUDIO_SYNC - Tick"))
}

#[test]
fn test_an_obs_plan_holds_the_lead_in_from_its_audio_sync() {
    // OBS starts recording on AUDIO_SYNC, a second ahead of the record
    // start, so the take's video is that much longer than the window and
    // the plan says so; the length check called good takes a second long.
    let mut config = mock_config();
    config.record_start_lead = 5.0;
    config.record_stop_trail = 5.0;
    config.capture_mode = crate::patch::CaptureMode::Obs;
    let streaks = vec![scanned_streak()];
    let (jobs, _) =
        build_batch_queue(streaks.clone(), &config, &std::collections::HashMap::new()).unwrap();
    let plan = jobs[1].blocks[0].plan.clone().expect("a plan");
    let lead = batch_lead_in_secs(&jobs, &streaks);
    assert!((lead - 1.0).abs() < 0.01, "batch lead-in {lead}");
    assert!(
        (plan.lead_secs.unwrap() - lead).abs() < 0.002,
        "plan {plan:?}, batch {lead}"
    );
    assert!((plan.video_length_secs() - (plan.length_secs + lead)).abs() < 0.002);
}

#[test]
fn test_an_old_obs_plan_is_given_the_lead_in_the_builder_gives_its_take() {
    // An OBS take captured before plans held a lead-in is checked with the
    // pre-roll up to `OBS_LEAD_SECS` (#2357): the lead this batch's own
    // AUDIO_SYNC gives, at a usual pre-roll and one under a second.
    use crate::hlcr::take_plan::{OBS_LEAD_SECS, with_old_obs_lead};
    assert_eq!(OBS_LEAD_SECS, f64::from(timing::SOUND_FLUSH_LEAD_SECONDS));
    for pre_roll in [4.0_f32, 0.5] {
        let mut config = mock_config();
        config.record_start_lead = 5.0;
        config.record_stop_trail = 5.0;
        config.pre_roll_seconds = pre_roll;
        config.capture_mode = crate::patch::CaptureMode::Obs;
        let streaks = vec![scanned_streak()];
        let (jobs, _) =
            build_batch_queue(streaks.clone(), &config, &std::collections::HashMap::new()).unwrap();
        let plan = jobs[1].blocks[0].plan.clone().expect("a plan");
        let lead = batch_lead_in_secs(&jobs, &streaks);
        let old = crate::hlcr::take_plan::TakePlan {
            lead_secs: None,
            ..plan.clone()
        };
        let given = with_old_obs_lead(old, "obs", f64::from(config.pre_roll_seconds));
        assert!(
            (given.lead_secs.unwrap() - lead).abs() < 0.002,
            "pre-roll {pre_roll}: given {given:?}, batch {lead}"
        );
        assert!((given.video_length_secs() - plan.video_length_secs()).abs() < 0.002);
    }
}

#[test]
fn test_a_frame_sequence_plan_has_no_lead_in() {
    // HLAE starts on START_RECORD: its video is the window, AUDIO_SYNC or not.
    let mut config = mock_config();
    config.record_start_lead = 5.0;
    config.record_stop_trail = 5.0;
    let (jobs, _) = build_batch_queue(
        vec![scanned_streak()],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    let plan = jobs[1].blocks[0].plan.clone().expect("a plan");
    assert_eq!(plan.lead_secs, None, "{plan:?}");
}

#[test]
fn test_an_obs_take_clamped_at_the_demo_start_records_a_lead_of_zero() {
    // A first kill 2 s into the demo: the 5 s start lead and the sound flush
    // both clamp to its first frame, so OBS starts recording on the record
    // start and the video holds no lead-in. The plan says so, a lead of
    // zero, which must survive the take's file and not be read as a plan
    // written before #2357, given a second it doesn't have and warned short.
    let mut config = mock_config();
    config.capture_mode = crate::patch::CaptureMode::Obs;
    config.record_start_lead = 5.0;
    config.record_stop_trail = 5.0;
    config.pre_roll_seconds = 4.0;
    let mut streak = streak_with_kills(200, 200, &[200]);
    streak.viewdemo_times = vec![2.0];
    let (jobs, _) =
        build_batch_queue(vec![streak], &config, &std::collections::HashMap::new()).unwrap();
    let block = &jobs[1].blocks[0];
    assert_eq!(block.record_start_tick, 0, "clamped to the demo's start");
    let plan = block.plan.clone().expect("a plan");
    assert_eq!(plan.lead_secs, Some(0.0), "{plan:?}");

    let take = Scratch::new("builder_obs_take_clamped_at_demo_start");
    let meta = crate::hlcr::take_meta::SessionMeta {
        plan: Some(plan.clone()),
        settings: Some(crate::hlcr::take_settings::CaptureSettings {
            mode: crate::patch::CaptureMode::Obs.to_str_id().to_string(),
            fps: 120,
            before: config.pre_roll_seconds,
            ..Default::default()
        }),
        ..crate::hlcr::take_meta::SessionMeta::new("s", 120)
    };
    crate::hlcr::take_meta::write(take.path(), &meta).unwrap();
    let (checked, _) = crate::hlcr::take_checks::recorded_plan(take.path());
    let checked = checked.expect("the plan read back");
    // The take is the 7 s record window, no more: no Length finding at its
    // span (a second more is past the 0.7 s slack).
    let frames = (plan.length_secs * 120.0).round() as u64;
    assert_eq!(frames, 840, "{plan:?}");
    let found =
        crate::hlcr::take_checks::plan_findings(Some(&checked), Some(120.0), Some(frames), None);
    assert!(found.is_empty(), "{found:?}");
    assert_eq!(checked, plan);
}

/// Each take's lead-in in the hook batch, in order: the seconds from each
/// `AUDIO_SYNC` echo to the `sys_record_start` after it (#2357).
fn batch_lead_ins_secs(jobs: &[PatchJob], streaks: &[CaptureStreak]) -> Vec<f64> {
    let text = crate::patch::runtime_batch::batch_file(jobs, streaks, false).unwrap();
    let mut sync = None;
    let mut leads = Vec::new();
    for line in text.lines() {
        let Some(at) = line.split('\t').nth(1).and_then(|t| t.parse::<f64>().ok()) else {
            continue;
        };
        if line.contains("AUDIO_SYNC - Tick") {
            sync = Some(at);
        } else if line.ends_with("sys_record_start") {
            let from = sync
                .take()
                .unwrap_or_else(|| panic!("no AUDIO_SYNC before {line}"));
            leads.push(at - from);
        }
    }
    leads
}

/// The lead-in every block's plan holds, in block order.
fn plan_leads_secs(job: &PatchJob) -> Vec<f64> {
    job.blocks
        .iter()
        .map(|b| {
            b.plan
                .as_ref()
                .expect("a plan")
                .lead_secs
                .expect("an OBS lead")
        })
        .collect()
}

#[test]
fn test_a_chained_obs_take_holds_the_lead_in_from_its_own_audio_sync() {
    // A chained take has no speed drop and no sound flush, but OBS still
    // starts it on its own AUDIO_SYNC (#1169), so its plan holds that lead.
    // Setup as obs_mode_starts_a_chained_clip_on_its_own_audio_sync.
    let mut config = mock_config();
    config.capture_mode = crate::patch::CaptureMode::Obs;
    config.pre_roll_seconds = 2.0;
    config.post_roll_seconds = 0.6;
    let mut first = streak_with_kills(1000, 1200, &[1000, 1200]);
    first.viewdemo_times = vec![10.0, 12.0];
    let mut second = streak_with_kills(1450, 1650, &[1450, 1650]);
    second.viewdemo_times = vec![14.5, 16.5];
    let streaks = vec![first, second];
    let (jobs, _) =
        build_batch_queue(streaks.clone(), &config, &std::collections::HashMap::new()).unwrap();
    let job = &jobs[1];
    assert_eq!(job.blocks.len(), 2, "two takes");
    assert_eq!(
        ticks_for(job, "sys_sound").len(),
        1,
        "the second is chained"
    );
    let planned = plan_leads_secs(job);
    let scheduled = batch_lead_ins_secs(&jobs, &streaks);
    assert_eq!(scheduled.len(), 2, "{scheduled:?}");
    for (plan, batch) in planned.iter().zip(&scheduled) {
        assert!((plan - 1.0).abs() < 0.01, "plans {planned:?}");
        assert!(
            (plan - batch).abs() < 0.002,
            "plans {planned:?}, batch {scheduled:?}"
        );
    }
}

#[test]
fn test_a_pre_roll_under_a_second_gives_its_own_shorter_lead_in() {
    // The sound flush, and so OBS's start, is min(pre-roll, 1 s) ahead of
    // the record start (#1109): a 0.4 s pre-roll leads in by 0.4 s.
    let mut config = mock_config();
    config.capture_mode = crate::patch::CaptureMode::Obs;
    config.record_start_lead = 5.0;
    config.record_stop_trail = 5.0;
    config.pre_roll_seconds = 0.4;
    let streaks = vec![scanned_streak()];
    let (jobs, _) =
        build_batch_queue(streaks.clone(), &config, &std::collections::HashMap::new()).unwrap();
    let planned = plan_leads_secs(&jobs[1]);
    let scheduled = batch_lead_ins_secs(&jobs, &streaks);
    assert_eq!(planned.len(), 1);
    assert!((planned[0] - 0.4).abs() < 0.01, "plan {planned:?}");
    assert!(
        (planned[0] - scheduled[0]).abs() < 0.002,
        "plan {planned:?}, batch {scheduled:?}"
    );
}

#[test]
fn test_a_sound_flush_clamped_at_the_demos_start_gives_a_shorter_lead_in() {
    // A kill 2.5 s in with a 2 s start lead: the record start is 0.5 s in,
    // so the flush a second ahead of it is clamped to the demo's first tick
    // and the take leads in by 0.5 s, not 1 s.
    let mut config = mock_config();
    config.capture_mode = crate::patch::CaptureMode::Obs;
    config.record_start_lead = 2.0;
    let mut streak = streak_with_kills(250, 450, &[250, 450]);
    streak.viewdemo_times = vec![2.5, 4.5];
    let streaks = vec![streak];
    let (jobs, _) =
        build_batch_queue(streaks.clone(), &config, &std::collections::HashMap::new()).unwrap();
    let job = &jobs[1];
    let syncs = audio_sync_ticks(job);
    assert_eq!(syncs, vec![0], "the flush is clamped to the demo's start");
    // The hook batch starts OBS on the AUDIO_SYNC at the demo's start and
    // the window 0.5 s later, at its own time, as planned.
    let planned = plan_leads_secs(job);
    assert_eq!(planned.len(), 1);
    assert!((planned[0] - 0.5).abs() < 0.01, "plan {planned:?}");
    // The video the plan expects is what the batch records: from the
    // AUDIO_SYNC at the demo's start to the record stop, 4.5 s.
    let text = crate::patch::runtime_batch::batch_file(&jobs, &streaks, false).unwrap();
    let at = |command: &str| -> f64 {
        text.lines()
            .find(|l| l.contains(command))
            .and_then(|l| l.split('\t').nth(1))
            .and_then(|t| t.parse().ok())
            .unwrap_or_else(|| panic!("no {command} in {text}"))
    };
    let lead_in = at("sys_record_start") - at("AUDIO_SYNC - Tick");
    assert!((lead_in - planned[0]).abs() < 0.002, "batch {text}");
    let recorded = at("sys_record_stop") - at("AUDIO_SYNC - Tick");
    assert!((recorded - 4.5).abs() < 0.002, "batch {text}");
    let plan = job.blocks[0].plan.as_ref().expect("a plan");
    assert!(
        (plan.video_length_secs() - recorded).abs() < 0.002,
        "plan {plan:?}, batch {recorded}"
    );
}

#[test]
fn test_a_highlight_without_viewdemo_times_has_blocks_without_a_plan() {
    let config = mock_config();
    let streak = streak_with_kills(1000, 1200, &[1000, 1200]);
    let (jobs, _) =
        build_batch_queue(vec![streak], &config, &std::collections::HashMap::new()).unwrap();
    assert!(jobs[1].blocks[0].plan.is_none());
}

#[test]
fn test_decal_flush_pins_the_ring_once_at_demo_load_and_never_again() {
    // r_decals bounds how far the rotating decal index may travel before it
    // wraps; it evicts nothing. Setting it a second time, lower, strands
    // every decal above the new limit permanently — so exactly one command
    // may own it, and it has to land at demo load.
    let mut config = mock_config();
    config.decal_ring_limit = 128;

    let (jobs, _) = build_batch_queue(
        vec![streak_with_kills(1000, 1200, &[1000, 1200])],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    let job = &jobs[1];

    assert_eq!(
        job.init_commands
            .iter()
            .filter(|c| c.starts_with("r_decals"))
            .count(),
        1,
        "exactly one command may own the ring: {:?}",
        job.init_commands
    );
    assert_eq!(
        job.init_commands.last().map(String::as_str),
        Some("r_decals 128"),
        "and it has to land at demo load: {:?}",
        job.init_commands
    );
    assert!(
        !job.scheduled_commands
            .iter()
            .any(|(_, c)| c.starts_with("r_decals")),
        "r_decals must never be touched mid-demo — that is what strands decals"
    );
}

#[test]
fn test_an_init_command_owns_the_ring_and_is_not_pinned_over() {
    // The sweep is sized to the ring, so the two are one number and
    // r_decals is where the engine reads it. Appending a second value could
    // only overrule what was asked for, with nothing on screen to show it:
    // the capture would run a ring the user did not choose, swept correctly
    // for a size they did not ask for.
    let mut config = mock_config();
    config.decal_ring_limit = 128;
    config.init_commands = vec!["r_decals 512".to_string()];

    let (jobs, _) = build_batch_queue(
        vec![streak_with_kills(1000, 1200, &[1000, 1200])],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();

    let pins: Vec<&String> = jobs[1]
        .init_commands
        .iter()
        .filter(|c| c.starts_with("r_decals"))
        .collect();
    assert_eq!(
        pins,
        vec![&"r_decals 512".to_string()],
        "the user's own line is the pin: {:?}",
        jobs[1].init_commands
    );
}

#[test]
fn test_decals_switched_off_entirely_is_left_alone() {
    // r_decals 0 means no decals at all. There is no ring to turn and
    // nothing to clear, so the flush has no work and no business pinning
    // the cvar back up to a value that would start collecting them.
    let mut config = mock_config();
    config.init_commands = vec!["r_decals 0".to_string()];

    let (jobs, _) = build_batch_queue(
        vec![streak_with_kills(1000, 1200, &[1000, 1200])],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();

    assert_eq!(
        jobs[1]
            .init_commands
            .iter()
            .filter(|c| c.starts_with("r_decals"))
            .count(),
        1,
        "the user's r_decals 0 must survive untouched: {:?}",
        jobs[1].init_commands
    );
}

#[test]
fn test_decal_flush_disabled_leaves_r_decals_untouched() {
    let mut config = mock_config();
    config.decal_flush = false;

    let (jobs, _) = build_batch_queue(
        vec![streak_with_kills(1000, 1200, &[1000, 1200])],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();

    assert!(
        !jobs[1]
            .init_commands
            .iter()
            .any(|c| c.starts_with("r_decals")),
        "with the flush off the pipeline must not touch the cvar at all"
    );
}

#[test]
fn test_a_maximum_ring_sweep_stops_pinning_the_cvar() {
    // r_decals is clamped to MAX_RENDER_DECALS, so a sweep that size turns
    // a full revolution whatever the cvar is. Pinning then buys nothing and
    // costs the precondition the rest of the design works around — that
    // nothing else may set r_decals.
    let mut config = mock_config();
    config.decal_ring_limit = crate::decals::MAX_RENDER_DECALS;

    let (jobs, _) = build_batch_queue(
        vec![streak_with_kills(1000, 1200, &[1000, 1200])],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();

    assert!(
        !jobs[1]
            .init_commands
            .iter()
            .any(|c| c.starts_with("r_decals")),
        "a maximum sweep must leave the cvar alone: {:?}",
        jobs[1].init_commands
    );
}

/// As `mock_config`, with a `config.cfg` in the game folder so the config
/// scan sees exactly what the test put there and nothing else.
///
/// The tag is fixed rather than counted: scans are cached per folder, so a
/// case has to name its own folder to be sure of what it is reading.
fn mock_config_with_game_cfg(tag: &str, cfg_body: &str) -> PatcherConfig {
    let config = mock_config_in(&format!("ring_{}", tag));
    let cfg = std::path::Path::new(&config.game_path)
        .parent()
        .expect("game folder")
        .join("dod")
        .join("config.cfg");
    if cfg_body.is_empty() {
        let _ = std::fs::remove_file(&cfg);
    } else {
        std::fs::write(&cfg, cfg_body).expect("config.cfg");
    }
    config
}

/// The `r_decals` lines in `commands`, in order.
fn r_decals_lines(commands: &[String]) -> Vec<&str> {
    commands
        .iter()
        .map(String::as_str)
        .filter(|c| c.starts_with("r_decals "))
        .collect()
}

#[test]
fn test_a_game_configs_r_decals_zero_is_sent_again_after_the_demo_loads() {
    // A config's `r_decals 0` is not silently pinned away to the maximum: it
    // follows the same config precedence mirv_fov has, and a resulting 0 is
    // reported as its own fact (`decal_flush_is_noop` /
    // `prepare_flushed_source`'s own zero-check). Loading the demo sets
    // r_decals to mp_decals, though, so the 0 only holds because the job sends
    // it again after the demo loads (#2057).
    let mut config = mock_config_with_game_cfg("zero", "r_decals 0\nfps_max 999\n");
    config.decal_ring_limit = crate::decals::MAX_RENDER_DECALS;

    let (jobs, _) = build_batch_queue(
        vec![streak_with_kills(1000, 1200, &[1000, 1200])],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();

    assert_eq!(
        r_decals_lines(&jobs[1].init_commands),
        ["r_decals 0"],
        "the config's own 0, sent once: {:?}",
        jobs[1].init_commands
    );
    assert_eq!(
        crate::game_config::ring_limit(&config),
        0,
        "and ring_limit agrees"
    );
}

#[test]
fn test_a_nonzero_game_config_value_is_sent_again_after_the_demo_loads() {
    // Loading the demo sets r_decals to mp_decals, so the config's line alone
    // is not the ring during capture: the job sends the config's value
    // after the demo loads, and the flush is sized to it (#2057).
    let config = mock_config_with_game_cfg("nonzero", "r_decals 512\n");
    // decal_ring_limit stays at its default (256): if the config's value
    // were being ignored in favor of it, the pin would read 256, not 512.

    let (jobs, _) = build_batch_queue(
        vec![streak_with_kills(1000, 1200, &[1000, 1200])],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();

    assert_eq!(
        r_decals_lines(&jobs[1].init_commands),
        ["r_decals 512"],
        "the config's value, not Studio's default: {:?}",
        jobs[1].init_commands
    );
    assert_eq!(crate::game_config::ring_limit(&config), 512);
}

#[test]
fn test_a_maximum_ring_leaves_the_cvar_alone_when_no_config_touches_it() {
    // The other half of the rule, against a game folder proven empty rather
    // than one that merely happens to be.
    let mut config = mock_config_with_game_cfg("clean", "");
    config.decal_ring_limit = crate::decals::MAX_RENDER_DECALS;

    let (jobs, _) = build_batch_queue(
        vec![streak_with_kills(1000, 1200, &[1000, 1200])],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();

    assert!(
        !jobs[1]
            .init_commands
            .iter()
            .any(|c| c.starts_with("r_decals")),
        "nothing else sets the cvar, so the pin buys nothing: {:?}",
        jobs[1].init_commands
    );
}

#[test]
fn test_a_config_never_overrides_what_init_commands_state() {
    // The config only decides whether the pin is worth spending. It is
    // never adopted as a value — `init_commands` stays the authority, and a
    // stated maximum is still the user's own line and still the pin.
    let mut config = mock_config_with_game_cfg("stated", "r_decals 0\n");
    config.decal_ring_limit = 256;
    config.init_commands = vec!["r_decals 4096".to_string()];

    let (jobs, _) = build_batch_queue(
        vec![streak_with_kills(1000, 1200, &[1000, 1200])],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();

    let pins: Vec<&String> = jobs[1]
        .init_commands
        .iter()
        .filter(|c| c.starts_with("r_decals"))
        .collect();
    assert_eq!(
        pins,
        vec![&"r_decals 4096".to_string()],
        "exactly the stated line, appended once"
    );
}

#[test]
fn test_anything_below_the_maximum_still_pins() {
    // Below the ceiling the sweep only covers the ring it was sized for, so
    // the cvar has to be held there or the sweep under-clears.
    let mut config = mock_config();
    config.decal_ring_limit = crate::decals::MAX_RENDER_DECALS - 1;

    let (jobs, _) = build_batch_queue(
        vec![streak_with_kills(1000, 1200, &[1000, 1200])],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();

    assert_eq!(
        jobs[1].init_commands.last().map(String::as_str),
        Some("r_decals 4095")
    );
}

#[test]
fn test_colliding_rolls_keep_separate_takes_without_fast_forwarding_between() {
    // Recordings are 2s apart (200 ticks @ 100fps): clear of the 0.5s
    // separation guard so they stay two takes, but inside the 2.6s the
    // pre-roll and post-roll need, so the fast-forward round trip between
    // them can't fit and is dropped instead of collapsing the two
    // highlights into one clip full of dead air.
    let mut config = mock_config();
    config.pre_roll_seconds = 2.0;
    config.post_roll_seconds = 0.6;
    let raw_streaks = vec![
        streak_with_kills(1000, 1200, &[1000, 1200]),
        streak_with_kills(1400, 1600, &[1400, 1600]),
    ];

    let (jobs, _) =
        build_batch_queue(raw_streaks, &config, &std::collections::HashMap::new()).unwrap();
    let job = &jobs[1];

    assert_eq!(
        job.streaks.len(),
        2,
        "recordings don't overlap, so don't merge"
    );
    assert_eq!(job.blocks.len(), 2);
    assert_eq!(job.blocks[0].source_streak_indices, vec![0]);
    assert_eq!(job.blocks[1].source_streak_indices, vec![1]);

    // Both clips still get their own recording.
    assert_eq!(ticks_for(job, "sys_record_start").len(), 2);
    assert_eq!(ticks_for(job, "sys_record_stop").len(), 2);

    // But only the first block exits fast-forward, and nothing re-enters it
    // between the two — playback simply stays at normal speed across the gap.
    assert_eq!(
        ticks_for(job, "sys_normal_speed").len(),
        3,
        "only the first block should drop out of fast-forward"
    );
    assert_eq!(
        ticks_for(job, "sys_sound").len(),
        1,
        "no fast-forward before the second clip means no audio to flush"
    );
    let fast_forwards = ticks_for(job, "sys_fast_forward");
    let record_stops = ticks_for(job, "sys_record_stop");
    assert!(
        !fast_forwards
            .iter()
            .any(|&t| t > record_stops[0] && t < record_stops[1]),
        "fast-forward must not be scheduled between the two takes, got {:?}",
        fast_forwards
    );
}

/// Ticks of the `AUDIO_SYNC` echoes, the marker OBS starts each take on.
fn audio_sync_ticks(job: &PatchJob) -> Vec<i32> {
    job.scheduled_commands
        .iter()
        .filter(|(_, c)| c.starts_with("echo") && c.contains("AUDIO_SYNC - Tick"))
        .map(|(t, _)| *t)
        .collect()
}

#[test]
fn obs_mode_starts_a_chained_clip_on_its_own_audio_sync() {
    // #1169: 2.5 s between the recordings (250 ticks @ 100 fps), past OBS's
    // 2 s take separation so they stay two takes, inside the 2.6 s of rolls
    // so the second is chained. OBS records each take from its AUDIO_SYNC,
    // so the chained one needs its own, after the first take stopped, and
    // without a sound flush that would cut the sound playing on.
    let mut config = mock_config();
    config.capture_mode = crate::patch::CaptureMode::Obs;
    config.pre_roll_seconds = 2.0;
    config.post_roll_seconds = 0.6;
    let raw_streaks = vec![
        streak_with_kills(1000, 1200, &[1000, 1200]),
        streak_with_kills(1450, 1650, &[1450, 1650]),
    ];
    let (jobs, _) =
        build_batch_queue(raw_streaks, &config, &std::collections::HashMap::new()).unwrap();
    let job = &jobs[1];
    assert_eq!(job.blocks.len(), 2, "two takes");
    let syncs = audio_sync_ticks(job);
    let starts = ticks_for(job, "sys_record_start");
    let stops = ticks_for(job, "sys_record_stop");
    assert!(
        !ticks_for(job, "sys_fast_forward")
            .iter()
            .any(|&t| t > stops[0] && t < starts[1]),
        "chained: no fast-forward between them"
    );
    assert_eq!(syncs.len(), 2, "one AUDIO_SYNC a take: {syncs:?}");
    assert!(syncs[0] < starts[0]);
    assert!(
        stops[0] < syncs[1] && syncs[1] < starts[1],
        "the chained take's AUDIO_SYNC between the first's stop and its own start: \
         stop {stops:?}, sync {syncs:?}, start {starts:?}"
    );
    assert_eq!(
        ticks_for(job, "sys_sound").len(),
        1,
        "no sound flush for the chained take"
    );

    // HLAE's modes start on sys_record_start: no AUDIO_SYNC for a chained
    // take there, as before.
    config.capture_mode = crate::patch::CaptureMode::DirectToVideo;
    let raw_streaks = vec![
        streak_with_kills(1000, 1200, &[1000, 1200]),
        streak_with_kills(1450, 1650, &[1450, 1650]),
    ];
    let (jobs, _) =
        build_batch_queue(raw_streaks, &config, &std::collections::HashMap::new()).unwrap();
    assert_eq!(jobs[1].blocks.len(), 2);
    assert_eq!(audio_sync_ticks(&jobs[1]).len(), 1);
}

#[test]
fn test_takes_too_close_together_are_merged_rather_than_restarted() {
    // Only 0.4s (40 ticks @ 100fps) between one recording stopping and the
    // next starting — under MIN_TAKE_SEPARATION_SECONDS (0.5s), so they merge
    // instead of a restart HLAE would start late, losing frames (#9).
    let config = mock_config();
    let raw_streaks = vec![
        streak_with_kills(1000, 1200, &[1000, 1200]),
        streak_with_kills(1240, 1400, &[1240, 1400]),
    ];

    let (jobs, _) =
        build_batch_queue(raw_streaks, &config, &std::collections::HashMap::new()).unwrap();
    let job = &jobs[1];

    assert_eq!(job.streaks.len(), 1, "too close to be separate takes");
    assert_eq!(job.blocks[0].source_streak_indices, vec![0, 1]);
    assert_eq!(ticks_for(job, "sys_record_start").len(), 1);
    assert_eq!(ticks_for(job, "sys_record_stop").len(), 1);
}

#[test]
fn test_takes_just_past_the_separation_stay_separate() {
    // 0.6s (60 ticks @ 100fps) between takes: past the 0.5s guard, so two
    // takes. HLAE lost nothing restarting 0.5s after a stop (#9).
    let config = mock_config();
    let raw_streaks = vec![
        streak_with_kills(1000, 1200, &[1000, 1200]),
        streak_with_kills(1260, 1400, &[1260, 1400]),
    ];

    let (jobs, _) =
        build_batch_queue(raw_streaks, &config, &std::collections::HashMap::new()).unwrap();
    let job = &jobs[1];

    assert_eq!(job.streaks.len(), 2, "far enough apart for two takes");
    assert_eq!(job.blocks[0].source_streak_indices, vec![0]);
    assert_eq!(job.blocks[1].source_streak_indices, vec![1]);
    assert_eq!(ticks_for(job, "sys_record_start").len(), 2);
    assert_eq!(ticks_for(job, "sys_record_stop").len(), 2);
}

#[test]
fn test_blocks_merge_only_when_padding_closes_the_gap() {
    // 100-tick gap between blocks. No padding: stays separate.
    assert!(!blocks_merge(1000, 1100, 0, 0));
    // Pre-roll alone reaches back far enough.
    assert!(blocks_merge(1000, 1100, 100, 0));
    // Post-roll alone reaches forward far enough.
    assert!(blocks_merge(1000, 1100, 0, 100));
    // Split across both, summing to exactly the gap — boundary is inclusive.
    assert!(blocks_merge(1000, 1100, 60, 40));
    // One tick short.
    assert!(!blocks_merge(1000, 1100, 60, 39));
}

#[test]
fn test_blocks_merge_clamps_negative_adjusted_start() {
    // A highlight near tick 0 with a large pre-roll must clamp at 0 rather
    // than going negative and merging with something it doesn't touch.
    assert!(blocks_merge(0, 50, 500, 0));
    assert!(!blocks_merge(-100, 50, 500, 0));
}

#[test]
fn test_ffd_allocation_succeeds_where_arrival_order_would_strand_a_block() {
    // Two drives: only drive 0 (capacity 7) is big enough for the size-7
    // block; drive 1 tops out at 6. In arrival order (7 is block 1, not
    // first), naive first-fit would let the size-3 block (block 0) land on
    // drive 0 first, leaving only 4 free there — too little for the size-7
    // block, which drive 1 could never fit either. FFD places the size-7
    // block first (while drive 0 is still empty), so both other blocks can
    // still find room afterward.
    let block_estimates = vec![3u64, 7u64, 2u64];
    let mut drive_free = vec![7u64, 6u64];
    let mut active_drive_idx = 0usize;

    let assignments = allocate_blocks_first_fit_decreasing(
        &block_estimates,
        &[0, 1],
        &mut drive_free,
        &mut active_drive_idx,
        0,
    )
    .expect("FFD should find a placement that naive arrival-order first-fit would miss");

    assert_eq!(assignments.len(), 3);
    let drive_of = |block: usize| assignments.iter().find(|(b, _)| *b == block).unwrap().1;

    // The size-7 block must land on drive 0 — it's the only drive with room for it.
    assert_eq!(drive_of(1), 0);
    assert_eq!(drive_free[0], 0); // 7 - 7 exactly consumed
    assert_eq!(drive_free[1], 6 - 3 - 2); // blocks 0 and 2 backfilled drive 1
}

#[test]
fn test_ffd_allocation_fails_when_no_drive_has_room() {
    let block_estimates = vec![10u64];
    let mut drive_free = vec![5u64, 5u64];
    let mut active_drive_idx = 0usize;

    let result = allocate_blocks_first_fit_decreasing(
        &block_estimates,
        &[0, 1],
        &mut drive_free,
        &mut active_drive_idx,
        0,
    );

    assert_eq!(result, Err(0));
}

/// #774: two capture folders on one drive share its free space. With room
/// for one block, the second block must not land on the other folder as if
/// the drive's space were there twice.
#[test]
fn test_ffd_two_folders_on_one_drive_share_one_budget() {
    let block_estimates = vec![10u64, 10u64];
    let mut volume_free = vec![15u64];
    let mut active_drive_idx = 0usize;

    let result = allocate_blocks_first_fit_decreasing(
        &block_estimates,
        &[0, 0],
        &mut volume_free,
        &mut active_drive_idx,
        0,
    );

    assert_eq!(result, Err(1));
}

/// #774, through the planner: `group_by_volume` maps two folders on one
/// drive to one budget, so the allocator sees the drive's space once.
#[cfg(windows)]
#[test]
fn test_two_capture_folders_on_one_drive_get_one_block_of_room() {
    let dirs = vec![
        std::path::PathBuf::from(r"C:\a"),
        std::path::PathBuf::from(r"C:\b"),
    ];
    let (volume_of_drive, mut volume_free) = crate::sys::disk::group_by_volume(&dirs, |_| Some(15));
    let mut active_drive_idx = 0usize;

    let result = allocate_blocks_first_fit_decreasing(
        &[10, 10],
        &volume_of_drive,
        &mut volume_free,
        &mut active_drive_idx,
        0,
    );

    assert_eq!(result, Err(1));
    assert_eq!(volume_free, vec![5]);
}

/// A regression guard for #198's fix -- `workspace_guard_drop_actually_
/// removes_chain_demos_when_auto_clear_is_on` above already covers the
/// enabled case; this is the one combination it doesn't, and the reason
/// `remove_file_retrying` is called through `auto_clear_temp_demos &&
/// !save_local_patched_copy` rather than unconditionally.
#[test]
fn dropping_the_workspace_guard_keeps_demos_when_a_local_copy_was_requested() {
    let root = Scratch::new("workspace_guard_keep");
    let dod = root.join("dod");
    std::fs::create_dir_all(&dod).unwrap();
    std::fs::write(dod.join("dodstudio_primer.dem"), b"x").unwrap();
    std::fs::write(dod.join("dodstudio_chain_01.dem"), b"x").unwrap();

    {
        let _guard = WorkspaceGuard {
            session_junction: root.join("session_junction"),
            exit_trigger: root.join("exit_trigger"),
            pool_junctions: vec![],
            route_junctions: vec![],
            scratch: crate::shared::paths::ScratchClear {
                auto_clear_temp_demos: true,
                save_local_patched_copy: true,
                ..Default::default()
            },
        };
    }

    assert!(dod.join("dodstudio_primer.dem").exists());
    assert!(dod.join("dodstudio_chain_01.dem").exists());

    let _ = std::fs::remove_dir_all(&root);
}

/// An HLTV highlight puts the camera on its player at the start and at every
/// drop back to real time, and locks it there; a POV highlight does neither
/// (#247).
#[test]
fn an_hltv_highlight_points_the_camera_at_its_player() {
    let mut config = PatcherConfig::default();
    let temp_game_path = Scratch::new("test_mock_hltv_247");
    std::fs::create_dir_all(temp_game_path.join("dod")).expect("Failed to create dummy dod dir");
    config.game_path = temp_game_path.to_string_lossy().to_string();
    config.primary_media_dir = Some(temp_game_path.to_path_buf());
    let streak = |start: i32, spectated: bool| CaptureStreak {
        start_tick: start,
        end_tick: start,
        source_demo: "demo1.dem".to_string(),
        target_player: Some("Player".to_string()),
        kill_count: 1,
        timeline_string: String::new(),
        duration_string: String::new(),
        player_index: 6,
        kills: vec![(start, start as f32 / 100.0, "Kar".to_string())],
        start_index: 0,
        end_index: 0,
        total_demo_frames: 20_000,
        demo_fps: 100.0,
        viewdemo_times: Vec::new(),
        frame_times: std::sync::Arc::new(Vec::new()),
        match_start_tick: None,
        source_key: None,
        spectated,
        steam_id: None,
        recorded_this_demo: false,
        status: Default::default(),
        headshots: Vec::new(),
    };

    let (jobs, _) = build_batch_queue(
        vec![streak(5000, true), streak(12_000, true)],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    let job = jobs.iter().find(|j| !j.blocks.is_empty()).unwrap();
    let targets = job
        .scheduled_commands
        .iter()
        .filter(|(_, c)| c == "ds_spec_target 7")
        .count();
    // The start, and the drop back to real time before each of the two clips.
    assert_eq!(targets, 3, "{:?}", job.scheduled_commands);
    assert!(job.init_commands.iter().any(|c| c == "ds_spec_lock 1"));
    // First person, each time the camera is pointed.
    let in_eye = job
        .scheduled_commands
        .iter()
        .filter(|(_, c)| c == "spec_mode 4")
        .count();
    assert_eq!(in_eye, 3, "{:?}", job.scheduled_commands);

    let (jobs, _) = build_batch_queue(
        vec![streak(5000, false)],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    let job = jobs.iter().find(|j| !j.blocks.is_empty()).unwrap();
    assert!(
        !job.scheduled_commands
            .iter()
            .any(|(_, c)| c.starts_with("ds_spec") || c.starts_with("spec_mode"))
    );
    assert!(!job.init_commands.iter().any(|c| c.starts_with("ds_spec")));
}

#[test]
fn the_batch_estimate_bills_each_highlight_and_never_under_counts_a_merge() {
    let mut config = PatcherConfig::default();
    config.resolution_width = 100;
    config.resolution_height = 100;
    config.capture_fps = 10;
    let streak = |start, end| CaptureStreak {
        start_tick: start,
        end_tick: end,
        source_demo: "demo1.dem".to_string(),
        target_player: None,
        kill_count: 3,
        timeline_string: String::new(),
        duration_string: String::new(),
        player_index: 0,
        kills: Vec::new(),
        start_index: 0,
        end_index: 2,
        total_demo_frames: 3000,
        demo_fps: 100.0,
        viewdemo_times: Vec::new(),
        frame_times: std::sync::Arc::new(Vec::new()),
        match_start_tick: None,
        source_key: None,
        spectated: false,
        steam_id: None,
        recorded_this_demo: false,
        status: Default::default(),
        headshots: Vec::new(),
    };
    // Two seconds each at 100 ticks a second.
    let streaks = vec![streak(1000, 1200), streak(1100, 1300)];
    let one = crate::sys::disk::calculate_raw_sequence_bytes(100, 100, 10, 2.0);
    let total = |s: &[CaptureStreak]| {
        estimate_batch_capture_blocks(s, &config)
            .iter()
            .sum::<u64>()
    };
    assert_eq!(total(&streaks), 2 * one);
    // The two overlap and merge into one three-second block, which needs less.
    let merged = crate::sys::disk::calculate_raw_sequence_bytes(100, 100, 10, 3.0);
    assert!(merged <= total(&streaks));
    assert_eq!(total(&[]), 0);

    // Per drive (#716): the two that merge are one block, billed at both
    // estimates; one far later, and another player's, are blocks of their own.
    assert_eq!(
        estimate_batch_capture_blocks(&streaks, &config),
        vec![2 * one]
    );
    // Another player is another job: `build_batch_queue` groups by the
    // player's name, and the estimate now asks the same planner.
    let mut other_player = streak(1000, 1200);
    other_player.player_index = 1;
    other_player.target_player = Some("Nifty".to_string());
    let spread = vec![
        streak(2500, 2700),
        streak(1000, 1200),
        other_player,
        streak(1100, 1300),
    ];
    let mut blocks = estimate_batch_capture_blocks(&spread, &config);
    blocks.sort_unstable();
    assert_eq!(blocks, vec![one, one, 2 * one]);
    assert!(estimate_batch_capture_blocks(&[], &config).is_empty());
}

#[test]
fn a_batch_with_no_room_is_refused_in_plain_words() {
    let gib = 1_073_741_824;
    let message = no_room_message(31 * gib, 22 * gib, None);
    assert_eq!(
        message,
        "Not enough free space on any capture drive for this batch: a clip needs 31.0 GB free on one drive, and the most any one has is 22.0 GB."
    );
}

/// #1430: when a capture folder is on the Windows drive, the refusal says the
/// drive counts only above "Keep free on the Windows drive".
#[test]
fn a_refusal_with_a_capture_folder_on_the_windows_drive_names_the_setting() {
    let gib = 1_073_741_824;
    let message = no_room_message(31 * gib, 22 * gib, Some(50 * gib));
    assert!(
        message.starts_with("Not enough free space on any capture drive"),
        "{message}"
    );
    assert!(
        message.ends_with(&crate::messages::windows_drive::kept_free_note(50 * gib)),
        "{message}"
    );
}

#[test]
fn a_direct_to_video_take_is_billed_as_compressed_video_not_raw_frames() {
    use crate::patch::types::{CaptureCodec, CaptureMode};
    // #1096: a real 2560x1440 Ut Video take was 12.1 GB where raw frames
    // billed 30.9 GB.
    let raw = crate::sys::disk::calculate_raw_sequence_bytes(2560, 1440, 300, 10.0);
    let video = crate::sys::disk::calculate_lossless_video_bytes(2560, 1440, 300, 10.0);
    assert_eq!(video * 3, raw * 2);
    assert!(video > 13_005_270_518, "above the measured take");

    let mut config = PatcherConfig::default();
    config.resolution_width = 100;
    config.resolution_height = 100;
    config.capture_fps = 10;
    let streak = CaptureStreak {
        start_tick: 1000,
        end_tick: 1200,
        source_demo: "demo1.dem".to_string(),
        target_player: None,
        kill_count: 1,
        timeline_string: String::new(),
        duration_string: String::new(),
        player_index: 0,
        kills: Vec::new(),
        start_index: 0,
        end_index: 0,
        total_demo_frames: 3000,
        demo_fps: 100.0,
        viewdemo_times: Vec::new(),
        frame_times: std::sync::Arc::new(Vec::new()),
        match_start_tick: None,
        source_key: None,
        spectated: false,
        steam_id: None,
        recorded_this_demo: false,
        status: Default::default(),
        headshots: Vec::new(),
    };
    let bill = |config: &PatcherConfig| block_byte_estimate(config, &streak, 100.0);
    let frames = bill(&config);
    config.capture_mode = CaptureMode::DirectToVideo;
    for codec in [
        CaptureCodec::UtVideo,
        CaptureCodec::Ffv1,
        CaptureCodec::X264Lossless,
    ] {
        config.ffmpeg_capture_codec = codec;
        assert_eq!(bill(&config) * 3, frames * 2, "{codec:?}");
    }
    config.ffmpeg_capture_codec = CaptureCodec::RawVideo;
    assert_eq!(bill(&config), frames);
}

#[test]
fn an_obs_take_is_billed_by_its_quality_setting_not_as_raw_frames() {
    use crate::patch::{CaptureMode, ObsRecordingQuality as Q};
    // #1096: one clip of a few seconds. The figures are pinned in
    // studio/src/capture_estimate.test.js too, so the Capture tab and the
    // backend stay in step.
    assert_eq!(
        crate::sys::disk::calculate_obs_bytes(Q::Standard, 2560, 1440, 120, 10.0),
        633_333_334
    );
    // A bigger picture or a faster capture scales it up, a smaller one does not shrink it.
    assert_eq!(
        crate::sys::disk::calculate_obs_bytes(Q::Standard, 3840, 2160, 240, 10.0),
        2_850_000_000
    );
    assert_eq!(
        crate::sys::disk::calculate_obs_bytes(Q::Standard, 1280, 720, 60, 10.0),
        633_333_334
    );
    // Above the largest take measured per quality (MB a minute, #1060).
    for (quality, measured) in [
        (Q::Small, 1_900u64),
        (Q::Standard, 3_170),
        (Q::High, 4_740),
        (Q::Max, 5_720),
        (Q::ObsSimple, 3_340),
    ] {
        let minute = crate::sys::disk::calculate_obs_bytes(quality, 2560, 1440, 120, 60.0);
        assert!(minute > measured * 1_000_000, "{quality:?}");
        assert!(
            minute < measured * 1_000_000 * 5 / 4,
            "{quality:?} within 25%"
        );
    }

    let mut config = PatcherConfig::default();
    config.capture_mode = CaptureMode::Obs;
    config.obs.recording_quality = Q::Standard;
    config.resolution_width = 2560;
    config.resolution_height = 1440;
    config.obs_capture_fps = 120;
    config.capture_fps = 300;
    let streak = CaptureStreak {
        start_tick: 1000,
        end_tick: 1200,
        source_demo: "demo1.dem".to_string(),
        target_player: None,
        kill_count: 1,
        timeline_string: String::new(),
        duration_string: String::new(),
        player_index: 0,
        kills: Vec::new(),
        start_index: 0,
        end_index: 0,
        total_demo_frames: 3000,
        demo_fps: 100.0,
        viewdemo_times: Vec::new(),
        frame_times: std::sync::Arc::new(Vec::new()),
        match_start_tick: None,
        source_key: None,
        spectated: false,
        steam_id: None,
        recorded_this_demo: false,
        status: Default::default(),
        headshots: Vec::new(),
    };
    let secs = config.calculate_total_capture_duration(2.0);
    let billed = block_byte_estimate(&config, &streak, 100.0);
    assert_eq!(
        billed,
        crate::sys::disk::calculate_obs_bytes(Q::Standard, 2560, 1440, 120, secs)
    );
    let raw = crate::sys::disk::calculate_raw_sequence_bytes(2560, 1440, 300, secs);
    assert!(
        billed * 10 < raw,
        "not billed as raw frames at the capture fps"
    );
    config.obs.recording_quality = Q::Max;
    assert!(block_byte_estimate(&config, &streak, 100.0) > billed);
}

/// #1613: a block is priced at 0 bytes only when it records nothing: a
/// one-kill highlight with Start Lead and Stop Trail both 0 starts and stops
/// recording on the same tick. Render While Capturing then checks its room
/// for the drive's headroom alone, which covers the frame or two such a
/// clip can write, and its take teaches the size model nothing.
#[test]
fn a_block_that_records_no_time_is_priced_at_nothing() {
    let mut config = PatcherConfig::default();
    config.record_start_lead = 0.0;
    config.record_stop_trail = 0.0;
    config.resolution_width = 2560;
    config.resolution_height = 1440;
    let streak = CaptureStreak {
        start_tick: 1000,
        end_tick: 1000,
        source_demo: "demo1.dem".to_string(),
        target_player: None,
        kill_count: 1,
        timeline_string: String::new(),
        duration_string: String::new(),
        player_index: 0,
        kills: Vec::new(),
        start_index: 0,
        end_index: 0,
        total_demo_frames: 3000,
        demo_fps: 100.0,
        viewdemo_times: Vec::new(),
        frame_times: std::sync::Arc::new(Vec::new()),
        match_start_tick: None,
        source_key: None,
        spectated: false,
        steam_id: None,
        recorded_this_demo: false,
        status: Default::default(),
        headshots: Vec::new(),
    };
    assert_eq!(config.calculate_total_capture_duration(0.0), 0.0);
    assert_eq!(block_byte_estimate(&config, &streak, 100.0), 0);
    // Any lead or trail prices it above nothing.
    config.record_stop_trail = 0.1;
    assert!(block_byte_estimate(&config, &streak, 100.0) > 0);
}

// ── Fast-forwarded gaps between kills (#831) ─────────────────────────────

fn fast_forward_gaps(config: &mut PatcherConfig) {
    config.kill_gaps.mode = crate::patch::types::KillGapMode::FastForward;
    config.kill_gaps.over_seconds = 8.0;
    config.kill_gaps.speed = 4.0;
}

fn ramp_commands(job: &PatchJob) -> Vec<(i32, &str)> {
    job.scheduled_commands
        .iter()
        .filter(|(_, c)| c == kill_gaps::RAMP_ON || c == kill_gaps::RAMP_OFF)
        .map(|(t, c)| (*t, c.as_str()))
        .collect()
}

#[test]
fn a_long_gap_inside_a_clip_is_scheduled_as_a_ramp_when_gaps_fast_forward() {
    let mut config = mock_config();
    fast_forward_gaps(&mut config);
    // Kills at 10 s and 30 s (100 fps, no frame times).
    let streaks = vec![streak_with_kills(1000, 3000, &[1000, 3000])];
    let (jobs, _) = build_batch_queue(streaks, &config, &std::collections::HashMap::new()).unwrap();
    let job = jobs.iter().find(|j| !j.blocks.is_empty()).unwrap();
    assert_eq!(
        ramp_commands(job),
        vec![(1200, "sys_ramp_on"), (2600, "sys_ramp_off")]
    );
    assert_eq!(job.blocks[0].ramped_gaps, 1);
    let helper = std::fs::read_to_string(
        std::path::Path::new(&config.game_path)
            .parent()
            .unwrap()
            .join("dod")
            .join("dodstudio_helper.cfg"),
    )
    .unwrap();
    assert!(
        helper.contains("alias sys_ramp_on \"dem_speed 4\""),
        "{helper}"
    );
}

#[test]
fn a_gap_speed_past_the_games_fastest_is_captured_and_planned_at_4x() {
    // A settings file from when the setting took up to 16x.
    for (set, played) in [(2.0, 2.0), (4.0, 4.0), (8.0, 4.0), (16.0, 4.0)] {
        let mut config = mock_config();
        fast_forward_gaps(&mut config);
        config.kill_gaps.speed = set;
        assert_eq!(config.kill_gaps.ramp_speed(), Some(played), "set to {set}x");
        let ramp_on = format!("alias sys_ramp_on \"dem_speed {played}\"");
        let aliases = super::speed::ramp_alias_lines(&config);
        assert!(aliases.contains(&ramp_on), "set to {set}x: {aliases}");
        let (jobs, _) = build_batch_queue(
            vec![scanned_streak()],
            &config,
            &std::collections::HashMap::new(),
        )
        .unwrap();
        let plan = jobs[1].blocks[0].plan.as_ref().expect("a plan");
        assert_eq!(plan.sped_up.len(), 1, "set to {set}x: {plan:?}");
        assert_eq!(plan.sped_up[0].speed, f64::from(played), "set to {set}x");
    }
}

#[test]
fn gaps_are_kept_by_default() {
    let config = mock_config();
    let streaks = vec![streak_with_kills(1000, 3000, &[1000, 3000])];
    let (jobs, _) = build_batch_queue(streaks, &config, &std::collections::HashMap::new()).unwrap();
    let job = jobs.iter().find(|j| !j.blocks.is_empty()).unwrap();
    assert!(ramp_commands(job).is_empty());
    assert_eq!(job.blocks[0].ramped_gaps, 0);
}

#[test]
fn the_gap_between_two_highlights_merged_into_one_take_ramps_too() {
    let mut config = mock_config();
    fast_forward_gaps(&mut config);
    config.record_start_lead = 5.0;
    config.record_stop_trail = 5.0;
    // 10 s apart: the two takes' 5 s lead and trail overlap, so one take.
    let streaks = vec![
        streak_with_kills(1000, 1000, &[1000]),
        streak_with_kills(2000, 2000, &[2000]),
    ];
    let (jobs, _) = build_batch_queue(streaks, &config, &std::collections::HashMap::new()).unwrap();
    let job = jobs.iter().find(|j| !j.blocks.is_empty()).unwrap();
    assert_eq!(job.blocks.len(), 1);
    assert_eq!(
        ramp_commands(job),
        vec![(1200, "sys_ramp_on"), (1600, "sys_ramp_off")]
    );
}

#[test]
fn a_fast_forwarded_take_is_planned_as_long_as_its_video_and_its_kills_where_they_land() {
    // The take checks (#1084) hold the video to its plan: with the gap at 4x
    // the video is shorter than the record window, and the second kill
    // earlier in it. scanned_streak's kills are 9.33 s apart, so the ramp
    // runs 2 s after the first to 4 s before the second: 3.33 s that play in
    // 0.83 s, 2.5 s saved.
    let mut config = mock_config();
    fast_forward_gaps(&mut config);
    config.record_start_lead = 5.0;
    config.record_stop_trail = 5.0;
    let (jobs, _) = build_batch_queue(
        vec![scanned_streak()],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    let block = &jobs[1].blocks[0];
    assert_eq!(block.ramped_gaps, 1);
    let plan = block.plan.as_ref().expect("a plan");
    assert!((plan.length_secs - 19.33).abs() < 0.01, "{plan:?}");
    assert!((plan.video_length_secs() - 16.83).abs() < 0.01, "{plan:?}");
    let second_kill = plan.video_secs(plan.kill_offsets_secs[1]);
    assert!((second_kill - 11.83).abs() < 0.01, "{plan:?}");
}

#[test]
fn a_fast_forwarded_takes_plan_speeds_up_what_the_hook_batch_schedules() {
    // The plan's sped-up stretch and the batch file's ramp read one clock.
    let mut config = mock_config();
    fast_forward_gaps(&mut config);
    config.record_start_lead = 5.0;
    config.record_stop_trail = 5.0;
    let streaks = vec![scanned_streak()];
    let (jobs, _) =
        build_batch_queue(streaks.clone(), &config, &std::collections::HashMap::new()).unwrap();
    let plan = jobs[1].blocks[0].plan.clone().expect("a plan");
    let text = crate::patch::runtime_batch::batch_file(&jobs, &streaks, false).unwrap();
    let at = |command: &str| -> f64 {
        text.lines()
            .find(|l| l.ends_with(command))
            .and_then(|l| l.split('\t').nth(1))
            .and_then(|t| t.parse().ok())
            .unwrap_or_else(|| panic!("no {command} in {text}"))
    };
    let start = at("sys_record_start");
    let stretch = plan.sped_up[0];
    assert!((stretch.from_secs - (at("sys_ramp_on") - start)).abs() < 0.002);
    assert!((stretch.to_secs - (at("sys_ramp_off") - start)).abs() < 0.002);
    assert_eq!(stretch.speed, 4.0);
}

#[test]
fn a_patched_batch_plans_its_takes_at_real_time() {
    let mut config = mock_config();
    fast_forward_gaps(&mut config);
    let (mut jobs, _) = build_batch_queue(
        vec![scanned_streak()],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    assert_eq!(kill_gaps::keep_gaps(&mut jobs), 1);
    let plan = jobs[1].blocks[0].plan.as_ref().expect("a plan");
    assert!(plan.sped_up.is_empty());
    assert!((plan.video_length_secs() - plan.length_secs).abs() < 1e-9);
}

#[test]
fn a_patched_obs_batch_keeps_its_takes_lead_in() {
    // A patched batch: the gaps are kept at real time, but OBS still
    // starts each take on its AUDIO_SYNC, so the plan keeps its lead (#2357).
    let mut config = mock_config();
    fast_forward_gaps(&mut config);
    config.capture_mode = crate::patch::CaptureMode::Obs;
    config.record_start_lead = 5.0;
    config.record_stop_trail = 5.0;
    let (mut jobs, _) = build_batch_queue(
        vec![scanned_streak()],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    let before = jobs[1].blocks[0].plan.clone().expect("a plan");
    assert!(!before.sped_up.is_empty(), "{before:?}");
    assert_eq!(kill_gaps::keep_gaps(&mut jobs), 1);
    let plan = jobs[1].blocks[0].plan.as_ref().expect("a plan");
    assert!(plan.sped_up.is_empty(), "{plan:?}");
    assert!((plan.lead_secs.unwrap() - 1.0).abs() < 0.01, "{plan:?}");
    assert_eq!(plan.lead_secs, before.lead_secs);
    assert!((plan.video_length_secs() - (plan.length_secs + plan.lead_secs.unwrap())).abs() < 1e-9);
}

#[test]
fn a_take_of_merged_highlights_plans_every_kill_it_records() {
    // The merge keeps only an absorbed highlight's last kill in the block's
    // own list; the plan checks the kills before it too.
    let mut config = mock_config();
    config.record_start_lead = 5.0;
    config.record_stop_trail = 5.0;
    let mut first = streak_with_kills(1000, 1000, &[1000]);
    first.viewdemo_times = vec![110.0];
    let mut second = streak_with_kills(1500, 2000, &[1500, 1800, 2000]);
    second.viewdemo_times = vec![115.0, 118.0, 120.0];
    let (jobs, _) = build_batch_queue(
        vec![first, second],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    let job = jobs.iter().find(|j| !j.blocks.is_empty()).unwrap();
    assert_eq!(job.blocks.len(), 1);
    let plan = job.blocks[0].plan.as_ref().expect("a plan");
    assert_eq!(plan.kill_offsets_secs.len(), 4, "{plan:?}");
}

// -- Pins on build_batch_queue's phases before the split (#1177) ---------

/// One HLTV demo, two clips far apart, with a Scheduled Command before each:
/// the whole schedule, in order, as a capture plays it.
fn two_clip_hltv_job() -> PatchJob {
    let mut config = mock_config();
    config.custom_commands = vec![crate::patch::CustomCommand {
        command: "echo early".to_string(),
        offset: 0.5,
        relation: CommandRelation::Before,
    }];
    let mut first = streak_with_kills(1000, 1200, &[1000, 1200]);
    let mut second = streak_with_kills(5000, 5200, &[5000, 5200]);
    for s in [&mut first, &mut second] {
        s.spectated = true;
        s.player_index = 3;
        s.total_demo_frames = 8000;
    }
    let (jobs, _) = build_batch_queue(
        vec![first, second],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    jobs.into_iter().find(|j| !j.blocks.is_empty()).unwrap()
}

/// Every command and its place in the order: the stable sort by tick keeps
/// each tick's commands in the order they were added, and the engine runs
/// them in that order.
#[test]
fn a_two_clip_hltv_demo_schedules_every_stage_in_this_order() {
    let echo = |s: &str| format!("echo \"[dod-studio] {s}\"");
    let expected: Vec<(i32, String)> = vec![
        (0, echo("BREADCRUMB - Tick 0")),
        (300, "sys_fast_forward".into()),
        (300, "spec_mode 4".into()),
        (300, "ds_spec_target 4".into()),
        (300, echo("DEMO_START 1 1 2")),
        (300, echo("NEXT_CLIP 1 1 1 2")),
        (800, "spec_mode 4".into()),
        (800, "ds_spec_target 4".into()),
        (800, "sys_normal_speed".into()),
        (800, echo("SPEED_FLUSH - Tick 800")),
        (801, "sys_normal_speed".into()),
        (802, "sys_normal_speed".into()),
        (900, "sys_sound".into()),
        (900, echo("AUDIO_SYNC - Tick 900")),
        (950, echo("CUSTOM_CMD1_BEFORE - Tick 950")),
        (950, "echo early".into()),
        (1000, "dodstudio_chain_01_route_0".into()),
        (1000, "sys_record_start".into()),
        (1000, echo("START_RECORD - Tick 1000")),
        (1050, echo("BREADCRUMB - Tick 1050")),
        (1100, echo("BREADCRUMB - Tick 1100")),
        (1150, echo("BREADCRUMB - Tick 1150")),
        (1200, "sys_record_stop".into()),
        (1200, echo("STOP_RECORD - Tick 1200")),
        (1260, "sys_fast_forward".into()),
        (1260, echo("FAST_FORWARD - Tick 1260")),
        (1260, echo("NEXT_CLIP 1 1 2 2")),
        (4800, "spec_mode 4".into()),
        (4800, "ds_spec_target 4".into()),
        (4800, "sys_normal_speed".into()),
        (4800, echo("SPEED_FLUSH - Tick 4800")),
        (4801, "sys_normal_speed".into()),
        (4802, "sys_normal_speed".into()),
        (4900, "sys_sound".into()),
        (4900, echo("AUDIO_SYNC - Tick 4900")),
        (4950, echo("CUSTOM_CMD1_BEFORE - Tick 4950")),
        (4950, "echo early".into()),
        (5000, "dodstudio_chain_01_route_1".into()),
        (5000, "sys_record_start".into()),
        (5000, echo("START_RECORD - Tick 5000")),
        (5000, echo("BREADCRUMB - Tick 5000")),
        (5050, echo("BREADCRUMB - Tick 5050")),
        (5100, echo("BREADCRUMB - Tick 5100")),
        (5150, echo("BREADCRUMB - Tick 5150")),
        (5200, "sys_record_stop".into()),
        (5200, echo("STOP_RECORD - Tick 5200")),
        (5260, "sys_fast_forward".into()),
        (5260, echo("FAST_FORWARD - Tick 5260")),
        (5260, echo("BATCH_COMPLETE")),
        (5261, "dodstudio_chain_01_next".into()),
    ];
    assert_eq!(two_clip_hltv_job().scheduled_commands, expected);
}

#[test]
fn director_events_label_each_highlight_and_mark_the_match_start_and_demo_end_in_tick_order() {
    let mut config = mock_config();
    config.custom_commands.clear();
    let mut first = streak_with_kills(5000, 5200, &[5000, 5200]);
    first.timeline_string = "0:50 - 0:52".to_string();
    let mut second = streak_with_kills(1000, 1100, &[1000, 1050, 1100]);
    second.timeline_string = "0:10 - 0:11".to_string();
    for s in [&mut first, &mut second] {
        s.total_demo_frames = 8000;
        s.match_start_tick = Some(2000);
    }
    let (jobs, _) = build_batch_queue(
        vec![first, second],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    let job = jobs.iter().find(|j| !j.blocks.is_empty()).unwrap();
    // Labels number the highlights in tick order, not the order passed in;
    // the match start comes from the first highlight.
    assert_eq!(
        job.director_events,
        vec![
            (1000, "#1: 3 kills: 0:10 - 0:11".to_string()),
            (2000, "echo [dod-studio] MATCH_START".to_string()),
            (5000, "#2: 2 kills: 0:50 - 0:52".to_string()),
            (8000, "echo [dod-studio] DEMO_END".to_string()),
        ]
    );
}

#[test]
fn breadcrumbs_echo_from_tick_0_every_interval_short_of_the_demo_end() {
    let config = mock_config();
    let mut streak = streak_with_kills(1000, 1200, &[1000, 1200]);
    streak.total_demo_frames = 2 * crate::patch::BREADCRUMB_INTERVAL_TICKS + 1;
    let (jobs, _) =
        build_batch_queue(vec![streak], &config, &std::collections::HashMap::new()).unwrap();
    let crumbs: Vec<i32> = jobs[1]
        .scheduled_commands
        .iter()
        .filter(|(_, c)| c.contains("BREADCRUMB"))
        .map(|(t, _)| *t)
        .collect();
    let step = crate::patch::BREADCRUMB_INTERVAL_TICKS;
    // The clip's own come on top.
    assert_eq!(crumbs, vec![0, 1050, 1100, 1150, step, 2 * step]);
}

/// The breadcrumbs inside a clip come twice a second by the demo's average
/// rate and never outside it, one a tick, and each fits a demo's 64-byte
/// command frame. A batch the hook runs gets none.
#[test]
fn a_clip_has_a_breadcrumb_every_half_second_between_its_start_and_stop() {
    let config = mock_config();
    let mut streak = streak_with_kills(4700, 5700, &[4700, 5700]);
    streak.total_demo_frames = 20_000;
    let (jobs, _) = build_batch_queue(
        vec![streak.clone()],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    let job = &jobs[1];
    let fps = streak.demo_fps;
    let block = &job.blocks[0];
    let (start, stop) = (block.record_start_tick, block.record_stop_tick);
    let crumbs: Vec<i32> = job
        .scheduled_commands
        .iter()
        .filter(|(tick, c)| c.contains("BREADCRUMB") && (start..=stop).contains(tick))
        .inspect(|(_, c)| assert!(c.len() < crate::patch::CMD_FRAME_SIZE, "{c}"))
        .map(|(tick, _)| *tick)
        .collect();
    let half_second = (fps * crate::patch::CLIP_BREADCRUMB_SECS) as i32;
    let marks = [vec![start], crumbs.clone(), vec![stop]].concat();
    assert!(crumbs.len() >= 15, "{crumbs:?}");
    for pair in marks.windows(2) {
        let apart = pair[1] - pair[0];
        assert!((1..=half_second).contains(&apart), "{marks:?}");
    }
    let outside = job
        .scheduled_commands
        .iter()
        .filter(|(tick, c)| c.contains("BREADCRUMB") && !(start..=stop).contains(tick));
    let step = crate::patch::BREADCRUMB_INTERVAL_TICKS;
    assert!(outside.into_iter().all(|(tick, _)| tick % step == 0));
    let longest = format!("echo \"[dod-studio] BREADCRUMB - Tick {}\"", i32::MAX);
    assert!(longest.len() < crate::patch::CMD_FRAME_SIZE);
}

#[test]
fn the_last_demo_completes_the_batch_and_hands_over_to_the_capture_done_alias() {
    let config = mock_config();
    let mut second_demo = streak_with_kills(3000, 3200, &[3000, 3200]);
    second_demo.source_demo = "demo2.dem".to_string();
    let (jobs, _) = build_batch_queue(
        vec![streak_with_kills(1000, 1200, &[1000, 1200]), second_demo],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    let root = config.primary_media_dir.clone().unwrap();
    let cfg = std::fs::read_to_string(root.join("dod").join("dodstudio_helper.cfg")).unwrap();
    assert!(
        cfg.contains("alias dodstudio_chain_01_next \"playdemo dodstudio_chain_02\"\n"),
        "{cfg}"
    );
    assert!(
        cfg.contains("alias dodstudio_chain_02_next \"sys_capture_done_path\"\n"),
        "{cfg}"
    );

    // An earlier demo moves on at its last post-roll end, with no BATCH_COMPLETE.
    let first = &jobs[1];
    let post_roll_end = *ticks_for(first, "sys_fast_forward").last().unwrap();
    assert_eq!(
        ticks_for(first, "dodstudio_chain_01_next"),
        vec![post_roll_end]
    );
    assert!(
        !first
            .scheduled_commands
            .iter()
            .any(|(_, c)| c.contains("BATCH_COMPLETE"))
    );

    // The last waits one tick per BATCH_COMPLETE echo after its post-roll end.
    let last = &jobs[2];
    let post_roll_end = *ticks_for(last, "sys_fast_forward").last().unwrap();
    let complete: Vec<i32> = last
        .scheduled_commands
        .iter()
        .filter(|(_, c)| c.contains("BATCH_COMPLETE"))
        .map(|(t, _)| *t)
        .collect();
    assert_eq!(complete.first(), Some(&post_roll_end));
    assert_eq!(
        ticks_for(last, "dodstudio_chain_02_next"),
        vec![post_roll_end + complete.len() as i32]
    );
}

#[test]
fn a_post_roll_past_the_demo_end_stops_five_frames_short_of_it() {
    let config = mock_config();
    let mut streak = streak_with_kills(1000, 1200, &[1000, 1200]);
    // The post-roll would run to 1260; the demo ends at 1262.
    streak.total_demo_frames = 1262;
    let (jobs, _) =
        build_batch_queue(vec![streak], &config, &std::collections::HashMap::new()).unwrap();
    let job = &jobs[1];
    let exit_frame = 1262 - 5;
    assert_eq!(ticks_for(job, "sys_record_stop"), vec![1200]);
    assert_eq!(
        ticks_for(job, "sys_fast_forward").last(),
        Some(&exit_frame),
        "the post-roll ends at the exit frame"
    );
    // Cut short, the hand-over waits for no BATCH_COMPLETE echo.
    assert_eq!(ticks_for(job, "dodstudio_chain_01_next"), vec![exit_frame]);
}

#[test]
fn a_scheduled_command_landing_on_a_stage_tick_runs_one_tick_after_it() {
    let mut config = mock_config();
    config.record_start_lead = 1.0;
    config.record_stop_trail = 1.0;
    // Exactly the record start's and record stop's offsets.
    config.custom_commands = vec![
        crate::patch::CustomCommand {
            command: "echo on_start".to_string(),
            offset: 1.0,
            relation: CommandRelation::Before,
        },
        crate::patch::CustomCommand {
            command: "echo on_stop".to_string(),
            offset: 1.0,
            relation: CommandRelation::After,
        },
    ];
    let (jobs, _) = build_batch_queue(
        vec![streak_with_kills(3000, 3200, &[3000, 3200])],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    let job = &jobs[1];
    assert_eq!(ticks_for(job, "sys_record_start"), vec![2900]);
    assert_eq!(ticks_for(job, "sys_record_stop"), vec![3300]);
    assert_eq!(ticks_for(job, "echo on_start"), vec![2901]);
    assert_eq!(ticks_for(job, "echo on_stop"), vec![3301]);
    for marker in [
        "CUSTOM_CMD1_BEFORE - Tick 2901",
        "CUSTOM_CMD2_AFTER - Tick 3301",
    ] {
        assert!(
            job.scheduled_commands
                .iter()
                .any(|(_, c)| c.contains(marker)),
            "{marker} missing"
        );
    }
}

/// A clip a Scheduled Command's activity-log note is asked for: one of its
/// demo's two, in the first of two demos of a patched batch with the shipped
/// rolls (Start Lead, Stop Trail and Pre-roll 5 s, Post-roll 1 s).
#[derive(Clone, Copy)]
struct NotedClip {
    kill: i32,
    clip_index: usize,
    job_index: usize,
    demo_frames: i32,
    /// The demo's other clip's kill.
    other_kill: Option<i32>,
    /// The last clip runs straight on from the first.
    chained: bool,
}

/// The first (`clip_index` 0) or the last (1) clip of the first demo, its
/// kill at `kill`.
fn noted_clip(kill: i32, clip_index: usize) -> NotedClip {
    NotedClip {
        kill,
        clip_index,
        job_index: 0,
        demo_frames: 30_000,
        other_kill: None,
        chained: false,
    }
}

/// The activity-log note on `command` for `clip`.
fn note_on(
    (command, offset, relation): (&str, f32, CommandRelation),
    clip: NotedClip,
) -> Option<String> {
    let mut config = mock_config();
    config.hook_runs_batch = false;
    config.initial_delay = 3.0;
    config.pre_roll_seconds = 5.0;
    config.record_start_lead = 5.0;
    config.record_stop_trail = 5.0;
    config.post_roll_seconds = 1.0;
    let mut streak = streak_with_kills(clip.kill, clip.kill, &[clip.kill]);
    streak.total_demo_frames = clip.demo_frames;
    let window = clip_window(&streak, &[], &config, 100.0);
    let mut windows = vec![clip_window(&streak, &[], &config, 100.0)];
    if let Some(kill) = clip.other_kill {
        let mut other = streak_with_kills(kill, kill, &[kill]);
        other.total_demo_frames = clip.demo_frames;
        let other = clip_window(&other, &[], &config, 100.0);
        windows.insert(1 - clip.clip_index, other);
    }
    let real_time = real_time_stretches(&windows, &[false, clip.chained]);
    let custom = crate::patch::CustomCommand {
        command: command.to_string(),
        offset,
        relation,
    };
    let job = ChainJob {
        demo_name: "dodstudio_chain_01",
        index: clip.job_index,
        total: 2,
        clip_count: 2,
        demo_fps: 100.0,
        spectate: None,
    };
    let tick = schedule::custom_command_tick(&custom, &window, &[], 100.0);
    JobSchedule::start(&config, job, window.speed_drop_tick).off_speed_note(
        &custom,
        tick,
        clip.clip_index,
        &window,
        &real_time,
    )
}

#[test]
fn an_after_command_past_a_demos_last_clip_is_noted_as_never_running() {
    let after = |offset| ("r_drawviewmodel 1", offset, CommandRelation::After);
    let note = note_on(after(8.0), noted_clip(3000, 1)).expect("a note");
    assert!(note.contains("never runs"), "{note}");
    assert!(note.contains("`r_drawviewmodel 1`"), "{note}");
    // The Stop Trail and the Post-roll both hold the demo.
    assert!(note.contains("6.0s"), "{note}");
    assert_eq!(
        note_on(after(6.0), noted_clip(3000, 1)),
        None,
        "the last that runs"
    );

    // Between two clips the demo plays on, in fast-forward.
    let note = note_on(after(8.0), noted_clip(3000, 0)).expect("a note");
    assert!(note.contains("runs during fast-forward"), "{note}");
}

/// Offsets count from the kill, so the lead or the trail the clip records
/// comes on top of the roll in the offset the note advises (#2273).
#[test]
fn the_fast_forward_note_advises_the_largest_offset_that_works() {
    let before = |offset| ("sv_gravity 1", offset, CommandRelation::Before);
    let after = |offset| ("sv_gravity 1", offset, CommandRelation::After);
    let note = note_on(before(10.5), noted_clip(3000, 1)).expect("a note");
    assert!(note.contains("is set 10.5s before the highlight"), "{note}");
    assert!(note.contains("keep the offset under 10.0s"), "{note}");
    assert_eq!(note_on(before(9.9), noted_clip(3000, 1)), None);
    let note = note_on(after(8.0), noted_clip(3000, 0)).expect("a note");
    assert!(note.contains("keep the offset under 6.0s"), "{note}");
    assert_eq!(note_on(after(5.9), noted_clip(3000, 0)), None);
}

/// Playback stays at normal speed from a clip into one chained to it, but not
/// past the last of them (#2273).
#[test]
fn a_command_between_two_chained_clips_gets_no_fast_forward_note() {
    let before = |offset| ("sv_gravity 1", offset, CommandRelation::Before);
    let after = |offset| ("sv_gravity 1", offset, CommandRelation::After);
    let pair = |clip_index, chained| NotedClip {
        other_kill: Some([4650, 3000][clip_index]),
        chained,
        ..noted_clip([3000, 4650][clip_index], clip_index)
    };
    // Normal speed: 2000 to 3600 and 3650 to 5250, or 2000 to 5250 chained.
    for (command, clip_index) in [(before(10.2), 1), (after(6.2), 0)] {
        let note = note_on(command, pair(clip_index, false)).expect("a note");
        assert!(note.contains("runs during fast-forward"), "{note}");
        assert_eq!(note_on(command, pair(clip_index, true)), None);
    }
    for (command, clip_index) in [(before(30.0), 1), (after(30.0), 0)] {
        let note = note_on(command, pair(clip_index, true)).expect("a note");
        assert!(note.contains("runs during fast-forward"), "{note}");
    }
}

/// A command that reaches into another clip runs at that one's normal speed.
#[test]
fn a_command_inside_another_clip_gets_no_fast_forward_note() {
    let clip = NotedClip {
        other_kill: Some(3000),
        ..noted_clip(9000, 1)
    };
    let before = |offset| ("sv_gravity 1", offset, CommandRelation::Before);
    assert_eq!(note_on(before(60.0), clip), None);
    assert!(note_on(before(40.0), clip).is_some());
    // On the tick fast-forward resumes, after it.
    assert!(note_on(before(54.0), clip).is_some());
    assert_eq!(note_on(before(54.1), clip), None);
}

/// The room a clip is given and its demo's place in the batch go by the Kill
/// Range's kills, as its recording does, where the ticks are still the whole
/// highlight's (#2273).
#[test]
fn a_kill_range_with_stale_ticks_is_sized_and_ordered_by_its_kills() {
    let config = mock_config();
    let whole = streak_with_kills(1000, 9000, &[1000, 5000, 5100, 9000]);
    let ranged = CaptureStreak {
        start_index: 1,
        end_index: 2,
        ..whole.clone()
    };
    let same = streak_with_kills(5000, 5100, &[5000, 5100]);
    let bytes = |streak| block_byte_estimate(&config, streak, 100.0);
    assert_eq!(bytes(&ranged), bytes(&same));
    assert!(bytes(&whole) > bytes(&ranged));

    let other = CaptureStreak {
        source_demo: "demo2.dem".to_string(),
        ..streak_with_kills(3000, 3100, &[3000, 3100])
    };
    let highlights = [ranged, other];
    let ranged_group = &group_highlights(&highlights)[1];
    let events = schedule::director_events(ranged_group);
    assert_eq!(events.iter().filter(|(tick, _)| *tick == 5000).count(), 1);
    let order: Vec<_> = group_highlights(&highlights)
        .iter()
        .map(|group| group.source_demo)
        .collect();
    assert_eq!(order, ["demo2.dem", "demo1.dem"]);
}

/// The batch's last demo hands over a tick later, once BATCH_COMPLETE has run.
#[test]
fn an_after_command_beside_the_last_demos_batch_complete_still_runs() {
    let after = ("r_drawviewmodel 1", 6.01, CommandRelation::After);
    let never_runs = |job_index| {
        let clip = NotedClip {
            job_index,
            ..noted_clip(3000, 1)
        };
        note_on(after, clip).is_some_and(|note| note.contains("never runs"))
    };
    assert!(never_runs(0), "the first demo has made way");
    assert!(!never_runs(1), "the last one is still up");
}

/// The rolls don't hold a demo past its own end, so neither their sum nor a
/// longer Post-roll is any help there.
#[test]
fn an_after_command_past_a_clip_cut_at_the_demos_end_is_told_when_the_demo_ends() {
    let after = |offset| ("r_drawviewmodel 1", offset, CommandRelation::After);
    let cut = NotedClip {
        demo_frames: 3302,
        ..noted_clip(3000, 1)
    };
    let note = note_on(after(3.0), cut).expect("a note");
    assert!(note.contains("keep the offset to 2.9s or less"), "{note}");
    assert!(!note.contains("Post-roll"), "{note}");
    assert_eq!(note_on(after(2.9), cut), None, "the offset it advises runs");

    // The hand-over an exact 2.9 s after the kill: a command there lands on
    // the record stop, which moves it past the hand-over.
    let cut = NotedClip {
        demo_frames: 3295,
        ..cut
    };
    let note = note_on(after(2.9), cut).expect("a note");
    assert!(note.contains("keep the offset to 2.8s or less"), "{note}");
    assert_eq!(note_on(after(2.8), cut), None, "the offset it advises runs");
}

/// What the note tells of is what the schedule does: the hand-over to the
/// next demo comes first, and the hook reads no line after it.
#[test]
fn an_after_command_past_a_demos_last_clip_comes_after_the_hand_over() {
    let mut config = mock_config();
    config.record_stop_trail = 5.0;
    config.post_roll_seconds = 1.0;
    config.custom_commands = vec![crate::patch::CustomCommand {
        command: "r_drawviewmodel 1".to_string(),
        offset: 8.0,
        relation: CommandRelation::After,
    }];
    let (jobs, _) = build_batch_queue(
        vec![streak_with_kills(3000, 3200, &[3000, 3200])],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    let command = ticks_for(&jobs[1], "r_drawviewmodel 1")[0];
    assert!(command > ticks_for(&jobs[1], "dodstudio_chain_01_next")[0]);
}

#[test]
fn a_before_command_ahead_of_a_clip_nothing_fast_forwards_to_gets_no_note() {
    let early = ("echo early", 10.5, CommandRelation::Before);
    // A kill 11 s in: the pre-roll starts at 1 s, and the demo plays at
    // normal speed from its first frame.
    let near = noted_clip(1100, 0);
    assert_eq!(note_on(early, near), None);
    // The next demo opens in the fast-forward the first one ended in.
    let second_demo = NotedClip {
        job_index: 1,
        ..near
    };
    for clip in [second_demo, noted_clip(3000, 0)] {
        let note = note_on(early, clip).expect("a note");
        assert!(note.contains("runs during fast-forward"), "{note}");
    }
}

#[test]
fn demos_play_in_the_order_of_their_first_highlight() {
    let config = mock_config();
    let mut late = streak_with_kills(9000, 9200, &[9000, 9200]);
    late.source_demo = "late.dem".to_string();
    let mut early = streak_with_kills(2000, 2200, &[2000, 2200]);
    early.source_demo = "early.dem".to_string();
    let mut early_player = streak_with_kills(4000, 4200, &[4000, 4200]);
    early_player.source_demo = "late.dem".to_string();
    early_player.target_player = Some("Other".to_string());
    let (jobs, _) = build_batch_queue(
        vec![late, early, early_player],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    let order: Vec<(&str, Option<&str>)> = jobs[1..]
        .iter()
        .map(|j| (j.source_demo.as_str(), j.target_player.as_deref()))
        .collect();
    assert_eq!(
        order,
        vec![
            ("early.dem", None),
            ("late.dem", Some("Other")),
            ("late.dem", None)
        ]
    );
    // The primer loads the first demo played.
    assert_eq!(jobs[0].source_demo, "early.dem");
}

#[test]
fn the_previous_batchs_cfg_files_are_removed_and_nothing_else() {
    let config = mock_config();
    let dod = config.primary_media_dir.clone().unwrap().join("dod");
    let stale = [
        "dodstudio_capture_done.cfg",
        "dod_quit.cfg",
        "dodstudio_chain_07.cfg",
    ];
    for name in stale {
        // What an older Studio wrote into dod_quit.cfg; the others go
        // whatever they hold.
        std::fs::write(dod.join(name), "quit\n").unwrap();
    }
    std::fs::write(dod.join("dodstudio_chain_notes.txt"), "keep").unwrap();
    build_batch_queue(
        vec![streak_with_kills(1000, 1200, &[1000, 1200])],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    for name in stale {
        assert!(!dod.join(name).exists(), "{name} left behind");
    }
    assert!(dod.join("dodstudio_chain_notes.txt").exists());
    assert!(dod.join("dodstudio_helper.cfg").exists());
}

/// #2273: each batch wrote over a player's own `dod_quit.cfg`, then deleted
/// it.
#[test]
fn a_players_own_quit_cfg_is_left_alone() {
    let config = mock_config();
    let quit_cfg = config
        .primary_media_dir
        .clone()
        .unwrap()
        .join("dod")
        .join("dod_quit.cfg");
    let own = "echo bye\nquit\n";
    std::fs::write(&quit_cfg, own).unwrap();
    build_batch_queue(
        vec![streak_with_kills(1000, 1200, &[1000, 1200])],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    assert_eq!(std::fs::read_to_string(&quit_cfg).unwrap(), own);
}

#[test]
fn block_routes_carry_each_blocks_highlight_bounds_and_drive() {
    let config = mock_config();
    let (jobs, _) = build_batch_queue(
        vec![
            streak_with_kills(1000, 1200, &[1000, 1200]),
            streak_with_kills(5000, 5300, &[5000, 5300]),
        ],
        &config,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    let mut routes = jobs[1].block_routes.clone();
    routes.sort_unstable();
    assert_eq!(routes, vec![(1000, 1200, 0), (5000, 5300, 0)]);
}

/// A Scheduled Command whose "after" offset runs past the demo's end is left
/// out of the schedule with a note naming the offset, not left for the
/// patcher to blame the highlights for (#1192).
#[test]
fn an_after_command_past_the_demo_end_is_left_out_and_explained() {
    let path = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    ));
    let ((_, streaks, ..), _) =
        crate::patch::scanner::scan_demo_for_highlights_with_analysis(path).expect("fixture scans");
    let last_frame = streaks[0].total_demo_frames;

    let mut config = mock_config();
    config.custom_commands = vec![crate::patch::CustomCommand {
        command: "echo late".to_string(),
        offset: 40.0,
        relation: CommandRelation::After,
    }];
    let (jobs, _) =
        build_batch_queue(streaks.clone(), &config, &std::collections::HashMap::new()).unwrap();
    let late: Vec<i32> = jobs
        .iter()
        .flat_map(|j| &j.scheduled_commands)
        .filter(|(_, c)| c.contains("echo late") || c.contains("CUSTOM_CMD1_AFTER"))
        .map(|(t, _)| *t)
        .collect();
    let blocks: usize = jobs.iter().map(|j| j.blocks.len()).sum();
    assert!(
        late.len() < 2 * blocks,
        "some command passed the end, so some are dropped"
    );
    assert!(
        late.iter().all(|t| *t <= last_frame),
        "nothing is scheduled past the last frame: {late:?} vs {last_frame}"
    );

    // The note for the last highlight names the command, offset, anchor and
    // the demo's end.
    let last = streaks.iter().max_by_key(|s| s.end_tick).unwrap();
    let window = schedule::clip_window(last, &last.frame_times, &config, last.demo_fps);
    let tick = schedule::custom_command_tick(
        &config.custom_commands[0],
        &window,
        &last.frame_times,
        last.demo_fps,
    );
    let note = schedule::past_demo_end_note(&config.custom_commands[0], tick, &window, last)
        .expect("40 s after the last highlight is past the end");
    assert!(
        note.contains("echo late") && note.contains("40.0s after"),
        "{note}"
    );
    assert!(
        note.contains(&format!("ends at frame {}", window.last_frame)),
        "{note}"
    );
    assert!(!note.contains("don't match"), "{note}");

    // An offset inside the demo gets no note.
    let near = crate::patch::CustomCommand {
        offset: 0.1,
        ..config.custom_commands[0].clone()
    };
    let t = schedule::custom_command_tick(&near, &window, &last.frame_times, last.demo_fps);
    assert!(schedule::past_demo_end_note(&near, t, &window, last).is_none());

    // A password's value stays out of the note (#1955).
    let secret = crate::patch::CustomCommand {
        command: "rcon_password hunter2".to_string(),
        ..config.custom_commands[0].clone()
    };
    let note = schedule::past_demo_end_note(&secret, tick, &window, last)
        .expect("the same offset is past the end");
    assert!(
        note.contains("`rcon_password <hidden>`") && !note.contains("hunter2"),
        "{note}"
    );
}

/// A Scheduled Command that runs during the fast-forward is named in its note
/// with a password's value hidden, and one inside the real-time window gets
/// no note (#1955).
#[test]
fn the_fast_forward_note_hides_a_password_value() {
    let path = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    ));
    let ((_, streaks, ..), _) =
        crate::patch::scanner::scan_demo_for_highlights_with_analysis(path).expect("fixture scans");
    let config = mock_config();
    let streak = &streaks[0];
    let window = schedule::clip_window(streak, &streak.frame_times, &config, streak.demo_fps);
    let secret = crate::patch::CustomCommand {
        command: "rcon_password hunter2".to_string(),
        offset: 1.0,
        relation: CommandRelation::Before,
    };
    let note = schedule::fast_forward_note(&config, &secret, window.speed_drop_tick - 1, &window)
        .expect("a tick before the speed drop runs during the fast-forward");
    assert!(
        note.contains("`rcon_password <hidden>`") && !note.contains("hunter2"),
        "{note}"
    );
    assert!(
        schedule::fast_forward_note(&config, &secret, window.speed_drop_tick, &window).is_none()
    );
}

/// Picks and makes drive 0's capture link for `config`, as a batch that
/// routes a clip to drive 0 does.
#[cfg(windows)]
fn make_drive_0_link(config: &PatcherConfig, others: OtherBatches) -> std::io::Result<()> {
    let links = pick_capture_links(config, &game_root(config), others);
    make_capture_links(links, &std::collections::HashSet::from([0]))
}

/// Whether `link` is a junction that reaches `folder`: a file written in
/// `folder` shows through it.
#[cfg(windows)]
fn reaches(link: &std::path::Path, folder: &std::path::Path) -> bool {
    let probe = format!("probe_{}", std::process::id());
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join(&probe), b"x").unwrap();
    let seen = crate::sys::junction::is_junction(link) && link.join(&probe).is_file();
    std::fs::remove_file(folder.join(&probe)).unwrap();
    seen
}

/// A game path and a capture folder both typed with forward slashes still
/// get their capture link: the link side was never made absolute, so
/// `mklink` read its `/` pieces as switches (#1846). Built again, the link
/// is known for this batch's in spite of the slashes, and kept.
#[cfg(windows)]
#[test]
fn route_links_are_made_when_the_game_path_is_typed_with_forward_slashes() {
    let root = Scratch::new("route_forward_slashes");
    let slashed = |rest: &str| format!("{}/{rest}", root.display()).replace('\\', "/");
    std::fs::create_dir_all(root.join("game")).unwrap();
    let config = PatcherConfig {
        game_path: slashed("game/hl.exe"),
        capture_directories: vec![std::path::PathBuf::from(slashed("caps/"))],
        session_id: "session_1".into(),
        ..PatcherConfig::default()
    };
    make_drive_0_link(&config, OtherBatches::NoneRunning).unwrap();
    make_drive_0_link(&config, OtherBatches::MayBeRunning).unwrap();
    let route = root.join("game").join(drive_route(0));
    assert!(reaches(&route, &root.join("caps").join("session_1")));
    assert!(!root.join("game").join(capture_link_name(0, 2)).exists());
    crate::sys::junction::remove(&route).unwrap();
}

/// #2350: a capture link that can't be made (here its game folder is
/// missing) stops the build with an error naming the link and its folder,
/// instead of showing up only as takes that never arrive (#1915). No other
/// name would fare better.
#[cfg(windows)]
#[test]
fn a_capture_link_that_cant_be_made_stops_the_build() {
    let root = Scratch::new("route_link_fails");
    let caps = root.join("caps");
    let config = PatcherConfig {
        game_path: root.join("no_game").join("hl.exe").display().to_string(),
        capture_directories: vec![caps.clone()],
        session_id: "session_1".into(),
        ..PatcherConfig::default()
    };
    let err = make_drive_0_link(&config, OtherBatches::NoneRunning).unwrap_err();
    let route = root.join("no_game").join(drive_route(0));
    let text = err.to_string();
    assert!(
        text.contains(&route.display().to_string()) && text.contains("session_1"),
        "the error names the link and its folder: {text}"
    );
}

/// A config whose game folder and one capture folder are in `root`.
#[cfg(windows)]
fn route_config(root: &std::path::Path) -> PatcherConfig {
    std::fs::create_dir_all(root.join("game")).unwrap();
    PatcherConfig {
        game_path: root.join("game").join("hl.exe").display().to_string(),
        capture_directories: vec![root.join("caps")],
        session_id: "session_1".into(),
        ..PatcherConfig::default()
    }
}

/// #2350: a real folder with files at the capture link's name (here a take
/// the game wrote when no link was there) is left exactly as it was, and
/// the drive's link takes the next name, to this batch's session folder.
#[cfg(windows)]
#[test]
fn a_real_folder_with_files_at_the_links_name_is_left_and_the_next_name_used() {
    let root = Scratch::new("route_real_folder");
    let config = route_config(&root);
    let real = root.join("game").join(drive_route(0));
    std::fs::create_dir_all(&real).unwrap();
    let take = real.join("take.avi");
    std::fs::write(&take, b"take").unwrap();

    make_drive_0_link(&config, OtherBatches::NoneRunning).unwrap();

    assert_eq!(std::fs::read(&take).unwrap(), b"take");
    assert_eq!(std::fs::read_dir(&real).unwrap().count(), 1);
    assert!(!crate::sys::junction::is_junction(&real));
    let next = root.join("game").join(capture_link_name(0, 2));
    assert!(reaches(&next, &root.join("caps").join("session_1")));
    crate::sys::junction::remove(&next).unwrap();
}

/// #2350: an empty real folder at the capture link's name is left too (it
/// is still not Studio's link), and the next name is used.
#[cfg(windows)]
#[test]
fn an_empty_real_folder_at_the_links_name_is_left_and_the_next_name_used() {
    let root = Scratch::new("route_empty_folder");
    let config = route_config(&root);
    let real = root.join("game").join(drive_route(0));
    std::fs::create_dir_all(&real).unwrap();

    let links = pick_capture_links(&config, &game_root(&config), OtherBatches::NoneRunning);
    let drive_0 = std::collections::HashSet::from([0]);
    let lines = links.passed_over_for(&drive_0);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains(&real.display().to_string()), "{lines:?}");
    make_capture_links(links, &drive_0).unwrap();

    assert!(real.is_dir() && !crate::sys::junction::is_junction(&real));
    let next = root.join("game").join(capture_link_name(0, 2));
    assert!(reaches(&next, &root.join("caps").join("session_1")));
    crate::sys::junction::remove(&next).unwrap();
}

/// A capture link already pointing at this batch's session folder is used
/// as it is, and no second name is taken.
#[cfg(windows)]
#[test]
fn a_capture_link_to_this_batchs_session_is_kept() {
    let root = Scratch::new("route_right_link");
    let config = route_config(&root);
    let session = root.join("caps").join("session_1");
    std::fs::create_dir_all(&session).unwrap();
    let route = root.join("game").join(drive_route(0));
    link_junction(&route, &session).unwrap();

    make_drive_0_link(&config, OtherBatches::MayBeRunning).unwrap();

    assert!(reaches(&route, &session));
    assert!(!root.join("game").join(capture_link_name(0, 2)).exists());
    crate::sys::junction::remove(&route).unwrap();
}

/// A capture link an earlier batch left is pointed at this batch's session
/// folder while no game runs, and the old target's takes stay.
#[cfg(windows)]
#[test]
fn an_earlier_batchs_capture_link_is_repointed() {
    let root = Scratch::new("route_stale_link");
    let config = route_config(&root);
    let old_session = root.join("caps").join("old_session");
    std::fs::create_dir_all(&old_session).unwrap();
    std::fs::write(old_session.join("old_take.avi"), b"x").unwrap();
    let route = root.join("game").join(drive_route(0));
    crate::sys::junction::create(&route, &old_session).unwrap();

    make_drive_0_link(&config, OtherBatches::NoneRunning).unwrap();

    assert!(reaches(&route, &root.join("caps").join("session_1")));
    assert!(old_session.join("old_take.avi").is_file());
    assert!(!root.join("game").join(capture_link_name(0, 2)).exists());
    crate::sys::junction::remove(&route).unwrap();
}

/// A capture link whose target is gone (a crashed batch's, whose session
/// folder was removed since) is still a link: it is repointed, not taken
/// for a real folder.
#[cfg(windows)]
#[test]
fn a_capture_link_whose_target_is_gone_is_repointed() {
    let root = Scratch::new("route_dangling_link");
    let config = route_config(&root);
    let old = root.join("caps").join("old");
    std::fs::create_dir_all(&old).unwrap();
    let route = root.join("game").join(drive_route(0));
    crate::sys::junction::create(&route, &old).unwrap();
    std::fs::remove_dir_all(&old).unwrap();

    make_drive_0_link(&config, OtherBatches::NoneRunning).unwrap();

    assert!(reaches(&route, &root.join("caps").join("session_1")));
    crate::sys::junction::remove(&route).unwrap();
}

/// While a game runs, a capture link to another folder may be another
/// Studio's batch recording through it: it is left pointing where it
/// points, and the drive's link takes the next name.
#[cfg(windows)]
#[test]
fn a_link_elsewhere_while_a_game_runs_is_left_and_the_next_name_used() {
    let root = Scratch::new("route_other_batch");
    let config = route_config(&root);
    let other_session = root.join("caps").join("other_session");
    std::fs::create_dir_all(&other_session).unwrap();
    let route = root.join("game").join(drive_route(0));
    crate::sys::junction::create(&route, &other_session).unwrap();

    make_drive_0_link(&config, OtherBatches::MayBeRunning).unwrap();

    assert!(reaches(&route, &other_session), "the other batch's link");
    let next = root.join("game").join(capture_link_name(0, 2));
    assert!(reaches(&next, &root.join("caps").join("session_1")));
    crate::sys::junction::remove(&route).unwrap();
    crate::sys::junction::remove(&next).unwrap();
}

/// #2350: when every name a drive's link may take is a real folder, the
/// build stops with an error naming the capture folder, and every folder
/// stays as it was.
#[cfg(windows)]
#[test]
fn every_name_taken_by_a_real_folder_stops_the_build_and_leaves_them() {
    let root = Scratch::new("route_names_taken");
    let config = route_config(&root);
    let taken: Vec<_> = (1..=10)
        .map(|attempt| root.join("game").join(capture_link_name(0, attempt)))
        .collect();
    for folder in &taken {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("take.avi"), b"take").unwrap();
    }

    let err = make_drive_0_link(&config, OtherBatches::NoneRunning).unwrap_err();

    assert!(
        err.to_string()
            .contains(&root.join("caps").display().to_string()),
        "the error names the capture folder: {err}"
    );
    for folder in &taken {
        assert!(!crate::sys::junction::is_junction(folder));
        assert_eq!(std::fs::read(folder.join("take.avi")).unwrap(), b"take");
    }
    assert!(!root.join("game").join(capture_link_name(0, 11)).exists());
}

/// A drive no clip is routed to needs no link: its names all being taken
/// doesn't stop the build.
#[cfg(windows)]
#[test]
fn a_drive_with_every_name_taken_but_no_clip_doesnt_stop_the_build() {
    let root = Scratch::new("route_names_taken_unused");
    let mut config = route_config(&root);
    config.capture_directories.push(root.join("caps_2"));
    for attempt in 1..=10 {
        std::fs::create_dir_all(root.join("game").join(capture_link_name(1, attempt))).unwrap();
    }
    let links = pick_capture_links(&config, &game_root(&config), OtherBatches::NoneRunning);
    // Drive 1 gets no link, so its ten names are not logged as passed over.
    let drive_0 = std::collections::HashSet::from([0]);
    assert!(links.passed_over_for(&drive_0).is_empty());
    assert_eq!(
        links
            .passed_over_for(&std::collections::HashSet::from([0, 1]))
            .len(),
        10
    );
    make_capture_links(links, &drive_0).unwrap();
    crate::sys::junction::remove(&root.join("game").join(drive_route(0))).unwrap();
}

/// An older Studio's `_route_N` link is unlinked when a batch is built (what
/// it points at stays), and a real `_route_N` folder is left as it is.
#[cfg(windows)]
#[test]
fn an_old_route_link_is_unlinked_and_an_old_real_folder_left() {
    let root = Scratch::new("route_old_names");
    let config = route_config(&root);
    let old_target = root.join("caps").join("old_session");
    std::fs::create_dir_all(&old_target).unwrap();
    std::fs::write(old_target.join("take.avi"), b"take").unwrap();
    let old_link = root.join("game").join("_route_0");
    crate::sys::junction::create(&old_link, &old_target).unwrap();
    let old_real = root.join("game").join("_route_1");
    std::fs::create_dir_all(&old_real).unwrap();
    std::fs::write(old_real.join("take.avi"), b"take").unwrap();

    make_drive_0_link(&config, OtherBatches::NoneRunning).unwrap();

    assert!(std::fs::symlink_metadata(&old_link).is_err(), "unlinked");
    assert_eq!(std::fs::read(old_target.join("take.avi")).unwrap(), b"take");
    assert_eq!(std::fs::read(old_real.join("take.avi")).unwrap(), b"take");
    crate::sys::junction::remove(&root.join("game").join(drive_route(0))).unwrap();
}

/// While a game runs, an older Studio's `_route_N` link may be that
/// Studio's batch's, so it is left.
#[cfg(windows)]
#[test]
fn an_old_route_link_stays_while_a_game_runs() {
    let root = Scratch::new("route_old_link_game_runs");
    let config = route_config(&root);
    let old_target = root.join("caps").join("old_session");
    std::fs::create_dir_all(&old_target).unwrap();
    let old_link = root.join("game").join("_route_0");
    crate::sys::junction::create(&old_link, &old_target).unwrap();

    make_drive_0_link(&config, OtherBatches::MayBeRunning).unwrap();

    assert!(reaches(&old_link, &old_target));
    crate::sys::junction::remove(&old_link).unwrap();
    crate::sys::junction::remove(&root.join("game").join(drive_route(0))).unwrap();
}

/// A session folder that can't be made (here the capture directory is a
/// file) stops the build with an error naming it, and no capture link is
/// made: a link to a folder that isn't there would lose that drive's takes
/// with nothing in the log.
#[cfg(windows)]
#[test]
fn a_session_folder_that_cant_be_made_stops_the_build() {
    let root = Scratch::new("route_no_session_folder");
    let config = route_config(&root);
    std::fs::write(root.join("caps"), b"not a folder").unwrap();

    let err = make_drive_0_link(&config, OtherBatches::NoneRunning).unwrap_err();

    let session = std::path::absolute(root.join("caps"))
        .unwrap()
        .join("session_1");
    assert!(
        err.to_string().contains(&session.display().to_string()),
        "the error names the folder: {err}"
    );
    assert!(std::fs::symlink_metadata(root.join("game").join(drive_route(0))).is_err());
}

/// The batch's end unlinks only its own capture links: those pointing at
/// one of its session folders. Another batch's link (to its own session)
/// and a real folder with a link's name are not listed.
#[cfg(windows)]
#[test]
fn the_batch_end_finds_only_its_own_capture_links() {
    let root = Scratch::new("route_own_links");
    let mut config = route_config(&root);
    config.capture_directories.push(root.join("caps_2"));
    let game = root.join("game");
    let own_0 = game.join(capture_link_name(0, 2));
    let own_1 = game.join(drive_route(1));
    for (link, caps) in [(&own_0, "caps"), (&own_1, "caps_2")] {
        let session = root.join(caps).join("session_1");
        std::fs::create_dir_all(&session).unwrap();
        link_junction(link, &session).unwrap();
    }
    let other_session = root.join("caps").join("session_2");
    std::fs::create_dir_all(&other_session).unwrap();
    let other = game.join(capture_link_name(0, 3));
    crate::sys::junction::create(&other, &other_session).unwrap();
    std::fs::create_dir_all(game.join(drive_route(0))).unwrap();

    let mut found = batch_capture_links(&config, &game);
    found.sort();
    let mut expected = vec![own_0.clone(), own_1.clone()];
    expected.sort();
    assert_eq!(found, expected);
    for link in [own_0, own_1, other] {
        crate::sys::junction::remove(&link).unwrap();
    }
}

/// #2350: the workspace's guard leaves a real folder with a link's name,
/// with takes in it or empty, alone when the batch ends, and still unlinks
/// a junction, one whose target is gone too.
#[cfg(windows)]
#[test]
fn the_workspace_guard_leaves_a_real_route_folder_alone() {
    let root = Scratch::new("route_guard_real_folder");
    let game = root.join("game");
    let real = game.join(drive_route(0));
    std::fs::create_dir_all(&real).unwrap();
    std::fs::write(real.join("take.avi"), b"take").unwrap();
    let target = root.join("caps");
    std::fs::create_dir_all(&target).unwrap();
    let link = game.join(drive_route(1));
    crate::sys::junction::create(&link, &target).unwrap();
    let empty = game.join(drive_route(2));
    std::fs::create_dir_all(&empty).unwrap();
    let gone = root.join("gone");
    std::fs::create_dir_all(&gone).unwrap();
    let dangling = game.join(drive_route(3));
    crate::sys::junction::create(&dangling, &gone).unwrap();
    std::fs::remove_dir_all(&gone).unwrap();

    drop(WorkspaceGuard {
        session_junction: game.join("session_junction"),
        exit_trigger: game.join("exit_trigger"),
        pool_junctions: vec![],
        route_junctions: vec![real.clone(), link.clone(), empty.clone(), dangling.clone()],
        scratch: crate::shared::paths::ScratchClear::default(),
    });

    assert_eq!(std::fs::read(real.join("take.avi")).unwrap(), b"take");
    assert!(empty.is_dir(), "an empty real folder is not removed either");
    assert!(!link.exists(), "the junction is unlinked");
    assert!(target.is_dir(), "what the junction pointed at stays");
    assert!(
        std::fs::symlink_metadata(&dangling).is_err(),
        "a junction whose target is gone is unlinked"
    );
}
