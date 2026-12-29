//! Golden tests: what a batch writes today, byte for byte.
//!
//! The batch planner (`passes.rs`, #1085 step 10) reorganises how
//! `build_batch_queue` groups and cuts highlights, and later steps add
//! variants on top of it. None of that may change a batch that has no
//! variants: these tests pin the three things a batch hands the game, for a
//! payload shaped like a real project (several demos, an HLTV demo with two
//! players, merged, chained and far-apart highlights, a long gap between
//! kills, Scheduled Commands), in each capture mode:
//!
//! - the hook's batch file (`runtime_batch::batch_file_playing`, the default
//!   route, as `hook_batch.rs` calls it),
//! - `dodstudio_helper.cfg`,
//! - every job's init and scheduled commands, director events and blocks (the
//!   patched route's schedule, and what the take checks and manifest read).
//!
//! The expected files live in `golden/`. Only the scratch folder's path and
//! the helper cfg's date and version line are masked. To regenerate after a
//! change that is meant to alter a batch, run the tests with
//! `DS_UPDATE_GOLDEN=1` and review the diff.

use super::*;
use crate::patch::types::{
    CaptureCodec, CaptureMode, CommandRelation, CustomCommand, KillGapMode, KillGaps,
};
use crate::test_support::Scratch;
use std::sync::Arc;

/// Every fixture demo's frame count, at [`FPS`].
pub(super) const FRAMES: i32 = 60_000;
pub(super) const FPS: f32 = 100.0;
/// Where the fixture demos' server clock starts: the viewdemo clock is not
/// the playback clock, so the batch file's seconds must come from it.
const SERVER_CLOCK_START: f32 = 120.0;

pub(super) fn frame_times() -> Arc<Vec<f32>> {
    Arc::new((0..FRAMES).map(|i| i as f32 / FPS).collect())
}

/// One highlight of `player` (name, slot) over `kill_ticks` in `demo`.
pub(super) fn highlight(
    demo: &str,
    player: (&str, usize),
    kill_ticks: &[i32],
    spectated: bool,
    frames: &Arc<Vec<f32>>,
) -> CaptureStreak {
    CaptureStreak {
        start_tick: kill_ticks[0],
        end_tick: kill_ticks[kill_ticks.len() - 1],
        source_demo: demo.to_string(),
        target_player: Some(player.0.to_string()),
        kill_count: kill_ticks.len(),
        timeline_string: format!("{} kills", kill_ticks.len()),
        duration_string: String::new(),
        player_index: player.1,
        kills: kill_ticks
            .iter()
            .map(|&t| (t, t as f32 / FPS, "Weapon::Kar".to_string()))
            .collect(),
        start_index: 0,
        end_index: kill_ticks.len() - 1,
        total_demo_frames: FRAMES,
        demo_fps: FPS,
        viewdemo_times: kill_ticks
            .iter()
            .map(|&t| SERVER_CLOCK_START + t as f32 / FPS)
            .collect(),
        frame_times: Arc::clone(frames),
        match_start_tick: None,
        source_key: None,
        spectated,
        steam_id: None,
        recorded_this_demo: false,
        status: Default::default(),
        headshots: Vec::new(),
    }
}

/// A project's picked highlights, deliberately not in play order, so the
/// indices each block points back at are tested too.
pub(super) fn payload() -> Vec<CaptureStreak> {
    let frames = frame_times();
    let alpha = "D:/demos/alpha_pov.dem";
    let bravo = "D:/demos/bravo_hltv.dem";
    let charlie = "D:/demos/charlie_pov.dem";
    vec![
        // Bravo, HLTV: two players whose first highlights start on one tick.
        highlight(bravo, ("stealthlol", 7), &[9000, 9300], true, &frames),
        highlight(bravo, ("Nifty", 5), &[9000, 9200], true, &frames),
        highlight(bravo, ("Nifty", 5), &[30000, 30150], true, &frames),
        // Alpha, POV: two that merge into one take, one chained straight on,
        // and one far later with a gap between kills over 8 s.
        highlight(alpha, ("m00cat", 3), &[3000, 3100, 3250], false, &frames),
        highlight(alpha, ("m00cat", 3), &[20000, 21500, 21600], false, &frames),
        highlight(alpha, ("m00cat", 3), &[3400, 3500], false, &frames),
        highlight(alpha, ("m00cat", 3), &[4000, 4100], false, &frames),
        // Charlie, POV: starts first, so it plays first.
        highlight(charlie, ("k4b00m", 1), &[1000, 1100], false, &frames),
    ]
}

/// A batch's config as Studio sends it, in `mode`, with the game, hook DLL
/// and capture folder under `root`.
pub(super) fn config(root: &std::path::Path, mode: CaptureMode) -> PatcherConfig {
    let game = root.join("game");
    std::fs::create_dir_all(game.join("dod")).unwrap();
    let hook_dll = root.join("dodstudio_goldsrc_hooks.dll");
    std::fs::write(&hook_dll, b"").unwrap();
    let mut config = PatcherConfig {
        capture_fps: 120,
        obs_capture_fps: 120,
        agr_fps: 60,
        init_commands: vec!["mirv_fov 90".to_string(), "cl_righthand 1".to_string()],
        custom_commands: vec![
            CustomCommand {
                command: "r_drawviewmodel 0".to_string(),
                offset: 2.0,
                relation: CommandRelation::Before,
            },
            CustomCommand {
                command: "r_drawviewmodel 1".to_string(),
                offset: 1.0,
                relation: CommandRelation::After,
            },
        ],
        pre_roll_seconds: 5.0,
        post_roll_seconds: 1.0,
        record_start_lead: 1.0,
        record_stop_trail: 1.0,
        capture_directories: vec![root.join("takes")],
        capture_mode: mode,
        resolution_width: 2560,
        resolution_height: 1440,
        primary_media_dir: Some(root.join("media")),
        kill_gaps: KillGaps {
            mode: KillGapMode::FastForward,
            over_seconds: 8.0,
            speed: 4.0,
        },
        session_id: "session_golden".to_string(),
        hlae_path: root.join("hlae").join("HLAE.exe").display().to_string(),
        game_path: game.join("hl.exe").display().to_string(),
        goldsrc_hooks_dll_path: Some(hook_dll.display().to_string()),
        ..PatcherConfig::default()
    };
    config.normalise_capture_mode();
    config
}

/// `text` with the scratch folder's path (as written, and JSON-escaped)
/// replaced by `<root>`, and line endings made `\n`.
fn masked(text: &str, root: &std::path::Path) -> String {
    let plain = root.display().to_string();
    let escaped = plain.replace('\\', "\\\\");
    text.replace(&escaped, "<root>")
        .replace(&plain, "<root>")
        .replace("\r\n", "\n")
}

/// The helper cfg without its creation date and the app version that wrote
/// it, the only lines that change from run to run.
fn helper_cfg_text(root: &std::path::Path) -> String {
    let text = std::fs::read_to_string(root.join("game").join("dod").join("dodstudio_helper.cfg"))
        .expect("build_batch_queue writes the helper cfg");
    text.lines()
        .filter(|l| !l.starts_with("# Date: ") && !l.starts_with("# Created by: "))
        .map(|l| format!("{l}\n"))
        .collect()
}

/// Every job as the game and the take checks see it.
fn jobs_text(jobs: &[PatchJob]) -> String {
    let mut out = String::new();
    for (i, job) in jobs.iter().enumerate() {
        out.push_str(&format!(
            "job {i}: {} -> {} ({:?})\n",
            job.source_demo,
            job.output_demo.display(),
            job.target_player
        ));
        for line in &job.init_commands {
            out.push_str(&format!("  init {line}\n"));
        }
        for (tick, command) in &job.scheduled_commands {
            out.push_str(&format!("  at {tick} {command}\n"));
        }
        for (tick, label) in &job.director_events {
            out.push_str(&format!("  director {tick} {label}\n"));
        }
        for route in &job.block_routes {
            out.push_str(&format!("  route {route:?}\n"));
        }
        for block in &job.blocks {
            out.push_str(&format!(
                "  block {}\n",
                serde_json::to_string(block).expect("a block serialises")
            ));
        }
    }
    out
}

/// The free space of the golden batch's capture drive: room for every block,
/// whatever the machine running the tests has free (a CI runner has far
/// less than a block of 2560x1440 frames needs).
const CAPTURE_DRIVE_FREE: u64 = 1_000_000_000_000;

/// [`build_batch_queue`] on a capture drive with [`CAPTURE_DRIVE_FREE`].
pub(super) fn build_golden_batch(
    streaks: &[CaptureStreak],
    config: &PatcherConfig,
) -> (Vec<PatchJob>, Vec<crate::patch::types::DriveHeadroom>) {
    build_batch_queue_with(
        streaks.to_vec(),
        config,
        &std::collections::HashMap::new(),
        |_| Some(CAPTURE_DRIVE_FREE),
        RouteLinks::Make(OtherBatches::NoneRunning),
    )
    .expect("the golden batch builds")
}

/// Builds the payload's batch in `mode` and checks it against
/// `golden/<name>.txt`.
fn check_golden(name: &str, mode: CaptureMode) {
    check_golden_recorded_in(name, mode, CaptureCodec::default());
}

fn check_golden_recorded_in(name: &str, mode: CaptureMode, codec: CaptureCodec) {
    let root = Scratch::new(format!("batch_golden_{name}"));
    let mut config = config(&root, mode);
    config.ffmpeg_capture_codec = codec;
    let streaks = payload();
    let (jobs, _headroom) = build_golden_batch(&streaks, &config);
    let batch_file = crate::patch::runtime_batch::batch_file_playing(
        &jobs,
        &streaks,
        config.decal_flush,
        &std::collections::HashMap::new(),
        config.capture_mode == CaptureMode::Obs,
    )
    .expect("the golden batch runs from the hook");

    let actual = masked(
        &format!(
            "== batch file\n{batch_file}== helper cfg\n{}== jobs\n{}",
            helper_cfg_text(&root),
            jobs_text(&jobs)
        ),
        &root,
    );
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/patch/builder/golden")
        .join(format!("{name}.txt"));
    if std::env::var_os("DS_UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("no golden file {}: {e}", path.display()))
        .replace("\r\n", "\n");
    assert!(
        actual == expected,
        "the {name} batch differs from {}; first differing line: {:?}",
        path.display(),
        actual
            .lines()
            .zip(expected.lines())
            .find(|(a, e)| a != e)
            .map(|(a, e)| format!("got `{a}`, expected `{e}`"))
            .unwrap_or_else(|| "one is a prefix of the other".to_string())
    );
}

#[test]
fn a_frame_sequence_batch_writes_what_it_always_has() {
    check_golden("frame_sequence", CaptureMode::FrameSequence);
}

#[test]
fn a_direct_to_video_batch_writes_what_it_always_has() {
    check_golden("direct_to_video", CaptureMode::DirectToVideo);
}

/// The finished picture's codec goes to HLAE's composited stream alone, after
/// the line that gives every stream Ut Video (#1863).
#[test]
fn a_batch_recorded_finished_names_its_codec_for_the_picture_alone() {
    check_golden_recorded_in(
        "finished_picture",
        CaptureMode::DirectToVideo,
        CaptureCodec::HevcNvenc,
    );
}

#[test]
fn an_obs_batch_writes_what_it_always_has() {
    check_golden("obs", CaptureMode::Obs);
}

#[test]
fn an_agr_batch_writes_what_it_always_has() {
    check_golden("agr", CaptureMode::Agr);
}

/// The take cleanup's disk estimate and the batch read one plan (#1085): one
/// figure per block the batch records, in play order, each the sum of its
/// highlights' own estimates.
#[test]
fn the_disk_estimate_bills_the_blocks_the_batch_records() {
    let root = Scratch::new("batch_golden_estimate");
    let config = config(&root, CaptureMode::FrameSequence);
    let streaks = payload();
    let (jobs, _headroom) = build_golden_batch(&streaks, &config);
    let billed: Vec<u64> = jobs
        .iter()
        .flat_map(|job| job.blocks.iter())
        .map(|block| {
            block
                .source_streak_indices
                .iter()
                .map(|&i| block_byte_estimate(&config, &streaks[i], FPS))
                .sum()
        })
        .collect();
    assert_eq!(billed.len(), 7);
    assert_eq!(estimate_batch_capture_blocks(&streaks, &config), billed);
}

/// #1497: every block carries the figure the planner routed it to its drive
/// by, for Render While Capturing's room checks: a merged block its merged
/// estimate (not the sum of its highlights'), and a 30 fps demo's block its
/// estimate at 30 fps. The running batch used to split the batch total by
/// record span, which put the merged block at 1.10x and the 30 fps block at
/// 0.55x of these.
#[test]
fn each_block_carries_the_bytes_the_plan_routed_it_by() {
    let root = Scratch::new("batch_golden_planned_bytes");
    let config = config(&root, CaptureMode::DirectToVideo);
    let mut streaks = payload();
    for streak in streaks
        .iter_mut()
        .filter(|s| s.source_demo.contains("charlie"))
    {
        streak.demo_fps = 30.0;
    }
    let (jobs, _headroom) = build_golden_batch(&streaks, &config);
    let blocks: Vec<&crate::patch::types::CaptureBlock> =
        jobs.iter().flat_map(|job| job.blocks.iter()).collect();
    let planned: Vec<Option<u64>> = plan_batch(&streaks, &config)
        .iter()
        .zip(&jobs)
        .flat_map(|(pass, job)| {
            job.blocks
                .iter()
                .map(|b| Some(pass.block_bytes[b.block_index]))
        })
        .collect();
    assert_eq!(
        blocks.iter().map(|b| b.planned_bytes).collect::<Vec<_>>(),
        planned
    );
    let merged = blocks
        .iter()
        .find(|b| b.source_streak_indices.len() > 1)
        .expect("the payload merges two highlights");
    let sum_of_parts: u64 = merged
        .source_streak_indices
        .iter()
        .map(|&i| block_byte_estimate(&config, &streaks[i], FPS))
        .sum();
    assert!(
        merged
            .planned_bytes
            .is_some_and(|b| b > 0 && b < sum_of_parts)
    );
    let slow = blocks
        .iter()
        .find(|b| b.source_streak_indices == [7])
        .expect("charlie's block");
    assert_eq!(
        slow.planned_bytes,
        Some(block_byte_estimate(&config, &streaks[7], 30.0))
    );
    assert_ne!(
        slow.planned_bytes,
        Some(block_byte_estimate(&config, &streaks[7], FPS))
    );
}

/// Watch in Game (#2113) plans the capture's batch on a drive that has no
/// room for its takes, since it records none, and leaves no route junction
/// behind it.
#[test]
fn a_watch_plans_the_captures_batch_without_room_and_leaves_no_junction() {
    let root = Scratch::new("batch_watch_plan");
    let mut config = config(&root, CaptureMode::FrameSequence);
    // A capture drive that can't exist: a real capture is refused room.
    config.capture_directories = vec![root.join("no_room")];
    let streaks = payload();
    let refused = build_batch_queue_with(
        streaks.clone(),
        &config,
        &std::collections::HashMap::new(),
        |_| Some(0),
        RouteLinks::Make(OtherBatches::NoneRunning),
    );
    assert!(refused.is_err(), "a capture with no room is refused");

    let jobs = build_watch_queue(streaks.clone(), &config).expect("a watch needs no room");
    let (captured, _) = build_golden_batch(&streaks, &config);
    let file = |jobs: &[PatchJob]| {
        crate::patch::runtime_batch::batch_file_playing(
            jobs,
            &streaks,
            config.decal_flush,
            &std::collections::HashMap::new(),
            false,
        )
        .unwrap()
    };
    assert_eq!(file(&jobs), file(&captured), "the same plan as a capture");
    // The capture planned just above made its junction (a capture batch's
    // guard unlinks it at the batch's end); a watch makes none of its own.
    let route = root.join("game").join(drive_route(0));
    crate::sys::junction::remove(&route).unwrap();
    build_watch_queue(streaks, &config).unwrap();
    assert!(!route.exists());
}

/// #2350: Watch in Game records nothing, so it makes no capture link, and
/// a real folder with drive 0's link name and a file in it and an empty one
/// with drive 1's are neither used nor touched. (It used to be refused with a capture
/// batch's message, and its clean-up deleted the empty folder.)
#[test]
fn a_watch_plans_past_a_real_route_folder_and_leaves_it() {
    let root = Scratch::new("batch_watch_real_route");
    let mut config = config(&root, CaptureMode::FrameSequence);
    config.capture_directories = vec![root.join("takes"), root.join("takes_2")];
    let full = root.join("game").join(drive_route(0));
    std::fs::create_dir_all(&full).unwrap();
    let take = full.join("take.avi");
    std::fs::write(&take, b"take").unwrap();
    let empty = root.join("game").join(drive_route(1));
    std::fs::create_dir_all(&empty).unwrap();

    build_watch_queue(payload(), &config).expect("a watch plans past the folders");

    assert_eq!(std::fs::read(&take).unwrap(), b"take");
    assert!(!crate::sys::junction::is_junction(&full));
    assert!(empty.is_dir(), "an empty real folder stays too");
}

/// #2350: an OBS-mode batch records through no capture link (the game only
/// echoes a marker, and OBS writes its own file), so a real folder with
/// drive 0's link name and a file in it stays as it was.
#[test]
fn an_obs_batch_builds_past_a_real_route_folder_and_leaves_it() {
    let root = Scratch::new("batch_obs_real_route");
    let config = config(&root, CaptureMode::Obs);
    let route = root.join("game").join(drive_route(0));
    std::fs::create_dir_all(&route).unwrap();
    let take = route.join("take.avi");
    std::fs::write(&take, b"take").unwrap();

    build_golden_batch(&payload(), &config);

    assert_eq!(std::fs::read(&take).unwrap(), b"take");
    assert!(!crate::sys::junction::is_junction(&route));
}

/// #2350: with a real folder holding a take at drive 0's link name, a
/// capture batch's helper cfg records every clip through the next name,
/// which links to the drive's session folder, and the folder and its take
/// stay as they were.
#[test]
fn a_batch_records_through_the_next_name_past_a_real_folder() {
    let root = Scratch::new("batch_next_link_name");
    let config = config(&root, CaptureMode::DirectToVideo);
    let real = root.join("game").join(drive_route(0));
    std::fs::create_dir_all(&real).unwrap();
    let take = real.join("take.avi");
    std::fs::write(&take, b"take").unwrap();

    let (jobs, _) = build_golden_batch(&payload(), &config);

    let next = super::route_links::capture_link_name(0, 2);
    let cfg = std::fs::read_to_string(root.join("game").join("dod").join("dodstudio_helper.cfg"))
        .unwrap();
    for block in jobs.iter().flat_map(|j| j.blocks.iter()) {
        assert!(
            cfg.contains(&format!(
                "mirv_movie_filename {next}/{}_b{}\"",
                block.demo_name, block.block_index
            )),
            "{cfg}"
        );
    }
    assert!(!cfg.contains(&format!("{}/", drive_route(0))), "{cfg}");
    let link = root.join("game").join(&next);
    let session = root.join("takes").join("session_golden");
    std::fs::write(session.join("probe"), b"x").unwrap();
    assert!(
        link.join("probe").is_file(),
        "the next name links to the session"
    );
    assert_eq!(std::fs::read(&take).unwrap(), b"take");
    assert!(!crate::sys::junction::is_junction(&real));
    crate::sys::junction::remove(&link).unwrap();
}
