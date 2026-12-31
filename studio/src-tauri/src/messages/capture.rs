// messages/capture.rs
// Activity-log lines and status texts of the capture batch's Tauri layer
// (`capture_manager.rs`, `capture_batch_cmd.rs`, `capture_guards.rs`,
// `capture_room_manager.rs`): the take check after a
// batch, the batch start-up failures and render-while-capturing (#237). Each
// function returns the text only; the caller still decides where it goes.

use native::hlcr::take_length::MeasuredAgainst;
use native::utils::plural::{counted, plural};
use std::fmt::Display;

// ── capture_manager.rs: take verification ────────────────────────────────

/// The capture settings file next to a take could not be written.
pub fn take_verify_settings_not_recorded(folder: impl Display, err: impl Display) -> String {
    format!(
        "[take-verify] could not record capture settings at {folder} — {err}. Render Studio will not be able to warn about an FPS mismatch for this take."
    )
}

/// How many of a batch's commands the activity log names.
const COMMANDS_NAMED: usize = 20;

/// "2 Initial Commands (`cl_showfps 1`, `mirv_fov 90`)", the value of any
/// password hidden (#1955), one in a comment or after `echo` too.
fn commands_named<'a>(kind: &str, commands: impl ExactSizeIterator<Item = &'a str>) -> String {
    let count = commands.len();
    let mut named: Vec<String> = commands
        .take(COMMANDS_NAMED)
        .map(|c| native::game_config::command_mask::masked(c))
        .map(|c| native::problem_report::console_secrets::hide_console_passwords(&c))
        .map(|c| format!("`{c}`"))
        .collect();
    if count > COMMANDS_NAMED {
        named.push(format!("and {} more", count - COMMANDS_NAMED));
    }
    let list = if named.is_empty() {
        String::new()
    } else {
        format!(" ({})", named.join(", "))
    };
    let word = plural(count, "Command", "Commands");
    format!("{count} {kind} {word}{list}")
}

/// The settings a batch records beside each of its takes (part of #1085).
pub fn take_settings_recorded(s: &native::hlcr::take_settings::CaptureSettings) -> String {
    let hook = if s.hook.is_empty() {
        "none found"
    } else {
        s.hook.as_str()
    };
    format!(
        "[capture] Each take records the settings it was captured with: {mode} {width}x{height} at {fps} fps, FOV {fov}, {install}, hook DLL {hook}, {lines}, {commands}, {before} s before and {after} s after. Hash {hash}.",
        mode = s.mode,
        width = s.width,
        height = s.height,
        fps = s.fps,
        fov = s.fov,
        install = s.install,
        lines = commands_named("Initial", s.lines.iter().map(String::as_str)),
        commands = commands_named("Scheduled", s.commands.iter().map(|c| c.command.as_str())),
        before = s.before,
        after = s.after,
        hash = s.hash,
    )
}

/// OBS began recording after the clip's first frame.
pub fn take_verify_started_late(take_key: &str, ms: impl Display, folder: &str) -> String {
    format!(
        "[take-verify] {take_key}: OBS started recording {ms} ms after the clip's first frame, so the take is missing its opening: not counted as captured. It is left at {folder}."
    )
}

/// A direct-to-video take with HLAE's sound and no picture: its FFmpeg
/// never started (#2082).
pub fn take_verify_no_video(take_key: &str, folder: &str) -> String {
    format!(
        "[take-verify] {take_key}: no video was written (HLAE's FFmpeg never started: check the FFmpeg path in HLAE's ffmpeg.ini, the HLAE FFmpeg row on Configuration's Paths tab): not counted as captured. What it wrote is left at {folder}."
    )
}

/// An OBS take salvaged after OBS's stop failed at the clip's end (#2066).
pub fn take_verify_obs_salvaged(take_key: &str, folder: &str) -> String {
    format!(
        "[take-verify] {take_key}: OBS's stop failed at the clip's end, so the take was salvaged from what OBS had written and may be cut off: not counted as captured. Its partial take is left at {folder}."
    )
}

/// A take whose OBS recording did not start, so its clip played on
/// unrecorded (#2271).
pub fn take_verify_obs_not_recorded(take_key: &str, folder: &str) -> String {
    format!(
        "[take-verify] {take_key}: this clip's OBS recording did not start, so nothing was recorded for it: not counted as captured, whatever {folder} holds."
    )
}

/// A take whose recording stopped before the clip ended.
pub fn take_verify_cut_short(take_key: &str, why: impl Display, folder: &str) -> String {
    format!(
        "[take-verify] {take_key} {why}: not counted as captured. Its partial take is left at {folder}."
    )
}

/// A clip the batch reached but didn't capture, on a capture drive that
/// can't be read now (#2014). The drive isn't named: past a junction (#2056)
/// it isn't the one `folder` names, and a dead link no longer says which.
pub fn take_verify_drive_gone(take_key: &str, folder: &str) -> String {
    format!(
        "[take-verify] {take_key}: its take at {folder} can't be found, because the drive that folder is on, or the one a folder link in its path leads to, can't be read now (unplugged?): not counted as captured."
    )
}

/// The clips a batch that ended early never got to (#1434): not missing.
pub fn take_verify_not_reached(count: usize, total: usize, why: impl Display) -> String {
    format!(
        "[take-verify] {count} of {} not reached ({why}): no take expected, not counted as missing.",
        counted(total, "clip", "clips")
    )
}

/// The clips of a demo the game's batch skipped, and why (#2025).
pub fn take_verify_demo_skipped(count: usize, demo: &str, why: &str) -> String {
    format!(
        "[take-verify] {} of {demo} {} no take: the game skipped the demo ({why}).",
        counted(count, "clip", "clips"),
        plural(count, "has", "have")
    )
}

/// A clip the game recorded with no start, no stop or no frames (#1401).
pub fn take_verify_clip_failed(
    take_key: &str,
    why: native::capture_engine::clip_verdict::ClipFailure,
    folder: &str,
) -> String {
    use native::capture_engine::clip_verdict::ClipFailure;
    let why = match why {
        ClipFailure::NoStart => "the game never started recording it (no START_RECORD)",
        ClipFailure::NoStop => "the game never stopped recording it (no STOP_RECORD)",
        ClipFailure::NoFrames => "the game recorded no frames of it",
    };
    format!(
        "⚠️ [take-verify] {take_key} failed: {why}. Not counted as captured; whatever it left is at {folder}."
    )
}

/// A clip the game recorded for less than its plan, or without one of its
/// planned kills (#1401).
pub fn take_verify_clip_short(
    take_key: &str,
    s: native::capture_engine::clip_verdict::ShortClip,
) -> String {
    let what = match s.kills_outside {
        0 => "is shorter than planned".to_string(),
        1 => "is missing 1 of its kills (outside the recording)".to_string(),
        n => format!("is missing {n} of its kills (outside the recording)"),
    };
    format!(
        "⚠️ [take-verify] {take_key} {what}: {:.2} s recorded of {:.2} s planned. Counted as captured; check it before using it.",
        s.recorded_secs, s.planned_secs
    )
}

/// An OBS clip the game froze in and came back while it recorded (#2388):
/// the take holds a still picture for about `secs` (the hook's watchdog
/// measures a freeze up to about a second over, more while it writes a
/// hang's dump).
pub fn take_verify_recorded_across_freeze(take_key: &str, secs: f64) -> String {
    format!(
        "⚠️ [take-verify] {take_key} was recorded across a freeze of about {:.0} s: OBS went on recording, so the video holds a still picture for that time. Counted as captured; cut the still out before using it.",
        secs.round()
    )
}

/// One of a partial take's lengths in words: `what` is "video" or "audio".
fn length_words(secs: Option<f64>, what: &str) -> String {
    match secs {
        Some(secs) => format!("{secs:.2} s of {what}"),
        None => format!("{what} length unknown"),
    }
}

/// The `why` of a take its own files show partial (#1105, #2014), as it
/// follows the take's key or its clip and folder.
pub fn partial_take_why(take: &native::hlcr::take_length::PartialTake) -> String {
    use native::hlcr::take_length::PartialCause;
    // #2300: a take with no sound is held to its plan, and says so.
    let expected = match take.against {
        MeasuredAgainst::Sound => length_words(take.audio_secs, "audio"),
        MeasuredAgainst::Plan => match take.audio_secs {
            Some(secs) => format!("{secs:.2} s planned; the take has no sound"),
            None => "planned length unknown; the take has no sound".to_string(),
        },
    };
    let lengths = format!("{}, {expected}", length_words(take.video_secs, "video"));
    match take.cause {
        PartialCause::StoppedEarly => format!("stopped writing video early ({lengths})"),
        PartialCause::NoFrames => format!("holds no video frames ({lengths})"),
        PartialCause::CutOff => format!(
            "was cut off mid-recording ({lengths}): its sound file was never finished (its capture drive went away while it recorded, or the game or HLAE ended)"
        ),
        PartialCause::DriveWent => format!(
            "had its capture drive go away (unplugged?) while it recorded or just after, and its files don't prove it whole ({lengths})"
        ),
    }
}

/// One line per session after the take check.
pub fn take_verify_session_summary(
    session_id: impl Display,
    captured: usize,
    total: usize,
    renderable: usize,
) -> String {
    format!(
        "[take-verify] session {session_id}: {captured}/{total} {} on disk or rendered while capturing, {renderable} renderable or rendered",
        plural(total, "take", "takes")
    )
}

/// One line per take after the take check.
pub fn take_verify_block_line(
    take_key: &str,
    captured: bool,
    renderable: bool,
    folder: &str,
) -> String {
    format!("[take-verify] {take_key} captured={captured} renderable={renderable} at {folder}")
}

// ── capture_batch_cmd.rs, capture_guards.rs, capture_manager.rs: start-up ─

/// The user pressed Cancel on a capture batch.
pub fn cancel_requested(is_running: bool) -> String {
    format!("[capture] Cancel requested (is_running={is_running})")
}

/// A batch refused before it started, with the error the user is shown.
pub fn batch_refused(why: &str) -> String {
    format!("**Capture batch refused:** {why}")
}

/// A `[capture]` line carrying an error that stopped the batch.
pub fn capture_error_line(err: impl Display) -> String {
    format!("[capture] {err}")
}

/// Building the queue of jobs failed.
pub fn build_batch_queue_failed(err: impl Display) -> String {
    format!("[capture] build_batch_queue failed: {err}")
}

pub const BUILD_BATCH_QUEUE_NO_JOBS: &str = "[capture] build_batch_queue produced no jobs";

/// The status the footer shows when the queue came out empty.
pub const STATUS_NO_JOBS: &str = "No jobs produced";

/// The footer's last line for a batch cancelled once its game had started.
pub const STATUS_CANCELLED: &str = "Cancelled";

/// The batch was refused before it started.
pub fn batch_not_started_line(status: impl Display) -> String {
    format!("⚠️ **Batch not started** — {status}")
}

/// Every capture batch needs DoD Studio's hook DLL, and none was found
/// (`capture_guards::require_hook_dll`). `file` and `folder` name where it
/// was looked for. `dev_build` (a build made from the source tree, which
/// uses Configuration's override) picks the fix: build the DLL there,
/// reinstall otherwise.
pub fn hook_dll_missing(file: impl Display, folder: impl Display, dev_build: bool) -> String {
    hook_dll_missing_for(
        "DoD Studio doesn't capture without it: clips would miss its fixes to the game",
        file,
        folder,
        dev_build,
    )
}

/// A missing hook DLL's text for any feature that needs it: where it was
/// looked for, `needs` (what goes without it) and the fix for the kind of
/// build, so Start Capture Batch, Watch in Game and Launch Preview say the
/// same thing about the same file.
pub fn hook_dll_missing_for(
    needs: impl Display,
    file: impl Display,
    folder: impl Display,
    dev_build: bool,
) -> String {
    let fix = if dev_build {
        "Build it with cargo build -p goldsrc-hooks --release --target i686-pc-windows-msvc --lib, then pick it in Configuration > Paths > GoldSrc Hooks DLL."
    } else {
        "Run the DoD Studio installer again to put it back, or, if your antivirus moved it to quarantine and your installer came from the Releases page, restore it from your antivirus's quarantine."
    };
    format!("DoD Studio's hook DLL, {file}, isn't in {folder}, and {needs}. {fix}")
}

/// The folder `hook_dll_missing` names when Studio can't tell its own.
pub const HOOK_DLL_FOLDER_UNKNOWN: &str = "DoD Studio's install folder";

/// A seeking batch fell back to patching the demos.
pub fn batch_patched_instead_of_seeking(why: impl Display) -> String {
    format!("ℹ️ **This batch is patched instead of seeking between clips** — {why}")
}

/// Patching a source demo failed.
pub fn patch_failed_line(demo: impl Display, err: impl Display) -> String {
    format!("[capture] Failed to patch {demo}: {err}")
}

/// The same failure as the footer shows it.
pub fn patch_failed_status(demo: impl Display, err: impl Display) -> String {
    format!("Failed to patch {demo}: {err}")
}

/// The event-listener thread panicked.
pub fn listener_panicked_line(msg: impl Display) -> String {
    format!("[capture] Event listener thread panicked: {msg}")
}

/// The same panic as the footer shows it.
pub fn listener_panicked_status(msg: impl Display) -> String {
    format!("Internal error in capture event listener: {msg}")
}

// ── capture_room_manager.rs: render while capturing ──────────────────────

/// Render-while-capturing switched on for a batch.
pub fn room_on(clips: usize, renders: usize, can_hold: bool) -> String {
    let tail = if can_hold {
        ", and the batch holds between clips when the next one would not fit"
    } else {
        "; this batch is patched, so it can't hold for space"
    };
    let at_once = if renders == 1 {
        "one render at a time".to_string()
    } else {
        format!("up to {renders} renders at a time")
    };
    format!(
        "[render-while-capturing] on for {}: each take renders once recorded, {at_once}{tail}",
        counted(clips, "clip", "clips")
    )
}

/// The line a clip that records to another drive instead of its own gets
/// (#1489): `why` says which of the three reasons sent it.
fn room_clip_elsewhere(
    clip: usize,
    why: &str,
    to: &str,
    needed: impl Display,
    free: impl Display,
) -> String {
    format!(
        "[render-while-capturing] Clip {clip} {why}, so it records to {to} instead: it needs {needed} there and {to} has {free} free."
    )
}

/// A clip that can never fit its drive, even once the takes there are gone,
/// records to another (#1489).
pub fn room_clip_never_fits_elsewhere(
    clip: usize,
    from: &str,
    to: &str,
    needed: impl Display,
    free: impl Display,
) -> String {
    room_clip_elsewhere(
        clip,
        &format!("can never fit on {from}, even once the takes there are rendered and deleted"),
        to,
        needed,
        free,
    )
}

/// A clip is short of room on its drive until renders free it (the batch
/// holds for that, or would have to); another drive has room for it now, so
/// it records there (#1489).
pub fn room_clip_short_elsewhere(
    clip: usize,
    from: &str,
    to: &str,
    needed: impl Display,
    free: impl Display,
) -> String {
    room_clip_elsewhere(
        clip,
        &format!("is short of room on {from}, and another drive has it now"),
        to,
        needed,
        free,
    )
}

/// A clip's drive can't be read (unplugged, gone to sleep for good), so it
/// records to another (#1489).
pub fn room_clip_unreadable_elsewhere(
    clip: usize,
    from: &str,
    to: &str,
    needed: impl Display,
    free: impl Display,
) -> String {
    room_clip_elsewhere(
        clip,
        &format!("was to record to {from}, which can't be read now"),
        to,
        needed,
        free,
    )
}

/// A clip that can never fit its drive waits for another drive's renders
/// to free room there (#1489): the batch holds rather than stopping.
pub fn room_clip_waits_for_drive(clip: usize, from: &str, to: &str) -> String {
    format!(
        "[render-while-capturing] Clip {clip} can never fit on {from}, and no capture drive has room for it now; {to} will once takes there are rendered and deleted, so the batch holds and the clip records there then."
    )
}

/// A clip's drive can't be read and no capture drive has room for it now;
/// another will once its takes render (#1489): the batch holds for it.
pub fn room_clip_unreadable_waits_for_drive(clip: usize, from: &str, to: &str) -> String {
    format!(
        "[render-while-capturing] Clip {clip} was to record to {from}, which can't be read now, and no other capture drive has room for it now; {to} will once takes there are rendered and deleted, so the batch holds and the clip records there then."
    )
}

/// No capture drive has room for a clip now or once takes there go (#1489):
/// `roomiest` is the drive with the most free, with what it has and what the
/// clip needs there; `None` when every other drive is unreadable or failed for
/// the clip.
pub fn room_clip_no_drive(
    clip: usize,
    from: &str,
    roomiest: Option<(String, String, String)>,
) -> String {
    match roomiest {
        Some((drive, free, needed)) => format!(
            "[render-while-capturing] Clip {clip} can't record to {from}, and no other capture drive has room for it now or once takes there are rendered and deleted: the roomiest, {drive}, has {free} free and the clip needs {needed} there."
        ),
        None => format!(
            "[render-while-capturing] Clip {clip} can't record to {from}, and no other capture drive can take it."
        ),
    }
}

/// The batch's session folders left empty as it ended (a drive whose clips
/// all recorded to other drives, #1489) were removed.
pub fn room_unused_session_folders(count: usize) -> String {
    format!(
        "[render-while-capturing] Removed {count} empty session {} the batch left on its capture drives.",
        plural(count, "folder", "folders")
    )
}

/// A clip could not be pointed at another drive (#1489): that drive is not
/// tried again for it; the next with room is.
pub fn room_clip_move_failed(clip: usize, from: &str, to: &str, e: impl Display) -> String {
    format!(
        "[render-while-capturing] Clip {clip} could not record to {to} instead of {from} ({e}); {to} is not tried again for it."
    )
}

/// The next clip would not fit beside the one recording. `why` is
/// [`room_hold_short_reclaimable`], [`room_hold_short_unpriced`],
/// [`room_hold_short_past_takes`] or [`room_hold_short_before_kept`].
pub fn room_holding_after_clip(
    clip: usize,
    needed: impl Display,
    free: impl Display,
    why: impl Display,
) -> String {
    format!(
        "[render-while-capturing] Clip {clip} needs {needed} free with the one recording now (free {free}): {why}. Holding the batch after this clip."
    )
}

/// Why a hold began: short, and a take there can't be priced: Studio hasn't
/// yet seen a finished render of this batch to learn a clip's size from.
pub fn room_hold_short_unpriced(short: impl Display) -> String {
    format!("{short} short, and how much the takes there will free isn't known yet")
}

/// Why a hold began: short, and the takes there (still to render, or kept
/// until their room is needed) are expected to free the rest.
pub fn room_hold_short_reclaimable(short: impl Display, reclaimable: impl Display) -> String {
    format!(
        "{short} short, and the takes there should free {reclaimable} once rendered and deleted"
    )
}

/// The holding line's reason for a clip waiting to be sent to a drive that
/// has the free space (#1489): exports have claimed part of it, or the clip
/// can't change drive at this moment.
pub const ROOM_HOLD_NOT_SENT_YET: &str = "that much is free, but the clip can only be sent there once running exports leave it that room and the batch holds";

/// The holding line's reason for a look that fits, which never begins a
/// hold; worded rather than left blank should one ever reach the log.
pub const ROOM_HOLD_FITS: &str = "room for it now";

/// Why a hold began: short by more than the takes still to render there
/// are expected to free, with the clip still recording counted at its
/// largest. The hold goes on once that clip lands smaller, or stops.
pub fn room_hold_short_past_takes(short: impl Display) -> String {
    format!(
        "{short} short, more than the takes there still to render should free while the clip recording is counted at its largest"
    )
}

/// Why a hold began with "Only when space is needed": as
/// [`room_hold_short_past_takes`], before the finished takes clean-up can
/// delete there were counted (#1489).
pub fn room_hold_short_before_kept(short: impl Display) -> String {
    format!(
        "{}; next, the finished takes kept there until their space is needed are counted",
        room_hold_short_past_takes(short)
    )
}

/// A clip never settled into a take.
pub fn room_clip_did_not_settle(clip: usize, folder: impl Display) -> String {
    format!(
        "[render-while-capturing] Clip {clip} at {folder} didn't settle into a take to render; any take there is left for the Render tab"
    )
}

/// A clip never settled into a take, and its capture drive can't be read:
/// it went before or while the clip recorded (#2014). `drive` is the one the
/// take landed on, past a junction `folder` may name (#2056).
pub fn room_clip_drive_gone(clip: usize, folder: impl Display, drive: &str) -> String {
    format!(
        "[render-while-capturing] Clip {clip} at {folder} didn't settle into a take: its capture drive {drive} can't be read now (unplugged?), so the clip may have recorded into nothing; any take there is left for the Render tab"
    )
}

/// How long a hold waits for a gone drive, in words: "a minute" for 60 s
/// (`watch::DRIVE_GONE_LIMIT`, which every line takes it from).
fn wait_words(limit_secs: u64) -> String {
    if limit_secs == 60 {
        "a minute".to_string()
    } else {
        format!("{limit_secs} s")
    }
}

/// A hold begins because the next clip's capture drive can't be read and no
/// other capture drive can take it (#2014). `recording`: a clip records now,
/// so the hold lands after it; else the batch is between clips and holds
/// before this one. `limit_secs`: how long it waits once the game holds.
pub fn room_holding_drive_gone(
    clip: usize,
    drive: &str,
    recording: bool,
    limit_secs: u64,
) -> String {
    let wait = wait_words(limit_secs);
    let holding = if recording {
        "holding the batch after the clip recording now rather than recording this one into nothing"
    } else {
        "holding the batch before it rather than recording it into nothing"
    };
    format!(
        "[render-while-capturing] Clip {clip}'s capture drive {drive} can't be read now (unplugged?), and no other capture drive can take the clip: {holding}. It goes on once {drive} can be read again, and stops if it can't be for {wait} after the game holds."
    )
}

/// A clip started before the hold for its unplugged capture drive reached
/// the game (#2014): it may have recorded into nothing.
pub fn room_clip_slipped_drive_gone(clip: usize, drive: &str) -> String {
    format!(
        "[render-while-capturing] Clip {clip} started before the hold for its unplugged capture drive {drive} reached the game: it may have recorded into nothing"
    )
}

/// After a clip slipped past a hold for a gone drive, the hold lands before
/// the clip after it, whose drive its first look reads (#2014).
pub fn room_hold_moved_on_unmeasured(next: usize) -> String {
    format!(
        "[render-while-capturing] Holding before clip {next} instead, until its capture drive has been read"
    )
}

/// The first look at the boundary a moved hold now waits on finds that
/// clip's capture drive gone too (#2014).
pub fn room_hold_boundary_drive_gone(clip: usize, drive: &str) -> String {
    format!(
        "[render-while-capturing] Clip {clip}'s capture drive {drive} can't be read either (unplugged?): the hold waits for it"
    )
}

/// A hold for a gone drive finds it again (#2014): the room check takes it
/// from here.
pub fn room_drive_back(clip: usize, drive: &str) -> String {
    format!("[render-while-capturing] Clip {clip}'s capture drive {drive} can be read again")
}

/// Why the game may have started a clip before it moved: the clip before
/// had stopped (for clip 1, the game was on its way to it) and the game
/// wasn't held (#2014).
fn moved_late_why(clip: usize) -> &'static str {
    if clip == 1 {
        "The game was on its way to it and wasn't held"
    } else {
        "The clip before had stopped and the game wasn't held"
    }
}

/// A clip whose drive went after the clip before stopped (or, for clip 1,
/// before the batch reached it) moved with the game not held (#2014): the
/// game may have started it first, so it may have recorded nothing whole to
/// either drive.
pub fn room_clip_unreadable_elsewhere_late(
    clip: usize,
    from: &str,
    to: &str,
    needed: impl Display,
    free: impl Display,
) -> String {
    room_clip_elsewhere(
        clip,
        &format!("was to record to {from}, which can't be read now"),
        to,
        needed,
        free,
    ) + &format!(
        " {}, so the game may have started it before the move: if its take doesn't settle there, it was lost.",
        moved_late_why(clip)
    )
}

/// A clip moved late (above) never settled into a take: the move most
/// likely came after the game started it (#2014).
pub fn room_clip_moved_late_lost(clip: usize, folder: impl Display) -> String {
    format!(
        "[render-while-capturing] Clip {clip} at {folder} didn't settle into a take: it moved there {when}, most likely after the game had started it, so it may be lost; any take there is left for the Render tab",
        when = if clip == 1 {
            "with the game on its way to it"
        } else {
            "after the clip before stopped"
        }
    )
}

/// OBS started recording after the clip did.
pub fn room_clip_started_late(clip: usize, folder: impl Display) -> String {
    format!(
        "[render-while-capturing] Clip {clip} at {folder}: OBS started recording after the clip did; not rendering a take missing its opening"
    )
}

/// The clip's OBS take was salvaged after OBS's stop failed (#2066).
pub fn room_clip_obs_salvaged(clip: usize, folder: impl Display) -> String {
    format!(
        "[render-while-capturing] Clip {clip} at {folder}: OBS's stop failed at the clip's end; not rendering a take that may be cut off"
    )
}

/// The clip's take is partial by its own files (#1105, #2014).
pub fn room_clip_partial(
    clip: usize,
    folder: impl Display,
    take: &native::hlcr::take_length::PartialTake,
) -> String {
    format!(
        "[render-while-capturing] Clip {clip} at {folder} {}; not rendering a partial take",
        partial_take_why(take)
    )
}

/// A clip was recorded and its render is queued.
pub fn room_clip_recorded(clip: usize, size: impl Display) -> String {
    format!("[render-while-capturing] Clip {clip} recorded ({size}); queueing its render")
}

/// "Stop after this clip" was pressed. `running`: a batch was there to stop;
/// `held`: it holds between two clips, so it ends without another one.
pub fn stop_after_clip_asked(running: bool, held: bool) -> String {
    format!("[capture] Stop after this clip requested (is_running={running}, held={held})")
}

pub const STOP_AFTER_CLIP_HELD: &str =
    "[capture] The game is holding between two clips; ending the batch here, as asked";

pub const STOP_AFTER_CLIP_WAS_LAST: &str =
    "[capture] That was the batch's last clip, so nothing is left to stop; going on to its end";

pub const ROOM_BATCH_HOLDING: &str = "[render-while-capturing] The batch is holding between clips";

/// Room opened up and the batch goes on.
pub fn room_going_on(clip: usize, free: impl Display, waited_secs: f64) -> String {
    format!(
        "[render-while-capturing] Room for clip {clip} ({free} free); going on after {waited_secs:.0} s"
    )
}

/// A hold goes on with the clip's own room but not the clip to spare it
/// waited for: nothing was left rendering to free it for a minute (#1684),
/// or take clean-up won't delete the finished takes there (#1697).
/// The next boundary may hold again.
pub fn room_going_on_without_spare(clip: usize, free: impl Display, waited_secs: f64) -> String {
    format!(
        "[render-while-capturing] Room for clip {clip} ({free} free) but not one clip to spare, and nothing left rendering to free it; going on after {waited_secs:.0} s"
    )
}

/// One look at the drive before a clip boundary, as a log line words it.
pub struct RoomLook<S> {
    /// What the drive must have free for the clip to start: the clip, what
    /// the one recording still writes there, and the headroom.
    pub needed: S,
    /// What the drive had free.
    pub free: S,
    /// The drive, as the player knows it (`F:`).
    pub drive: String,
}

/// A clip started before the hold reached the game (#1497), with no look at
/// its boundary to say what it started with. Clip numbers count from 1.
pub fn room_clip_slipped(started: usize) -> String {
    format!("[render-while-capturing] Clip {started} started before the hold reached the game")
}

/// A clip started before the hold reached the game, short of the room it
/// needed (#1613): a full drive later in the batch can be traced back to it.
pub fn room_clip_slipped_short<S: Display>(started: usize, look: RoomLook<S>) -> String {
    let RoomLook {
        needed,
        free,
        drive,
    } = look;
    format!(
        "[render-while-capturing] Clip {started} started before the hold reached the game, short of room: {free} free on {drive} of the {needed} it needed"
    )
}

/// A clip started before the hold reached the game with the room it needed,
/// while the hold still waited for one more clip's worth (`may_resume`), or
/// as the hold was lifting (#1613).
pub fn room_clip_slipped_with_room<S: Display>(started: usize, look: RoomLook<S>) -> String {
    let RoomLook {
        needed,
        free,
        drive,
    } = look;
    format!(
        "[render-while-capturing] Clip {started} started before the hold reached the game, with room: {free} free on {drive}, {needed} needed"
    )
}

/// After a clip slipped past the hold, the hold lands before the clip after
/// it (#1497).
pub fn room_hold_moved_on(next: usize) -> String {
    format!("[render-while-capturing] Holding before clip {next} instead until it has room")
}

/// The first look at the boundary a moved hold now waits on (#1613): what
/// that clip needs, maybe on another drive.
pub fn room_hold_boundary(clip: usize, look: RoomLook<impl Display>) -> String {
    let RoomLook {
        needed,
        free,
        drive,
    } = look;
    format!("[render-while-capturing] Clip {clip} needs {needed} free on {drive} (free {free})")
}

/// A hold ends with no clip left after the last one to hold for (#1613).
pub fn room_hold_nothing_left(last_clip: usize, waited_secs: f64) -> String {
    format!(
        "[render-while-capturing] Clip {last_clip} is the batch's last, so there is nothing left to hold for; going on after {waited_secs:.0} s"
    )
}

/// A hold ends because the drive's free space can't be read, with the drive
/// there (a share Windows lists no volume for): the batch isn't held on a
/// guess (#1613). An unplugged drive holds instead (#2014).
pub fn room_hold_unreadable(clip: usize, drive: &str, waited_secs: f64) -> String {
    format!(
        "[render-while-capturing] Couldn't read the free space on {drive} for clip {clip}; going on without the hold after {waited_secs:.0} s"
    )
}

/// Why some of a batch's clips are checked against another clip's figure
/// (#1613): they carry no planned size. For the activity log.
pub fn room_unplanned_borrowed_reason(unplanned: usize, total: usize) -> String {
    if unplanned == 1 {
        format!(
            "1 of {total} clips has no planned size, so it is checked for room as the largest planned clip on its drive (or in the batch, when its drive has none)"
        )
    } else {
        format!(
            "{unplanned} of {total} clips have no planned size, so each is checked for room as the largest planned clip on its drive (or in the batch, when its drive has none)"
        )
    }
}

/// Why a batch only holds to keep its drives' headroom free (#1613): none of
/// its clips carries a planned size. For the activity log.
pub fn room_unplanned_headroom_reason(total: usize) -> String {
    let which = if total == 1 {
        "The batch's one clip has no planned size".to_string()
    } else {
        format!("None of the batch's {total} clips has a planned size")
    };
    format!(
        "{which}, so the batch holds only when a drive gets down to the space a capture keeps free; renders still run beside it"
    )
}

/// The activity-log line for [`room_unplanned_borrowed_reason`] or
/// [`room_unplanned_headroom_reason`].
pub fn room_unplanned_clips(reason: &str) -> String {
    format!("[render-while-capturing] {reason}")
}

/// A hold starts: renders of the takes on the clip's drive go first (#1438).
pub fn room_renders_first(drive: &str) -> String {
    format!(
        "[render-while-capturing] Renders of takes on {drive} start first until the batch has room there again"
    )
}

/// Why a held batch stops: renders still to come on the clip's drive can't
/// free what it is short (#1438).
pub fn room_cannot_fit_reason(clip: usize, drive: &str, short: impl Display) -> String {
    format!(
        "clip {clip} needs {short} more on {drive} than the drive will have even once every take there still to render is rendered and deleted"
    )
}

/// Why a held batch stops: nothing has rendered for a minute.
pub fn room_idle_reason(clip: usize, drive: &str, short: impl Display) -> String {
    format!(
        "clip {clip} needs {short} more on {drive}, and no render has run for a minute to free it"
    )
}

/// Added to a stopped batch's reason when its clips keep the drives the
/// plan gave them: starting it again plans the clips left onto drives with
/// room (#1438).
pub const ROOM_REPLAN_HINT: &str =
    "; starting the batch again plans the clips left onto drives that have room";

/// Added to a stopped batch's reason when each clip could record to any
/// capture drive (#1489): none had room, so starting again finds none
/// either until room is made.
pub const ROOM_NO_DRIVE_HINT: &str = "; no capture drive had room for it, so free space on one (or add a capture folder on another drive) before starting the batch again";

/// Why a held batch stops: the clip's capture drive stayed unreadable for
/// `limit_secs` with the game held (#2014).
pub fn room_drive_gone_reason(clip: usize, drive: &str, limit_secs: u64) -> String {
    let wait = wait_words(limit_secs);
    format!(
        "clip {clip}'s capture drive {drive} has not been readable for {wait} (unplugged?), and no other capture drive can take the clip; plug it back in (or add a capture folder on another drive) before starting the batch again"
    )
}

/// The batch stops before a clip: no room, or its drive stayed gone.
pub fn room_stopping_batch(clip: usize, why: impl Display) -> String {
    format!(
        "[render-while-capturing] Stopping the batch before clip {clip}: {why}. The clips recorded so far are kept."
    )
}

/// What a hold that gives up adds about the partial takes on its drive.
pub fn room_partial_takes_note(size: impl Display, count: usize) -> String {
    format!(
        " ({size} of the drive is {} kept for you to check, which Studio never deletes)",
        counted(count, "partial take", "partial takes")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #2406's review, findings 2 and 4: the length is "about" and comes
    /// after the word, so 80 s doesn't read "a 80 s freeze".
    #[test]
    fn a_take_recorded_across_a_freeze_says_about_how_long() {
        assert_eq!(
            take_verify_recorded_across_freeze("k", 80.2),
            "⚠️ [take-verify] k was recorded across a freeze of about 80 s: OBS went on recording, so the video holds a still picture for that time. Counted as captured; cut the still out before using it."
        );
    }

    #[test]
    fn a_batch_names_the_commands_it_ran_without_a_password() {
        let mut settings = native::hlcr::take_settings::CaptureSettings {
            lines: vec!["cl_showfps 1".into(), "rcon_password hunter2".into()],
            ..Default::default()
        };
        let line = take_settings_recorded(&settings);
        assert!(
            line.contains(
                ", 2 Initial Commands (`cl_showfps 1`, `rcon_password <hidden>`), 0 Scheduled Commands, "
            ),
            "{line}"
        );
        settings.lines = vec![
            "cl_showfps 1 // rcon_password hunter2".into(),
            "echo rcon_password hunter2".into(),
        ];
        let line = take_settings_recorded(&settings);
        assert!(!line.contains("hunter2"), "{line}");
        settings.lines = (0..22).map(|i| format!("echo {i}")).collect();
        let line = take_settings_recorded(&settings);
        assert!(line.contains("22 Initial Commands (`echo 0`, "), "{line}");
        assert!(line.contains("`echo 19`, and 2 more), "), "{line}");
        settings.lines = vec!["cl_showfps 1".into()];
        let line = take_settings_recorded(&settings);
        assert!(
            line.contains(", 1 Initial Command (`cl_showfps 1`), "),
            "{line}"
        );
    }

    #[test]
    fn take_lines_keep_their_wording() {
        use native::hlcr::take_length::PartialCause;
        assert_eq!(
            take_verify_started_late("k", 40, "/f"),
            "[take-verify] k: OBS started recording 40 ms after the clip's first frame, so the take is missing its opening: not counted as captured. It is left at /f."
        );
        assert_eq!(
            partial_take_why(&partial(PartialCause::StoppedEarly, Some(1.0), Some(2.5))),
            "stopped writing video early (1.00 s of video, 2.50 s of audio)"
        );
        // #2300: a take with no sound is held to its plan, and says so.
        let planned = native::hlcr::take_length::PartialTake {
            against: MeasuredAgainst::Plan,
            ..partial(PartialCause::StoppedEarly, Some(1.0), Some(2.5))
        };
        assert_eq!(
            partial_take_why(&planned),
            "stopped writing video early (1.00 s of video, 2.50 s planned; the take has no sound)"
        );
        assert_eq!(
            room_clip_partial(
                2,
                "/f",
                &partial(PartialCause::StoppedEarly, Some(1.0), Some(2.5))
            ),
            "[render-while-capturing] Clip 2 at /f stopped writing video early (1.00 s of video, 2.50 s of audio); not rendering a partial take"
        );
        assert_eq!(
            take_verify_not_reached(165, 340, "the batch was cancelled"),
            "[take-verify] 165 of 340 clips not reached (the batch was cancelled): no take expected, not counted as missing."
        );
        use native::capture_engine::clip_verdict::{ClipFailure, ShortClip};
        assert_eq!(
            take_verify_clip_failed("k", ClipFailure::NoStart, "/f"),
            "⚠️ [take-verify] k failed: the game never started recording it (no START_RECORD). Not counted as captured; whatever it left is at /f."
        );
        let short = ShortClip {
            recorded_secs: 16.75,
            planned_secs: 16.76,
            kills_outside: 1,
        };
        assert_eq!(
            take_verify_clip_short("k", short),
            "⚠️ [take-verify] k is missing 1 of its kills (outside the recording): 16.75 s recorded of 16.76 s planned. Counted as captured; check it before using it."
        );
    }

    #[test]
    fn room_lines_keep_their_wording() {
        assert!(
            room_on(3, 1, false).ends_with("; this batch is patched, so it can't hold for space")
        );
        assert!(room_on(3, 1, true).contains("once recorded, one render at a time, and"));
        assert!(room_on(3, 2, true).contains("once recorded, up to 2 renders at a time, and"));
        assert_eq!(
            room_going_on(2, "5 GB", 12.4),
            "[render-while-capturing] Room for clip 2 (5 GB free); going on after 12 s"
        );
    }

    fn look() -> RoomLook<&'static str> {
        RoomLook {
            needed: "20.0 GB",
            free: "16.0 GB",
            drive: "F:".into(),
        }
    }

    /// #1613: the log says what a clip that slipped past a hold started with.
    #[test]
    fn a_clip_that_slips_past_a_hold_says_what_it_started_with() {
        assert_eq!(
            room_clip_slipped_short(2, look()),
            "[render-while-capturing] Clip 2 started before the hold reached the game, short of room: 16.0 GB free on F: of the 20.0 GB it needed"
        );
        assert_eq!(
            room_clip_slipped_with_room(
                2,
                RoomLook {
                    free: "22.0 GB",
                    ..look()
                }
            ),
            "[render-while-capturing] Clip 2 started before the hold reached the game, with room: 22.0 GB free on F:, 20.0 GB needed"
        );
        assert_eq!(
            room_clip_slipped(2),
            "[render-while-capturing] Clip 2 started before the hold reached the game"
        );
        assert_eq!(
            room_hold_moved_on(3),
            "[render-while-capturing] Holding before clip 3 instead until it has room"
        );
        assert_eq!(
            room_hold_boundary(3, look()),
            "[render-while-capturing] Clip 3 needs 20.0 GB free on F: (free 16.0 GB)"
        );
    }

    /// #1613: a hold that ends without a measurement says why.
    #[test]
    fn a_hold_released_unmeasured_says_why() {
        assert_eq!(
            room_hold_nothing_left(5, 3.2),
            "[render-while-capturing] Clip 5 is the batch's last, so there is nothing left to hold for; going on after 3 s"
        );
        assert_eq!(
            room_hold_unreadable(2, "F:", 1.0),
            "[render-while-capturing] Couldn't read the free space on F: for clip 2; going on without the hold after 1 s"
        );
    }

    /// #2014: a clip whose capture drive went is named with its drive at
    /// each step: the hold, the stop, a take that never settled, and the
    /// take check after the batch.
    #[test]
    fn a_gone_drive_is_named_with_its_clip() {
        assert_eq!(
            room_holding_drive_gone(5, "H:", true, 60),
            "[render-while-capturing] Clip 5's capture drive H: can't be read now (unplugged?), and no other capture drive can take the clip: holding the batch after the clip recording now rather than recording this one into nothing. It goes on once H: can be read again, and stops if it can't be for a minute after the game holds."
        );
        assert_eq!(
            room_holding_drive_gone(5, "H:", false, 90),
            "[render-while-capturing] Clip 5's capture drive H: can't be read now (unplugged?), and no other capture drive can take the clip: holding the batch before it rather than recording it into nothing. It goes on once H: can be read again, and stops if it can't be for 90 s after the game holds."
        );
        assert_eq!(
            room_clip_slipped_drive_gone(5, "H:"),
            "[render-while-capturing] Clip 5 started before the hold for its unplugged capture drive H: reached the game: it may have recorded into nothing"
        );
        assert_eq!(
            room_hold_moved_on_unmeasured(6),
            "[render-while-capturing] Holding before clip 6 instead, until its capture drive has been read"
        );
        assert_eq!(
            room_hold_boundary_drive_gone(6, "H:"),
            "[render-while-capturing] Clip 6's capture drive H: can't be read either (unplugged?): the hold waits for it"
        );
        assert_eq!(
            room_drive_back(6, "H:"),
            "[render-while-capturing] Clip 6's capture drive H: can be read again"
        );
        assert_eq!(
            room_clip_unreadable_elsewhere_late(6, "H:", "F:", "2.0 GB", "9.0 GB"),
            "[render-while-capturing] Clip 6 was to record to H:, which can't be read now, so it records to F: instead: it needs 2.0 GB there and F: has 9.0 GB free. The clip before had stopped and the game wasn't held, so the game may have started it before the move: if its take doesn't settle there, it was lost."
        );
        assert_eq!(
            room_clip_moved_late_lost(6, "F:/s/b5"),
            "[render-while-capturing] Clip 6 at F:/s/b5 didn't settle into a take: it moved there after the clip before stopped, most likely after the game had started it, so it may be lost; any take there is left for the Render tab"
        );
        // Clip 1 has no clip before it: the game was on its way to it.
        assert_eq!(
            room_clip_unreadable_elsewhere_late(1, "H:", "F:", "2.0 GB", "9.0 GB"),
            "[render-while-capturing] Clip 1 was to record to H:, which can't be read now, so it records to F: instead: it needs 2.0 GB there and F: has 9.0 GB free. The game was on its way to it and wasn't held, so the game may have started it before the move: if its take doesn't settle there, it was lost."
        );
        assert_eq!(
            room_clip_moved_late_lost(1, "F:/s/b0"),
            "[render-while-capturing] Clip 1 at F:/s/b0 didn't settle into a take: it moved there with the game on its way to it, most likely after the game had started it, so it may be lost; any take there is left for the Render tab"
        );
        // The wait is said from the limit it is given, so the line and
        // `DRIVE_GONE_LIMIT` can't drift apart.
        assert_eq!(wait_words(60), "a minute");
        assert_eq!(wait_words(45), "45 s");
        assert_eq!(
            room_stopping_batch(5, room_drive_gone_reason(5, "H:", 60)),
            "[render-while-capturing] Stopping the batch before clip 5: clip 5's capture drive H: has not been readable for a minute (unplugged?), and no other capture drive can take the clip; plug it back in (or add a capture folder on another drive) before starting the batch again. The clips recorded so far are kept."
        );
        assert_eq!(
            room_clip_drive_gone(5, "G:/caps/s/b4", "H:"),
            "[render-while-capturing] Clip 5 at G:/caps/s/b4 didn't settle into a take: its capture drive H: can't be read now (unplugged?), so the clip may have recorded into nothing; any take there is left for the Render tab"
        );
        assert_eq!(
            take_verify_drive_gone("k", "H:/s/b4"),
            "[take-verify] k: its take at H:/s/b4 can't be found, because the drive that folder is on, or the one a folder link in its path leads to, can't be read now (unplugged?): not counted as captured."
        );
    }

    fn partial(
        cause: native::hlcr::take_length::PartialCause,
        video_secs: Option<f64>,
        audio_secs: Option<f64>,
    ) -> native::hlcr::take_length::PartialTake {
        native::hlcr::take_length::PartialTake {
            cause,
            video_secs,
            audio_secs,
            against: MeasuredAgainst::Sound,
        }
    }

    /// #2014: a take cut by a drive that went is named for what its files
    /// show, in the Render While Capturing line and the take check's.
    #[test]
    fn a_partial_take_is_named_by_why() {
        use native::hlcr::take_length::PartialCause;
        let drive_went = partial(PartialCause::DriveWent, None, Some(3.0));
        assert_eq!(
            room_clip_partial(1, "L:/s/b0", &drive_went),
            "[render-while-capturing] Clip 1 at L:/s/b0 had its capture drive go away (unplugged?) while it recorded or just after, and its files don't prove it whole (video length unknown, 3.00 s of audio); not rendering a partial take"
        );
        let cut_off = partial(PartialCause::CutOff, Some(2.9), Some(3.0));
        assert_eq!(
            take_verify_cut_short("k", partial_take_why(&cut_off), "L:/s/b0"),
            "[take-verify] k was cut off mid-recording (2.90 s of video, 3.00 s of audio): its sound file was never finished (its capture drive went away while it recorded, or the game or HLAE ended): not counted as captured. Its partial take is left at L:/s/b0."
        );
        assert_eq!(
            partial_take_why(&partial(PartialCause::NoFrames, Some(0.0), None)),
            "holds no video frames (0.00 s of video, audio length unknown)"
        );
    }

    /// #2020's step 47: the last clip's take, its AVI header never finished
    /// and its sound file never finished, is named cut off in both lines.
    #[test]
    fn the_step_47_take_is_named_cut_off_in_both_lines() {
        use native::hlcr::take_length::PartialCause;
        let cut_off = partial(PartialCause::CutOff, Some(0.0), Some(1.53));
        assert_eq!(
            room_clip_partial(2, "L:/s/b1", &cut_off),
            "[render-while-capturing] Clip 2 at L:/s/b1 was cut off mid-recording (0.00 s of video, 1.53 s of audio): its sound file was never finished (its capture drive went away while it recorded, or the game or HLAE ended); not rendering a partial take"
        );
        assert_eq!(
            take_verify_cut_short("s/b1", partial_take_why(&cut_off), "L:/s/b1"),
            "[take-verify] s/b1 was cut off mid-recording (0.00 s of video, 1.53 s of audio): its sound file was never finished (its capture drive went away while it recorded, or the game or HLAE ended): not counted as captured. Its partial take is left at L:/s/b1."
        );
    }

    /// #1613: one clip or several, with a planned figure to borrow or none.
    #[test]
    fn unplanned_clips_are_counted_in_words() {
        assert_eq!(
            room_unplanned_borrowed_reason(1, 3),
            "1 of 3 clips has no planned size, so it is checked for room as the largest planned clip on its drive (or in the batch, when its drive has none)"
        );
        assert!(
            room_unplanned_borrowed_reason(2, 3)
                .starts_with("2 of 3 clips have no planned size, so each is checked")
        );
        assert_eq!(
            room_unplanned_headroom_reason(1),
            "The batch's one clip has no planned size, so the batch holds only when a drive gets down to the space a capture keeps free; renders still run beside it"
        );
        assert!(
            room_unplanned_headroom_reason(4)
                .starts_with("None of the batch's 4 clips has a planned size, so")
        );
        assert_eq!(room_unplanned_clips("x"), "[render-while-capturing] x");
    }

    /// A batch without the hook DLL names the file, the folder and the fix
    /// for the kind of build.
    #[test]
    fn the_missing_hook_dll_refusal_names_the_file_the_folder_and_the_fix() {
        let installed = hook_dll_missing(
            "dodstudio_goldsrc_hooks.dll",
            "C:/Studio/goldsrc-hooks",
            false,
        );
        assert_eq!(
            installed,
            "DoD Studio's hook DLL, dodstudio_goldsrc_hooks.dll, isn't in C:/Studio/goldsrc-hooks, and DoD Studio doesn't capture without it: clips would miss its fixes to the game. Run the DoD Studio installer again to put it back, or, if your antivirus moved it to quarantine and your installer came from the Releases page, restore it from your antivirus's quarantine."
        );
        let dev = hook_dll_missing("dodstudio_goldsrc_hooks.dll", "D:/repo/target", true);
        assert!(dev.contains("isn't in D:/repo/target"));
        assert!(dev.ends_with(
            "Build it with cargo build -p goldsrc-hooks --release --target i686-pc-windows-msvc --lib, then pick it in Configuration > Paths > GoldSrc Hooks DLL."
        ));
    }

    #[test]
    fn cancel_and_refusal_lines_keep_their_wording() {
        assert_eq!(
            cancel_requested(true),
            "[capture] Cancel requested (is_running=true)"
        );
        assert_eq!(
            batch_refused("no room"),
            "**Capture batch refused:** no room"
        );
    }

    #[test]
    fn the_partial_takes_note_counts_them() {
        assert_eq!(
            room_partial_takes_note("3.0 GB", 1),
            " (3.0 GB of the drive is 1 partial take kept for you to check, which Studio never deletes)"
        );
        assert_eq!(
            room_partial_takes_note("3.0 GB", 2),
            " (3.0 GB of the drive is 2 partial takes kept for you to check, which Studio never deletes)"
        );
    }
}
