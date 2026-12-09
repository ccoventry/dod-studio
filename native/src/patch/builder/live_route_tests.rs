//! Render While Capturing batches write each clip through a folder link of
//! its own, which Studio can point at another capture drive before the clip
//! starts (#1489).

use super::tests::{mock_config_in, streak_with_kills};
use super::*;

/// A batch of two clips far apart in one demo, on two capture drives in the
/// test's own folder: the jobs, the helper cfg, the game's folder and the
/// two drives.
fn build_two_drive_batch(
    tag: &str,
    mode: crate::patch::CaptureMode,
    render_while_capturing: bool,
) -> (
    Vec<PatchJob>,
    String,
    std::path::PathBuf,
    [std::path::PathBuf; 2],
) {
    let mut config = mock_config_in(tag);
    let game = game_root(&config);
    let drives = [game.join("drive_a"), game.join("drive_b")];
    for drive in &drives {
        std::fs::create_dir_all(drive).unwrap();
    }
    config.capture_directories = drives.to_vec();
    config.session_id = "session_live".to_string();
    config.capture_mode = mode;
    config.agr_fps = 60;
    config.render_while_capturing = render_while_capturing;
    let streaks = vec![
        streak_with_kills(1000, 1200, &[1000, 1200]),
        streak_with_kills(9000, 9300, &[9000, 9300]),
    ];
    let (jobs, _) = build_batch_queue(streaks, &config, &std::collections::HashMap::new()).unwrap();
    let cfg = std::fs::read_to_string(game.join("dod").join("dodstudio_helper.cfg")).unwrap();
    (jobs, cfg, game, drives)
}

fn blocks(jobs: &[PatchJob]) -> Vec<&crate::patch::types::CaptureBlock> {
    jobs.iter().flat_map(|j| j.blocks.iter()).collect()
}

fn canonical(path: &std::path::Path) -> std::path::PathBuf {
    crate::sys::junction::plain_canonical(path).unwrap()
}

#[test]
fn a_render_while_capturing_batch_writes_each_clip_through_a_link_of_its_own() {
    let (jobs, cfg, game, _) =
        build_two_drive_batch("live_links", crate::patch::CaptureMode::DirectToVideo, true);
    let blocks = blocks(&jobs);
    assert_eq!(blocks.len(), 2);
    for block in &blocks {
        let name = take_link_name(&block.demo_name, block.block_index);
        let link = game.join(&name);
        assert_eq!(block.route_link.as_deref(), Some(link.as_path()));
        // The link points at the planned drive's session folder: the take
        // folder's parent, so the take lands where the plan says.
        assert_eq!(
            crate::sys::junction::target(&link).unwrap(),
            canonical(block.take_folder.parent().unwrap())
        );
        assert!(
            cfg.contains(&format!(
                "alias {}_route_{} \"mirv_movie_filename {name}/{}_b{}\"",
                block.demo_name, block.block_index, block.demo_name, block.block_index
            )),
            "{cfg}"
        );
    }
    assert!(
        !game.join("_route_0").exists(),
        "no drive link: nothing writes through one"
    );
    assert!(!cfg.contains("_route_0/"), "{cfg}");
    remove_take_links(&game);
}

/// Pointing a clip's link at the other drive before the clip starts is all
/// a move takes: the game's relative path then lands there, in the folder of
/// the same name under that drive's session folder.
#[test]
fn a_repointed_link_sends_the_clip_to_the_other_drive() {
    let (jobs, _, game, drives) = build_two_drive_batch(
        "live_repoint",
        crate::patch::CaptureMode::DirectToVideo,
        true,
    );
    let block = blocks(&jobs)[1];
    let planned = block.take_folder.parent().unwrap().to_path_buf();
    let other = if planned.starts_with(&drives[0]) {
        &drives[1]
    } else {
        &drives[0]
    };
    let other_session = other.join("session_live");
    std::fs::create_dir_all(&other_session).unwrap();
    let link = block.route_link.clone().unwrap();
    crate::sys::junction::repoint(&link, &other_session).unwrap();

    // What HLAE does with `mirv_movie_filename <link>/<demo>_b<N>`.
    let folder = format!("{}_b{}", block.demo_name, block.block_index);
    let through = game.join(link.file_name().unwrap()).join(&folder);
    std::fs::create_dir_all(through.join("take0000")).unwrap();
    std::fs::write(through.join("take0000").join("video.avi"), b"x").unwrap();

    assert!(
        other_session
            .join(&folder)
            .join("take0000/video.avi")
            .is_file()
    );
    assert!(!planned.join(&folder).exists());
    remove_take_links(&game);
}

#[test]
fn without_render_while_capturing_each_clip_keeps_its_drives_route() {
    let (jobs, cfg, game, _) =
        build_two_drive_batch("live_off", crate::patch::CaptureMode::DirectToVideo, false);
    for block in blocks(&jobs) {
        assert_eq!(block.route_link, None);
        assert!(
            cfg.contains(&format!(
                "mirv_movie_filename {}/{}_b{}\"",
                drive_route(block.drive_index),
                block.demo_name,
                block.block_index
            )),
            "{cfg}"
        );
    }
    assert!(!cfg.contains(TAKE_LINK_PREFIX), "{cfg}");
    let links = std::fs::read_dir(&game)
        .unwrap()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(TAKE_LINK_PREFIX)
        })
        .count();
    assert_eq!(links, 0);
}

/// OBS records outside HLAE's movie path, so no link would steer it.
#[test]
fn obs_mode_keeps_the_drive_routes() {
    let (jobs, cfg, ..) = build_two_drive_batch("live_obs", crate::patch::CaptureMode::Obs, true);
    assert!(blocks(&jobs).iter().all(|b| b.route_link.is_none()));
    assert!(!cfg.contains(TAKE_LINK_PREFIX), "{cfg}");
}

/// AGR's `.agr` goes through the same link as its sound, into the take
/// folder made ahead for it.
#[test]
fn an_agr_batch_writes_both_recordings_through_the_clips_link() {
    let (jobs, cfg, game, _) =
        build_two_drive_batch("live_agr", crate::patch::CaptureMode::Agr, true);
    for block in blocks(&jobs) {
        let name = take_link_name(&block.demo_name, block.block_index);
        let agr = agr_route_path(&name, &block.demo_name, block.block_index);
        assert!(cfg.contains(&format!("mirv_agr start {agr};")), "{cfg}");
        assert!(block.take_folder.is_dir(), "mirv_agr makes no folder");
        let via_link = game.join(&agr);
        assert_eq!(
            canonical(via_link.parent().unwrap()),
            canonical(&block.take_folder)
        );
    }
    remove_take_links(&game);
}

/// Links left by a batch that never ended go when the next one is built;
/// a real folder that happens to share the prefix stays.
#[test]
fn leftover_links_are_cleared_but_never_a_real_folder() {
    let config = mock_config_in("live_leftovers");
    let game = game_root(&config);
    let target = game.join("old_drive");
    std::fs::create_dir_all(target.join("kept")).unwrap();
    let stale = game.join(format!("{TAKE_LINK_PREFIX}dodstudio_chain_09_b3"));
    crate::sys::junction::create(&stale, &target).unwrap();
    let real = game.join(format!("{TAKE_LINK_PREFIX}not_a_link"));
    std::fs::create_dir_all(&real).unwrap();

    remove_take_links(&game);

    assert!(
        std::fs::symlink_metadata(&stale).is_err(),
        "the link is gone"
    );
    assert!(target.join("kept").is_dir(), "and what it pointed at stays");
    assert!(real.is_dir(), "a real folder is never removed");
}

/// The test link `live_routes` makes for each capture folder is gone after,
/// whatever it found.
#[test]
fn the_link_check_leaves_no_link_behind() {
    let mut config = mock_config_in("live_probe");
    let game = game_root(&config);
    let drive = game.join("drive_a");
    std::fs::create_dir_all(&drive).unwrap();
    config.capture_directories = vec![drive];
    config.render_while_capturing = true;
    assert!(live_routes(&config, &game));
    assert!(std::fs::symlink_metadata(game.join(format!("{TAKE_LINK_PREFIX}probe"))).is_err());
    config.render_while_capturing = false;
    assert!(!live_routes(&config, &game));
}
