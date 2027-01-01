// messages.rs
// native's own error-string catalog — the same idea as
// studio/src-tauri/src/messages.rs (itself the counterpart to the
// frontend's strings.js), but crate-local: native has no direct UI of its
// own, but many of its `Result<T, String>` errors bubble straight through a
// Tauri command (studio's messages.rs wraps them with extra context,
// e.g. `failed_to_patch_preview_demo`, but the inner text — what actually
// went wrong — is authored here). Scoped to the modules studio's
// Tauri layer actually calls (maps::map_fetch, shared::hlae_ffmpeg,
// obs::session), plus the user-facing output of the real command-line
// binaries (`dod-studio-cli`, `check_maps`, `check_cfgs`; see
// the `bin/` sections below). Not in scope: the dev-only binaries
// (`dod-studio-dump`, `dod-studio-inspect`, `strip_decals`) and
// `native/examples/`, whose output is for the developer running them
// (#237, D19). Issue #33.

pub mod activity_log;
pub mod batch_links;
pub mod batch_problems;
pub mod bsp;
pub mod capture_folders;
pub mod clip_summary;
pub mod cloud;
pub mod decal_atlas;
pub mod decal_probe;
pub mod demo_bar_res;
pub mod demo_files;
pub mod demo_groups;
pub mod demo_split;
pub mod downloads;
pub mod engine_build;
pub mod error_boxes;
pub mod ffmpeg_stall;
pub mod game_cfgs_line;
pub mod game_folder;
pub mod game_freeze;
pub mod game_remote;
pub mod game_requests;
pub mod game_reuse;
pub mod game_start;
pub mod hd;
pub mod headshot_louder;
pub mod hlae_release;
pub mod hook_dll;
pub mod kill_gaps;
pub mod killfeed_layout;
pub mod known_demos;
pub mod local_copies;
pub mod map_builds;
pub mod map_check;
pub mod map_wads;
pub mod menu_scale;
pub mod moved_demos;
pub mod movie_copy;
pub mod obs_bench;
pub mod obs_preflight;
pub mod obs_setup;
pub mod overview;
pub mod player_origins;
pub mod player_overrides;
pub mod player_search;
pub mod problem_report;
pub mod protocol47;
pub mod release_history;
pub mod rename_undo;
pub mod render;
pub mod repair;
pub mod runtime_batch;
pub mod schedule;
pub mod seek_route;
pub mod several_maps;
pub mod sound_export;
pub mod source_copies;
pub mod take_delete;
pub mod take_tidy;
pub mod take_verdict;
pub mod tool_versions;
pub mod trimmed_copies;
pub mod viewdemo_clock;
pub mod whole_files;
pub mod windows_drive;

use std::fmt::Display;

use crate::utils::plural::{counted, plural};

// ── lib.rs (activity log) ───────────────────────────────────────────────

/// First line of a redirected activity log, so a binary built with the test
/// redirect (#1883) says where its log went.
pub fn activity_log_redirected_by_build(dir: impl Display) -> String {
    format!(
        "[log] this build redirects the activity log to {} (test build or the test-log-redirect feature); the real log is untouched",
        dir
    )
}

// ── maps/map_fetch.rs ───────────────────────────────────────────────────

pub fn not_a_usable_map_name(map_name: &str) -> String {
    format!("`{}` is not a usable map name", map_name)
}

pub const MAP_MIRRORS_MUST_BE_HTTPS: &str = "map mirrors must be https";

/// Generic "<path or URL>: <underlying error>" — the shape every I/O/network
/// failure in this file reduces to once the specific operation is already
/// clear from surrounding context (a scratch-file write, a download, a
/// directory create). Six independently-authored copies of this exact
/// `format!("{}: {}", ...)` collapsed into one call.
pub fn labeled(label: impl Display, err: impl Display) -> String {
    format!("{}: {}", label, err)
}

pub fn served_unreadable_bsp(url: &str, err: impl Display) -> String {
    format!("what {} served is not a readable BSP: {}", url, err)
}

pub fn served_unparseable_map(url: &str, err: impl Display) -> String {
    format!("what {} served does not parse as a map: {}", url, err)
}

pub fn served_wrong_build(url: &str, got: u32, want: u32) -> String {
    format!(
        "{} served build {:08x}, but the demo needs {:08x} — not installing it",
        url, got, want
    )
}

pub fn could_not_move_existing_aside(target: impl Display, err: impl Display) -> String {
    format!("could not move the existing {} aside: {}", target, err)
}

pub fn url_returned_status(url: &str, status: impl Display) -> String {
    format!("{} returned {}", url, status)
}

// ── patch/scanner.rs ─────────────────────────────────────────────────────

pub fn source_demo_unreadable(demo: impl Display) -> String {
    format!(
        "{} could not be read. It was scanned, but has since been moved, deleted or \
         locked. Put it back, or remove its highlights and scan again.",
        demo
    )
}

pub fn source_demo_changed(demo: impl Display) -> String {
    format!(
        "{} is not the file that was scanned: it has been replaced or edited since. \
         Scan it again before capturing, so the highlights match what is in it now.",
        demo
    )
}

pub fn demo_bytes_too_short(at: usize, wanted: usize) -> String {
    format!("The demo ends early: {wanted} bytes were expected at byte {at}")
}

pub fn scanner_alignment_lost(len: usize, pos: usize) -> String {
    format!(
        "Scanner alignment lost! Read impossible packet size: {} bytes at pos {}",
        len, pos
    )
}

pub fn scan_failed_to_parse_demo(err: impl Display) -> String {
    format!("Failed to parse demo: {}", err)
}

pub fn scan_failed_to_read_file(err: impl Display) -> String {
    format!("Failed to read file: {}", err)
}

// ── demo writes (decal flush, entity trim, split, highlight patch) ───────

/// An edited demo whose frames do not fit its own delta tables, so it can't
/// be written back out (`dem::write_error::WriteError`, #1510).
pub fn demo_could_not_be_rewritten(err: impl Display) -> String {
    format!("the edited demo could not be written: {err}")
}

/// One map of a split that could not be written ([`demo_could_not_be_rewritten`]).
pub fn split_part_not_written(part: usize, map: &str, err: impl Display) -> String {
    format!("map {part} ({map}) could not be written: {err}")
}

// ── shared/hlae_ffmpeg.rs ────────────────────────────────────────────────

pub fn not_a_file(path: impl Display) -> String {
    format!("{} is not a file", path)
}

pub fn hlae_already_has_ffmpeg(path: impl Display) -> String {
    format!(
        "HLAE already has its own FFmpeg at {} — left alone, since it works",
        path
    )
}

pub fn could_not_run(path: impl Display, err: impl Display) -> String {
    format!("could not run {}: {}", path, err)
}

pub fn did_not_respond_to_version_flag(path: impl Display) -> String {
    format!("{} did not respond to -version", path)
}

pub fn did_not_identify_as_ffmpeg(path: impl Display) -> String {
    format!("{} did not identify itself as FFmpeg", path)
}

/// A picked file that isn't named like FFmpeg: refused without starting it.
pub fn not_named_ffmpeg(name: impl Display) -> String {
    format!(
        "{} isn't ffmpeg.exe, so it wasn't started to check it. Pick ffmpeg.exe",
        name
    )
}

pub fn reports_itself_as(path: impl Display, banner: &str) -> String {
    format!(
        "{} is not FFmpeg — it reports itself as \"{}\"",
        path, banner
    )
}

// ── shared/hlae_ffmpeg_report.rs ─────────────────────────────────────────

pub const NO_FFMPEG_ON_PATH: &str = "no ffmpeg.exe was found on PATH, and no override is set";

pub fn no_ffmpeg_file_at(configured: impl Display) -> String {
    format!("there is no file at \"{}\"", configured)
}

// ── obs/session.rs ───────────────────────────────────────────────────────

/// Independently authored twice (`start_record`/`stop_record`'s
/// `ObsError::Transport` guard) for the same "no client, never connected"
/// state.
pub const NOT_CONNECTED_TO_OBS: &str = "not connected to OBS";

pub fn obs_reported_file_missing(recorded: impl Display) -> String {
    format!("OBS reported {} but no file is there", recorded)
}

pub fn could_not_move_after_retries(
    recorded: impl Display,
    target: impl Display,
    retry_secs: f64,
    last_err: impl Display,
) -> String {
    format!(
        "could not move {} to {} after {} of retries: {}",
        recorded,
        target,
        crate::utils::duration_text::duration_text(retry_secs),
        last_err
    )
}

// ── hd/setup.rs ──────────────────────────────────────────────────────────

pub const HD_SETUP_CANCELLED: &str = "cancelled";

pub fn hd_download_incomplete(url: &str, got: u64, want: u64) -> String {
    format!("{url} stopped after {got} of {want} bytes")
}

// ── blender/mod.rs ───────────────────────────────────────────────────────

pub const BLENDER_CANCELLED: &str = "cancelled";

pub const BLENDER_IMPORT_FIRST: &str = "Import the .agr first: this step opens the imported scene.";

pub const BLENDER_SCENE_FIRST: &str =
    "Build the scene first: this step renders the textured scene.";

pub const BLENDER_RENDER_FIRST: &str = "Render the frames first: this step encodes them.";

pub fn blender_missing_input(path: &str) -> String {
    format!("{path} is not a file")
}

pub fn blender_no_assets(dir: &str) -> String {
    format!("{dir} has no models folder; choose the folder Crowbar decompiled the models into")
}

pub fn blender_bad_map(name: &str) -> String {
    format!("{name:?} is not a map name")
}

pub fn blender_step_failed(status: impl Display, detail: &str) -> String {
    if detail.is_empty() {
        format!("Blender stopped ({status})")
    } else {
        format!(
            "Blender stopped ({status}):
{detail}"
        )
    }
}

// ── hd/build.rs ──────────────────────────────────────────────────────────

pub const HD_BUILD_NO_GAME_FOLDER: &str =
    "The Half-Life Executable path has no folder to build into.";

pub const HD_BUILD_NOTHING_CHOSEN: &str = "Pick at least one style and one kind of file to build.";

pub fn hd_build_bad_style(style: &str) -> String {
    format!("{style:?} is not a style name: lowercase letters, digits, - and _ only")
}

pub fn hd_build_bad_type(kind: &str) -> String {
    format!("{kind:?} is not something the build makes")
}

pub fn hd_build_bad_cap(cap: u32) -> String {
    format!("{cap} is not a size the build makes: 1024, 2048 or 4096")
}

pub fn hd_build_unknown_style(style: &str) -> String {
    format!("{style:?} is neither a built-in style nor one in my_styles.txt")
}

pub fn hd_build_needs_upscaler(style: &str) -> String {
    format!("The {style} style needs the upscaler and its model: use Download first")
}

pub fn hd_build_failed(status: impl Display, detail: &str) -> String {
    if detail.is_empty() {
        format!("the build stopped ({status})")
    } else {
        format!(
            "the build stopped ({status}):
{detail}"
        )
    }
}

// ── hd/preview.rs ────────────────────────────────────────────────────────

pub fn hd_preview_bad_map(map: &str) -> String {
    format!("{map:?} is not a map name")
}

pub fn hd_preview_failed(status: impl Display, detail: &str) -> String {
    if detail.is_empty() {
        format!("the comparison stopped ({status})")
    } else {
        format!(
            "the comparison stopped ({status}):
{detail}"
        )
    }
}

// ── hd/map_list.rs ───────────────────────────────────────────────────────

pub const HD_MAP_LIST_EMPTY: &str = "The map list picks no maps, so a build would make no map textures. Add a map, or choose Every map.";

// ── hd/my_styles.rs ──────────────────────────────────────────────────────
// The scripts' own wording (styles.py's load_my_styles), so a file refused
// on the HD page reads the same as one refused on the command line.

/// Where a problem in the custom-style form is, in place of a line number.
pub const HD_STYLE_FORM: &str = "New style";

pub fn hd_style_expected_eq(where_: &str, line: &str) -> String {
    format!("{where_}: expected `name = ...`, got {line:?}")
}

pub fn hd_style_bad_name(where_: &str, name: &str) -> String {
    format!("{where_}: {name:?} -- style names are lowercase letters, digits, - and _ only")
}

pub fn hd_style_built_in(where_: &str, name: &str) -> String {
    format!("{where_}: {name:?} is a built-in style; pick another name")
}

pub fn hd_style_bad_value(where_: &str, value: &str) -> String {
    format!("{where_}: can't read {value:?}; see my_styles.example.txt")
}

pub fn hd_style_blends_unknown(name: &str, source: &str) -> String {
    format!("my_styles.txt: {name} blends {source:?}, which isn't a style")
}

pub fn hd_style_blends_itself(name: &str) -> String {
    format!("{name} can't blend itself")
}

pub fn hd_build_bad_my_styles(error: &str) -> String {
    format!("my_styles.txt needs fixing before a build: {error}")
}

pub fn hd_build_needs_model(style: &str, model: &str) -> String {
    format!("The {style} style needs the model {model} in the upscaler's models folder")
}

pub fn hd_not_an_upscaler_folder(dir: impl Display) -> String {
    format!("{dir} has no realesrgan-ncnn-vulkan.exe; choose the folder it is in")
}

pub fn hd_download_checksum(url: &str, got: &str, want: &str) -> String {
    format!("{url} is not the expected file (SHA-256 {got}, expected {want}); nothing was kept")
}

pub fn hd_unzip_failed(zip: impl Display, status: impl Display) -> String {
    format!("could not unpack {zip} ({status})")
}

pub fn hd_zip_missing_upscaler(dir: impl Display) -> String {
    format!(
        "the Real-ESRGAN zip didn't contain realesrgan-ncnn-vulkan.exe; unzip it into {dir} by hand"
    )
}

// ── sys/hook_copy.rs (#1146) ──────────────────────────────────────────────

/// What the activity log says after removing hook DLL copies no game uses.
pub fn hook_copies_removed(count: usize, root: impl Display) -> String {
    let (noun, verb) = if count == 1 {
        ("copy", "uses")
    } else {
        ("copies", "use")
    };
    format!("goldsrc-hooks: removed {count} hook DLL {noun} no game {verb} from {root}")
}

pub fn could_not_read_hook_dll(path: impl Display, err: impl Display) -> String {
    format!("could not read the hook DLL {}: {}", path, err)
}

pub fn hook_dll_names_no_file(path: impl Display) -> String {
    format!("{} names no file", path)
}

pub fn could_not_make_hook_folder(dir: impl Display, err: impl Display) -> String {
    format!("could not make the folder {}: {}", dir, err)
}

pub fn could_not_copy_hook_dll(copy: impl Display, err: impl Display) -> String {
    format!("could not copy the hook DLL to {}: {}", copy, err)
}

pub fn could_not_write_hook_source(file: &str, dir: impl Display, err: impl Display) -> String {
    format!("could not write {} in {}: {}", file, dir, err)
}

// ── patch/trimmed_copies.rs (#207) ────────────────────────────────────────

/// Why a trimmed copy wasn't saved: its drive is too full. Read after "no
/// trimmed copy could be made: ".
pub fn no_room_for_trimmed_copy(folder: &std::path::Path, free: u64, needed: u64) -> String {
    let gb = |b: u64| b as f64 / (1024.0 * 1024.0 * 1024.0);
    let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
    format!(
        "the drive it goes on ({}) has {:.1} GB free, and the copy needs {:.0} MB plus {:.0} GB to spare; free some space there and try again",
        folder.display(),
        gb(free),
        mb(needed),
        gb(crate::shared::movie_copy::FREE_SPACE_HEADROOM_BYTES)
    )
}

/// The activity log's line when a demo's trimmed copy is made again because
/// its map's `.bsp` is not the one the copy was made with.
pub fn trimmed_copy_map_changed(demo: &str) -> String {
    format!(
        "✂️ **Trimmed copy** — `{demo}`'s map isn't the one its trimmed copy was made with (the .bsp changed, or was added or removed), so the copy is made again"
    )
}

// ── crash_maps.rs (#207) ──────────────────────────────────────────────────

/// What the hook log says about a crash that ended a batch.
pub fn crash_explained(what: &str, site: &str, map: Option<&str>, cause: Option<&str>) -> String {
    let on = map.map(|m| format!(" on {m}")).unwrap_or_default();
    match cause {
        Some(cause) => format!("The game crashed{on} ({what} at {site}). {cause}"),
        None => format!(
            "The game crashed{on} ({what} at {site}), a crash DoD Studio doesn't know yet. goldsrc-hooks/tools/crash_report.py shows what led up to it."
        ),
    }
}

// ── sys/child_job.rs (#1496) ──────────────────────────────────────────────

// What each child in Studio's job is, by the area that started it: in the
// activity log when one can't be tied to Studio, and in the exit's count of
// what it stopped.
pub const FFMPEG_RENDER: &str = "[render] FFmpeg";
pub const FFMPEG_COMBINE: &str = "[combine] FFmpeg";
/// `combine::probe`'s `ffmpeg -i`, for a combine's plan and the OBS benchmark.
pub const FFMPEG_CLIP_PROBE: &str = "[clip probe] FFmpeg";
/// `take_frames::run_ffmpeg_watched`: take checks, frame sheets, video probes.
pub const FFMPEG_TAKE_FRAMES: &str = "[take frames] FFmpeg";
pub const FFMPEG_OBS_BENCH: &str = "[obs bench] FFmpeg";

/// A child Studio started could not be tied to Studio's job object: it would
/// outlive a Studio that exits while it runs. `what` is one of the names
/// above. A render's FFmpeg has its own, naming the job:
/// `render::not_tied_to_studio`.
pub fn not_tied_to_studio(what: &str, err: impl Display) -> String {
    format!(
        "{what} could not be set to end with DoD Studio ({err}); closing DoD Studio while it runs may leave it running"
    )
}

/// An FFmpeg got no job object shared with the programs it starts. `who` is
/// one of the names above, or `ffmpeg_stall`'s for a render.
pub fn no_ffmpeg_family(who: impl Display, err: impl Display) -> String {
    format!(
        "{who}: Windows would not group this FFmpeg with the programs it starts ({err}); if it only starts another FFmpeg, as one from Chocolatey or Scoop does, stopping it may leave that one running"
    )
}

/// Windows would not make Studio's job object: logged once, at the first
/// child that would have joined it.
pub fn no_studio_job(err: impl Display) -> String {
    format!(
        "[child processes] Windows would not make the job that ends Studio's FFmpegs with it ({err}); closing DoD Studio while one runs may leave it running"
    )
}

/// Studio's way out stopped the children still running in its job, counted
/// by what they are.
pub fn exit_children_stopped(counts: &[(&str, usize)]) -> String {
    let list: Vec<String> = counts
        .iter()
        .map(|(what, n)| format!("{n} {what}"))
        .collect();
    format!(
        "[exit] DoD Studio is closing: stopped the processes it started: {}",
        list.join(", ")
    )
}

// ── hlcr/combine.rs (#107) ────────────────────────────────────────────────

pub const COMBINE_NEEDS_TWO: &str = "pick at least two clips to combine";
pub const COMBINE_OUTPUT_IS_INPUT: &str =
    "the combined video can't be saved over one of the clips going into it";
pub const COMBINE_CANCELLED: &str = "cancelled";
/// The chosen name is one a render or another combine is writing now (#1496).
pub const COMBINE_NAME_BEING_WRITTEN: &str =
    "a render or another combine is writing a video with that name right now: pick another name";

pub fn combine_unreadable_clip(path: &str) -> String {
    format!("FFmpeg can't read {path} as a video")
}

/// A finished combine could not take its real name (#1496).
pub fn combine_rename_failed(partial: impl Display, err: impl Display) -> String {
    format!("Combined, but could not give {partial} its name: {err}")
}

pub fn combine_failed(log: &str) -> String {
    if log.is_empty() {
        "FFmpeg stopped without saying why".to_string()
    } else {
        format!("FFmpeg failed: {log}")
    }
}

/// FFmpeg exited as if all went well, but only `read_secs` of a clip's `its_secs` can be read.
pub fn combine_clip_cut_short(clip: &str, read_secs: f64, its_secs: f64, log: &str) -> String {
    let length = crate::utils::duration_text::duration_text;
    let (read, its) = (length(read_secs), length(its_secs));
    format!(
        "the video was not saved: only {read} of {its} could be read from {clip}.{}",
        ffmpeg_said(log)
    )
}

/// FFmpeg exited as if all went well, but only `written_secs` of the clips' `total_secs` are there.
pub fn combine_came_out_short(written_secs: f64, total_secs: f64, log: &str) -> String {
    let length = crate::utils::duration_text::duration_text;
    let (written, total) = (length(written_secs), length(total_secs));
    format!(
        "the video was not saved: only {written} of {total} came out. A clip could not be read while they were joined.{}",
        ffmpeg_said(log)
    )
}

fn ffmpeg_said(log: &str) -> String {
    if log.is_empty() {
        String::new()
    } else {
        format!(" FFmpeg said: {log}")
    }
}

// ── hlcr/take_frames.rs (#1069) ───────────────────────────────────────────

pub const TAKE_FRAMES_CANCELLED: &str = "cancelled";

pub fn take_frames_no_stream(stream: &str, take: impl Display) -> String {
    format!("{take} has no stream folder `{stream}` with frames or a video in it")
}

pub fn take_frames_no_length(video: impl Display) -> String {
    format!("FFmpeg can't tell how long {video} is, so no frames were picked")
}

/// Activity-log line: frames were made for a take's stream.
pub fn take_frames_made(take: impl Display, stream: &str, frames: usize, secs: f64) -> String {
    format!(
        "[take frames] made {} of {stream} in {take} in {}",
        counted(frames, "frame", "frames"),
        crate::utils::duration_text::duration_text(secs)
    )
}

/// Activity-log line: making a take's frames failed.
pub fn take_frames_failed(take: impl Display, stream: &str, err: impl Display) -> String {
    format!("[take frames] {stream} in {take} failed: {err}")
}

pub fn take_frames_no_frame(at: &str, source: impl Display) -> String {
    format!("FFmpeg made no picture at {at} in {source}")
}

// ── sys/wmi_late_start.rs (#1243) ─────────────────────────────────────────
// Activity-log lines.

pub fn late_launcher_watch_started(secs: u64) -> String {
    format!(
        "[launch] Watching {secs} s for a launcher the cancelled WMI call may still start, to end it"
    )
}

pub fn late_launcher_watch_failed(err: impl Display) -> String {
    format!(
        "[launch] Could not watch for a launcher the cancelled WMI call may still start ({err}); \
         one that starts late keeps running"
    )
}

pub fn late_launcher_ended(pid: u32, games: usize, after_secs: f64) -> String {
    format!(
        "[launch] The cancelled WMI call started the launcher (PID {pid}) late, {after_secs:.1} s \
         into the watch; ended it and {} it had started",
        counted(games, "game", "games")
    )
}

pub fn late_launcher_none(secs: u64) -> String {
    format!("[launch] The cancelled WMI call started no launcher within {secs} s")
}

pub fn late_launcher_watch_superseded() -> String {
    "[launch] Stopped watching for the cancelled WMI call's launcher: a new launch began"
        .to_string()
}

pub fn take_frames_timed_out(secs: u64) -> String {
    format!("FFmpeg took over {secs} s for one picture and was stopped")
}

pub fn take_frames_bad_stream_name(stream: &str) -> String {
    format!("`{stream}` isn't a stream folder name")
}

// ── hlcr/take_checks.rs (#1084) ───────────────────────────────────────────

pub fn take_checks_no_rate(take: impl Display) -> String {
    format!("{take}'s frame rate isn't known, so its frames can't be timed for the checks")
}

pub fn take_checks_unnumbered(take: impl Display) -> String {
    format!(
        "{take}'s frame files aren't numbered the way HLAE numbers them, so they weren't checked"
    )
}

/// `secs` as "45 min" or "5 h 30 min".
pub fn minutes_or_hours(secs: u64) -> String {
    let mins = secs / 60;
    if mins < 60 {
        format!("{mins} min")
    } else if mins.is_multiple_of(60) {
        format!("{} h", mins / 60)
    } else {
        format!("{} h {} min", mins / 60, mins % 60)
    }
}

pub fn take_checks_timed_out(secs: u64) -> String {
    format!(
        "FFmpeg took over {} checking the take and was stopped",
        minutes_or_hours(secs)
    )
}

pub fn take_checks_stalled(minutes: u64) -> String {
    format!("FFmpeg made no progress for {minutes} min checking the take and was stopped")
}

pub fn take_checks_started(stream: &str, limit_secs: u64) -> String {
    format!(
        "Checking take stream {stream}: FFmpeg may run up to {}",
        minutes_or_hours(limit_secs)
    )
}

pub fn take_checks_ended(stream: &str, secs: u64, frames: Option<u64>) -> String {
    match frames {
        Some(n) => format!("Checked take stream {stream}: {n} frames in {secs} s"),
        None => format!("Checked take stream {stream} in {secs} s"),
    }
}

pub fn take_checks_failed(stream: &str, secs: u64, error: &str) -> String {
    format!("Take check of stream {stream} ended after {secs} s: {error}")
}

pub fn take_frames_stalled(secs: u64) -> String {
    format!("FFmpeg made no progress for {secs} s and was stopped")
}

// ── demo_rename.rs (#469) ─────────────────────────────────────────────────

pub const RENAME_NOT_IN_PLACE: &str =
    "a demo is only renamed within its own folder, never moved to another";
pub const RENAME_SOURCE_GONE: &str = "the demo is no longer there";
pub const RENAME_TARGET_EXISTS: &str = "a file with the new name is already there";
/// Why each demo of an Undo stayed put when another program held the
/// batch's undo log open (#1945); the activity log gets the error itself
/// ([`rename_undo_journal_busy`]).
pub const RENAME_UNDO_LOG_BUSY: &str =
    "another program has the undo log open, so nothing was put back; try Undo again";

pub fn rename_bad_name(name: &str) -> String {
    format!("`{name}` isn't a usable demo name")
}

/// An Undo left renames it was refused for now, to try on the next Undo.
pub fn rename_undo_waiting(count: usize, log: impl Display) -> String {
    format!(
        "[Rename Demos] {} could not be undone for now and {} tried again on the next Undo (log {log})",
        counted(count, "rename", "renames"),
        plural(count, "is", "are")
    )
}

/// Undo could not take a running batch's journal aside, so it put nothing
/// back (#1945).
pub fn rename_undo_journal_busy(log: impl Display, err: impl Display) -> String {
    format!(
        "[Rename Demos] Undo put nothing back: the journal of `{log}` could not be taken aside ({err}); try again"
    )
}

/// A rename log could not be written.
pub fn rename_log_not_saved(log: impl Display, err: impl Display) -> String {
    format!("[Rename Demos] the undo log `{log}` could not be saved ({err})")
}

// ── capture_engine/watch.rs (#237) ────────────────────────────────────────
// Activity-log lines and the reasons a batch fails with.

pub fn stall_log_line(stalled_for: impl Display, never_started: bool) -> String {
    format!(
        "[HLAE] No console markers for {stalled_for} with hl.exe still running — treating the batch as stalled. {}",
        if never_started {
            "Playback never produced a single marker, so the demo most likely failed to load."
        } else {
            "`disconnect` typed in the console, a demo that ended early, and a frozen engine all look like this from out here."
        }
    )
}

pub fn stall_reason(never_started: bool) -> &'static str {
    if never_started {
        "the demo never started: the game came up, but no demo began playing in it. Check that the \
         hook DLL is up to date (an older one may not start this batch) and that the demo file is \
         still where Studio found it"
    } else {
        "the batch stopped progressing: the game was still open, but its demo said nothing for \
         several minutes. The demo most likely ended or stopped early, so the clips after that \
         point weren't captured"
    }
}

pub const BORROWED_GAME_CLOSED_LOG: &str = "[HLAE] Closing the game that was already open \
    (the batch borrowed it): an error box stops the game until it is answered, and the boxes it \
    shows (a fatal error, a failed assertion) end it once they are (#1231)";

pub fn error_box_closed_borrowed_game(summary: &str) -> String {
    format!(
        "{summary} DoD Studio closed the game you had open: it was stuck on that error box \
         and couldn't carry on."
    )
}

pub const COMPLETION_VIA_PIPE: &str = "BATCH_COMPLETE from the game events pipe";
pub const COMPLETION_VIA_OBS_MARKER: &str = "BATCH_COMPLETE marker";

pub fn completion_via_folders(done_marker: bool, exit_trigger: bool) -> String {
    format!("done marker: {done_marker}, exit trigger: {exit_trigger}")
}

pub fn obs_recording_game_waited(waited_ms: u128) -> String {
    format!("[OBS] Recording; the game waited {waited_ms} ms for it and plays on")
}

/// The go-ahead's line when the clip's recording did not start and the batch
/// goes on (#2071). Neutral on why: the start can fail on Studio's side too.
pub fn obs_not_recording_game_plays_on(waited_ms: u128) -> String {
    format!(
        "[OBS] Not recording: this clip's recording did not start; the game waited {waited_ms} \
         ms and plays on unrecorded"
    )
}

/// The go-ahead's line when the clip's recording did not start and the batch
/// ends in the same pass (a Cancel, or OBS lost or refusing), whose own line
/// says why (#2071).
pub fn obs_not_recording_batch_ends(waited_ms: u128) -> String {
    format!(
        "[OBS] Not recording: this clip's recording did not start; the game waited {waited_ms} \
         ms, and the batch ends"
    )
}

pub fn hold_sent(command: impl Display) -> String {
    format!("[HLAE] Sent `{command}`")
}

pub fn hold_send_failed(command: impl Display, outcome: impl std::fmt::Debug) -> String {
    format!("[HLAE] Could not send `{command}` yet ({outcome:?}); trying again")
}

pub fn launcher_exited(after: impl Display, status: impl Display) -> String {
    format!(
        "[HLAE] Launcher exited after {after} (status: {status}) — expected handoff behaviour, not a crash by itself"
    )
}

pub fn launcher_try_wait_failed(err: impl Display) -> String {
    format!("[HLAE] try_wait() failed: {err}")
}

pub fn game_up_batch_started(pid: u32, lines: impl Display) -> String {
    format!("[HLAE] The game is up (PID {pid}); started the batch: `{lines}`")
}

/// #2121: how long the open game took to run the batch's early lines.
pub fn open_game_ran_early_lines(millis: u128) -> String {
    format!("[HLAE] The open game ran the batch's early lines in {millis} ms")
}

/// #725: lines the open game sent before it ran this batch's early lines,
/// which an earlier batch left (a clip a frozen game summed up after a
/// Cancel), so this batch did not take them for its own.
pub fn earlier_batch_lines_left_out(count: usize) -> String {
    let lines = if count == 1 { "line" } else { "lines" };
    format!(
        "[HLAE] Left out {count} {lines} the open game sent before it ran this batch's early lines: they are an earlier batch's"
    )
}

/// #725: marker sources of the open game, each with how many lines it held,
/// never brought this batch's early-lines echo within `grace` of the first
/// line each brought after the start, so their lines go on as this batch's
/// unsorted. Only a source whose own grace ran out is named as such; the log
/// letting go with the pipe is said as that (#2402's re-check, finding 14).
pub fn open_game_echo_never_came(
    sources: &[crate::game_handoff::NeverEchoed],
    grace: impl Display,
) -> String {
    use crate::game_handoff::MarkerSource;
    let name = |source| match source {
        MarkerSource::ConsoleLog => "the console log",
        MarkerSource::EventsPipe => "the events pipe",
    };
    let own: Vec<&str> = sources
        .iter()
        .filter(|s| !s.with_pipe)
        .map(|s| name(s.source))
        .collect();
    let (on, whose) = match own.as_slice() {
        [one] => ((*one).to_string(), "its"),
        _ => (format!("either {}", own.join(" or ")), "each one's"),
    };
    let along: String = sources
        .iter()
        .filter(|s| s.with_pipe)
        .map(|s| format!(", and from {} with it,", name(s.source)))
        .collect();
    let held: usize = sources.iter().map(|s| s.held).sum();
    let lines = if held == 1 { "line" } else { "lines" };
    let held = if held == 0 {
        String::new()
    } else {
        format!(" ({held} {lines} held till now)")
    };
    format!(
        "[HLAE] The open game's early-lines echo never came on {on} within {grace} of {whose} first line after the batch's start, so what comes from there{along} is taken as this batch's{held}"
    )
}

/// #725: lines the open game's sources still held, with no echo yet, when
/// the batch stopped inside the grace: dropped, since that soon after the
/// start no clip of the batch can end in them.
pub fn open_game_held_lines_dropped_at_stop(count: usize) -> String {
    let lines = if count == 1 { "line" } else { "lines" };
    format!(
        "[HLAE] Dropped {count} {lines} the open game sent before this batch's early-lines echo, which had not come when the batch stopped"
    )
}

/// #2121: the open game never said it ran the early lines, so the batch
/// started once the wait for it ran out.
pub fn open_game_never_echoed(waited: impl Display) -> String {
    format!(
        "[HLAE] The open game didn't confirm the batch's early lines within {waited}; starting the batch anyway"
    )
}

pub fn handoff_failed(why: impl Display) -> String {
    format!("[HLAE] {why}")
}

pub fn error_box_seen(pid: u32, after: impl Display, text: impl Display) -> String {
    format!("[HLAE] Error box from PID {pid} after {after}: {text}")
}

pub fn error_box_answered_ignore(text: impl Display) -> String {
    format!(
        "[HLAE] The game was already exiting and couldn't be ended; answered its box with Ignore: {text}"
    )
}

pub fn cancelled_by_user(after: impl Display) -> String {
    format!("[HLAE] Cancelled by user after {after}")
}

/// The app ended the batch because Render While Capturing could not make room
/// for clip `clip`, which is not the user's Cancel (#1685).
pub fn stopped_for_room(after: impl Display, clip: usize) -> String {
    format!("[HLAE] Stopped for lack of room before clip {clip} after {after}")
}

pub fn stopped_after_clip(after: impl Display) -> String {
    format!("[HLAE] Stopped after a clip, as asked, after {after}")
}

pub const LAUNCHER_CLOSED_TOO: &str =
    "[HLAE] Closed the launcher too: it had not handed off to hl.exe yet";

pub fn obs_refused_abort(why: impl Display) -> String {
    format!("[HLAE] {why} — aborting rather than finishing the batch with nothing recorded.")
}

pub const OBS_UNREACHABLE_LOG: &str = "[HLAE] OBS is unreachable and could not be reconnected — aborting rather than finishing the batch with nothing recorded.";

pub const OBS_LOST_REASON: &str = "lost contact with OBS mid-batch and could not reconnect";

/// [`OBS_LOST_REASON`] when OBS never answered a clip's start or stop.
pub const OBS_LOST_WHILE_RECORDING_REASON: &str = "lost contact with OBS mid-batch and could not reconnect. \
     OBS may still be recording: look there, and stop the recording if it is";

pub fn batch_complete_log(
    after: impl Display,
    via: impl Display,
    leaving_game_open: bool,
) -> String {
    format!(
        "[HLAE] Batch complete after {after} (via {via}) — {}",
        if leaving_game_open {
            "leaving the game open"
        } else {
            "taskkilling hl.exe"
        }
    )
}

pub fn game_never_started_log(after: impl Display) -> String {
    format!(
        "[HLAE] hl.exe never came up after the launcher exited ({after} elapsed) — treating as failure"
    )
}

pub const GAME_NEVER_STARTED_REASON: &str = "hl.exe never started after the HLAE launcher exited. Check that Steam is running and signed in to an account that owns Day of Defeat";

pub fn game_went_away_log(after: impl Display) -> String {
    format!(
        "[HLAE] hl.exe is gone with no exit trigger after {after} — either the game was closed (quit / ALT+F4 / End Process) or it crashed"
    )
}

pub fn game_crash_log(crash: impl Display) -> String {
    format!("[HLAE] {crash}")
}

pub const GAME_ENDED_EARLY_REASON: &str = "hl.exe ended before the batch finished — the game was either closed manually or crashed (no exit trigger was written)";

/// The loud warning for a console log the engine isn't writing.
pub fn console_log_not_written(log_path: impl Display, unchanged_for: impl Display) -> String {
    format!(
        "⚠️ **The engine is not writing its console log.** `{log_path}` is unchanged \
         {unchanged_for} after the game started, so dod-studio is getting no console \
         markers from it.\n\n\
         Per-demo progress, fast-forward-to-clip notifications, crash \
         detection and OBS capture all read that log — without it they do \
         not fail, they simply never fire, and this batch may finish looking \
         like it worked.\n\n\
         `-condebug` is passed on every launch and this is the folder the \
         engine writes to, so the cause is on the writing side: the folder \
         may not be writable (antivirus and Controlled Folder Access can \
         block it as well as permissions), something else may be holding \
         the file open, or HLAE may not be passing the flag through to the \
         game."
    )
}

// ── sys/launcher.rs, sys/wmi_launch.rs (#545, #1243) ──────────────────────

pub const LAUNCH_OUTSIDE_JOB: &str =
    "[launch] Started outside Studio's job, so the game outlives Studio (#545)";

pub fn launch_through_wmi(pid: u32) -> String {
    format!("[launch] Started through WMI (PID {pid}), so the game outlives this dev Studio (#545)")
}

/// How `sys::bring_forward`'s watch ended, `took` after the launch. A
/// refusal is a failure and carries Windows' error.
pub fn bring_forward_outcome(
    outcome: crate::sys::bring_forward::Outcome,
    took: std::time::Duration,
) -> String {
    use crate::sys::bring_forward::Outcome;
    let what = match outcome {
        Outcome::Brought => "brought the game's window to the front".to_string(),
        Outcome::AlreadyInFront => "the game's window opened in front".to_string(),
        Outcome::OtherWindowInFront => {
            "left the game's window behind: another program's window was in front".to_string()
        }
        Outcome::NoForeground => {
            "left the game's window behind: no window was in front".to_string()
        }
        Outcome::Refused(0) => "failed to bring the game's window to the front: Windows refused \
             SetForegroundWindow and gave no error code"
            .to_string(),
        Outcome::Refused(code) => format!(
            "failed to bring the game's window to the front: Windows refused \
             SetForegroundWindow: {}",
            std::io::Error::from_raw_os_error(code as i32)
        ),
        Outcome::NoWindow => "no new game window showed".to_string(),
        Outcome::Superseded => {
            "stopped watching for the game's window: a newer launch took over".to_string()
        }
    };
    format!(
        "[launch] {what} ({:.1} s after the launch)",
        took.as_secs_f64()
    )
}

pub fn launch_cancelled_in_wmi(program: impl Display, started: Option<u32>) -> String {
    format!(
        "[launch] Cancelled while WMI was starting {program}; {}",
        match started {
            Some(pid) => format!("ended the launcher it had started (PID {pid})"),
            None => "it had started nothing yet".to_string(),
        }
    )
}

pub fn launch_wmi_failed_fell_back(program: impl Display, err: impl Display) -> String {
    format!(
        "[launch] Could not start {program} outside Studio's job ({err}); started it as Studio's own, \
         so closing this dev Studio closes the game too"
    )
}

pub fn launcher_still_running(pid: u32, secs: u64) -> String {
    format!("[launch] The launcher (PID {pid}) was still running {secs} s after it was ended")
}

pub fn wmi_ended_without_answer(err: impl Display, pid: u32) -> String {
    format!(
        "[launch] WMI's call ended without an answer ({err}), but it had started the \
         launcher (PID {pid}): that one is used, not a second"
    )
}

// ── capture_engine/game.rs, launch.rs, markers.rs, obs_capture.rs (#237) ──

pub const GAME_NEVER_SEEN_LOG: &str = "[HLAE] This batch's hl.exe was never seen in the process list, so no game is ended: \
     any hl.exe open was running before the launch and isn't the batch's (#1212)";

pub const MOUSE_RELEASED_LOG: &str =
    "[capture] Released the mouse the closed game had confined to its window.";

pub fn game_left_open(pid: u32, lines: impl Display) -> String {
    format!("[HLAE] Left the game open (PID {pid}): `{lines}`")
}

/// `taskkill` refused to end a process that is still running, or could not
/// run at all (#2148). Launch and capture both end processes this way.
pub fn taskkill_failed(pid: u32, why: impl Display) -> String {
    format!("[process] Could not end process {pid} with taskkill: {why}")
}

/// The batch's game was still listed once the wait after ending it ran out
/// (#2148), worded as [`launcher_still_running`].
pub fn game_still_running_after_kill(pid: u32, secs: u64) -> String {
    format!("[capture] The game (PID {pid}) was still running {secs} s after it was ended")
}

pub fn game_unreachable_to_stop(pid: u32, outcome: impl std::fmt::Debug) -> String {
    format!(
        "[HLAE] Could not reach the game (PID {pid}) to stop its recording and demo: {outcome:?}"
    )
}

pub const FOREGROUND_LOCKED_LOG: &str = "[HLAE] The game can't take the foreground while it starts";

pub fn hlae_spawning(program: impl std::fmt::Debug, args: impl std::fmt::Debug) -> String {
    format!("[HLAE] Spawning: {program:?} {args:?}")
}

pub fn hlae_reusing_open_game(pid: u32) -> String {
    format!(
        "[HLAE] Running the batch in the game that is already open (PID {pid}), not starting one (#725)"
    )
}

/// The value a batch gives the open game's HUD streams, `line`: a value typed
/// in its console ends there, so the log says what replaced it.
pub fn open_game_hud_streams(line: impl Display) -> String {
    format!(
        "[HLAE] The open game gets `{line}`, as a launch would leave it, before the batch's own commands"
    )
}

pub fn hlae_spawned(pid: u32) -> String {
    format!("[HLAE] Spawned (PID {pid})")
}

pub fn failed_to_launch_hlae(program: impl Display, err: impl Display) -> String {
    format!("Failed to launch HLAE ({program}): {err}")
}

pub fn events_pipe_connected(pid: u32, hello: impl Display) -> String {
    format!(
        "[HLAE] Game events pipe connected (hl.exe PID {pid}, `{hello}`) — markers now come from the game directly, not qconsole.log"
    )
}

pub fn events_reader_failed(err: impl Display) -> String {
    format!("[HLAE] Could not start the game events reader ({err}); using qconsole.log only")
}

pub fn obs_connected(
    obs_version: impl Display,
    websocket_version: impl Display,
    address: impl Display,
    width: impl Display,
    height: impl Display,
    fps: f64,
    scene: impl Display,
) -> String {
    format!(
        "🎥 **OBS capture** — connected to OBS {obs_version} (obs-websocket {websocket_version}) at {address}. \
         Canvas {width}x{height} @ {fps:.0}fps, scene `{scene}`. HLAE will record nothing; OBS is \
         driven from the engine's own console markers."
    )
}

pub fn obs_blocks_summary(recorded: usize, skipped: usize) -> String {
    format!(
        "🎥 **OBS capture** — {} recorded, {skipped} skipped.",
        counted(recorded, "block", "blocks")
    )
}

pub fn obs_problem(problem: impl Display) -> String {
    format!("⚠️ **OBS** — {problem}")
}

pub fn obs_recorded_block(
    take_folder: impl Display,
    duration: impl Display,
    salvaged: bool,
    video: impl Display,
) -> String {
    format!(
        "- [obs] {take_folder} ({duration}{}) -> {video}",
        if salvaged {
            " of recording, salvaged — the file is shorter"
        } else {
            ""
        }
    )
}

pub const OBS_NO_BLOCKS_PLANNED: &str = "OBS capture was requested but no blocks were planned";

pub fn obs_could_not_start(err: impl Display) -> String {
    format!("OBS capture could not start — {err}")
}

// ── capture_engine/workspace.rs, leftovers.rs (#237) ──────────────────────

pub fn cleanup_failed(what: &str, path: impl Display, err: impl Display) -> String {
    format!("[cleanup] Failed to {what} {path}: {err}")
}

pub fn pool_junction_created(junction: impl Display, target: impl Display) -> String {
    format!("[pool] Junction created: {junction} -> {target}")
}

pub fn io_copy_from(os: &str, source: impl Display) -> String {
    format!("- [IO] Copying ({os}) from {source}")
}

pub fn io_copy_to(os: &str, dest: impl Display) -> String {
    format!("- [IO] Copying ({os}) to {dest}")
}

pub fn io_copy_ok(bytes: u64) -> String {
    format!("- [IO] Copy SUCCESS! Bytes written: {bytes}")
}

pub fn io_copy_failed(err: impl Display) -> String {
    format!("- [IO] Copy FAILED! Error: {err}")
}

pub fn io_saved_local_copy(demo_filename: impl Display) -> String {
    format!("- [IO] Saved local copy to demos/{demo_filename}")
}

pub fn io_local_copy_failed(dest: impl Display, err: impl Display) -> String {
    format!("- [IO] Failed to save local patched copy to {dest}: {err}")
}

pub fn failed_to_copy_demo(err: impl Display) -> String {
    format!("Failed to copy demo to game folder: {err}")
}

// ── capture_engine/mod.rs, workspace.rs: what a batch aborts with (#237) ──

/// The `Error` text a batch ends with, around what failed.
pub fn capture_aborted(msg: impl Display) -> String {
    format!("Capture Engine Aborted — {msg} (see View Logs for details)")
}

pub fn capture_thread_failed(err: impl Display) -> String {
    format!("Could not start the capture thread: {err}")
}

pub const HL_PATH_NO_PARENT: &str = "Invalid hl.exe path: it has no parent folder";

pub const LAUNCHING_EVENT_UNSENT: &str = "Failed to send Launching event (channel disconnected)";

pub fn console_log_reader_failed(err: impl Display) -> String {
    format!("could not start the console log reader: {err}")
}

pub fn batch_failed_see_log(reason: impl Display) -> String {
    format!("{reason} — see [HLAE] lines above in this log for timing.")
}

pub fn folder_link_unusable_path(junction: impl Display, target: impl Display) -> String {
    format!("Can't link {junction} to {target}: the path is empty or not valid Unicode")
}

pub fn folder_link_failed(
    junction: impl Display,
    target: impl Display,
    err: impl Display,
) -> String {
    format!("Could not link {junction} to {target}: {err}")
}

/// A folder link's target is on a network share, which a junction can't
/// point at (#1915).
pub fn junction_to_network_path(target: impl Display) -> String {
    format!("{target} is a network path; a folder link needs a local drive")
}

pub fn capture_dir_create_failed(dir: impl Display, err: impl Display) -> String {
    format!("Failed to create capture directory {dir}: {err}")
}

pub fn capture_dir_unusable_path(junction: impl Display, dir: impl Display) -> String {
    format!(
        "Can't link {junction} to capture directory {dir}: the path is empty or not valid Unicode"
    )
}

pub fn capture_dir_link_failed(
    junction: impl Display,
    dir: impl Display,
    err: impl Display,
) -> String {
    format!("Could not link {junction} to capture directory {dir}: {err}")
}

pub fn invalid_demo_path(path: impl Display) -> String {
    format!("Invalid demo path: {path}")
}

pub fn source_demo_open_failed(err: impl Display) -> String {
    format!("Failed to open source demo for copy: {err}")
}

pub fn demo_copy_target_busy(dest: impl Display, source: impl Display) -> String {
    format!(
        "Could not create {dest} after several tries (copying from {source}). Is the file open in another program?"
    )
}

// ── bin/check_cfgs.rs (#237) ──────────────────────────────────────────────
// Constants that start with "\n" keep the blank line the report puts before
// a section; the binary prints each with `println!("{}", ..)`.

pub const CHECK_CFGS_USAGE: &str = "usage: check_cfgs <dod-folder> [\"init command\"...]";
pub const CFGS_NOTHING_SET: &str = "Nothing the pipeline depends on is set by an executed config.";
pub const CFGS_SET_BY_CONFIGS: &str = "Set by configs the engine runs on its own:";
pub const CFGS_OVERRIDDEN_LATER: &str = "\nAlso set, but overridden later in the chain:";
pub const CFGS_NO_INIT_CONFLICT: &str = "No value those init commands set conflicts with another.";
pub const CFGS_INIT_CONFLICTS: &str = "Values that conflict (the last one is in effect):";
pub const CFGS_WILL_QUIT_GAME: &str = "\nWill quit the game the moment the HUD renders:";
pub const CFGS_UNREFERENCED: &str =
    "\nConfigs present that nothing execs (they set nothing today):";

pub fn cfgs_folder_and_count(dir: impl Display, files_read: impl Display) -> String {
    format!(
        "{}\n{} executed\n",
        dir,
        counted(files_read, "config file", "config files")
    )
}

/// One `cvar value file:line` row of the effective and overridden lists.
pub fn cfgs_setting_row(
    cvar: impl Display,
    value: impl Display,
    file: impl Display,
    line: impl Display,
) -> String {
    format!("  {:<12} {:<8} {}:{}", cvar, value, file, line)
}

pub fn cfgs_assignments_seen(count: usize) -> String {
    format!(
        "\n{} seen across those configs.",
        counted(count, "assignment", "assignments")
    )
}

pub fn cfgs_value_from_config(
    value: impl Display,
    file: impl Display,
    line: impl Display,
) -> String {
    format!("{} ({}:{})", value, file, line)
}

pub fn cfgs_value_from_init(value: impl Display) -> String {
    format!("{} (init)", value)
}

pub fn cfgs_conflict_row(cvar: impl Display, values: impl Display) -> String {
    format!("  {:<20} {}", cvar, values)
}

pub fn cfgs_fatal_row(
    cvar: impl Display,
    value: impl Display,
    required: impl Display,
    file: impl Display,
    line: impl Display,
) -> String {
    format!(
        "  {:<12} {:<8} DoD requires {} ({}:{})",
        cvar, value, required, file, line
    )
}

pub fn cfgs_unreferenced_row(file: impl Display) -> String {
    format!("  {}", file)
}

// ── bin/check_maps.rs (#237) ──────────────────────────────────────────────

pub const CHECK_MAPS_USAGE: &str = "usage: check_maps <demo-or-folder> [maps-dir] [--fetch]";
pub fn maps_read_folder_failed(dir: impl Display, err: impl Display) -> String {
    format!("could not read folder {}: {}", dir, err)
}
pub const MAPS_TO_FETCH: &str = "\nmaps to fetch:";
pub const MAPS_PASS_FETCH: &str = "\npass --fetch to download these.";

pub fn maps_dir_line(dir: impl Display) -> String {
    format!("maps: {}", dir)
}

pub fn maps_demo_count(count: usize) -> String {
    format!("demos: {}\n", count)
}

pub fn maps_demo_status(name: impl Display, summary: impl Display) -> String {
    format!("{:<52} {}", name, summary)
}

pub fn maps_unreadable_demo(name: impl Display, err: impl Display) -> String {
    format!("{:<52} unreadable demo: {}", name, err)
}

pub fn maps_totals(
    ok: usize,
    wrong: usize,
    missing: usize,
    unverifiable: usize,
    unreadable_map: usize,
    unreadable_demo: usize,
) -> String {
    format!(
        "\nok {}  wrong-build {}  missing {}  unverifiable {}  unreadable-map {}  unreadable-demo {}",
        ok, wrong, missing, unverifiable, unreadable_map, unreadable_demo
    )
}

pub fn maps_to_fetch_row(map: impl Display, build: u32, demos: usize, url: impl Display) -> String {
    format!(
        "  {:<24} build {:08x}, {}  {}",
        map,
        build,
        counted(demos, "demo", "demos"),
        url
    )
}

pub fn maps_to_fetch_row_unstated(map: impl Display, demos: usize, url: impl Display) -> String {
    format!(
        "  {:<24} build unstated, {}  {}",
        map,
        counted(demos, "demo", "demos"),
        url
    )
}

pub fn maps_already_correct(map: impl Display) -> String {
    format!("  {:<24} already correct", map)
}

/// `previous_kept` is the ", previous kept at <path>" tail, or empty.
pub fn maps_installed(
    map: impl Display,
    build: u32,
    megabytes: f64,
    previous_kept: &str,
) -> String {
    format!(
        "  {:<24} installed {:08x} ({:.1} MB){}",
        map, build, megabytes, previous_kept
    )
}

pub fn maps_previous_kept_at(path: impl Display) -> String {
    format!(", previous kept at {}", path)
}

pub fn maps_fetch_failed(map: impl Display, err: impl Display) -> String {
    format!("  {:<24} FAILED: {}", map, err)
}

// ── bin/cli.rs (dod-studio-cli, #237) ─────────────────────────────────────
// The Markdown report's headings and table columns are the report's layout,
// not messages, and stay in cli.rs; so does clap's `--help` text, which is the
// doc comments on its argument structs.

pub const CLI_NO_DEMOS: &str =
    "Error: Please specify at least one demo file to analyze, or use a subcommand.";
pub const CLI_READING_RAW_BYTES: &str = "Reading raw demo bytes...";
pub const CLI_PATCHING_HIGHLIGHTS: &str = "Patching demo highlights...";
pub const CLI_EXPORT_DONE: &str = "Successfully exported patched demo!";

pub fn cli_error(err: impl Display) -> String {
    format!("Error: {}", err)
}

pub fn cli_error_analyzing(path: impl Display, err: impl Display) -> String {
    format!("Error analyzing {}: {}", path, err)
}

/// A demo whose deaths came before their spawns: those lives are left out of
/// the report's lifespans (#1998).
pub fn cli_invalid_lifespans(path: impl Display, count: usize) -> String {
    let lives = if count == 1 { "life" } else { "lives" };
    format!(
        "Warning: {path}: {count} {lives} left out of the lifespans (each death is stamped before its spawn)"
    )
}

pub fn cli_analyzing_input(path: impl Display) -> String {
    format!("Analyzing input demo: {}", path)
}

pub fn cli_no_player_match(query: impl Display, available: impl Display) -> String {
    format!(
        "Could not find player matching query '{}'. Available players: {}",
        query, available
    )
}

/// `patch-streak` found nothing to patch: says which player, how long a streak
/// was asked for and the longest one the player had, so a short demo reads as
/// "no streak" and not as a failure (#1237).
pub fn cli_no_killstreaks(
    player: impl Display,
    min_streak: usize,
    weapon: Option<&str>,
    longest: usize,
) -> String {
    let weapon = weapon
        .map(|w| format!(" with a weapon matching '{w}'"))
        .unwrap_or_default();
    format!(
        "{player} has no killstreak of {min_streak} or more kills{weapon} in this demo \
         (longest streak: {longest}), so there is nothing to patch. \
         Lower --min-streak to patch a shorter one."
    )
}

pub fn cli_found_player(name: impl Display, id: impl Display) -> String {
    format!("Found player: {} ({})", name, id)
}

pub fn cli_selected_streak(kills: usize, start: f32, stop: f32) -> String {
    format!(
        "Selected Streak: {} kills starting at {:.2}s, ending at {:.2}s",
        kills, start, stop
    )
}

pub fn cli_failed_to_read(path: impl Display, err: impl Display) -> String {
    format!("Failed to read {}: {}", path, err)
}

pub fn cli_writing_patched(path: impl Display) -> String {
    format!("Writing patched demo to: {}", path)
}

pub fn cli_failed_to_write(path: impl Display, err: impl Display) -> String {
    format!("Failed to write {}: {}", path, err)
}

// ── obs/provision.rs, obs/session.rs, obs/take_state.rs: activity log (#237) ──
//
// Each function returns the line only; the caller writes it to the log.

pub fn obs_recording_quality_not_set(profile: &str, err: impl Display) -> String {
    format!(
        "⚠️ **OBS** — couldn't set the `{profile}` profile's recording quality ({err}). \
         Clips record at whatever OBS's Settings → Output has for it."
    )
}

pub fn obs_only_profile_applies_next_start(profile: &str) -> String {
    format!(
        "⚠️ **OBS** — `{profile}` is OBS's only profile, so its new recording settings \
         apply from OBS's next start."
    )
}

pub fn obs_recording_settings_set(profile: &str, changed: impl Display) -> String {
    format!("🎬 **OBS** — set the `{profile}` profile's recording settings: {changed}.")
}

pub fn obs_profile_folder_not_found(profile: &str) -> String {
    format!(
        "⚠️ **OBS** — couldn't find the `{profile}` profile's folder, so it records in \
         OBS's Simple mode, which may drop frames at 120 fps."
    )
}

pub fn obs_encoder_file_not_written(
    file: impl Display,
    err: impl Display,
    profile: &str,
) -> String {
    format!(
        "⚠️ **OBS** — couldn't write `{file}` ({err}), so the `{profile}` profile records \
         in OBS's Simple mode, which may drop frames at 120 fps."
    )
}

pub fn obs_audio_offset_set(source: &str, ms: i64) -> String {
    format!(
        "🎬 **OBS** — set `{source}`'s sync offset to {ms} ms, so its sound lines up with the picture."
    )
}

pub fn obs_audio_offset_not_set(source: &str, e: impl Display) -> String {
    format!(
        "⚠️ **OBS** — could not set `{source}`'s sync offset, so its sound may be about 0.3 s late: {e}"
    )
}

pub fn obs_preflight_warning(warning: impl Display) -> String {
    format!("⚠️ **OBS** — {warning}")
}

pub fn obs_started_late(late_ms: impl Display, take_folder: impl Display) -> String {
    format!(
        "⚠️ **OBS** — started recording {late_ms} ms after the clip's first frame, so `{take_folder}` is \
         missing the clip's opening; it won't count as captured."
    )
}

pub fn obs_waited_for_previous_stop(waited_ms: u128) -> String {
    format!(
        "**OBS** — waited {waited_ms} ms for OBS to finish the last recording before starting \
         the next"
    )
}

pub fn obs_waited_before_batch(waited_ms: u128) -> String {
    format!("**OBS** — waited {waited_ms} ms for OBS to finish its last recording")
}

/// Why a start was given up on when OBS was still recording long after the
/// last clip's stop (`ObsClient::start_record`): either OBS is far behind
/// on encoding, or a recording was never stopped (a lost stop, or one
/// started in OBS by hand), and the status can't tell which.
pub fn obs_still_stopping(waited_secs: u64) -> String {
    format!(
        "OBS was still recording {waited_secs} s after the last clip's stop, so it would have \
         ignored the next start. Either OBS is far behind on encoding (see its own log; lower \
         the recording quality or resolution), or a recording is running in OBS that the batch \
         did not stop (stop it in OBS). Then run the batch again"
    )
}

pub fn obs_record_status_refused(e: impl Display) -> String {
    format!(
        "⚠️ **OBS** — could not ask whether the last recording has finished ({e}); starting \
         the next anyway"
    )
}

pub const OBS_START_CANCELLED: &str =
    "cancelled while waiting for OBS to finish the last recording";

pub const OBS_START_CANCELLED_LOG: &str =
    "**OBS** — batch cancelled while waiting for OBS to finish the last recording; no next start";

pub const OBS_BLOCK_STARTED_WHILE_RECORDING: &str = "⚠️ **OBS** — a new block started while still recording; closing the previous \
     take first. No `STOP_RECORD` came for it.";

/// OBS's `StopRecord` failed at a clip's end and its file was salvaged
/// (#2066): the recording had already ended, or the connection dropped.
pub fn obs_stop_failed_salvaged(err: impl Display, video: impl Display) -> String {
    format!(
        "⚠️ **OBS** — stopping the recording at the clip's end failed ({err}): \
         OBS's recording had already ended, or the connection dropped. Salvaged \
         `{video}` as a partial take: it ends where OBS's recording did (if the \
         connection dropped, its last moment may be damaged), so it is not \
         counted as captured."
    )
}

pub fn obs_frames_dropped(
    skipped_delta: impl Display,
    total_delta: impl Display,
    percent: f64,
    effect: &str,
) -> String {
    format!(
        "⚠️ **OBS** — this block dropped {skipped_delta}/{total_delta} frames \
         ({percent:.1}%) due to encoding lag: {effect}. The encoder can't keep up with \
         OBS Capture FPS on this PC; lower it (Configuration → Output Format), \
         or the resolution."
    )
}

/// A clip whose stop only counted once the connection was back
/// (`obs::stop_retry`).
pub fn obs_clip_runs_on(take: impl Display, secs: f64) -> String {
    format!(
        "**OBS** — `{take}` is whole, but its video runs on about {secs:.1} s past the clip's \
         end: the connection to OBS dropped as the clip ended, so OBS was stopped late."
    )
}

/// A clip whose demo stopped while OBS recorded it.
pub fn obs_clip_cut_by_demo_end(take: impl Display) -> String {
    format!(
        "**OBS** — `{take}` is not the whole clip: its demo stopped while OBS recorded it, so \
         the recording was ended there."
    )
}

pub fn obs_take_state_not_recorded(path: impl Display, err: impl Display) -> String {
    format!(
        "⚠️ **OBS** — could not record the take's state at {path}: {err}. A catch-up after a \
         restart may count this take as whole."
    )
}

// ── game_config/cfg_warn.rs: activity log (#237) ───────────────────

// The game-configs line and its clauses live in `messages/game_cfgs_line.rs`.

pub const DECAL_FLUSH_SKIPPED_NO_RING: &str = "⚠️ **Decal flush skipped** — Flush Decals Between Clips is on, but r_decals \
     resolves to 0 (stated in Initial Commands or a config they exec, in one of the game's configs, \
     or the app's own configured default). \
     The game draws no decals at that value, so there is nothing to clean between clips. Capture continues.";

pub fn decal_flush_skipped_no_record_bounds(demo: impl Display) -> String {
    format!(
        "⚠️ **Decal flush skipped** — not every block in `{demo}` carries usable record \
         bounds. Capture continues; walls will not be cleaned between clips."
    )
}

pub fn decal_flush_skipped_unreadable(demo: impl Display, err: impl Display) -> String {
    format!("⚠️ **Decal flush skipped** — could not read `{demo}`: {err}")
}

pub fn decal_flush_failed(demo: impl Display, err: impl Display) -> String {
    format!(
        "⚠️ **Decal flush failed** on `{demo}`: {err}. Capture continues with the unmodified \
         demo; walls will not be cleaned between clips."
    )
}

pub fn decal_flush_skipped_scratch_not_written(path: impl Display, err: impl Display) -> String {
    format!("⚠️ **Decal flush skipped** — could not write scratch demo `{path}`: {err}")
}

pub const DECAL_FLUSH_EXPERIMENT_PVS_ONLY: &str = "🧪 **EXPERIMENT: `DOD_FLUSH_PVS_ONLY` is set.** The sweep was placed only where leaf \
     visibility says the engine never renders it. This is the test of whether a decal on \
     an unrendered face still allocates a ring slot — if old bullet holes survive into a \
     clip, it does not. Unset the variable for a normal capture.";

pub const DECAL_FLUSH_EXPERIMENT_MAP_GEOMETRY_ONLY: &str = "🧪 **EXPERIMENT: `DOD_FLUSH_MAP_GEOMETRY_ONLY` is set.** The sweep was placed from \
     the map's own world faces alone — no harvested decals, no tiled planes, no \
     coordinate store, no floor path. This is how the source meant for maps nobody has \
     captured yet gets watched on a map somebody can watch. Unset the variable for a \
     normal capture.";

#[expect(
    clippy::too_many_arguments,
    reason = "one sentence whose every number is its own argument"
)]
pub fn decal_flush_summary(
    demo: impl Display,
    wall_stripped: impl Display,
    sprays_stripped: impl Display,
    clips: impl Display,
    injected: impl Display,
    positions: impl Display,
    positions_wanted: impl Display,
    source: &str,
    bursts: impl Display,
    ring_limit: impl Display,
) -> String {
    format!(
        "🧹 **Decal flush** on `{demo}`: stripped {wall_stripped} wall decals and {sprays_stripped} sprays outside {}; \
         injected {injected} flush decals across {positions} of {} from {source}, in {}; \
         r_decals pinned to {ring_limit}.",
        counted(&clips, "clip", "clips"),
        counted(&positions_wanted, "position", "positions"),
        counted(&bursts, "burst", "bursts")
    )
}

pub fn decal_flush_placement_used_geometry(faces: impl Display, vis_note: &str) -> String {
    format!(
        "👁️ **Placement used map geometry** — {faces} world faces{vis_note}. Positions were kept only \
         where the map says the camera cannot see them, not merely where they fall outside \
         the frame."
    )
}

pub const DECAL_FLUSH_GEOMETRY_WITH_VIS: &str = ", with visibility data";

pub const DECAL_FLUSH_GEOMETRY_NO_VIS: &str = ", but the map carries no visibility data, so every in-frame candidate needed a \
     trace";

pub const DECAL_FLUSH_PLACEMENT_CONE_ONLY: &str = "⚠️ **Placement used the frame cone alone** — no map geometry was available, so the \
     pass cannot tell a wall from a sightline. It rejects spots that are genuinely \
     hidden, and where that leaves it with nothing it will settle for a marginal one.";

pub fn decal_flush_atlas_summary(
    map: impl Display,
    known: impl Display,
    added: impl Display,
    total: impl Display,
    available_note: &str,
) -> String {
    format!(
        "🗺️ **Map coordinate store** for `{map}`: {} already known, {added} added by \
         this demo, {total} now held{available_note}.",
        counted(&known, "coordinate", "coordinates")
    )
}

pub const DECAL_FLUSH_ATLAS_REFUSED_BY_GATE: &str =
    " (the experiment gate refused them as a source for this run)";

pub const DECAL_FLUSH_ATLAS_AVAILABLE: &str = " and available to the flush";

pub const DECAL_FLUSH_MAP_WHY_GATE: &str =
    "every source drawn from the match was refused by the experiment gate";

pub const DECAL_FLUSH_MAP_WHY_SHORT: &str =
    "the demo's decals and the coordinate store together could not fill a sweep";

pub fn decal_flush_placed_from_geometry(
    why: &str,
    candidates: impl Display,
    camera_safe: impl Display,
) -> String {
    format!(
        "🧱 **Placed from the map's own geometry** — {why}, so {} {} sampled off the \
         map's world faces and {camera_safe} of those stayed clear of every in-clip camera. This source \
         owes nothing to where anyone shot or walked, which is what lets it cover a map the \
         store has never seen.",
        counted(&candidates, "point", "points"),
        plural(&candidates, "was", "were")
    )
}

pub fn decal_flush_partial_sweep(
    positions: impl Display,
    wanted: impl Display,
    tiles: impl Display,
    tiles_camera_safe: impl Display,
    ring_hint: impl Display,
) -> String {
    format!(
        "⚠️ **Partial decal sweep** — only {positions} of the {wanted} distinct positions a full ring \
         revolution needs, so some decals will survive into the clip. {tiles} tiles were laid \
         across the demo's proven planes and {tiles_camera_safe} of those stayed clear of every in-clip \
         camera. An `r_decals {ring_hint}` init command would give a complete sweep of a smaller \
         ring instead."
    )
}

pub fn decal_flush_spots_close_to_camera(nearest: f32, preferred: f32) -> String {
    format!(
        "ℹ️ **Decal flush spots are closer to the camera than preferred** — nearest \
         approach {nearest:.0} units against a {preferred:.0}-unit preference. The surface each one is \
         drawn on cleared the line-of-sight test, so none should be in shot; this is the \
         margin narrowing, not a decal on screen."
    )
}

pub fn decal_flush_may_be_on_camera(
    spots: impl Display,
    frames: impl Display,
    samples: impl Display,
) -> String {
    let (spots, fall) = (
        plural(&spots, "spot", "spots"),
        plural(&spots, "falls", "fall"),
    );
    format!(
        "⚠️ **Flush decals may be on camera** — the chosen {spots} {fall} inside the camera cone \
         on {frames} of {samples} sampled in-clip frames. Review the takes."
    )
}

pub fn decal_flush_short_burst(
    window_start: impl Display,
    placed: impl Display,
    wanted: impl Display,
) -> String {
    format!(
        "⚠️ **Short decal burst** before frame {window_start} — placed {placed} of {wanted}. That clip is not \
         guaranteed to start clean."
    )
}

pub const DECAL_FLUSH_COMPUTED_FLOOR_ANCHOR: &str = "⚠️ **Decal flush anchored on a computed floor point** — the demo contained no real \
     decal to borrow a proven surface from. If that point misses geometry, the sweep does \
     nothing at all.";

// ── Error texts shared by several files (#237) ────────────────────────────

/// `<path>: <why>`, the form an I/O error takes when it names the file.
pub fn path_failed(path: impl std::fmt::Display, why: impl std::fmt::Display) -> String {
    format!("{path}: {why}")
}

pub fn could_not_create(path: impl std::fmt::Display, why: impl std::fmt::Display) -> String {
    format!("could not create {path}: {why}")
}

pub fn could_not_write(path: impl std::fmt::Display, why: impl std::fmt::Display) -> String {
    format!("could not write {path}: {why}")
}

/// `could not read <path>: <why>`, a file that would not open or read.
pub fn could_not_read(path: impl std::fmt::Display, why: impl std::fmt::Display) -> String {
    format!("could not read {path}: {why}")
}

// ── crosshair_import.rs (#237) ────────────────────────────────────────────

pub fn crosshair_name_missing() -> String {
    "type a name for the crosshair (letters or numbers)".into()
}

pub fn crosshair_sprite_too_big(kilobytes: usize) -> String {
    format!("the sprite is {kilobytes} KB, too big for a crosshair")
}

pub fn crosshair_zip_empty() -> String {
    "the ZIP holds no crosshair (.spr) file".into()
}

pub fn crosshair_zip_many(count: usize, names: impl std::fmt::Display) -> String {
    format!("the ZIP holds {count} sprites ({names}): unzip it and add the one you want")
}

pub fn crosshair_zip_unreadable(why: impl std::fmt::Display) -> String {
    format!("the ZIP can't be read: {why}")
}

pub fn crosshair_zip_entry_unreadable(
    name: impl std::fmt::Display,
    why: impl std::fmt::Display,
) -> String {
    format!("{name} in the ZIP can't be read: {why}")
}

pub fn crosshair_zip_entry_invalid(
    name: impl std::fmt::Display,
    why: impl std::fmt::Display,
) -> String {
    format!("{name} in the ZIP: {why}")
}

pub fn crosshair_entry_too_big(name: impl std::fmt::Display) -> String {
    format!("{name} is too big for a crosshair")
}

pub fn crosshair_name_taken(file: impl std::fmt::Display) -> String {
    format!("there's already a crosshair called {file}: pick another name")
}

pub fn crosshair_source_too_big(path: impl std::fmt::Display, megabytes: u64) -> String {
    format!("{path} is {megabytes} MB, too big to be a crosshair file")
}

// ── overview/files.rs (#237) ──────────────────────────────────────────────

pub fn overview_drawing_incomplete(why: impl std::fmt::Display) -> String {
    format!("the drawing did not arrive whole: {why}")
}

// ── sys/analysis_server.rs: activity log (#237) ───────────────────────────

pub fn analysis_server_serving(pipe: impl std::fmt::Display) -> String {
    format!("Analysis server: serving {pipe}")
}

pub fn analysis_server_name_held(pipe: impl std::fmt::Display) -> String {
    format!("Analysis server: could not serve {pipe}, which another process holds")
}

pub fn analysis_server_plain_name_shared(pipe: impl std::fmt::Display) -> String {
    format!(
        "Analysis server: {pipe} is served by another DoD Studio, so this one serves only its own name until that one closes"
    )
}

pub fn analysis_server_request(path: impl std::fmt::Display) -> String {
    format!("Analysis server: the game asked for {path}")
}

// ── sys/game_damage_notices.rs: activity log (#1373) ──────────────────────

pub fn game_damage_notice(
    path: impl std::fmt::Display,
    seconds: Option<f64>,
    reason: &str,
) -> String {
    let at = seconds.map_or_else(|| "an unknown time".to_string(), |s| format!("{s:.2} s"));
    format!("Damaged demo: the game says {path} is damaged at {at} ({reason})")
}

pub fn game_damage_bad_notice(why: &str) -> String {
    format!("Damaged demo: the game's notice could not be read: {why}")
}

pub fn game_damage_not_handed_on(why: &str) -> String {
    format!("Damaged demo: the notice could not be passed to the window: {why}")
}

pub const GAME_DAMAGE_STUDIO_STARTING: &str = "DoD Studio is still starting";

// ── patch/engine.rs (#237) ────────────────────────────────────────────────

/// Why a demo's working copy wasn't written: the batch was cancelled.
pub const PATCH_CANCELLED: &str = "Cancelled by user";

pub fn demo_buffer_eof(
    label: impl std::fmt::Display,
    expected_bytes: usize,
    offset: u64,
) -> String {
    format!(
        "Buffer Error [{label}]: Expected {expected_bytes} bytes at offset {offset}, but hit EOF."
    )
}

pub fn demo_alignment_lost(size: usize, offset: u64) -> String {
    format!("Alignment lost! Read impossible size: {size} at offset {offset}")
}

pub fn demo_commands_past_end(
    count: usize,
    demo: impl std::fmt::Display,
    frames: impl std::fmt::Display,
    first_tick: impl std::fmt::Display,
    first_command: impl std::fmt::Display,
) -> String {
    format!(
        "⚠️ **{} fell past the end of** `{demo}` ({frames} frames) **and {} not written.** \
         The highlights don't match this file. First: frame {first_tick} `{first_command}`.",
        counted(count, "scheduled command", "scheduled commands"),
        plural(count, "was", "were")
    )
}

// ── decals/decal_atlas.rs: activity log (#237) ─────────────────────────────

pub fn decal_atlas_unreadable(path: impl std::fmt::Display) -> String {
    format!("⚠️ **Decal atlas unreadable** at `{path}` — ignoring it for this run.")
}

pub fn decal_atlas_checksum_mismatch(path: impl std::fmt::Display) -> String {
    format!(
        "⚠️ **Decal atlas checksum mismatch** at `{path}` — the map has been rebuilt since these \
         coordinates were recorded, so they are ignored."
    )
}

/// `action` is the verb that failed: "create", "write" or "replace".
pub fn decal_atlas_not_saved(
    action: &str,
    path: impl std::fmt::Display,
    why: impl std::fmt::Display,
) -> String {
    format!("⚠️ **Decal atlas not saved** — could not {action} `{path}`: {why}")
}

// ── hlcr/agr_take.rs: activity log (#237) ─────────────────────────────────

pub fn agr_sound_empty(take: impl std::fmt::Display, agr: impl std::fmt::Display) -> String {
    format!(
        "⚠️ **AGR sound** — {take}: HLAE recorded nothing into {agr} (header only), so there is \
         nothing for Blender to import; its sound is kept beside it all the same."
    )
}

pub fn agr_sound_missing(take: impl std::fmt::Display, folder: impl std::fmt::Display) -> String {
    format!(
        "⚠️ **AGR sound** — {take}: no `sound.wav` under {folder}, so its `.agr` has no sound \
         beside it. HLAE writes one only with `mirv_movie_export_sound` on (the batch's Sound \
         line says whether it was) and, in AGR mode, with its FFmpeg found."
    )
}

pub fn agr_sound_move_failed(
    take: impl std::fmt::Display,
    agr: impl std::fmt::Display,
    why: impl std::fmt::Display,
) -> String {
    format!("⚠️ **AGR sound** — {take}: could not move the sound beside {agr}: {why}")
}

pub fn agr_sound_placed(placed: usize, agrs: usize) -> String {
    format!(
        "🦴 **AGR sound** — {placed} of {agrs} `.agr` {} {} as a \
         `.wav` of the same name.",
        plural(agrs, "file", "files"),
        plural(
            placed,
            "has its sound beside it",
            "have their sound beside them"
        )
    )
}

// ── demo_bar_res.rs: activity log (#237) ──────────────────────────────────

pub fn demo_bar_written(target: impl std::fmt::Display, source: impl std::fmt::Display) -> String {
    format!("- Demo bar layout: wrote {target} from {source} with the loading progress controls")
}

pub fn demo_bar_kept_edit(target: impl std::fmt::Display) -> String {
    format!(
        "- Demo bar layout: kept your edited {target} (delete it to go back to the game's own layout)"
    )
}

pub fn demo_bar_added_to_edit(target: impl std::fmt::Display) -> String {
    format!(
        "- Demo bar layout: added the loading progress controls to your edited {target}, keeping your edit"
    )
}

pub fn demo_bar_skipped(why: impl std::fmt::Display) -> String {
    format!(
        "- Demo bar layout: skipped, the game will show no loading progress on the demo bar ({why})"
    )
}

// ── Activity-log lines of the small native files (#237) ───────────────────

pub fn game_window_borderless(width: i32, height: i32) -> String {
    format!(
        "Game window: {width}x{height} doesn't fit the screen with a title bar on the pre-Anniversary build, so it opens borderless (-noborder) and every frame is whole"
    )
}

pub fn hooks_injecting(dll: impl std::fmt::Display) -> String {
    format!("goldsrc-hooks: injecting {dll}")
}

pub fn hooks_launching_from_copy(
    copy: impl std::fmt::Display,
    source: impl std::fmt::Display,
) -> String {
    format!("goldsrc-hooks: launching from a copy, {copy} (of {source})")
}

pub fn hooks_copy_failed(why: impl std::fmt::Display, source: impl std::fmt::Display) -> String {
    format!(
        "⚠️ goldsrc-hooks: {why}; launching from {source} itself, which stays locked while the game runs"
    )
}

pub fn game_plays_copy(copy: impl std::fmt::Display, original: impl std::fmt::Display) -> String {
    format!("The game plays DoD Studio's copy {copy}: taken as {original}")
}

pub fn review_from_game(demo: impl std::fmt::Display, start: &impl std::fmt::Debug) -> String {
    format!("Review from the game: {demo} ({start:?})")
}

pub fn post_roll_cut_at_demo_end(
    highlight: usize,
    demo: impl std::fmt::Display,
    player: impl std::fmt::Display,
) -> String {
    format!(
        "⚠️ **EOF Boundary Reached:** Highlight #{highlight} in demo '{demo}' (Player: {player}) has a post-roll that exceeds the demo's end frame. Post-roll truncated to save batch."
    )
}

pub fn pre_roll_too_short(
    pre_roll: impl std::fmt::Display,
    floor: impl std::fmt::Display,
    set_by: impl std::fmt::Display,
) -> String {
    format!(
        "⚠️ **Pre-roll is shorter than this capture needs** — {pre_roll:.1}s, against a {floor:.1}s floor \
         set by {set_by}. Playback returns to real time {pre_roll:.1}s before recording, which is not enough \
         for it: the engine's audio buffers are left unflushed by the fast-forward. Raise the \
         pre-roll to at least {floor:.1}s."
    )
}

pub fn post_roll_too_short(
    post_roll: impl std::fmt::Display,
    floor: impl std::fmt::Display,
    set_by: impl std::fmt::Display,
) -> String {
    format!(
        "⚠️ **Post-roll is shorter than this capture needs** — {post_roll:.1}s, against a {floor:.1}s floor \
         set by {set_by}. Anything past the post-roll fires while playback is fast-forwarding again."
    )
}

pub fn decal_flush_map_other_build(map: impl std::fmt::Display, wanted: u32, found: u32) -> String {
    format!(
        "⚠️ **Decal flush is ignoring `{map}`** — the map here is a different build than \
         the demo was recorded on (demo wants `{wanted:08x}`, this is `{found:08x}`). Its \
         geometry describes a different world, so it cannot be trusted to say what a \
         camera can see. Falling back to the frame cone alone."
    )
}

pub fn decal_flush_no_geometry(map: impl std::fmt::Display, why: impl std::fmt::Display) -> String {
    format!(
        "ℹ️ **Decal flush has no map geometry** for `{map}`: {why}. Falling back to the frame \
         cone alone, which cannot tell a wall from a sightline and so rejects spots that \
         are actually hidden."
    )
}

pub fn batch_copy_made(
    source: impl std::fmt::Display,
    copy: impl std::fmt::Display,
    megabytes: f64,
) -> String {
    format!(
        "📋 **Copied for the batch** — `{source}` can't be played where it is (on another drive with a hook DLL older than #779, or a path viewdemo can't open), so it plays from `{copy}` ({megabytes:.0} MB); the copy goes when the batch ends"
    )
}

pub fn batch_copy_cleanup_failed(
    copy: impl std::fmt::Display,
    why: impl std::fmt::Display,
) -> String {
    format!("⚠️ **Cleanup** — could not remove the batch's copy {copy}: {why}")
}

pub fn trimmed_copy_in_use(
    demo: impl std::fmt::Display,
    engine: impl std::fmt::Display,
    limit: impl std::fmt::Display,
    copy: impl std::fmt::Display,
) -> String {
    format!(
        "✂️ **Trimmed copy** — `{demo}` has more entities in one snapshot than the {engine} engine takes ({limit}); \
         the game plays the trimmed copy made earlier, `{copy}`. The original is unchanged."
    )
}

pub fn trimmed_copy_map_unreadable(
    demo: impl std::fmt::Display,
    why: impl std::fmt::Display,
) -> String {
    format!(
        "⚠️ **Trimmed copy** — couldn't read the map for `{demo}` ({why}); its decorations are left out of the trim"
    )
}

pub fn cleanup_primer_demo_failed(
    demo: impl std::fmt::Display,
    why: impl std::fmt::Display,
) -> String {
    format!(
        "⚠️ **Cleanup** — could not remove {demo} after retrying: {why} (auto_clear_temp_demos left it behind; hl.exe may still have had it open)"
    )
}

/// The `_preview.dem` copies an older Launch Preview patched, cleared
/// (`shared::paths::remove_old_previews`, #2269).
pub fn old_previews_removed(count: usize, dir: impl std::fmt::Display) -> String {
    format!(
        "🧹 **Cleanup** — removed {count} old Launch Preview cop{} from `{dir}`",
        if count == 1 { "y" } else { "ies" }
    )
}

pub fn cleanup_scratch_file_failed(
    name: impl std::fmt::Display,
    why: impl std::fmt::Display,
    setting: impl std::fmt::Display,
) -> String {
    format!(
        "⚠️ **Cleanup** — could not remove {name} after retrying: {why} ({setting} left it behind; something may still have had it open)"
    )
}

// ── demo_cache.rs: activity log (#237) ────────────────────────────────────

/// Older cache entries upgraded in place; `parsing_rest` is the clause naming
/// what must be parsed again, empty when nothing does.
pub fn cache_entries_upgraded(upgraded: usize, total: usize, parsing_rest: &str) -> String {
    format!("Cache demos: upgraded {upgraded} of {total} older cache entries{parsing_rest}")
}

/// The clause of [`cache_entries_upgraded`] for entries that need a new parse.
pub fn cache_parsing_the_rest(reasons: &[String]) -> String {
    format!("; parsing the rest ({})", reasons.join(", "))
}

pub fn cache_could_not_analyse(demo: impl Display, why: impl Display) -> String {
    format!("Cache demos: could not analyse {demo}: {why}")
}

// ── patch/builder/mod.rs: activity log (#237) ──────────────────────────────

pub fn direct_to_video_capture(codec_args: impl Display, video_file: impl Display) -> String {
    format!(
        "🎬 **Direct-to-video capture** — HLAE pipes frames to FFmpeg (`{codec_args}`) instead of \
         writing a BMP sequence, one `{video_file}` per stream folder. Render Studio reads these the \
         same way it reads frame sequences."
    )
}

/// The Render While Capturing plan (#861, #1438), when the batch's clips
/// don't all fit the capture drives at once: how many were routed one at a
/// time, and how many of those have room only once the takes before them on
/// their drive have rendered. `takes_counted`: how many of the latest takes
/// the plan counts as still on disk at least (a big take counts longer).
pub fn room_plan(one_at_a_time: usize, waits: usize, takes_counted: usize) -> String {
    let wait_note = if waits == 0 {
        format!(
            "each has room beside the takes still on its drive (at least the {takes_counted} recorded before it, and a big take until the clips after it add up to its size)"
        )
    } else {
        format!(
            "{waits} of them have room only once the takes recorded before them on their drive have rendered, so the batch may hold before those until they have"
        )
    };
    format!(
        "[render-while-capturing] Plan: the clips don't all fit the capture drives at once, so {} to drives with room for {} one at a time; {wait_note}. That is the best case, with renders one clip behind: when they fall further behind, the batch also holds until they catch up",
        plural(
            one_at_a_time,
            "1 clip goes",
            &format!("{one_at_a_time} clips go")
        ),
        plural(one_at_a_time, "it", "them")
    )
}

/// Live routing (#1489) is on for this batch: each clip records through a
/// folder link of its own.
pub fn live_routes_on(clips: usize) -> String {
    format!(
        "[render-while-capturing] {} written through a folder link of its own beside the game. A clip starts out on the drive the plan gave it; Studio sends it to another capture drive only when it can't record there: it can never fit, it is short of room until the clip recording before it is rendered, the batch holds for its room, or that drive can't be read",
        plural(
            clips,
            "The clip is",
            &format!("Each of the {clips} clips is")
        )
    )
}

/// Live routing (#1489) is off for this batch: a capture folder can't take a
/// folder link from the game's folder.
pub fn live_routes_off(dir: impl Display, e: impl Display) -> String {
    format!(
        "[render-while-capturing] Each clip keeps the capture drive the plan gave it: no folder link could be made from the game's folder to {dir} ({e}), so Studio can't send a clip to another drive mid-batch"
    )
}

/// Live routing (#1489) is off for this batch: a capture folder isn't there
/// and can't be made.
pub fn live_routes_off_no_folder(dir: impl Display, e: impl Display) -> String {
    format!(
        "[render-while-capturing] Each clip keeps the capture drive the plan gave it: the capture folder {dir} isn't there and can't be made ({e}), so Studio can't send a clip to another drive mid-batch"
    )
}

/// Live routing (#1489) is off for this batch: something that isn't a folder
/// link has a clip link's name beside the game. The game makes such a real
/// folder when it writes through a link that is gone.
pub fn live_routes_off_in_the_way(path: impl Display) -> String {
    format!(
        "[render-while-capturing] Each clip keeps the capture drive the plan gave it: {path} is a real folder or file, not a folder link, and has the name a clip's link would take, so Studio can't send a clip to another drive mid-batch. Move it out of the game's folder (a take the game wrote there may be in it) to have Studio pick drives again"
    )
}

/// A clip's own folder link (#1489) could not be made at batch start.
pub fn take_link_failed(link: impl Display, target: impl Display, e: impl Display) -> String {
    format!("Could not link {link} to the capture folder {target}: {e}")
}

/// The session folder a clip's link points at could not be made.
pub fn take_link_folder_failed(folder: impl Display, e: impl Display) -> String {
    format!("Could not make the capture session folder {folder} for the clips' folder links: {e}")
}

/// A clip's folder link (#1489) could not be removed when its batch ended.
pub fn take_link_remove_failed(link: impl Display, e: impl Display) -> String {
    format!("Could not remove the clip's folder link {link} beside the game: {e}")
}

/// A folder link call refused `path`: it is not a link, so nothing was
/// changed through it.
pub fn not_a_folder_link(path: impl Display) -> String {
    format!("{path} is not a folder link (a real folder or file is there), so it was left alone")
}

pub fn agr_capture(fps: impl Display) -> String {
    format!(
        "🦴 **AGR capture** — HLAE records no video. Each clip is saved as one `.agr` file \
         (models and camera, for the Blender page) at {fps} fps, in its take folder, with the \
         game's sound for the same stretch beside it as a `.wav` of the same name (HLAE's \
         movie recorder, its picture sent to FFmpeg's null muxer)."
    )
}

pub const SEPARATE_HUD_CAPTURE: &str = "🎬 **Separate HUD** — `mirv_movie_separate_hud` is on, so \
     HLAE writes the HUD as two streams of its own beside each clip's picture. The free space \
     each clip needs is counted for all three.";

// ── vegas.rs ─────────────────────────────────────────────────────────────

pub const VEGAS_NO_SCRIPT: &str = "This copy of DoD Studio doesn't have all its VEGAS scripts to install (the vegas folder in the DoD Studio repo).";

pub const VEGAS_NO_DOCUMENTS: &str =
    "Windows did not say where your Documents folder is, so the VEGAS script cannot be placed.";

/// Pins every function above against the exact `format!`/literal it replaced
/// at its original call site (text copied verbatim from the pre-PR source,
/// not re-derived), so this refactor can't have silently changed any
/// user-visible wording.
#[cfg(test)]
#[path = "messages_tests.rs"]
mod tests;
