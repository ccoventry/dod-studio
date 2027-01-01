// messages/render.rs
// Activity-log lines of the render pipeline's export-drive reservations,
// frame-rate choice, stopping on Studio's way out and segmented renders
// (`hlcr/renderer.rs`) (#237, #1439, #1451), and why a render was refused or
// failed, as its row says it.

use std::fmt::{Debug, Display};

use crate::hlcr::config::RenderColours;
use crate::hlcr::kill_times::NoKillTimes;
use crate::hlcr::take_meta::StopsShort;
use crate::utils::plural::{counted, plural};

const GB: f64 = 1024.0 * 1024.0 * 1024.0;

/// A job's reservation on an export drive was given back.
pub fn reservation_released(
    job_id: impl Display,
    amount: u64,
    dir: impl Debug,
    remaining: u64,
) -> String {
    format!(
        "[render-reservation] job {job_id} released {:.2} GB on {dir:?} ({:.2} GB still reserved by other jobs)",
        amount as f64 / GB,
        remaining as f64 / GB,
    )
}

/// Why a render with no export folder is refused. Studio's Render button says
/// the same before it gets that far.
pub const NO_EXPORT_FOLDER: &str =
    "Not rendered: there is no export folder. Add one in Configuration → Render Settings.";

pub fn output_folder_not_made(dir: impl Display, err: impl Display) -> String {
    format!("Failed to create output folder {dir}: {err}")
}

pub const CANCELLED: &str = "Cancelled by user";

/// Source Copy's video is gone.
pub fn source_video_not_found(video: impl Display) -> String {
    format!("Source video not found: {video}")
}

pub fn source_copy_failed(err: impl Display) -> String {
    format!("Failed to copy source video to export pool: {err}")
}

/// A drive's free bytes for [`reservation_made`].
pub fn live_free(free: Option<u64>) -> String {
    free.map_or("unknown".to_string(), |free| {
        format!("{:.2} GB", free as f64 / GB)
    })
}

/// A job goes past an export folder that can't be reached.
pub fn export_folder_not_connected(job_id: impl Display, dir: impl Display) -> String {
    format!(
        "[render] job {job_id}: {dir} can't be reached (its drive may not be connected), so it is passed over"
    )
}

/// A job claimed room on an export drive.
pub fn reservation_made(
    job_id: impl Display,
    estimate: u64,
    dir: impl Debug,
    already_reserved: u64,
    live_free_text: impl Display,
) -> String {
    format!(
        "[render-reservation] job {job_id} reserved {:.2} GB on {dir:?} (already had {:.2} GB reserved by other jobs, {live_free_text} live free)",
        estimate as f64 / GB,
        already_reserved as f64 / GB,
    )
}

/// Which frame rate the job reads its frames at, and where that came from.
pub fn render_fps(job_id: impl Display, fps_used: u32, source: impl Display) -> String {
    format!("[render-fps] job {job_id} — reading the frames at {fps_used} fps, {source}")
}

/// The kill times that go with the job's video, or why it gets none (part of
/// #2067).
pub fn kill_times(job_id: impl Display, kills: &Result<String, NoKillTimes>) -> String {
    let what = match kills {
        Ok(text) => match crate::hlcr::kill_times::count(text) {
            1 => "1 kill time goes with the video".to_string(),
            n => format!("{n} kill times go with the video"),
        },
        Err(why) => format!("the video gets no kill times: {}", no_kill_times(*why)),
    };
    format!("[render] job {job_id}: {what}")
}

/// A video's kill times could not be kept in app data (`kill_list`, part of
/// #2067): its file can't hold them, so a VEGAS script finds none for it.
pub fn kill_times_not_kept(video: impl Display, error: impl Display) -> String {
    format!(
        "[kill-times] couldn't keep the kill times of {video}: {error}; no kill markers for it in VEGAS"
    )
}

/// How many of an OBS batch's videos had their kill times kept in app data,
/// for clips edited straight from their take folders.
pub fn kill_times_kept_for_obs(kept: usize, videos: usize) -> String {
    let videos = match videos {
        1 => "1 video".to_string(),
        n => format!("{n} videos"),
    };
    format!("[kill-times] this OBS batch left {videos}, {kept} with kill times kept")
}

/// One of an OBS batch's videos has no kill times, and why.
pub fn no_kill_times_for_obs(video: impl Display, why: NoKillTimes) -> String {
    format!("[kill-times] none for {video}: {}", no_kill_times(why))
}

/// A patched OBS batch: OBS's start isn't exact enough to place its kills.
pub fn kill_times_dropped_for_patched_obs(clips: usize) -> String {
    let clips = match clips {
        1 => "1 clip gets".to_string(),
        n => format!("{n} clips get"),
    };
    format!(
        "[kill-times] {clips} no kill times: in a patched batch the game doesn't wait for OBS to record"
    )
}

/// A take rendered while its batch runs could not have its plan saved first.
pub fn plan_not_noted(take_folder: impl Display, error: impl Display) -> String {
    format!(
        "[kill-times] couldn't save what the take at {take_folder} was planned to hold: {error}; its video gets no kill times"
    )
}

fn no_kill_times(why: NoKillTimes) -> &'static str {
    match why {
        NoKillTimes::NotSaved => "the take has none saved, or it came up short",
        NoKillTimes::LengthOff => "the take is not as long as planned",
        NoKillTimes::GameFroze => "the game froze while OBS recorded it",
        NoKillTimes::LeadOff => "OBS may have started recording it earlier or later than planned",
        NoKillTimes::NoneInVideo => "every kill falls outside the take",
        NoKillTimes::SpeedChanged => {
            "the take's commands change the game's speed (sys_timescale or dem_speed)"
        }
        NoKillTimes::Retimed => "the Custom codec's arguments cut or retime the video",
    }
}

/// A take with no sound renders with a silent track (#2300).
pub fn rendering_with_silent_track(job_id: impl Display, take_folder: impl Display) -> String {
    format!(
        "[render] job {job_id} — the take at {take_folder} has no sound (the game's sound export was off), so the clip gets a silent sound track"
    )
}

/// The colours the job's video is written in, as Configuration > Render's
/// "Colours" had them when it started (#2128).
pub fn render_colours(job_id: impl Display, colours: RenderColours) -> String {
    format!("[render] job {job_id}: colours {}", colours_name(colours))
}

/// A "Colours" choice (#2128) as the activity log names it.
pub fn colours_name(colours: RenderColours) -> &'static str {
    match colours {
        RenderColours::Bt709 => "BT.709",
        RenderColours::Untagged => "as in older versions (BT.601, no tags)",
    }
}

/// FFmpeg couldn't be asked whether it can take the chroma location tag off
/// the take's frames, so the render runs without that step (#1680).
pub fn chroma_tag_not_checked(job_id: impl Display, why: impl Display) -> String {
    format!(
        "[render] job {job_id}: couldn't ask FFmpeg about its setparams filter ({why}). On FFmpeg 9.1 an x264 take's colours may come out slightly different"
    )
}

/// A Custom render of a video take has a filter of its own, so Studio adds
/// none and the chroma location tag stays on the take's frames (#1680).
pub fn chroma_tag_left_to_own_filter(job_id: impl Display) -> String {
    format!(
        "[render] job {job_id}: the custom FFmpeg arguments have a filter of their own, so Studio adds none. On FFmpeg 9.1 an x264 take's colours may come out slightly different; there, starting the picture's own filter with setparams=chroma_location=unspecified keeps them the same"
    )
}

/// Why asking FFmpeg something was given up.
pub fn ffmpeg_did_not_answer(limit: std::time::Duration) -> String {
    format!("no answer in {} s", limit.as_secs())
}

/// Why a render is refused when no export folder has room for it: `needed`
/// is the job's estimate plus the usual safety margin; `unconnected` is how
/// many more folders were passed over as their drive isn't connected; `note` is
/// added after (the Windows-drive note, #1430, or nothing).
pub fn no_export_folder_with_room(
    folders: usize,
    unconnected: usize,
    needed: u64,
    note: impl Display,
) -> String {
    let and_unconnected = match unconnected {
        0 => String::new(),
        1 => ", and 1 more isn't connected".to_string(),
        n => format!(", and {n} more aren't connected"),
    };
    format!(
        "Not rendered: every export folder ({folders}) has less than {:.1} GB free once the other renders running now are counted{and_unconnected}. Free some space or add another export folder in Configuration → Render Settings.{note}",
        needed as f64 / GB
    )
}

pub const FPS_FROM_TAKE: &str = "the rate the take was captured at";

/// The rate the job was queued with, for a take whose own file has none: its
/// batch's capture rate where Studio knows it (#2010), else the setting's.
pub fn fps_from_row(take_folder: impl Display) -> String {
    format!(
        "the rate its row shows: its batch's capture rate if known, else Render Settings' Source FPS (the take's own file doesn't say what it was captured at; {take_folder})"
    )
}

/// A clip name cut at render time to keep its path within Windows' limit in
/// an export folder longer than the ones it was cut for when queued (#1430).
pub fn clip_name_shortened(name: &str, folder: impl Display) -> String {
    format!(
        "[render] Clip name \"{name}\" shortened to fit the path limit in {folder}, an export folder longer than the ones it was named for"
    )
}

/// A render's FFmpeg could not be tied to Studio's job object (#1439): it
/// would outlive a Studio that exits while it runs.
pub fn not_tied_to_studio(job_id: impl Display, err: impl Display) -> String {
    format!(
        "[render] job {job_id}: FFmpeg could not be set to end with DoD Studio ({err}); closing DoD Studio while it runs may leave it running"
    )
}

/// Why a finished render kept its partial name.
pub fn rename_failed(partial: impl Display, out_file: impl Display, err: impl Display) -> String {
    format!("Rendered, but could not rename {partial} to {out_file}: {err}")
}

/// Studio's way out could not end the FFmpegs in its job (renders, combines,
/// take checks, the OBS benchmark: #1496).
pub fn exit_stop_failed(err: impl Display) -> String {
    format!("[exit] DoD Studio is closing: could not stop the FFmpegs it started: {err}")
}

/// Studio's way out stopped `renders` renders and `combines` combines and
/// removed `removed` of their unfinished files (one not written yet has none
/// to remove).
pub fn exit_renders_stopped(
    renders: usize,
    combines: usize,
    removed: usize,
    took: std::time::Duration,
) -> String {
    format!(
        "[exit] DoD Studio is closing: stopped {renders} running {} and {} and removed {} in {} ms",
        plural(renders, "render", "renders"),
        counted(combines, "combine", "combines"),
        counted(removed, "unfinished file", "unfinished files"),
        took.as_millis()
    )
}

/// A render took a name whose unfinished file a render that never finished
/// left behind (#1439): it is written over.
pub fn leftover_partial_replaced(partial: impl Display) -> String {
    format!("[render] {partial} was left by a render that never finished: writing over it")
}

/// A render was cancelled or failed, and its unfinished file is still there.
pub fn partial_not_removed(partial: impl Display, err: impl Display) -> String {
    format!("[render] could not remove the unfinished file {partial}: {err}")
}

/// An unfinished render or combine file Studio's way out could not remove.
pub fn exit_partial_left(path: impl Display, err: impl Display) -> String {
    format!("[exit] DoD Studio is closing: could not remove the unfinished file {path}: {err}")
}

/// A render cut into segments (#1451) started: how many, how long each, the
/// FFmpeg threads its first segment takes (each segment recounts them,
/// #1512), where they are kept until joined, and `reused`
/// ([`segments_reused`], or nothing).
pub fn segments_started(
    job_id: impl Display,
    segments: usize,
    segment_frames: usize,
    threads: usize,
    dir: impl Display,
    reused: impl Display,
) -> String {
    format!(
        "[render] job {job_id}: rendering in {segments} segments of {segment_frames} frames with {threads} FFmpeg threads (recounted as each segment starts), kept in {dir} until they are joined{reused}"
    )
}

/// The segments a stopped render finished, which this one keeps.
pub fn segments_reused(ranges: &str, count: usize, total: usize) -> String {
    format!(
        "; reusing {} {ranges} ({count} of {total}) finished by a render that was stopped",
        plural(count, "segment", "segments")
    )
}

/// A segmented render's segments were joined into its clip.
pub fn segments_joined(job_id: impl Display, segments: usize, took: std::time::Duration) -> String {
    format!(
        "[render] job {job_id}: joined {segments} segments into the clip in {} ms",
        took.as_millis()
    )
}

/// Why a segmented render's finished segments were removed without a clip.
pub const SEGMENTS_CANCELLED: &str = "the render was cancelled";
pub const SEGMENTS_FAILED: &str = "the render failed";
pub const SEGMENTS_SHORT: &str = "a segment came out short, so the take renders in one piece";

/// A segment came out with fewer frames than it was cut for: the take's
/// pictures or sound end early there, which one piece trims to as it always
/// did (`number` counts from 1).
pub fn segment_short(
    job_id: impl Display,
    number: usize,
    frames: usize,
    expected: usize,
) -> String {
    format!(
        "[render] job {job_id}: segment {number} came out with {frames} of its {expected} frames (the take ends early there); rendering it in one piece"
    )
}

/// How many of FFmpeg's last lines [`stops_short`] quotes: it prints its
/// reason last, and a damaged take can print one a frame.
const STOPS_SHORT_LOG_LINES: usize = 3;

/// A finished video stops before its take does: the take could not be read
/// further. `ffmpeg_log` is what FFmpeg printed, `None` when it said nothing
/// (an empty frame file).
pub fn stops_short(
    job_id: impl Display,
    take_folder: impl Display,
    short: StopsShort,
    ffmpeg_log: Option<&str>,
) -> String {
    let lines: Vec<&str> = ffmpeg_log
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let said = match &lines[lines.len().saturating_sub(STOPS_SHORT_LOG_LINES)..] {
        [] => "FFmpeg gave no reason".to_string(),
        last => format!("FFmpeg said: {}", last.join(" / ")),
    };
    format!(
        "[render] job {job_id}: the video stops at frame {} of {}: the take can't be read further. The video is kept, and take cleanup leaves the take alone ({take_folder}). {said}",
        short.frames, short.of
    )
}

/// How many of FFmpeg's lines [`quoted_complaints`] keeps: they say what is
/// wrong with a frame, not which one, and a damaged take prints some for each.
const COMPLAINT_LINES: usize = 3;

/// The first lines of `ffmpeg_log` on one line, for a render that went well all
/// the same. The log can be the end of a longer one, so what isn't quoted isn't
/// counted. `None` when it holds no words.
fn quoted_complaints(ffmpeg_log: &str) -> Option<String> {
    let lines: Vec<&str> = ffmpeg_log
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let quoted = &lines[..lines.len().min(COMPLAINT_LINES)];
    if quoted.is_empty() {
        return None;
    }
    let more = if lines.len() > quoted.len() {
        " / and more"
    } else {
        ""
    };
    Some(format!("{}{more}", quoted.join(" / ")))
}

/// A video that has all its frames, though FFmpeg printed `ffmpeg_log` on the
/// way; `segment` is the segment's number and first frame when it was making
/// one, which is the only place in the take there is. `None` when the log holds
/// no words.
pub fn ffmpeg_complained(
    job_id: impl Display,
    take_folder: impl Display,
    segment: Option<(usize, usize)>,
    ffmpeg_log: &str,
) -> Option<String> {
    let said = quoted_complaints(ffmpeg_log)?;
    let place = segment.map_or(String::new(), |(index, first_frame)| {
        format!(" in segment {index}, which starts at frame {first_frame}")
    });
    Some(format!(
        "[render] job {job_id}: FFmpeg went on to the end but reported errors{place}. Where it couldn't read a frame of the take, the video shows the frame before it, or leaves out one at the very start or end ({take_folder}). FFmpeg said: {said}"
    ))
}

/// A video nobody can count (its take's length can't be read, or custom
/// arguments may have changed it) for which FFmpeg printed `ffmpeg_log`. `None`
/// when the log holds no words.
pub fn may_stop_short(
    job_id: impl Display,
    take_folder: impl Display,
    ffmpeg_log: &str,
) -> Option<String> {
    let said = quoted_complaints(ffmpeg_log)?;
    Some(format!(
        "[render] job {job_id}: FFmpeg went on to the end but reported errors, and this take's length can't be checked against the video's, so the video may stop early. The video is kept, and take cleanup leaves the take alone ({take_folder}). FFmpeg said: {said}"
    ))
}

/// The segments' join went through, though FFmpeg printed `ffmpeg_log` on the
/// way. `None` when the log holds no words.
pub fn join_complained(
    job_id: impl Display,
    take_folder: impl Display,
    ffmpeg_log: &str,
) -> Option<String> {
    let said = quoted_complaints(ffmpeg_log)?;
    Some(format!(
        "[render] job {job_id}: FFmpeg joined the segments but reported errors on the way ({take_folder}). FFmpeg said: {said}"
    ))
}

/// A segmented render that ended without its clip removed its segments.
pub fn segments_removed(job_id: impl Display, removed: usize, why: &str) -> String {
    format!(
        "[render] job {job_id}: removed {}: {why}",
        counted(removed, "finished segment", "finished segments")
    )
}

/// Whose segments a sweep removed, for [`leftover_segments_removed`].
pub const LEFTOVER_OTHER_SETTINGS: &str = "a render of this take with other settings";
pub const LEFTOVER_OTHER_FOLDER: &str = "a stopped render of this take in another export folder (this render's room is in a different one)";
pub const LEFTOVER_TAKE_GONE: &str = "a take that is no longer there";
pub const LEFTOVER_ONE_PIECE: &str =
    "a stopped render of this take, which is now rendering in one piece";

/// Segments no render will join, thrown away: `why` is whose they were.
pub fn leftover_segments_removed(dir: impl Display, why: &str) -> String {
    format!("[render] removed the segments of {why}: {dir}")
}

/// No export folder has room for a segmented render's segments and clip
/// together, so it renders in one piece, which needs room for the clip only.
pub fn segments_no_room(job_id: impl Display, segmented: u64) -> String {
    format!(
        "[render] job {job_id}: no export folder has {:.2} GB free for the segments and the clip together; rendering it in one piece",
        segmented as f64 / GB
    )
}

/// No export folder's path is short enough for a segment folder of at most
/// `max_units` characters (Windows' path limits), so the render runs whole.
pub fn segments_path_too_long(job_id: impl Display, max_units: usize) -> String {
    format!(
        "[render] job {job_id}: every export folder's path is too long for a segment folder (at most {max_units} characters in all); rendering it in one piece"
    )
}

/// The Render tab row's speed cell while the segments are joined.
pub fn joining_segments(count: usize) -> String {
    format!("Joining {count} segments")
}

/// A segmented render's FFmpeg threads changed between its segments as
/// other renders started or finished (#1512): the first segment's `first`
/// threads, then each change as (segment counted from 1, threads), over
/// `segments` segments: `5 → 8 at segment 2, → 16 at segment 4 of 30`.
pub fn segment_threads_changed(
    job_id: impl Display,
    first: usize,
    changes: &[(usize, usize)],
    segments: usize,
) -> String {
    let steps: Vec<String> = changes
        .iter()
        .map(|(segment, threads)| format!("→ {threads} at segment {segment}"))
        .collect();
    format!(
        "[render] job {job_id}: FFmpeg threads went {first} {} of {segments}",
        steps.join(", ")
    )
}

/// The Render tab row's speed cell once a segmented render is done (#1512):
/// the whole render's frames a second and its speed against the take's
/// rate, in the form FFmpeg's own `fps` and `speed` take while it runs.
pub fn whole_render_speed(fps: f64, speed: f64) -> String {
    format!("{fps:.2} fps ({}x)", three_significant(speed))
}

/// The Render tab row's speed cell while one FFmpeg renders it: FFmpeg's
/// own `fps=` and `speed=` as it printed them. FFmpeg says 0 frames a second
/// for its first second, whatever it did in it, so once it gives a speed that 0
/// is left out: a shorter render ends on it.
pub fn ffmpeg_speed(fps: &str, speed: &str) -> String {
    let is_above_zero = |text: &str| text.trim().parse::<f64>().is_ok_and(|n| n > 0.0);
    if !is_above_zero(fps) && is_above_zero(speed.trim_end_matches('x')) {
        return speed.to_string();
    }
    format!("{fps} fps ({speed})")
}

/// The Render tab row's speed cell while `count` of a render's segments run
/// at once (#1512): their FFmpegs' frames a second and speeds added up.
pub fn segments_at_once_speed(fps: f64, speed: f64, count: usize) -> String {
    let fps = format!("{fps:.1}");
    let fps = fps.strip_suffix(".0").unwrap_or(&fps);
    format!(
        "{}, {count} {} at once",
        ffmpeg_speed(fps, &format!("{}x", three_significant(speed))),
        plural(count, "segment", "segments")
    )
}

/// A segmented render now runs `count` of its segments at once, the most so
/// far, on runners no queued render needed (#1512); `left` segments were not
/// started yet.
pub fn segments_at_once(job_id: impl Display, count: usize, left: usize) -> String {
    format!(
        "[render] job {job_id}: {count} segments at once on free render runners ({left} not started yet)"
    )
}

/// A segmented render stopped `count` of its extra segments to give their
/// runners back: a render is queued, the cap fell, or a capture records
/// (#1698); they are rendered again later.
pub fn segments_given_back(job_id: impl Display, count: usize) -> String {
    format!(
        "[render] job {job_id}: stopped {} to give {} back (a render queued, a lower cap or a capture recording); {} again later",
        counted(count, "extra segment", "extra segments"),
        plural(count, "its runner", "their runners"),
        plural(count, "it renders", "they render")
    )
}

/// A segmented render stopped with segments still to render, and neither
/// Cancel nor a segment says why (#1512 review): its finished segments are
/// kept for a resume.
pub const SEGMENTS_STOPPED_UNEXPLAINED: &str = "The render stopped before every segment was rendered, for no reason it could tell. Its finished segments are kept: Retry carries on from them.";

/// `speed` to three significant figures without trailing zeros, as
/// FFmpeg's `%.3g` prints its `speed=` for the range a render reaches.
fn three_significant(speed: f64) -> String {
    if !speed.is_finite() || speed <= 0.0 {
        return "0".to_string();
    }
    let decimals = (2 - speed.log10().floor() as i32).max(0) as usize;
    let text = format!("{speed:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

/// Why a join that FFmpeg finished without an error is no clip: it holds
/// fewer frames than the segments did when each was counted, so one was
/// damaged on the disk since. The segments are removed with it, so the next
/// render of the take starts afresh.
pub fn join_short(frames: usize, total: usize) -> String {
    format!(
        "Joining the segments gave {frames} of the take's {total} frames: a segment was damaged on the disk. The segments were removed; render the take again to render it afresh."
    )
}

/// Neither the joined clip's header nor FFmpeg said how many frames it
/// holds, so the clip is kept unchecked.
pub fn join_uncounted(job_id: impl Display) -> String {
    format!("[render] job {job_id}: could not count the joined clip's frames; keeping it unchecked")
}

/// A render batch's first line, logged once as it starts: which FFmpeg it
/// runs (`banner` is the first line of its `-version`), so a user's log shows
/// the build if a join ever fails, and whether "Resumable renders" is on
/// (#1451).
pub fn render_batch_start(banner: &str, path: impl Display, resumable: bool) -> String {
    format!(
        "[render] Rendering with FFmpeg {banner} ({path}); resumable renders {}",
        on_off(resumable)
    )
}

/// "on" or "off", for a setting in a log line.
fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// Why the batch's first line can't name FFmpeg, when none is found for the
/// setting.
pub const NO_FFMPEG_FOUND: &str = "not found";

/// A render's refusal when the FFmpeg path in its settings is no file (and
/// no other FFmpeg stood in for it, #1658).
pub fn ffmpeg_not_found_at(path: impl Display) -> String {
    format!("FFmpeg not found at: {path}. Pick it again in Configuration > Paths.")
}

/// [`render_batch_start`] when the FFmpeg version could not be read; the
/// batch goes ahead.
pub fn render_batch_start_unread(configured: &str, why: impl Display, resumable: bool) -> String {
    format!(
        "[render] could not read the version of the FFmpeg this batch renders with ({configured}): {why}; resumable renders {}",
        on_off(resumable)
    )
}

/// A segmented render's join failed: the activity log's line.
pub fn join_failed(job_id: impl Display, message: &str) -> String {
    format!("[render] job {job_id}: joining the segments failed: {message}")
}

/// Segments that could not be removed.
pub fn segments_left(dir: impl Display, err: impl Display) -> String {
    format!("[render] could not remove the render segments in {dir}: {err}")
}

/// Another render of this take and stream with the same settings holds its
/// segment folder (or a clean-up of old segments is removing it), so this
/// one runs whole.
pub fn segments_busy(job_id: impl Display) -> String {
    format!(
        "[render] job {job_id}: another render of this take with the same settings, or a clean-up of old segments, is using its segment folder; rendering it in one piece"
    )
}

/// The segment folder could not be made, so the render runs whole.
pub fn segments_folder_failed(
    job_id: impl Display,
    dir: impl Display,
    err: impl Display,
) -> String {
    format!(
        "[render] job {job_id}: could not make the segment folder {dir} ({err}); rendering it in one piece"
    )
}

/// Why a segmented render failed before its join.
pub fn join_list_failed(list: impl Display, err: impl Display) -> String {
    format!("Rendered every segment, but could not write the list to join them, {list}: {err}")
}

/// The take's folder is gone.
pub fn take_folder_not_found(folder: impl Display) -> String {
    format!("Take folder not found: {folder}")
}

/// The take's `sound.wav` is gone.
pub fn audio_file_not_found(path: impl Display) -> String {
    format!("Audio file not found: {path}")
}

/// A HUD/alpha composite has no sound of its own.
pub fn hud_needs_separate_audio() -> String {
    "HUD/alpha clips need a separate audio track (sound.wav), but this take has none.".to_string()
}

/// Neither a wav nor a video with sound to render from.
pub fn no_audio_source() -> String {
    "No audio source for this take: no sound.wav and no audio-bearing video.".to_string()
}

/// "Skip (keep original)" on a HUD/alpha clip.
pub fn skip_not_for_hud() -> String {
    "Skip (keep original) isn't available for HUD/alpha clips \u{2014} pick a codec to render them."
        .to_string()
}

/// "Skip (keep original)" on a take with its own audio track.
pub fn skip_not_with_separate_audio() -> String {
    "Skip (keep original) isn't available for a take with its own separate audio track \u{2014} pick a codec to render it."
        .to_string()
}

/// "Skip (keep original)" on a take with no sound (#2300): the copy would
/// have no sound track, where a render adds a silent one.
pub fn skip_not_without_sound() -> String {
    "Skip (keep original) isn't available for a take with no sound \u{2014} pick a codec to render it with a silent track."
        .to_string()
}

/// "Skip (keep original)" on a take with no captured video.
pub fn skip_needs_video() -> String {
    "Skip (keep original) requires a captured video file, but this take has none.".to_string()
}

/// FFmpeg is not on the path and no custom path is set.
pub fn ffmpeg_not_installed() -> String {
    "FFmpeg not found. Please install FFmpeg or set a custom path in Settings.".to_string()
}

/// FFmpeg exists but could not be started.
pub fn ffmpeg_would_not_start(err: impl Display) -> String {
    format!("Failed to spawn FFmpeg process: {err}")
}

/// FFmpeg ran and exited with an error.
pub fn ffmpeg_failed(exit_code: &str, log: &str) -> String {
    format!("FFmpeg failed with exit code: {exit_code}. Log: {log}")
}

/// Leads a failed render's text when FFmpeg says an NVENC encoder could not
/// start on this PC (#1853).
pub fn nvenc_unavailable() -> String {
    "This codec needs an NVIDIA graphics card that supports it: pick ProRes or H.264 (Software) instead.".to_string()
}

/// Leads a failed NVENC render's text when the card had no free encoder
/// session (too many NVENC encodes at once, #1853).
pub fn nvenc_sessions_full() -> String {
    "The graphics card has no free NVENC encoder session: lower Max Concurrent Renders, or close other programs using the encoder (OBS), then retry.".to_string()
}

/// Leads a failed NVENC render's text when the card's encoder refused this
/// clip with this codec: no support for it, or a frame too big for it (#1853).
pub fn nvenc_cannot_encode() -> String {
    "The graphics card's NVENC encoder cannot encode this clip with this codec (the card does not support it, or the frame is too big for it): pick HEVC (NVENC), ProRes or H.264 (Software).".to_string()
}

/// Leads a failed render's text when the codec can't store a picture with an
/// odd number of pixels across, or for H.264 (Software) down. The two named
/// take any odd size. VEGAS 21 opened an odd-sized `.avi` of the RGB one
/// (#2273); it imports no DNxHR `.mov` (docs/intermediate_codec_comparison.md).
/// A retry keeps the row's codec, so the row has to go and come back with a
/// scan.
pub fn codec_needs_even_size(codec: &str, width: u32, height: u32) -> String {
    format!(
        "This take is {width}x{height}, and {codec} can't store a picture with an odd size like that. Remove this row, pick Uncompressed RGB (big files), then press Scan for Takes: Retry keeps the codec. DNxHR HQ takes this size too, but VEGAS 21 can't open it."
    )
}

/// FFmpeg's end could not be awaited.
pub fn ffmpeg_wait_failed(err: impl Display) -> String {
    format!("Failed to wait for FFmpeg: {err}")
}

/// A source-copy job reached the FFmpeg codec path, which it never should.
pub fn source_copy_reached_codec_path() -> String {
    "Internal error: SourceCopy reached the FFmpeg codec path.".to_string()
}

/// The custom codec has no arguments to run.
pub fn custom_codec_needs_arguments() -> String {
    "Custom codec selected but no FFmpeg arguments were entered.".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder that isn't connected is only spoken of when there is one.
    #[test]
    fn a_full_export_folder_isnt_said_to_be_unplugged() {
        let refusal = |unconnected| no_export_folder_with_room(1, unconnected, GB as u64, "");
        assert!(refusal(0).contains("(1) has less than 1.0 GB free"));
        assert!(!refusal(0).contains("connected"), "{}", refusal(0));
        assert!(refusal(1).contains("counted, and 1 more isn't connected. Free"));
        assert!(refusal(2).contains("counted, and 2 more aren't connected. Free"));
    }

    #[test]
    fn render_lines_keep_their_wording() {
        let gb = 1024 * 1024 * 1024;
        assert_eq!(
            reservation_released("j1", gb, "D:/x", 2 * gb),
            "[render-reservation] job j1 released 1.00 GB on \"D:/x\" (2.00 GB still reserved by other jobs)"
        );
        assert_eq!(
            reservation_made("j1", gb, "D:/x", 0, "unknown"),
            "[render-reservation] job j1 reserved 1.00 GB on \"D:/x\" (already had 0.00 GB reserved by other jobs, unknown live free)"
        );
        assert_eq!(
            render_fps("j1", 60, FPS_FROM_TAKE),
            "[render-fps] job j1 — reading the frames at 60 fps, the rate the take was captured at"
        );
        assert_eq!(
            fps_from_row("D:/t"),
            "the rate its row shows: its batch's capture rate if known, else Render Settings' Source FPS (the take's own file doesn't say what it was captured at; D:/t)"
        );
    }

    #[test]
    fn an_obs_batch_counts_its_videos_and_clips_in_words_that_fit() {
        assert_eq!(
            kill_times_kept_for_obs(1, 1),
            "[kill-times] this OBS batch left 1 video, 1 with kill times kept"
        );
        assert_eq!(
            kill_times_kept_for_obs(1, 2),
            "[kill-times] this OBS batch left 2 videos, 1 with kill times kept"
        );
        assert!(kill_times_dropped_for_patched_obs(1).contains(" 1 clip gets no kill times"));
        assert!(kill_times_dropped_for_patched_obs(2).contains(" 2 clips get no kill times"));
    }

    #[test]
    fn a_job_says_how_many_kill_times_it_has_or_why_none() {
        assert_eq!(
            kill_times("j1", &Ok("v1/9.000/1.000,hs,/2.000,,".to_string())),
            "[render] job j1: 2 kill times go with the video"
        );
        assert_eq!(
            kill_times("j1", &Ok("v1//1.000,,".to_string())),
            "[render] job j1: 1 kill time goes with the video"
        );
        assert_eq!(
            kill_times("j1", &Err(NoKillTimes::LengthOff)),
            "[render] job j1: the video gets no kill times: the take is not as long as planned"
        );
    }

    #[test]
    fn a_video_that_stops_short_says_where_and_why() {
        let short = StopsShort {
            frames: 70,
            of: 120,
        };
        let line = stops_short(
            "7",
            "D:/t/take0000",
            short,
            Some("a\nb\n\nc\nd: I/O error\n"),
        );
        assert!(
            line.contains("the video stops at frame 70 of 120: the take can't be read further"),
            "{line}"
        );
        assert!(
            line.ends_with("FFmpeg said: b / c / d: I/O error"),
            "{line}"
        );
        let line = stops_short("7", "D:/t/take0000", short, None);
        assert!(line.ends_with("FFmpeg gave no reason"), "{line}");
    }

    #[test]
    fn what_ffmpeg_printed_in_a_whole_render_is_quoted() {
        let said = |segment, log| ffmpeg_complained("7", "D:/t/take0000", segment, log);
        assert_eq!(said(None, " \n\n"), None);
        let one = said(None, "bad magic number\n").unwrap();
        assert!(one.contains("(D:/t/take0000)"), "{one}");
        assert!(one.ends_with("FFmpeg said: bad magic number"), "{one}");
        assert!(!one.contains("segment"), "{one}");
        let four = said(Some((3, 9000)), "a\nb\nc\nd").unwrap();
        assert!(
            four.ends_with("FFmpeg said: a / b / c / and more"),
            "{four}"
        );
        assert!(
            four.contains("in segment 3, which starts at frame 9000"),
            "{four}"
        );
    }

    #[test]
    fn a_join_quotes_what_ffmpeg_printed_and_says_nothing_of_the_takes_frames() {
        let said = |log| join_complained("7", "D:/t/take0000", log);
        assert_eq!(said(" \n"), None);
        assert_eq!(
            said("bad dts\n").unwrap(),
            "[render] job 7: FFmpeg joined the segments but reported errors on the way (D:/t/take0000). FFmpeg said: bad dts"
        );
        assert!(
            said("a\nb\nc\nd")
                .unwrap()
                .ends_with("a / b / c / and more")
        );
    }

    /// FFmpeg's last figures for a render of under a second.
    #[test]
    fn a_speed_without_a_frame_rate_leaves_the_rate_out() {
        assert_eq!(ffmpeg_speed("0.00", "3.7x"), "3.7x");
        assert_eq!(ffmpeg_speed("90.5", "0.3x"), "90.5 fps (0.3x)");
        assert_eq!(ffmpeg_speed("0", "0x"), "0 fps (0x)");
        assert_eq!(
            segments_at_once_speed(0.0, 3.2, 2),
            "3.2x, 2 segments at once"
        );
    }

    #[test]
    fn a_short_join_says_how_many_frames_it_got() {
        assert_eq!(
            join_short(300, 1000),
            "Joining the segments gave 300 of the take's 1000 frames: a segment was damaged on the disk. The segments were removed; render the take again to render it afresh."
        );
    }
}
