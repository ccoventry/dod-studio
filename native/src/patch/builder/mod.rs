// patch/builder/mod.rs
// Batch job construction: `build_batch_queue`, the steps it runs in order,
// and the init commands it adds. The helpers it uses live beside it —
// `passes` (the batch planner: which demo loads and blocks a batch makes,
// with no side effects), `blocks` (highlights into chain jobs and recording
// blocks), `schedule`
// (each job's scheduled commands and director events), `helper_cfg` (the
// helper cfg's aliases), `timing` (tick walks, roll floors, block merging),
// `speed` (the fast-forward and normal-speed aliases), `kill_gaps` (long
// gaps between kills recorded sped up, #831), `alloc` (drive allocation),
// `session_folders` (the empty session folders of a refused batch),
// `workspace` (junctions and the legacy channel-based worker spawner),
// `safe_stem` (the playdemo-safe name of a demo copy).
// Calls std::fs::create_dir_all and std::thread::spawn — native-only.

use crate::game_config::final_init_commands;
use crate::patch::engine::StreamPatcher;
use crate::patch::types::{
    CaptureStreak, CaptureWorker, CommandRelation, PatchEvent, PatchJob, PatcherConfig,
};
use crate::shared::paths::{CHAIN_DEMO_PREFIX, PRIMER_DEMO_STEM};
use std::sync::{Arc, atomic::AtomicBool};

mod alloc;
mod blocks;
mod helper_cfg;
pub mod kill_gaps;
mod passes;
pub mod planned_kills;
mod route_links;
mod safe_stem;
mod schedule;
mod session_folders;
mod speed;
mod timing;
mod workspace;

use alloc::DriveBudget;
// The builder's tests reach these through `use super::*`.
#[cfg(test)]
use alloc::{allocate_blocks_first_fit_decreasing, no_room_message};
use blocks::{Blocks, HighlightGroup, cut_blocks, group_highlights};
#[cfg(test)]
use helper_cfg::record_alias_lines;
use helper_cfg::{
    helper_cfg_preamble, next_alias_line, remove_previous_batch_cfgs, route_alias_line,
    write_helper_cfg,
};
use passes::{Pass, plan_batch};
pub use route_links::batch_capture_links;
use route_links::{CaptureLinks, OtherBatches, make_capture_links, pick_capture_links};
#[cfg(test)]
use safe_stem::NAME_ROOM;
pub use safe_stem::playdemo_safe_stem;
use schedule::{
    ChainJob, ClipWindow, JobSchedule, clip_window, director_events, frame_times_for,
    log_post_roll_cut, real_time_stretches,
};
use session_folders::NewSessionFolders;
pub use speed::*;
pub use timing::*;
pub use workspace::*;

/// The `fps_max` OBS mode gives the game: twice OBS's rate (see
/// `final_init_commands`), within the engine's own 1000 cap. A rate that
/// isn't positive counts as 60, the OBS preflight's floor.
pub(crate) fn obs_game_fps_max(config: &PatcherConfig) -> i32 {
    let obs_fps = if config.obs_capture_fps > 0 {
        config.obs_capture_fps
    } else {
        60
    };
    obs_fps.saturating_mul(2).min(1000)
}

/// The `host_framerate` that makes `mirv_agr` record at `effective_agr_fps`.
pub fn agr_host_framerate(config: &PatcherConfig) -> f32 {
    1.0 / config.effective_agr_fps() as f32
}

/// The `.agr` file a block records to, inside its take folder. Named after the
/// block rather than a fixed `take.agr` so a file copied out of its folder
/// still says which take it is.
pub fn agr_file_name(demo_name: &str, block_index: usize) -> String {
    format!("{demo_name}_b{block_index}.agr")
}

/// The first name of the folder link beside `hl.exe` a block on capture
/// drive `drive_idx` is written through when each clip keeps the drive the
/// plan gave it: one per drive, pointing at its session folder. A batch
/// uses the next name when something else has it
/// ([`route_links::capture_link_name`], #2350).
pub fn drive_route(drive_idx: usize) -> String {
    route_links::capture_link_name(drive_idx, 1)
}

/// The folder link beside `hl.exe` a block is written through when the
/// batch routes each clip through its own (#1489, [`live_routes`]): one per
/// block, which Studio may point at another capture drive's session folder
/// before the clip starts. Starts with [`TAKE_LINK_PREFIX`].
pub fn take_link_name(demo_name: &str, block_index: usize) -> String {
    format!("{TAKE_LINK_PREFIX}{demo_name}_b{block_index}")
}

/// What every per-block link's name starts with ([`take_link_name`]): the
/// links a batch's end and the next batch's start clear.
pub const TAKE_LINK_PREFIX: &str = "_take_";

/// How a batch's clips reach their capture drives.
#[derive(Debug, Clone, Copy)]
enum Routing<'a> {
    /// Through each drive's capture link, by the name picked for it
    /// (`links`, [`drive_route`]): each clip's drive is the plan's.
    ByDrive { links: &'a CaptureLinks },
    /// Through a link of each clip's own beside `hl.exe` in `game_root`
    /// ([`take_link_name`], [`live_routes`]), which Studio may point at
    /// another drive before the clip starts (#1489).
    PerClip { game_root: &'a std::path::Path },
}

impl Routing<'_> {
    /// The link name a block's take is written through.
    fn link_name(self, demo_name: &str, block_index: usize, drive_idx: usize) -> String {
        match self {
            Routing::ByDrive { links } => links.name(drive_idx),
            Routing::PerClip { .. } => take_link_name(demo_name, block_index),
        }
    }

    /// The block's own link (`CaptureBlock::route_link`), named `name`;
    /// `None` when it writes through its drive's.
    fn own_link(self, name: &str) -> Option<std::path::PathBuf> {
        match self {
            Routing::ByDrive { .. } => None,
            Routing::PerClip { game_root } => Some(game_root.join(name)),
        }
    }
}

/// The path `mirv_agr start` is given for a block written through the link
/// `route` ([`drive_route`] or [`take_link_name`]): the same link
/// `mirv_movie_filename` uses, so it lands in the block's `take_folder`.
///
/// Relative, and unquoted, on purpose. Both were settled offline rather than
/// assumed (#450's one open question):
///
/// - **Relative works.** `AfxHookGoldSrc.dll` (2.25.3) hands `mirv_agr start`'s
///   argument, converted to UTF-16 and otherwise untouched, straight to
///   `_wfopen_s` (the call at `+0x28bfb`). A relative path therefore resolves
///   against `hl.exe`'s working directory, which the custom loader leaves at
///   the game root (`docs/hlae_protocols.md`) — the folder the capture links
///   are made in.
/// - **An absolute path cannot get here at all.** GoldSrc's tokenizer splits a
///   bare word at `:` (`COM_Parse`; addresses here are the pre-Anniversary
///   `hw.dll`'s, `0x1d2b1ae`), so `C:\x.agr` reaches HLAE as `C` — #403's
///   "writes nothing unquoted". It must be
///   quoted, but an alias body cannot carry quotes: `alias` rebuilds its body
///   from the parsed arguments (`0x1d27cf0`), dropping every quote. `exec` of
///   a per-block cfg is no way round it either — from a demo it is refused
///   unless the file is on a short class/map-config whitelist (`0x1d27858`),
///   and an alias invoked from a demo runs its body with the same privilege
///   (`0x1d28647`). And a quoted absolute path typed straight into a
///   ConsoleCommand frame has 64 bytes to fit in, which a real capture folder
///   plus a file name does not.
///
/// The relative form contains none of the characters the tokenizer splits on
/// (`{ } ( ) ' , :`, quotes, whitespace), so it survives both the alias and
/// the tokenizer as one argument. It also never appears in a demo frame: the
/// frame carries only the `<demo>_route_<N>` alias name, as in every mode.
pub fn agr_route_path(route: &str, demo_name: &str, block_index: usize) -> String {
    format!(
        "{route}/{demo_name}_b{block_index}/{}",
        agr_file_name(demo_name, block_index)
    )
}

/// The hook DLL's camera follow for HLTV demos (goldsrc-hooks
/// `spectator_follow.rs`, #206): the command that puts the camera on a
/// player by number, and the setting that keeps it there through their death.
pub const SPEC_TARGET: &str = "ds_spec_target";
pub const SPEC_LOCK: &str = "ds_spec_lock";
/// The game's first-person spectator mode (HL's `OBS_IN_EYE`): an HLTV demo
/// otherwise plays in a chase camera behind the player.
pub const IN_EYE: &str = "spec_mode 4";

/// The hook DLL's `ds_capture_run_in_background` (goldsrc-hooks
/// `run_in_background.rs`), which every batch turns on.
pub const RUN_IN_BACKGROUND: &str = "ds_capture_run_in_background";

/// Bytes one recording block is expected to need on its capture drive: the
/// figure `build_batch_queue` routes blocks to drives by. A take with the HUD
/// as streams of its own is billed for them ([`with_hud_streams`]) where HLAE
/// writes the picture to disk; OBS captures one picture, and an AGR take's
/// pictures all go to FFmpeg's null muxer.
fn block_byte_estimate(config: &PatcherConfig, streak: &CaptureStreak, demo_fps: f32) -> u64 {
    let recorded_frames = last_kill_frame(streak) - first_kill_frame(streak);
    let anchor_duration = recorded_frames as f32 / demo_fps.max(1.0);
    let clip_duration_secs = config.calculate_total_capture_duration(anchor_duration);
    if config.capture_mode == crate::patch::CaptureMode::Agr {
        crate::sys::disk::calculate_agr_bytes(config.effective_agr_fps(), clip_duration_secs)
    } else if config.capture_mode == crate::patch::CaptureMode::Obs {
        // OBS's encoder takes, by its quality setting (#1096).
        crate::sys::disk::calculate_obs_bytes(
            config.obs.recording_quality,
            config.resolution_width,
            config.resolution_height,
            config.obs_capture_fps,
            clip_duration_secs,
        )
    } else if config.capture_mode == crate::patch::CaptureMode::DirectToVideo
        && config.ffmpeg_capture_codec != crate::patch::types::CaptureCodec::RawVideo
    {
        // A compressed take, not raw frames (#1096).
        let picture = crate::sys::disk::calculate_lossless_video_bytes(
            config.resolution_width,
            config.resolution_height,
            config.capture_fps,
            clip_duration_secs,
        );
        with_hud_streams(
            config,
            picture,
            crate::sys::disk::LOSSLESS_SEPARATE_HUD_FACTOR,
        )
    } else {
        let picture = crate::sys::disk::calculate_raw_sequence_bytes(
            config.resolution_width,
            config.resolution_height,
            config.capture_fps,
            clip_duration_secs,
        );
        with_hud_streams(config, picture, crate::sys::disk::RAW_SEPARATE_HUD_FACTOR)
    }
}

/// `picture_bytes` for a take whose HUD stays in the picture, `factor` times
/// that when HLAE writes it as streams of its own.
fn with_hud_streams(config: &PatcherConfig, picture_bytes: u64, factor: f64) -> u64 {
    if crate::game_config::separate_hud(config) {
        (picture_bytes as f64 * factor) as u64
    } else {
        picture_bytes
    }
}

/// What each recording block of a batch is expected to need on the one
/// capture drive it is written to, before `build_batch_queue` runs: the
/// pieces the automatic take cleanup (#644) makes room for, drive by drive.
/// The blocks are the batch planner's ([`plan_batch`]), the ones
/// `build_batch_queue` records, in play order. A block that merges several
/// highlights is billed at the sum of their own estimates, so a block is
/// never under-counted for the footage its highlights share.
pub fn estimate_batch_capture_blocks(
    streaks: &[CaptureStreak],
    config: &PatcherConfig,
) -> Vec<u64> {
    plan_batch(streaks, config)
        .iter()
        .flat_map(|pass| {
            pass.blocks.sources.iter().map(|sources| {
                sources
                    .iter()
                    // A block's sources index `streaks`, the plan's own input.
                    .map(|&i| block_byte_estimate(config, &streaks[i], pass.demo_fps))
                    .fold(0u64, u64::saturating_add)
            })
        })
        .collect()
}

/// The hook DLL's `ds_capture_stay_behind` (goldsrc-hooks `hlae_window.rs`),
/// which every batch sets from `PatcherConfig::keep_game_behind`.
pub const STAY_BEHIND: &str = "ds_capture_stay_behind";

/// The console line that sets it for a batch. Off is 2, not 0: 0 leaves HLAE
/// taking the game window's title bar off as each clip starts, which can shift
/// the clip's first frames (goldsrc-hooks `hlae_window.rs`).
pub fn stay_behind_line(keep_game_behind: bool) -> String {
    format!("{STAY_BEHIND} {}", if keep_game_behind { 1 } else { 2 })
}

/// On a capture batch's game launch line, with `keep_game_behind` on: the hook
/// DLL keeps the window behind from the moment it opens, before the pipe can
/// carry the setting (goldsrc-hooks `hlae_window::START_BEHIND_FLAG`; keep the
/// two in step). The engine ignores a `-` argument it doesn't know.
pub const START_BEHIND_ARG: &str = "-dodstudio_start_behind";

/// Whether a patched batch plays the primer demo before its first chain job,
/// given whether the launch injects the hook DLL (`config.goldsrc_hooks_dll()`,
/// the test `build_hlae_process` makes).
///
/// The primer loads the first map once so the real first demo isn't dark, and
/// plays [`crate::patch::PRIMER_DELAY_TICKS`] before `playdemo`. With the hook
/// DLL neither is needed (#365): its `lightmap_gamma` fixes the first load's
/// lighting (#397), the first demo goes over its pipe only after config.cfg
/// and movie.cfg have run (#705), and `GameHandoff`'s settle wait covers the
/// delay. Every chain job carries `init_commands` and `sys_autodir` itself
/// ([`final_init_commands`]). Without the DLL nothing else covers the first
/// two, so the primer stays. Studio's batches always have the hook DLL: one
/// without it is refused before launch (studio's
/// `capture_guards::require_hook_dll`, #2409), so `false` here is only the
/// path for a config with no hook DLL, which Studio no longer starts.
pub fn plays_primer(hook_dll: bool) -> bool {
    !hook_dll
}

/// Builds a capture batch: one [`PatchJob`] per demo and player (and slot, on
/// an HLTV demo) whose highlights `raw_streaks` lists (plus the primer first when
/// [`plays_primer`]), each block routed to a capture drive, and the helper
/// cfg every job's scheduled commands call into. Returns the jobs in play
/// order and the headroom left on each capture drive the batch records to.
///
/// `global_arrays` holds each demo's frame times when the caller has them,
/// by demo path; a highlight's own `frame_times` stand in otherwise.
///
/// Side effects, in the game's folder: removes the previous batch's cfg
/// files, writes `dodstudio_helper.cfg`, makes or repoints each capture
/// drive's link (`route_links`; an older Studio's `_route_<N>` links are
/// unlinked) or, when each clip routes through its own, its
/// `_take_<demo>_b<N>` link ([`live_routes`]), and the session folders
/// (neither in OBS mode, [`RouteLinks`]), and in AGR mode every block's
/// take folder. A real folder or file with a link's name is never touched:
/// the link takes the next name.
/// Logs a warning for rolls shorter than the capture needs, a note for each
/// Scheduled Command that runs during fast-forward and each post-roll cut at
/// a demo's end, and whether the takes record sound (#2300).
///
/// Errors when `game_path` has no parent folder or `primary_media_dir` is
/// unset (`NotFound`), when a block fits on no capture drive, when a drive a
/// block is routed to gets no capture link (every name taken, or the link
/// can't be made, #2350), and when a folder or the helper cfg can't be made.
/// The session folders it made go again then ([`NewSessionFolders`]).
pub fn build_batch_queue(
    raw_streaks: Vec<CaptureStreak>,
    config: &PatcherConfig,
    global_arrays: &std::collections::HashMap<std::path::PathBuf, std::sync::Arc<Vec<f32>>>,
) -> Result<(Vec<PatchJob>, Vec<crate::patch::types::DriveHeadroom>), std::io::Error> {
    let _configs_read_once = crate::game_config::hold_followed_execs(config);
    let planned = build_batch_queue_with(
        raw_streaks,
        config,
        global_arrays,
        alloc::plannable_free_bytes,
        RouteLinks::Make(OtherBatches::now()),
    )?;
    // A capture batch's own line: a watch records nothing (#2300).
    crate::game_config::sound_export::log_sound_export(config);
    Ok(planned)
}

/// Whether a batch's build makes the folder links beside `hl.exe` that the
/// game records through: each capture drive's link
/// ([`make_capture_links`]), or a live batch's per-clip links
/// ([`make_take_links`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RouteLinks {
    /// A capture batch: they are made, except in OBS mode, where OBS writes
    /// its own file and the game records nothing through them. Whether
    /// another batch may be recording decides whether an earlier batch's
    /// link may be pointed at this one's folder ([`OtherBatches`]).
    Make(OtherBatches),
    /// A batch that records nothing (Watch in Game): none is made, so a real
    /// folder of a link's name beside the game neither stops it nor is
    /// touched.
    None,
}

/// [`build_batch_queue`] for a batch that records nothing: Watch in Game
/// (#2113), which plays a highlight as its capture would. The plan is the
/// capture's, but no drive needs room for a take, so none is refused for
/// lack of it, and no folder link is made beside the game
/// ([`RouteLinks::None`]): the watch's batch file has no line that records
/// through one (`patch::watch_batch`). So a real folder of a link's name
/// there (#2350) is neither read nor touched by a watch.
pub fn build_watch_queue(
    raw_streaks: Vec<CaptureStreak>,
    config: &PatcherConfig,
) -> Result<Vec<PatchJob>, std::io::Error> {
    // Room on every drive, far from overflowing any sum the planner makes.
    const ROOM: u64 = u64::MAX / 4;
    build_batch_queue_with(
        raw_streaks,
        config,
        &std::collections::HashMap::new(),
        |_| Some(ROOM),
        RouteLinks::None,
    )
    .map(|(jobs, _)| jobs)
}

/// [`build_batch_queue`] with each capture directory's free bytes read from
/// `free_of`, so the golden tests plan against a drive of a known size and
/// don't depend on the free space of the machine running them.
pub(super) fn build_batch_queue_with(
    raw_streaks: Vec<CaptureStreak>,
    config: &PatcherConfig,
    global_arrays: &std::collections::HashMap<std::path::PathBuf, std::sync::Arc<Vec<f32>>>,
    free_of: impl FnMut(&std::path::Path) -> Option<u64>,
    route_links: RouteLinks,
) -> Result<(Vec<PatchJob>, Vec<crate::patch::types::DriveHeadroom>), std::io::Error> {
    // Each config is read once for the whole plan, also when no caller holds
    // them (`hold_followed_execs`), so every demo's jobs agree.
    let _configs_read_once = crate::game_config::hold_followed_execs(config);
    let passes = plan_batch(&raw_streaks, config);
    warn_short_rolls(config);

    let dod_dir = game_mod_dir(config)?;
    remove_previous_batch_cfgs(&dod_dir);
    let game_root = game_root(config);
    remove_take_links(&game_root);
    let batch_live = live_routes(config, &game_root);
    // Snapshot every capture directory's free bytes so each clip is routed
    // to a drive with room for it at build time.
    let mut drives = DriveBudget::snapshot(&config.capture_directories, free_of);
    let windows_keep_free = crate::sys::windows_drive::raised_on_any(
        &config.capture_directories,
        alloc::FAILOVER_THRESHOLD,
    );
    if let Some(keep_free) = windows_keep_free {
        alloc::log_windows_drive_folders(&config.capture_directories, keep_free);
    }
    drives.note_windows_drive(windows_keep_free);
    let new_folders = NewSessionFolders::before_the_build(config);
    let session_dir = make_session_dir(config)?;
    // OBS mode records through no link: the game only echoes a marker at a
    // block's start and OBS writes its own file (`helper_cfg`).
    let route_links = match route_links {
        RouteLinks::Make(_) if config.capture_mode == crate::patch::CaptureMode::Obs => {
            RouteLinks::None
        }
        other => other,
    };
    // Each drive's link name is picked before any clip is routed, since the
    // helper cfg names it; the links are made once the drives in use are
    // known, below.
    let capture_links = match route_links {
        RouteLinks::Make(others) if !batch_live => pick_capture_links(config, &game_root, others),
        _ => CaptureLinks::unpicked(),
    };

    let mut helper_cfg = helper_cfg_preamble(config, &dod_dir);
    announce_capture_mode(config);

    let total_jobs = passes.len();
    let mut jobs = Vec::new();
    if total_jobs > 0 {
        helper_cfg.push_str("# Demo specific next demos\n");
    }
    // The primer, only when the launch has no hook DLL ([`plays_primer`],
    // #365). It is then first, so a test asserting on this queue gets one job
    // more than the streak groups it passed in; with the DLL the game starts
    // on dodstudio_chain_01 directly.
    if let Some(first_pass) = passes.first()
        && plays_primer(config.goldsrc_hooks_dll().is_some())
    {
        let (primer, alias_line) = primer_job(config, first_pass.group.source_demo, &dod_dir);
        helper_cfg.push_str(&alias_line);
        jobs.push(primer);
    }

    let batch = BatchContext {
        config,
        highlights: &raw_streaks,
        global_arrays,
        dod_dir: &dod_dir,
        session_dir: &session_dir,
        total_jobs,
        routing: if batch_live {
            Routing::PerClip {
                game_root: &game_root,
            }
        } else {
            Routing::ByDrive {
                links: &capture_links,
            }
        },
    };
    for (job_idx, pass) in passes.into_iter().enumerate() {
        jobs.push(chain_job(
            &batch,
            job_idx,
            pass,
            &mut drives,
            &mut helper_cfg,
        )?);
    }

    // Every patched demo lands in dod/, never on a capture directory, so the
    // drives in use are only those that receive a recording block (#8).
    let utilized_drives: std::collections::HashSet<usize> = jobs
        .iter()
        .flat_map(|j| j.blocks.iter().map(|b| b.drive_index))
        .collect();
    match route_links {
        RouteLinks::None => {}
        RouteLinks::Make(_) if batch_live => {
            make_take_links(&jobs)?;
            crate::log_markdown(&crate::messages::live_routes_on(
                jobs.iter().map(|j| j.blocks.len()).sum(),
            ));
        }
        RouteLinks::Make(_) => make_capture_links(capture_links, &utilized_drives)?,
    }
    make_agr_take_folders(config, &jobs)?;
    write_helper_cfg(&dod_dir, &helper_cfg)?;

    let planned = drives.one_at_a_time;
    if planned.blocks > 0 {
        crate::log_markdown(&crate::messages::room_plan(
            planned.blocks,
            planned.waits,
            alloc::TAKES_STILL_ON_DISK,
        ));
    }
    let drive_headroom = drives.headroom(utilized_drives, &config.capture_directories);
    new_folders.keep();
    Ok((jobs, drive_headroom))
}

/// What every chain job of a batch reads and none changes.
struct BatchContext<'a> {
    config: &'a PatcherConfig,
    /// The batch's highlights as dispatched, for the `viewdemo` clock.
    highlights: &'a [CaptureStreak],
    global_arrays: &'a std::collections::HashMap<std::path::PathBuf, std::sync::Arc<Vec<f32>>>,
    dod_dir: &'a std::path::Path,
    session_dir: &'a std::path::Path,
    total_jobs: usize,
    /// How its clips reach their drives.
    routing: Routing<'a>,
}

/// The folder `hl.exe` is in: where the route links go and what the game's
/// relative paths resolve against.
fn game_root(config: &PatcherConfig) -> std::path::PathBuf {
    std::path::Path::new(&config.game_path)
        .parent()
        .unwrap_or(std::path::Path::new(""))
        .to_path_buf()
}

/// The game's mod folder (`dod/`) beside `config.game_path`: where every
/// patched demo and the helper cfg go, since it is the only place GoldSrc's
/// `playdemo` finds a demo (#8). `NotFound` when `game_path` has no parent.
fn game_mod_dir(config: &PatcherConfig) -> std::io::Result<std::path::PathBuf> {
    match std::path::Path::new(&config.game_path).parent() {
        Some(parent) => Ok(crate::shared::paths::mod_dir(parent)),
        None => Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "Target game output directory not found",
        )),
    }
}

/// The batch's session folder under `primary_media_dir` (the folder itself
/// when there is no session id), made if missing: where a block's take lands
/// when no capture directory is configured. `NotFound` when
/// `primary_media_dir` is unset.
fn make_session_dir(config: &PatcherConfig) -> std::io::Result<std::path::PathBuf> {
    let Some(active_export_dir) = config.primary_media_dir.clone() else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "Target game output directory not found",
        ));
    };
    let session_dir = if !config.session_id.is_empty() {
        active_export_dir.join(&config.session_id)
    } else {
        active_export_dir
    };
    if !session_dir.exists() {
        // A folder that can't be made shows up when the first take can't be
        // written there, which names the folder.
        let _ = std::fs::create_dir_all(&session_dir);
    }
    Ok(session_dir)
}

/// Says in the activity log how a direct-to-video or AGR batch records,
/// since neither writes the frame sequence the other modes do.
fn announce_capture_mode(config: &PatcherConfig) {
    if config.capture_mode == crate::patch::CaptureMode::DirectToVideo {
        crate::log_markdown(&crate::messages::direct_to_video_capture(
            config.ffmpeg_capture_codec.args(),
            crate::hlcr::scanner::VIDEO_FILE,
        ));
    }

    if config.capture_mode == crate::patch::CaptureMode::Agr {
        crate::log_markdown(&crate::messages::agr_capture(config.effective_agr_fps()));
    }

    let writes_streams = matches!(
        config.capture_mode,
        crate::patch::CaptureMode::FrameSequence | crate::patch::CaptureMode::DirectToVideo
    );
    if writes_streams && crate::game_config::separate_hud(config) {
        crate::log_markdown(crate::messages::SEPARATE_HUD_CAPTURE);
    }
}

/// The patched demo stem of chain job `job_idx` (0-based):
/// `dodstudio_chain_01` for the first.
fn chain_demo_name(job_idx: usize) -> String {
    format!("{}{:02}", CHAIN_DEMO_PREFIX, job_idx + 1)
}

/// The primer job, played before the first chain job when the launch has no
/// hook DLL: `first_source` (the first chain job's demo) patched to load its
/// map and, after [`crate::patch::PRIMER_DELAY_TICKS`], play
/// `dodstudio_chain_01`. Returns the job and the helper cfg line defining
/// the alias it schedules.
fn primer_job(
    config: &PatcherConfig,
    first_source: &str,
    dod_dir: &std::path::Path,
) -> (PatchJob, String) {
    let mut primer_init = config.init_commands.clone();
    primer_init.push("sys_autodir".to_string());

    // Every patched demo lands directly in the game's own dod/ folder --
    // that's the only place GoldSrc's `playdemo` can find it. This used
    // to resolve to capture_directories[0] instead, with the capture engine
    // copying it into dod/ as a second step -- pure redundant I/O, since
    // that copy loop already ran everything upfront before hl.exe even
    // launched, so dod/'s drive needed the full batch footprint either
    // way. capture_directories is only ever about where recorded video
    // blocks land now, not these small demo files. See issue #8.
    let primer_out = dod_dir.join(format!("{PRIMER_DEMO_STEM}.dem"));

    // Delay playdemo of the first chain to tick 500 (~5 seconds) to allow the engine to fully finish the
    // 2-second GoldSrc server handshake without buffer overflows before jumping to the first real chain.
    let primer_next_alias = format!("{PRIMER_DEMO_STEM}_next");
    let alias_line = format!("alias {primer_next_alias} \"playdemo {CHAIN_DEMO_PREFIX}01\"\n");
    let primer_scheduled = vec![(crate::patch::PRIMER_DELAY_TICKS, primer_next_alias)];

    let job = PatchJob {
        source_demo: first_source.to_string(),
        output_demo: primer_out,
        streaks: Vec::new(),
        target_player: None,
        init_commands: primer_init,
        scheduled_commands: primer_scheduled,
        director_events: Vec::new(),
        block_routes: Vec::new(),
        blocks: Vec::new(),
    };
    (job, alias_line)
}

/// Builds chain job `job_idx` from one planned pass (the highlights of one
/// demo and player, and slot on an HLTV demo, already cut into blocks):
/// routes each block to a drive in `drives`, schedules every clip, and
/// appends the job's route and `_next` aliases to `helper_cfg`. Errors when a
/// block fits on no drive or a capture directory's path can't be made
/// absolute.
fn chain_job(
    batch: &BatchContext,
    job_idx: usize,
    pass: Pass,
    drives: &mut DriveBudget,
    helper_cfg: &mut String,
) -> std::io::Result<PatchJob> {
    let config = batch.config;
    let Pass {
        group,
        demo_fps,
        blocks: cut,
        block_bytes,
    } = pass;
    let first = group.first();

    // An HLTV demo's camera follows no one by itself (#247): every clip
    // puts it on the highlight's player, by number (slot + 1), and the
    // lock keeps it there through their death. A job's highlights all come
    // from one slot (`group_highlights`), so the first one's is every clip's.
    let spectate = first
        .spectated
        .then(|| format!("{SPEC_TARGET} {}", first.player_index + 1));
    let director_events = director_events(&group);
    let total_demo_frames = first.total_demo_frames;

    let demo_name = chain_demo_name(job_idx);
    // Lands directly in dod/ -- see `primer_job` for why.
    let output_demo = batch.dod_dir.join(format!("{}.dem", demo_name));

    let assignments = drives.allocate(&block_bytes, config)?;
    let (mut blocks, block_routes) = capture_blocks(
        batch,
        &demo_name,
        &cut,
        &block_bytes,
        &assignments,
        helper_cfg,
    )?;
    helper_cfg.push_str(&next_alias_line(&demo_name, job_idx, batch.total_jobs));

    let spectated = spectate.is_some();
    let job = ChainJob {
        demo_name: &demo_name,
        index: job_idx,
        total: batch.total_jobs,
        clip_count: cut.streaks.len(),
        demo_fps,
        spectate,
    };
    let scheduled_commands = schedule_clips(batch, job, &cut, &mut blocks, total_demo_frames);

    let mut final_init_commands = final_init_commands(config);
    if spectated {
        final_init_commands.push(format!("{SPEC_LOCK} 1"));
    }

    Ok(PatchJob {
        source_demo: group.source_demo.to_string(),
        output_demo,
        streaks: cut.streaks,
        target_player: group.target_player.map(|s| s.to_string()),
        init_commands: final_init_commands,
        scheduled_commands,
        director_events,
        block_routes,
        blocks,
    })
}

/// One [`CaptureBlock`](crate::patch::types::CaptureBlock) per block of
/// `cut`, on the drive `assignments` gives it, sorted by block index, each
/// carrying its figure from `block_bytes` (index-aligned with `cut`), and
/// the job's `(start_tick, end_tick, drive)` block routes. Appends each
/// block's route alias to `helper_cfg`, in allocation order. The record
/// bounds and plan are left empty for [`schedule_clips`] to fill.
fn capture_blocks(
    batch: &BatchContext,
    demo_name: &str,
    cut: &Blocks,
    block_bytes: &[u64],
    assignments: &[(usize, usize)],
    helper_cfg: &mut String,
) -> std::io::Result<(
    Vec<crate::patch::types::CaptureBlock>,
    Vec<(i32, i32, usize)>,
)> {
    // Route aliases key off each block's original index in `cut`, not
    // allocation order, so the scheduling (which walks `cut` in its
    // original order) is unaffected.
    let mut block_routes = Vec::new();
    let mut blocks: Vec<crate::patch::types::CaptureBlock> = Vec::new();
    for &(block_index, drive_idx) in assignments {
        let streak = &cut.streaks[block_index];
        block_routes.push((streak.start_tick, streak.end_tick, drive_idx));
        let route = batch.routing.link_name(demo_name, block_index, drive_idx);
        helper_cfg.push_str(&route_alias_line(
            batch.config,
            demo_name,
            block_index,
            &route,
        ));

        let take_folder = take_folder(batch, demo_name, block_index, drive_idx)?;
        blocks.push(crate::patch::types::CaptureBlock {
            demo_name: demo_name.to_string(),
            block_index,
            drive_index: drive_idx,
            take_key: crate::shared::paths::take_key(&take_folder).unwrap_or_default(),
            take_folder,
            source_streak_indices: cut.sources[block_index].clone(),
            start_tick: streak.start_tick,
            end_tick: streak.end_tick,
            // Filled in by `schedule_clips`, which is where the record
            // bounds are actually derived. Left at 0 here rather than
            // duplicating that arithmetic.
            record_start_tick: 0,
            record_stop_tick: 0,
            ramped_gaps: 0,
            plan: None,
            planned_bytes: Some(block_bytes[block_index]),
            route_link: batch.routing.own_link(&route),
        });
    }
    blocks.sort_by_key(|b| b.block_index);
    Ok((blocks, block_routes))
}

/// The folder a block's take lands in.
///
/// Mirror of the junction target `make_capture_links` builds, so the two
/// can't drift: a drive's capture link points at `<capture_dir>/<session_id>`, and
/// HLAE writes `<demo_name>_b<block_index>` underneath it. With no capture
/// directories configured (the drive budget's sentinel), the session dir
/// under `primary_media_dir`, where output actually lands.
fn take_folder(
    batch: &BatchContext,
    demo_name: &str,
    block_index: usize,
    drive_idx: usize,
) -> std::io::Result<std::path::PathBuf> {
    let folder = format!("{}_b{}", demo_name, block_index);
    Ok(match batch.config.capture_directories.get(drive_idx) {
        Some(out_dir) => {
            let absolute_drive = std::path::absolute(out_dir)?;
            let session_root = if batch.config.session_id.is_empty() {
                absolute_drive
            } else {
                absolute_drive.join(&batch.config.session_id)
            };
            session_root.join(folder)
        }
        None => batch.session_dir.join(folder),
    })
}

/// A chain job's scheduled commands, sorted by tick: its start, every
/// clip's stages and Scheduled Commands, the hand-over and the breadcrumbs
/// up to `total_demo_frames`.
///
/// Also hands each of `blocks` the record window, ramp count and take plan
/// its clip was just scheduled with: the decal flush needs the frames that
/// end up in the take, which `start_tick`/`end_tick` are not, and the take
/// checks (#1084) need the plan.
fn schedule_clips(
    batch: &BatchContext,
    job: ChainJob,
    cut: &Blocks,
    blocks: &mut [crate::patch::types::CaptureBlock],
    total_demo_frames: i32,
) -> Vec<(i32, String)> {
    let config = batch.config;
    let demo_fps = job.demo_fps;
    let windows: Vec<ClipWindow> = cut
        .streaks
        .iter()
        .map(|streak| {
            let frame_times = frame_times_for(streak, batch.global_arrays);
            clip_window(streak, frame_times, config, demo_fps)
        })
        .collect();
    let real_time = real_time_stretches(&windows, &cut.chained_to_previous);
    let clip_1_speed_drop = windows.first().map_or(0, |window| window.speed_drop_tick);
    let mut schedule = JobSchedule::start(config, job, clip_1_speed_drop);
    let ramp_speed = config.kill_gaps.ramp_speed();

    for (i, (streak, window)) in cut.streaks.iter().zip(&windows).enumerate() {
        let frame_times = frame_times_for(streak, batch.global_arrays);
        if window.cut_at_demo_end {
            log_post_roll_cut(i, streak);
        }

        // On the clock the hook records on (`viewdemo_clock`), from the
        // same highlights and kills `runtime_batch` builds it from:
        // `frame_times` stops at the demo's loading segment and never
        // reaches a clip's frames.
        let clock = crate::patch::viewdemo_clock::clock_for(&streak.source_demo, batch.highlights)
            .map(|clock| clock.of_clip(&cut.kill_frames[i]))
            .ok();
        let timeline = kill_gaps::Timeline {
            frame_times,
            fps: demo_fps,
            clock: clock.as_ref(),
        };
        // Long gaps between kills, recorded sped up (#831). Inside the
        // record window by construction: between two of its kills.
        let ramps = match ramp_speed {
            Some(_) => kill_gaps::ramps(
                &cut.kill_frames[i],
                config.kill_gaps.over_seconds,
                &timeline,
                (window.record_start_tick, window.record_stop_tick),
            ),
            None => Vec::new(),
        };
        // `blocks` is sorted by block index and `cut` is in block order, so
        // `i` is the block index — matched on rather than indexed with.
        if let Some(block) = blocks.iter_mut().find(|b| b.block_index == i) {
            block.record_start_tick = window.record_start_tick;
            block.record_stop_tick = window.record_stop_tick;
            block.ramped_gaps = ramps.len();
            block.plan = take_plan(&timeline, window, &cut.kill_frames[i], &ramps, ramp_speed)
                .map(|plan| with_recording_lead(plan, &timeline, window, config.capture_mode))
                .map(|plan| with_kills(plan, batch, &cut.sources[i], &timeline, window));
        }

        schedule.push_custom_commands(i, window, &real_time, frame_times, streak);
        schedule.push_clip_stages(i, window, &cut.chained_to_previous, &ramps);
        schedule.push_clip_breadcrumbs(window);
    }

    schedule.push_breadcrumbs(total_demo_frames);
    schedule.into_sorted()
}

/// The plan a block's take is checked against (#1084): its length and where
/// each of `kill_frames` falls in it, every kill the block records, the
/// merged highlights' too, so the check finds any of them outside the
/// video. A ramp makes the video shorter than the window, which the plan
/// carries. `None` without a `viewdemo` clock.
fn take_plan(
    timeline: &kill_gaps::Timeline,
    window: &ClipWindow,
    kill_frames: &[i32],
    ramps: &[kill_gaps::Ramp],
    ramp_speed: Option<f32>,
) -> Option<crate::hlcr::take_plan::TakePlan> {
    let clock = timeline.clock?;
    let mut plan = crate::hlcr::take_plan::plan_for_block(
        |tick| clock.seconds(tick),
        window.record_start_tick,
        window.record_stop_tick,
        kill_frames,
    )?;
    let start = clock.seconds(window.record_start_tick);
    plan.sped_up = kill_gaps::sped_up(ramps, ramp_speed.unwrap_or(1.0), |tick| {
        clock.seconds(tick) - start
    });
    Some(plan)
}

/// `plan` with the lead-in its video holds ahead of the record start
/// (#2357): OBS starts each take's recording on its `AUDIO_SYNC`, at the
/// sound flush (`push_clip_stages`), so the video runs that much longer than
/// the record window. Read from the two ticks, so a sound flush clamped to a
/// short pre-roll gives its own, shorter lead, and one clamped to the record
/// start at the demo's first frame gives `Some(0.0)`: recorded, so the
/// checks don't take it for a plan written before the lead-in. HLAE and AGR
/// start on `START_RECORD` and keep none (`None`).
fn with_recording_lead(
    mut plan: crate::hlcr::take_plan::TakePlan,
    timeline: &kill_gaps::Timeline,
    window: &ClipWindow,
    mode: crate::patch::CaptureMode,
) -> crate::hlcr::take_plan::TakePlan {
    if mode != crate::patch::CaptureMode::Obs {
        return plan;
    }
    let lead = timeline.clock.map_or(0.0, |clock| {
        clock.seconds(window.record_start_tick) - clock.seconds(window.sound_flush_tick)
    });
    plan.lead_secs = Some(if lead.is_finite() && lead > 0.0 {
        lead
    } else {
        0.0
    });
    plan
}

/// `plan` with what each kill of the batch's highlights `sources` was, the
/// ones the block records (`planned_kills`), on the plan's own clock.
fn with_kills(
    plan: crate::hlcr::take_plan::TakePlan,
    batch: &BatchContext,
    sources: &[usize],
    timeline: &kill_gaps::Timeline,
    window: &ClipWindow,
) -> crate::hlcr::take_plan::TakePlan {
    let Some(clock) = timeline.clock else {
        return plan;
    };
    let start = clock.seconds(window.record_start_tick);
    let highlights = sources.iter().filter_map(|&i| batch.highlights.get(i));
    crate::hlcr::take_plan::TakePlan {
        kills: planned_kills::planned_kills(highlights, |tick| clock.seconds(tick) - start),
        ..plan
    }
}

/// Makes every block's take folder ahead of an AGR batch.
///
/// `mirv_agr start` opens its file with a plain `_wfopen_s` and creates no
/// folders (#403: a missing parent means it says "Started AGR recording."
/// and writes nothing). HLAE's movie recorder makes its own take folder, so
/// only this mode needs them made in advance. Failing here is loud on
/// purpose: the alternative is a batch that runs to the end and saves
/// nothing.
fn make_agr_take_folders(config: &PatcherConfig, jobs: &[PatchJob]) -> std::io::Result<()> {
    if config.capture_mode == crate::patch::CaptureMode::Agr {
        for block in jobs.iter().flat_map(|j| j.blocks.iter()) {
            std::fs::create_dir_all(&block.take_folder)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod grouping_tests;

#[cfg(test)]
mod blocks_tests;

#[cfg(test)]
mod first_clip_tests;

#[cfg(test)]
mod golden_tests;

#[cfg(test)]
mod rule_tests;

#[cfg(test)]
mod live_route_tests;

#[cfg(test)]
mod live_route_sweep_tests;
