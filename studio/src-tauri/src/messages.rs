// messages.rs
// Rust-side counterpart to studio/src/strings.js: the Tauri command
// layer's own authored user-facing error/status text, centralized so the
// same message can't drift into two different wordings at two call sites
// (see the `background_task_crashed` cluster below, previously duplicated
// verbatim 13 times across 4 files) and shared boilerplate lives in exactly
// one place. Scope matches strings.js's own: text that reaches the frontend
// as a toast/dialog string, and, since #237's decision, the activity-log
// lines too (moved area by area, e.g. `messages/capture.rs`). Per-item
// eprintln! diagnostics stay inline. Issue #33, track 2 — a parallel catalog
// to strings.js, not a merge into it (Rust and JS strings are never shared
// cross-language here).
//
// Covers every Tauri command file's error/status strings: the `*_cmd.rs`
// files, capture_manager.rs, render_manager.rs, audit_manager.rs, map_manager.rs,
// hd_manager.rs, updater_manager.rs, settings_manager.rs, and
// dir_browser.rs. Errors built in `native` and `analysis` are wrapped here
// too, as `failed_to_<action>(err)` around the lower crate's text (#650).
// Where the frontend already names the action around the error
// (`STRINGS.IPC.hdBuildFailed` and the like), the command passes the cause
// through unwrapped rather than stacking two prefixes: the demo split and its
// map read (`SPLIT.splitFailed`, `detailsFailed`, `queueSplitFailed`), the
// menu size (`menuScaleFailed`), HLAE's FFmpeg link
// (`HLAE_FFMPEG_LINK_FAILED`), the demo links list (`listFailed`), the map
// download (`downloadFailedToast`), the take checks, previews and deletion
// (`takeCheckFailed`, `takeThumbFailed`, `takeSheetFailed`,
// `deleteTakeRefused`) and the demo preview (`previewFailed`). Check the JS
// caller before wrapping.

pub mod after_damage;
pub mod analyzer;
pub mod audit;
pub mod audit_delete;
pub mod auditor_build;
pub mod batch;
pub mod blender;
pub mod capture;
pub mod catch_up;
pub mod clip_relink;
pub mod combine;
pub mod demo_rename;
pub mod form_history;
pub mod game_process;
pub mod game_setup;
pub mod hd;
pub mod hook_batch;
pub mod movie_copy;
pub mod obs_test;
pub mod open_with;
pub mod overview;
pub mod players;
pub mod preview;
pub mod preview_start;
pub mod project_convert;
pub mod protocol47_convert;
pub mod render;
pub mod repair;
pub mod report;
pub mod review;
pub mod scan;
pub mod setting_values;
pub mod settings;
pub mod split;
pub mod take_cleanup;
pub mod take_delete;
pub mod take_tidy;
pub mod update;
pub mod vegas;
pub mod watch_in_game;

use std::fmt::Display;
use std::path::Path;

// ── spawn_blocking join-error flattening ────────────────────────────────────
//
// Two closure shapes appear at Tauri command call sites: one whose closure
// itself returns `Result<T, String>` (needs the outer JoinError flattened
// into that same Result via `?`), and one whose closure returns a plain `T`
// (the JoinError becomes the whole function's error case directly, no `?`
// needed). Each gets its own helper rather than forcing one shape to fit
// the other.

/// For a `spawn_blocking` closure returning `Result<T, String>`. Awaits the
/// handle and flattens `Result<Result<T, String>, JoinError>` into
/// `Result<T, String>`, converting a join failure (the blocking task itself
/// panicked) into the same error-string shape as any other command failure.
pub async fn flatten_spawn_blocking<T>(
    handle: tokio::task::JoinHandle<Result<T, String>>,
) -> Result<T, String> {
    handle.await.map_err(background_task_crashed)?
}

/// For a `spawn_blocking` closure returning a plain `T` (no inner Result).
/// Awaits the handle and turns a join failure into the same error-string
/// shape the rest of the command layer uses.
pub async fn spawn_blocking_result<T>(handle: tokio::task::JoinHandle<T>) -> Result<T, String> {
    handle.await.map_err(background_task_crashed)
}

/// A `spawn_blocking` task that panicked or was cancelled.
pub fn background_task_crashed(err: impl Display) -> String {
    format!("Background task crashed: {}", err)
}

// ── lib.rs ───────────────────────────────────────────────────────────────

/// Activity-log line when `Builder::build` fails (event loop, plugin, menu or
/// tray set-up), just before Studio exits.
pub fn studio_start_failed(err: impl Display) -> String {
    format!("❌ **Studio** — could not start: {err}")
}

/// The activity-log line `panic_log` writes as Studio ends on a panic: the
/// `PANIC:` word matches the hook DLL's own line in the game's log, and
/// Studio finds the line again by its mark after a restart.
pub fn studio_panicked(message: &str, location: &str, thread: &str) -> String {
    let mark = native::messages::problem_report::STUDIO_PANIC_MARK;
    format!("{mark}{message} at {location} (thread {thread})")
}

/// `studio_panicked`'s message when the panic carried no text.
pub const PANIC_NO_MESSAGE: &str = "(no message)";
/// `studio_panicked`'s location when the panic carried none.
pub const PANIC_NO_LOCATION: &str = "an unknown location";
/// `studio_panicked`'s thread for a thread with no name.
pub const PANIC_UNNAMED_THREAD: &str = "unnamed";

// ── project_session_cmd.rs ───────────────────────────────────────────────

/// `default_projects_dir` when Windows reports no Documents folder.
pub const NO_DOCUMENTS_FOLDER: &str = "Could not find the Documents folder";

/// Generic "Failed to write <path>: <err>" — same shape independently
/// authored at least twice (project_session_cmd.rs's session save, plus whatever
/// else reads a user-given path); reused rather than re-typed per call site.
pub fn failed_to_write_file(path: &str, err: impl Display) -> String {
    format!("Failed to write {}: {}", path, err)
}

/// See [`failed_to_write_file`] — the read-side counterpart, same reuse
/// rationale (project_session_cmd.rs's session load, dir_browser.rs's directory
/// listing).
pub fn failed_to_read_file(path: &str, err: impl Display) -> String {
    format!("Failed to read {}: {}", path, err)
}

/// The folder a command was asked to work in is not a folder.
pub fn not_a_folder(folder: impl Display) -> String {
    format!("{folder} is not a folder")
}

pub const HLAE_EXECUTABLE_NOT_FOUND: &str = "HLAE executable not found at the specified path.";
pub const HL_EXECUTABLE_NOT_FOUND: &str = "Half-Life executable not found at the specified path.";
pub const STEAM_NOT_FOUND: &str =
    "Couldn't find Steam to start it. Start Steam yourself, then try again.";

/// [`STEAM_NOT_FOUND`] with the reason Windows gave for failing to start it.
pub fn steam_would_not_start(err: impl Display) -> String {
    format!("{STEAM_NOT_FOUND} ({err})")
}

pub fn demo_file_not_found(demo_path: &str) -> String {
    format!("Demo file not found: {}", demo_path)
}

/// The Demo Auditor's renamer was given a folder that isn't there (#469).
pub fn rename_folder_not_found(folder: &str) -> String {
    format!("Folder not found: {folder}")
}

// Why a scan skipped a demo, in the user's words (#23). The scanner's own
// error text ("failed to fill whole buffer") still goes to the log.
/// The Demo Analyzer's Cache all, clicked while a run is going (#569).
pub const DEMO_CACHE_ALREADY_RUNNING: &str = "Already caching demos; stop that run first.";
pub const SCAN_FAIL_TOO_SHORT: &str = "File too short to be a demo";
pub const SCAN_FAIL_NOT_A_DEMO: &str = "Not a Half-Life demo (bad header)";
pub const SCAN_FAIL_CORRUPT: &str = "Demo is corrupt partway through";

pub fn scan_path_not_found(path: &str) -> String {
    format!("Not found: {path} (moved or deleted?)")
}

pub fn not_a_directory(path: &str) -> String {
    format!("Not a directory: {}", path)
}

pub fn analyzer_error(err: impl Display) -> String {
    format!("Analyzer error: {}", err)
}

pub fn ffmpeg_could_not_be_resolved(ffmpeg_path: &str) -> String {
    format!(
        "Could not find FFmpeg from \"{}\": no such file, and no ffmpeg.exe on the Windows \
         PATH. Pick your ffmpeg.exe first (Setup's FFmpeg step, or Configuration > Paths > \
         FFmpeg Override Path): HLAE's ini needs a full path.",
        ffmpeg_path
    )
}

// ── blender_manager.rs ──────────────────────────────────────────────────────

pub const BLENDER_NEEDS_GAME_PATH: &str = "Set the Half-Life Executable in Configuration → Paths first: the maps and HD textures come from its dod folder.";
pub const BLENDER_ALREADY_RUNNING: &str =
    "A Blender step is already running. Wait for it, or Cancel it.";
pub const BLENDER_NO_SCRIPTS: &str =
    "This copy of DoD Studio has no Blender scripts (the blender folder in the DoD Studio repo).";
pub const BLENDER_NOT_FOUND: &str = "No Blender found: choose blender.exe (Blender 4.4).";

pub fn blender_not_blender(path: &str) -> String {
    format!("{path} is not blender.exe")
}

// ── hd_manager.rs ───────────────────────────────────────────────────────────

pub const HD_NEEDS_GAME_PATH: &str = "Set the Half-Life Executable in Configuration → Paths first: the HD files live in its dod folder.";
pub const HD_ALREADY_RUNNING: &str =
    "A download or build is already running. Wait for it, or Cancel it.";
pub const HD_COVERAGE_RUNNING: &str = "Studio is already checking which maps each style covers.";
pub const HD_NO_SCRIPTS: &str =
    "This copy of DoD Studio has no HD build scripts (goldsrc-hooks/tools/hd).";
pub const HD_NO_PYTHON: &str =
    "No Python to run the build with: use Download, or choose a python.exe.";

pub fn hd_not_python(path: &str) -> String {
    format!("{path} didn't run as Python 3")
}

// ── capture_manager.rs ──────────────────────────────────────────────────────

pub const CAPTURE_BATCH_ALREADY_RUNNING: &str = "Capture batch already in progress";
pub const NO_STREAKS_IN_PAYLOAD: &str = "No streaks in payload";
pub const AGR_FPS_REQUIRED: &str =
    "AGR FPS is empty: set it on Configuration > Output Format before starting an AGR capture.";

pub fn configure_paths_before(action: &str) -> String {
    format!(
        "Configure the HLAE and Half-Life executable paths before {}.",
        action
    )
}

pub const HLAE_NOT_FOUND_AT_CONFIGURED_PATH: &str =
    "HLAE executable not found at the configured path.";
pub const HL_NOT_FOUND_AT_CONFIGURED_PATH: &str =
    "Half-Life executable not found at the configured path.";
pub const NO_HIGHLIGHTS_TO_PREVIEW: &str = "This demo has no highlights to preview.";
pub const CONFIGURE_OBS_PATH_BEFORE_LAUNCHING: &str =
    "Configure the OBS executable path before launching.";
pub const OBS_NOT_FOUND_AT_CONFIGURED_PATH: &str =
    "OBS executable not found at the configured path.";

pub fn obs_connection_test_failed(err: impl Display) -> String {
    format!("OBS connection test failed to run: {}", err)
}

pub fn obs_orphan_check_failed(err: impl Display) -> String {
    format!("OBS orphan check failed to run: {}", err)
}

pub fn obs_orphan_recovery_failed(err: impl Display) -> String {
    format!("OBS orphan recovery failed to run: {}", err)
}

// ── OBS capture test (#646) ──
pub const OBS_TEST_NO_DEMO: &str = "The OBS capture test's demo isn't in DoD Studio's install folder. Reinstall DoD Studio to get it back.";

pub fn obs_test_unreadable_demo(path: &Path, err: impl Display) -> String {
    format!("Could not read the test demo {}: {err}", path.display())
}

pub fn obs_test_no_clip(path: &Path, seconds: f32) -> String {
    format!(
        "{} has no kill with {seconds:.0} s of demo around it to record.",
        path.display()
    )
}

pub fn obs_test_no_video(folder: &Path) -> String {
    format!(
        "OBS recorded no video into {}. Check OBS's own window for why.",
        folder.display()
    )
}

pub fn obs_test_not_a_test_folder(folder: &str) -> String {
    format!("{folder} isn't an OBS capture test's folder, so it was not deleted.")
}

pub fn obs_test_delete_failed(folder: &Path, err: impl Display) -> String {
    format!("Could not delete the test clip {}: {err}", folder.display())
}

pub fn failed_to_create_dod_directory(err: impl Display) -> String {
    format!(
        "Failed to create the game folder `{}` beside hl.exe: {}",
        native::shared::paths::game_folder(),
        err
    )
}

pub fn failed_to_launch_hlae_for_preview(err: impl Display) -> String {
    format!("Failed to launch HLAE for preview: {}", err)
}

pub fn failed_to_launch_hlae(err: impl Display) -> String {
    format!("Failed to launch HLAE: {}", err)
}

pub fn failed_to_launch_obs(err: impl Display) -> String {
    format!("Failed to launch OBS: {}", err)
}

/// The batch status line while the game fast-forwards to, then records, a
/// clip (#76) of the demo `demo` (#952). 1-based.
pub fn capturing_clip(clip: u32, total: u32, demo: &str) -> String {
    if demo.is_empty() {
        format!("Capturing clip {clip} of {total}")
    } else {
        format!("Capturing clip {clip} of {total} ({demo})")
    }
}

/// The batch status line from the click that opens the game until its first
/// demo loads (#952). `first_demo` is the batch's first demo, `demos` how
/// many it plays.
pub fn starting_the_game(first_demo: Option<&str>, demos: usize) -> String {
    match first_demo {
        None => "Starting the game…".to_string(),
        Some(name) if demos > 1 => format!("Starting the game for {name} (demo 1 of {demos})"),
        Some(name) => format!("Starting the game for {name}"),
    }
}

/// The batch status line while the game loads a demo (#952).
pub fn loading_demo(demo: &str) -> String {
    if demo.is_empty() {
        "Loading the next demo…".to_string()
    } else {
        format!("Loading {demo}…")
    }
}

/// The batch status line while the takes are checked on disk after the
/// game closes (#952).
pub fn checking_takes(done: usize, total: usize) -> String {
    format!("Checking the takes: {done} of {total}")
}

/// The batch status line while a demo whose highlights have no demo-player
/// times is read again before a Seek Between Clips batch (#434). 1-based.
pub fn reading_demo_again(demo: &str, index: u32, total: u32) -> String {
    format!("Reading {demo} again for its clip times ({index} of {total})")
}

/// A batch that was to run in the open game (#725) but has to be patched,
/// which only a fresh game can play. `why` says why it can't seek.
pub fn batch_needs_fresh_game(why: &str) -> String {
    format!(
        "This batch has to be patched ({why}), and a patched batch needs a fresh game. Close Day of Defeat and start the batch again."
    )
}

/// The activity-log line when a Seek Between Clips batch falls back to
/// patching and some of its Initial or Scheduled Commands are ones the
/// game's demo filter drops (#679), or `None` when there are none.
pub fn dropped_when_patched(
    dropped: &[native::game_config::cfg_scan::DemoFiltered],
) -> Option<String> {
    if dropped.is_empty() {
        return None;
    }
    let list = dropped
        .iter()
        .map(|d| {
            format!(
                "`{}`",
                native::game_config::command_mask::masked(&d.command)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "⚠️ **Commands dropped** — a patched batch puts Initial and Scheduled Commands in the demo, \
         and the game drops these from a demo without running them: {list}"
    ))
}

/// `resolve_preview_env` derives `dod_dir` from `hl.exe`'s parent and
/// fails this way when that parent can't be resolved.
pub const COULD_NOT_RESOLVE_DOD_DIRECTORY: &str =
    "Could not resolve the game folder next to hl.exe";

pub fn failed_to_send_to_running_game(e: impl std::fmt::Display) -> String {
    format!("Could not send the preview to the running game: {e}")
}

// ── review_manager.rs (#623) ────────────────────────────────────────────────
pub fn failed_to_send_review(e: impl std::fmt::Display) -> String {
    format!("Could not send the review to the game: {e}")
}
/// The game asked for a review, and the page could not be told (#1142).
pub fn game_review_not_handed_on(e: impl std::fmt::Display) -> String {
    format!("DoD Studio's window could not take the request: {e}")
}
/// The game said a demo is damaged, and the page could not be told (#1373).
pub fn damage_notice_not_handed_on(e: impl std::fmt::Display) -> String {
    format!("DoD Studio's window could not take the damaged-demo notice: {e}")
}
pub fn could_not_write_review_queue(e: impl std::fmt::Display) -> String {
    format!("Could not save the list of highlights to review: {e}")
}
pub const REVIEW_GAME_NOT_FROM_STUDIO: &str = "Day of Defeat is open, but DoD Studio didn't start it, so it can't play the review. Close the game and press Review highlights again.";
/// Review reached a game started with other launch settings without the
/// frontend's ask first (#666).
pub const REVIEW_GAME_LAUNCH_SETTINGS_DIFFER: &str = "Day of Defeat is open with other launch settings than DoD Studio's (another install or resolution). Close the game and press Review highlights again.";
pub const GAME_DID_NOT_CLOSE: &str = "Day of Defeat didn't close within 10 seconds, so nothing was started. Close it yourself, then try again.";
pub const REVIEW_GAME_DID_NOT_START: &str = "Day of Defeat wasn't ready within two minutes. If it shows an error box, answer that first. Once the game is open (Launch Game starts it), press Review highlights again.";
/// The game Review started never opened, closed, or runs without a hook DLL,
/// so it can't take the review (#1598, #1726); an error box's own message,
/// when there was one, has been shown already.
pub const REVIEW_GAME_CLOSED_AT_START: &str = "The review didn't start: Day of Defeat didn't open, closed as it opened, or opened without HLAE or DoD Studio's hook DLL. If an error box came up, the message about it says what went wrong: put that right, then press Review highlights again.";
// ── review_library.rs (#848) ────────────────────────────────────────────────
pub fn review_library_unreadable(path: &std::path::Path, e: impl Display) -> String {
    format!(
        "Could not read your saved Review marks ({}): {e}",
        path.display()
    )
}
pub fn review_library_unwritable(path: &std::path::Path, e: impl Display) -> String {
    format!("Could not save your Review marks ({}): {e}", path.display())
}
/// The batch status line from the moment the batch starts until a step
/// with a count says more (#952): checking the demos are unchanged, reading
/// any again, copying them beside the game.
pub const GETTING_DEMOS_READY: &str = "Getting demos ready…";

/// The batch status line while demos are patched (#75), in plain words
/// (#952): `running` is each in-flight demo's name and its percent written,
/// `None` while it is in a step that reports none (the decal pass, whose
/// name stays out of the line).
pub fn preparing_status(done: u32, total: usize, running: &[(&str, Option<u8>)]) -> String {
    let head = "Getting demos ready";
    match running {
        [] => format!("{head}: {done} of {total}"),
        [(name, percent)] => {
            let number = (done as usize + 1).min(total);
            match percent {
                Some(p) => format!("{head}: {number} of {total} ({name}, {p}%)"),
                None => format!("{head}: {number} of {total} ({name})"),
            }
        }
        _ => {
            let writing: Vec<u8> = running.iter().filter_map(|(_, p)| *p).collect();
            let at_once = running.len();
            if writing.is_empty() {
                format!("{head}: {done} of {total} done, {at_once} at once")
            } else {
                let average = writing.iter().map(|&p| p as usize).sum::<usize>() / writing.len();
                format!("{head}: {done} of {total} done, {at_once} at once ({average}% on average)")
            }
        }
    }
}

// ── render_manager.rs ────────────────────────────────────────────────────

pub const RENDER_SCAN_ALREADY_RUNNING: &str =
    "A scan for takes is already running — wait for it to finish.";
pub const RENDER_BATCH_ALREADY_IN_PROGRESS: &str = "Render batch already in progress";
/// A scan's takes, a Render While Capturing clip, or a Retry or Reset refused
/// while Clear Queue stops the batch, rather than added and cleared with the
/// rest (#1881). The frontend tells this refusal apart by its first words
/// (`render_clear_refusals.js`; `messages_tests.rs` reads both sides).
pub const RENDER_QUEUE_CLEARING: &str = "Clear Queue is stopping the render batch, so nothing new joins the list until it has stopped. Scan for Takes once the list is empty to render what was left out.";
/// A Start Render Batch whose list Clear Queue emptied while it got ready:
/// no batch started, which is what the click asked for (#1885 review). The
/// frontend shows it as a warning by its first words, as above.
pub const RENDER_START_EMPTIED_BY_CLEAR: &str = "Clear Queue emptied the list before the batch started. Scan for Takes to queue the takes again.";

/// Render While Capturing's clip waited `secs` for another Start Render
/// Batch to get going and gave up (#1881): its row stays Queued, and that
/// batch renders it if it starts.
pub fn handoff_wait_timed_out(secs: u64) -> String {
    format!(
        "Another Start Render Batch was still getting ready after {secs} seconds. This clip stays queued and renders when that batch starts; if no batch is running later, click Start Render Batch."
    )
}
pub const NOTHING_QUEUED_TO_RENDER: &str = "Nothing queued to render — scan for takes first.";
pub const SKIP_ONLY_FOR_OBS_TAKE: &str = "Skip (keep original) is only available for a captured OBS take (its own audio, not a HUD/alpha clip).";

/// Start on a recovered batch whose autosave lacks something a render needs
/// (#770): the rows show, but only a fresh scan can fill `what` in.
pub fn recovered_batch_needs_scan(what: &str) -> String {
    format!(
        "recovered batch: scan again to set {} (Clear Queue, then Scan for Takes).",
        what
    )
}

pub fn no_such_job(job_id: &str) -> String {
    format!("No such job: {}", job_id)
}

pub fn job_not_queued(job_id: &str, status: impl Display) -> String {
    format!(
        "Job {} is {} — only a Queued job's codec can be changed",
        job_id, status
    )
}

pub fn job_still_rendering(job_id: &str) -> String {
    format!("Job {} is still rendering — cancel it first", job_id)
}

// ── take_preview_manager.rs (#1069) ─────────────────────────────────────

pub fn take_not_listed_for_preview(take_folder: &str) -> String {
    format!("{take_folder} isn't in the Render tab's list, so no pictures were made")
}

pub fn take_preview_empty(take_folder: &str) -> String {
    format!("No pictures were made from {take_folder}")
}

// ── take_delete_manager.rs (#644) ───────────────────────────────────────

pub fn take_not_listed(take_folder: &str) -> String {
    format!(
        "{} isn't in the Render tab's list, so it was not deleted",
        take_folder
    )
}

pub fn take_is_rendering(take_folder: &str) -> String {
    format!(
        "{} is rendering. Cancel it first, then delete the take.",
        take_folder
    )
}

pub const NO_TAKES_TO_DELETE: &str = "No takes were picked to delete.";

// ── take_cleanup_manager.rs (#644, the automatic half) ──────────────────

/// The Capture footer's line while finished takes make room for a capture.
pub const MAKING_ROOM_LOOKING: &str = "Making room: looking for finished takes";

pub fn making_room_measuring(done: usize, total: usize) -> String {
    format!("Making room: measuring finished takes ({done} of {total})")
}

pub fn making_room_deleting(done: usize, total: usize) -> String {
    format!("Making room: deleting finished takes ({done} of {total})")
}

pub fn take_is_queued_or_rendering(take_folder: &str) -> String {
    format!("{take_folder} is queued or rendering, so it was not deleted")
}

/// A Cancel seen between the steps before the game starts (after making
/// room, between protocol-48 copies), which can't tell which step it came in.
pub const CAPTURE_CANCELLED_BEFORE_THE_GAME: &str =
    "Capture cancelled before the game started. Nothing was captured.";

// ── trimmed_demos.rs (#207) ──────────────────────────────────────────────

pub const CAPTURE_CANCELLED_WHILE_TRIMMING: &str =
    "Capture cancelled while making a trimmed copy. Nothing was captured.";

/// The status line while Studio learns whether a demo is over the engine's
/// entity limit, or makes its trimmed copy.
pub fn trimming_demo(demo: &str, step: native::patch::trimmed_copies::Progress) -> String {
    use native::patch::trimmed_copies::Progress;
    let percent = |f: f32| (f.clamp(0.0, 1.0) * 100.0).round() as u32;
    match step {
        Progress::Counting(f) => format!("Checking {demo} for too many entities ({}%)", percent(f)),
        Progress::CountingReadable(f) => format!(
            "{demo} is damaged: checking the part that can be read ({}%)",
            percent(f)
        ),
        Progress::Reading(f) => format!(
            "Making a trimmed copy of {demo}: reading it ({}%)",
            percent(f)
        ),
        Progress::Writing => format!("Making a trimmed copy of {demo}: writing it"),
        Progress::Checking(f) => format!(
            "Making a trimmed copy of {demo}: checking it ({}%)",
            percent(f)
        ),
    }
}

/// What was going to play a demo that can't be trimmed: the way to leave
/// it out differs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrimmedFor {
    /// A capture batch or a Launch Preview: untick its highlights.
    Capture,
    /// Review highlights: leave its row out of the review.
    Review,
}

/// Why a demo over the engine's entity limit can't be played: no trimmed copy
/// could be made safely. Only a pre-Anniversary engine is told to switch
/// installs: the 25th Anniversary engine takes the most entities of any, so
/// there the demo can't play at all, unless the copy only lacked room or
/// couldn't be saved, or the demo needs a repair (whose reason already says what to do).
pub fn demo_cannot_be_trimmed(
    demo: &str,
    engine: &native::patch::trimmed_copies::Engine,
    why: &native::patch::entity_trim::TrimError,
    trimmed_for: TrimmedFor,
) -> String {
    use native::patch::entity_trim::TrimError;
    let leave_out = match trimmed_for {
        TrimmedFor::Capture => "untick its highlights",
        TrimmedFor::Review => "review without it (tick the other demos in the Master Demo Queue)",
    };
    let advice = match why {
        _ if engine.limit < native::sys::packet_limit::ANNIVERSARY_PACKET_ENTITIES => format!(
            " Play it with the 25th Anniversary install instead (Configuration → Paths), or {leave_out}."
        ),
        TrimError::NoRoom { .. }
        | TrimError::NotSaved(_)
        | TrimError::DamagedOver {
            repairable: true, ..
        } => String::new(),
        _ => format!(
            " No install takes more entities than this one, so this demo can't be played: {leave_out}."
        ),
    };
    format!(
        "{demo} has more entities in one snapshot than the {} engine takes ({}), and no trimmed copy could be made: {why}.{advice}",
        engine.name(),
        engine.limit
    )
}

/// A Launch Preview's or a batch's demo that isn't at its path any more:
/// renamed, moved or deleted since it was added to the queue.
pub fn demo_file_missing(demo: &std::path::Path) -> String {
    format!(
        "{} isn't there any more: it was renamed, moved or deleted. \
         Use Locate… on its row in the Master Demo Queue to point at it again.",
        demo.display()
    )
}

/// A demo that is there but could not be read to learn whether the engine
/// can play it: nothing is said about its entities, which are unknown.
pub fn demo_could_not_be_read(demo: &str, why: impl Display) -> String {
    format!(
        "{demo} could not be read, so it can't be checked against the game's entity limit before it plays: {why}. \
         If it's still being copied or synced, wait and try again."
    )
}

/// A demo that isn't the file that was checked any more, or that another
/// program has open. Waiting never helps when that program only holds it open,
/// so closing it is named too.
pub fn demo_not_settled(demo: &str, why: native::patch::settled_demo::NotSettled) -> String {
    use native::patch::settled_demo::NotSettled;
    let line = demo_could_not_be_read(demo, why);
    match why {
        NotSettled::Changed => line,
        NotSettled::BeingWritten => format!("{line} If not, close the program that has it open."),
    }
}

/// A demo whose end is zeros (#2059), when the copy without them couldn't be
/// made.
pub fn demo_zeros_not_left_out(demo: &str, why: impl Display) -> String {
    format!(
        "{demo} stops partway and the rest of the file is empty, which the game can take minutes to read, and no copy without that part could be made: {why}. \
         Or repair the demo (its Damaged · Repair button) and play the repaired one."
    )
}

/// What a Launch Preview says when it plays a copy without the zeros the demo
/// ends in (#2059).
pub const PREVIEW_PLAYS_WITHOUT_ZEROS: &str = "This demo stops partway and the rest of the file is empty, so the preview plays a copy without the empty part. The original is unchanged.";

/// What a Launch Preview says when it plays a trimmed copy.
pub fn preview_plays_trimmed_copy(engine: &native::patch::trimmed_copies::Engine) -> String {
    format!(
        "This demo has more entities than the {} engine takes, so the preview plays a trimmed copy: fog, invisible hulls and a few far decorations are left out. The original is unchanged.",
        engine.name()
    )
}

// ── protocol48_demos.rs (#1549) ──────────────────────────────────────────

/// The status line while Studio makes a protocol-47 demo's converted copy.
pub fn converting_demo(demo: &str, step: native::patch::protocol48_copies::Step) -> String {
    use native::patch::protocol48_copies::Step;
    match step {
        Step::Reading(f) => format!(
            "Converting {demo}, an older protocol-47 demo: reading it ({}%)",
            (f.clamp(0.0, 1.0) * 100.0).round() as u32
        ),
        Step::Writing => {
            format!("Converting {demo}, an older protocol-47 demo: writing the copy")
        }
    }
}

/// Why a protocol-47 demo can't play: no converted copy could be made, and
/// the game's viewdemo refuses the original.
pub fn demo_cannot_be_converted(demo: &str, why: impl std::fmt::Display) -> String {
    format!(
        "{demo} is an older protocol-47 demo, which the game's viewdemo can't play, \
         and no converted copy could be made: {why}."
    )
}

/// What a Launch Preview says when it plays a converted copy.
pub const PREVIEW_PLAYS_CONVERTED_COPY: &str = "This is an older protocol-47 demo, which the game's viewdemo can't play, so the preview plays a converted copy. The original is unchanged.";

// ── audit_manager.rs ─────────────────────────────────────────────────────

/// A path as Explorer shows it: the audit's canonical paths carry a `\\?\`
/// (or `\\?\UNC\`) prefix, which the Duplicates table hides too.
fn shown(path: &Path) -> String {
    let text = path.display().to_string();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        text
    }
}

pub fn failed_to_delete_audit_file(path: &Path, err: impl Display) -> String {
    format!("Failed to delete {}: {}", shown(path), err)
}

/// A copy kept because it isn't byte for byte the copy its group keeps:
/// the audit's key reads only the first 64 KiB.
pub fn copy_differs_from_kept(copy: &Path, keep: &Path, offset: u64) -> String {
    format!(
        "Not deleted: {} is not an exact copy of {} (they differ from byte {}), so it may be a different demo",
        shown(copy),
        shown(keep),
        offset
    )
}

pub fn kept_copy_missing(copy: &Path, keep: &Path) -> String {
    format!(
        "Not deleted: {} could not be checked against the copy being kept, {}, which is no longer there",
        shown(copy),
        shown(keep)
    )
}

pub fn copy_is_the_kept_copy(copy: &Path) -> String {
    format!("Not deleted: {} is the copy being kept", shown(copy))
}

/// `why` is a `native::sys::two_files::Doubt` (#844).
pub fn copy_may_be_the_kept_copy(copy: &Path, keep: &Path, why: impl Display) -> String {
    format!(
        "Not deleted: {} could not be told apart from the copy being kept, {}: {}",
        shown(copy),
        shown(keep),
        why
    )
}

pub fn kept_copy_goes_too(copy: &Path, keep: &Path) -> String {
    format!(
        "Not deleted: the copy {} was to be kept for, {}, is ticked to be deleted too",
        shown(copy),
        shown(keep)
    )
}

pub fn changed_since_compared(copy: &Path, keep: &Path) -> String {
    format!(
        "Not deleted: {} or the copy being kept, {}, changed or went away after they were compared",
        shown(copy),
        shown(keep)
    )
}

pub fn copy_compare_failed(copy: &Path, keep: &Path, err: impl Display) -> String {
    format!(
        "Not deleted: {} could not be compared with {}: {}",
        shown(copy),
        shown(keep),
        err
    )
}

/// The Duplicates delete only removes `.dem` files (#844).
pub fn not_a_demo_file(path: &Path) -> String {
    format!(
        "Not deleted: {} is not a demo file, or is no longer there",
        shown(path)
    )
}

pub fn audit_folder_not_found(path: &Path) -> String {
    format!("Folder not found: {}", path.display())
}

pub const NO_AUDIT_FOLDERS: &str = "Add a folder to check, or choose All drives.";

pub fn path_no_longer_exists(path: &str) -> String {
    format!("Path no longer exists: {}", path)
}

pub fn failed_to_open_explorer(err: impl Display) -> String {
    format!("Failed to open Explorer: {}", err)
}

// These three are the macOS and Linux arms of `audit_manager::reveal_in_explorer`
// (its `#[cfg(target_os = "macos")]` and `#[cfg(not(any(windows, macos)))]`
// blocks), so a Windows build has no call to them. Allowed rather than gated,
// so the tests below keep covering the wording on every platform.
#[allow(dead_code, reason = "called only on macOS")]
pub fn failed_to_open_finder(err: impl Display) -> String {
    format!("Failed to open Finder: {}", err)
}

#[allow(dead_code, reason = "called only on Linux")]
pub const NO_PARENT_DIRECTORY_FOR_PATH: &str = "No parent directory for path";

#[allow(dead_code, reason = "called only on Linux")]
pub fn failed_to_open_folder(err: impl Display) -> String {
    format!("Failed to open folder: {}", err)
}

// ── map_manager.rs ───────────────────────────────────────────────────────

pub fn no_map_folder_beside_exe(game_path: &str) -> String {
    format!(
        "No map folder beside `{}` — maps are expected at `<hl.exe folder>/{}/maps`",
        game_path,
        native::shared::paths::game_folder()
    )
}

pub fn map_check_failed(err: impl Display) -> String {
    format!("Map check failed: {}", err)
}

pub fn config_scan_failed(err: impl Display) -> String {
    format!("Config scan failed: {}", err)
}

pub fn map_download_failed(err: impl Display) -> String {
    format!("Map download failed: {}", err)
}

pub fn map_download_started(map: &str, folder: impl Display) -> String {
    format!("- Maps: downloading {map} into {folder}")
}

pub fn map_download_ended(map: &str, bytes: u64, ms: u128) -> String {
    format!("- Maps: {map} in place ({bytes} bytes) in {ms} ms")
}

pub fn map_download_stopped(map: &str, err: impl Display, ms: u128) -> String {
    format!("- Maps: {map} not downloaded after {ms} ms: {err}")
}

// ── map_builds_manager.rs ────────────────────────────────────────────────

pub fn no_game_folder_beside(game_path: &str) -> String {
    format!("No game folder beside `{game_path}`: set the game's hl.exe in Configuration")
}

pub fn map_build_add_failed(err: impl Display) -> String {
    format!("Could not add the map build: {err}")
}

// ── updater_manager.rs ───────────────────────────────────────────────────

pub fn unknown_update_channel(channel: &str) -> String {
    format!("Unknown update channel: {}", channel)
}

pub fn invalid_updater_endpoint_url(err: impl Display) -> String {
    format!("Invalid updater endpoint URL: {}", err)
}

pub fn failed_to_set_updater_endpoint(err: impl Display) -> String {
    format!("Failed to set updater endpoint: {}", err)
}

pub fn failed_to_build_updater(err: impl Display) -> String {
    format!("Failed to build updater: {}", err)
}

pub const NO_UPDATE_AVAILABLE_TO_INSTALL: &str =
    "No update available to install — check for updates first";

pub const LOCAL_BUILD_CANNOT_INSTALL_UPDATE: &str = "This is a local or debug build, so updates aren't installed from here: installing would replace your installed DoD Studio, not this copy";

// ── settings_manager.rs ──────────────────────────────────────────────────

pub fn failed_to_serialize_settings(err: impl Display) -> String {
    format!("Failed to serialize settings: {}", err)
}

// ── native / analysis errors, named at the command boundary (#650) ──────────
//
// A `native` or `analysis` function returns its error as plain text, so a
// command that passed it through showed the toast a bare cause ("Permission
// denied") with no hint of what failed. Each function here puts the action
// first and leaves the lower crate's text as the cause, so the crates keep
// their wording for `dod-studio-cli` and the web analyzer.

/// A stop the user asked for comes back as native's cancelled error, which
/// the frontend matches exactly (`'cancelled'`), so it is never given a prefix.
fn failed_to(action: &str, err: impl Display) -> String {
    let cause = err.to_string();
    if native::hlcr::take_frames::is_cancelled(&cause) {
        return cause;
    }
    format!("Failed to {action}: {cause}")
}

pub fn failed_to_set_blender_exe(err: impl Display) -> String {
    failed_to("use that Blender", err)
}

pub fn failed_to_check_demo_sources(err: impl Display) -> String {
    failed_to("check the demos against the scan", err)
}

pub fn failed_to_copy_demos_for_batch(err: impl Display) -> String {
    failed_to("copy the demos for the batch", err)
}

pub fn failed_to_read_map_for_flags(err: impl Display) -> String {
    failed_to("read the map's flags", err)
}

pub fn failed_to_discard_render_autosave(err: impl Display) -> String {
    failed_to("discard the saved render queue", err)
}

// ── menu_scale_manager.rs, movie_copy_manager.rs, overview_manager.rs, players_tab.rs ──

pub fn menu_size_check_stopped(err: impl Display) -> String {
    format!("menu size check stopped: {err}")
}

/// The activity log's line for a menu size switch in `game_dir`: what it
/// did, or why not.
pub fn menu_size_logged(on: bool, game_dir: impl Display, outcome: &Result<(), String>) -> String {
    let what = if on { "on" } else { "off" };
    match outcome {
        Ok(()) => format!("[menu size] turned {what} for {game_dir}"),
        Err(e) => format!("[menu size] turning {what} failed for {game_dir}: {e}"),
    }
}

pub fn menu_size_change_stopped(err: impl Display) -> String {
    format!("menu size change stopped: {err}")
}

pub fn could_not_list_to_copy(source: impl Display, err: impl Display) -> String {
    format!("Couldn't list {source} to copy it: {err}")
}

pub const MOVIE_COPY_ALREADY_RUNNING: &str = "A movie copy is already running";

pub const LOCAL_COPIES_ALREADY_RUNNING: &str = "Demos are already being copied to this PC";

pub const DEMO_BACKUP_ALREADY_RUNNING: &str =
    "The Backups tab is already comparing or copying demos";

pub const OVERVIEW_IMAGE_NOT_RAW_BYTES: &str = "the high-quality image did not arrive as raw bytes";

pub fn not_a_sprite_file_name(sprite: &str) -> String {
    format!("{sprite:?} is not a sprite file name")
}

/// Pins every function/constant above against the exact `format!`/literal it
/// replaced at its original call site (text copied verbatim from the pre-PR
/// source, not re-derived), so this refactor can't have silently changed any
/// user-visible wording.
#[cfg(test)]
#[path = "messages_tests.rs"]
mod tests;
