// messages/render.rs
// Activity-log lines of the render queue (`render_manager.rs`) and the render
// history's helpers (`capture_history_manager.rs`, `render_autosave.rs`)
// (#237).

use crate::render_log_stats::{BatchTotals, RenderStats};
use native::hlcr::config::RenderColours;
use native::messages::render::colours_name;
use native::utils::plural::{counted, plural};
use std::fmt::{Debug, Display};

/// A lookup of rendered videos that had to search the export folders.
pub fn videos_located(total: usize, moved: usize, missing: usize, ms: u128) -> String {
    format!(
        "[render-locate] {total} rendered {}: {moved} found again in the export folders, {missing} missing ({ms} ms)",
        plural(total, "video", "videos")
    )
}

pub fn video_played(path: &str) -> String {
    format!("[play-video] opened {path} in the PC's player")
}

pub fn video_not_played(path: &str, err: impl Display) -> String {
    format!("[play-video] couldn't open {path}: {err}")
}

pub fn not_a_video(path: impl Display) -> String {
    format!("{path} isn't a video Studio renders")
}

pub fn autosave_write_failed(err: impl Display) -> String {
    format!("[render_autosave] Failed to write lockfile: {err}")
}

pub fn recovery_unreadable(err: impl Display) -> String {
    format!("[render_autosave] The saved render batch can't be offered for recovery: {err}")
}

pub const AUTOSAVE_ANOTHER_STUDIOS: &str = "[render_autosave] Another DoD Studio's render batch, still rendering or left unfinished, is in the recovery file, so this one's batch isn't saved for recovery";

pub const RECOVERY_NOT_OFFERED: &str = "[render_autosave] The saved render batch is another open DoD Studio's: not offered for recovery here";

pub const RECOVERED_ELSEWHERE: &str = "Another open DoD Studio has this render batch now.";

pub const RECOVERY_GONE: &str =
    "This render batch is gone: another DoD Studio recovered or discarded it.";

pub fn autosave_read_failed(path: impl Display, err: impl Display) -> String {
    format!("Couldn't read {path}: {err}")
}

pub fn autosave_parse_failed(path: impl Display, err: impl Display) -> String {
    format!("Couldn't parse {path}: {err}")
}

pub fn recover_gap(gap: impl Display) -> String {
    format!("[render] recover_render_batch: {gap}")
}

/// A Recover that went through, from the status of each row it brought back:
/// how many came back in which one, left out at 0.
pub fn batch_recovered<'a>(statuses: impl Iterator<Item = &'a str>) -> String {
    const IN_WORDS: [(&str, &str); 4] = [
        ("Queued", "queued to render"),
        ("Finished", "finished"),
        ("Cancelled", "cancelled"),
        ("Error", "failed"),
    ];
    let mut counts = [0usize; IN_WORDS.len()];
    let mut rows = 0;
    for status in statuses {
        rows += 1;
        if let Some(at) = IN_WORDS.iter().position(|(known, _)| *known == status) {
            counts[at] += 1;
        }
    }
    let by_state: Vec<String> = IN_WORDS
        .iter()
        .zip(counts)
        .filter(|(_, count)| *count > 0)
        .map(|((_, words), count)| format!("{count} {words}"))
        .collect();
    format!(
        "[render] recover_render_batch: {} recovered ({})",
        counted(rows, "row", "rows"),
        by_state.join(", ")
    )
}

/// A Recover that brought no row back, and why.
pub fn batch_not_recovered(why: impl Display) -> String {
    format!("[render] recover_render_batch: nothing recovered: {why}")
}

pub fn history_end_not_recorded(take_folder: impl Display, error: impl Display) -> String {
    format!("[render-history] couldn't record how a render of {take_folder} ended: {error}")
}

pub fn history_start_not_recorded(take_folder: impl Display, error: impl Display) -> String {
    format!("[render-history] couldn't record the start of a render of {take_folder}: {error}")
}

/// A render's numbers for the log (#1864), each left out when unknown:
/// ` took=1m05s size=123.4MB footage=6.1s ratio=10.7x`. The ratio is render
/// time over footage length.
pub fn stats_suffix(stats: &RenderStats) -> String {
    let mut out = String::new();
    if let Some(ms) = stats.took_ms {
        out.push_str(&format!(" took={}", duration_token(ms)));
    }
    if let Some(bytes) = stats.size_bytes {
        out.push_str(&format!(" size={}", size_token(bytes)));
    }
    if let Some(ms) = stats.footage_ms {
        out.push_str(&format!(" footage={}", duration_token(ms)));
    }
    if let Some(ratio) = stats.ratio() {
        out.push_str(&format!(" ratio={}", ratio_token(ratio)));
    }
    out
}

fn duration_token(ms: u64) -> String {
    native::utils::duration_text::duration_token(ms as f64 / 1000.0)
}

/// Three decimals under 0.1 (`0.040x`), two under 1 (`0.45x`), so a fast job
/// never reads `0.0x`; one decimal from 1 up (`10.7x`).
fn ratio_token(ratio: f64) -> String {
    if ratio < 0.1 {
        format!("{ratio:.3}x")
    } else if ratio < 1.0 {
        format!("{ratio:.2}x")
    } else {
        format!("{ratio:.1}x")
    }
}

/// `912B`, `12.3KB`, `123.4MB`, `2.61GB`, `1.50TB` (1024-based, the way
/// Explorer shows it). The unit is picked after rounding, so a size just
/// under a boundary reads `1.0MB`, never `1024.0KB`.
fn size_token(bytes: u64) -> String {
    const STEP: f64 = 1024.0;
    if bytes < 1024 {
        return format!("{bytes}B");
    }
    let units = [("KB", 1), ("MB", 2), ("GB", 3), ("TB", 4)];
    let mut index = 0;
    while index + 1 < units.len() {
        let value = bytes as f64 / STEP.powi(units[index].1);
        let rounded = if index >= 2 {
            (value * 100.0).round() / 100.0
        } else {
            (value * 10.0).round() / 10.0
        };
        if rounded < STEP {
            break;
        }
        index += 1;
    }
    let (unit, power) = units[index];
    let value = bytes as f64 / STEP.powi(power);
    if power >= 3 {
        format!("{value:.2}{unit}")
    } else {
        format!("{value:.1}{unit}")
    }
}

/// The longest custom argument text one log line prints in full.
const CUSTOM_ARGS_LOG_MAX: usize = 400;

/// The user's custom FFmpeg arguments as the render reads them: split on
/// whitespace and joined by single spaces, so the same arguments typed with
/// other spacing or a line break hash the same and cannot break a log line.
fn normalized_custom_args(args: &str) -> String {
    args.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A short stable id (8 hex characters, FNV-1a) for custom arguments, so two
/// custom encodes can be told apart in the log (#1886). Hashes the user's
/// argument text, never a per-take expanded command, so every take of one
/// custom setup shares it.
pub fn custom_args_hash(args: &str) -> String {
    format!(
        "{:08x}",
        analysis::fnv1a::fnv1a32(&[normalized_custom_args(args).as_bytes()])
    )
}

/// What follows `codec=` on a take line: the codec id, and for Custom also
/// `args=<hash>` (#1886). Other codecs are unchanged, and a parser that reads
/// the first word after `codec=` still gets `custom`.
pub fn codec_label(codec_id: &str, custom_args: &str) -> String {
    if codec_id == "custom" {
        format!("custom args={}", custom_args_hash(custom_args))
    } else {
        codec_id.to_string()
    }
}

/// The line that maps a custom-arguments hash to the arguments (#1886), cut
/// to a safe length (in characters) with the full length said. Empty
/// arguments print `(empty)`.
pub fn custom_args_defined(args: &str) -> String {
    let normalized = normalized_custom_args(args);
    let total = normalized.chars().count();
    let shown: String = normalized.chars().take(CUSTOM_ARGS_LOG_MAX).collect();
    let shown = if shown.is_empty() {
        "(empty)".to_string()
    } else {
        shown
    };
    let cut = if total > CUSTOM_ARGS_LOG_MAX {
        format!(" (cut, {total} characters in all)")
    } else {
        String::new()
    };
    format!(
        "[render] custom codec args={}: {shown}{cut}",
        custom_args_hash(args)
    )
}

/// A finished render's line: the old start, then which codec rendered it
/// and its numbers (#1864).
pub fn take_finished(
    job_id: impl Display,
    key: impl Debug,
    take_folder: impl Display,
    base_name: impl Display,
    clip_type: impl Display,
    codec: impl Display,
    stats: &RenderStats,
) -> String {
    format!(
        "[render-take-finished] job {job_id} take_key={key:?} take_folder={take_folder} base_name={base_name} clip_type={clip_type} codec={codec}{}",
        stats_suffix(stats)
    )
}

/// A render that failed or was cancelled still says how long it ran, with no
/// size. The error stays last.
pub fn take_failed(
    job_id: impl Display,
    base_name: impl Display,
    error: impl Display,
    codec: impl Display,
    stats: &RenderStats,
) -> String {
    format!(
        "[render-take-failed] job {job_id} base_name={base_name} codec={codec}{} error={error}",
        stats_suffix(stats)
    )
}

/// A cancelled render's reason, when Cancel came before its job began. The
/// renderer's own says the same.
pub const CANCELLED_BY_USER: &str = native::messages::render::CANCELLED;

pub const CLEAR_QUEUE_EMPTIED: &str =
    "[render] clear_render_queue: list emptied once the batch stopped";

/// A running render batch took export folders changed in Settings (#1430).
pub fn export_dirs_changed(dirs: &[std::path::PathBuf]) -> String {
    let list: Vec<String> = dirs.iter().map(|d| d.display().to_string()).collect();
    format!(
        "[render] Export folders changed during the batch: renders starting now go to {}",
        list.join(", ")
    )
}

/// The batch's end line. The totals follow when any render ended in it
/// (#1864): counts and sums, never a list. `render_time` adds up every
/// render's own time, so with renders at once it is longer than `wall`, how
/// long the batch ran. `wall` includes the idle time of a Render While
/// Capturing batch waiting for takes, so there it can be many hours beside a
/// short `render_time`.
pub fn scheduler_exiting(totals: &BatchTotals, wall_ms: u64) -> String {
    let mut line =
        String::from("[render] scheduler loop exiting: nothing left Rendering or Queued");
    if totals.is_empty() {
        return line;
    }
    line.push_str(&format!(
        "; finished={} failed={} cancelled={} render_time={} wall={} size={}",
        totals.finished,
        totals.failed,
        totals.cancelled,
        duration_token(totals.render_time_ms),
        duration_token(wall_ms),
        size_token(totals.size_bytes),
    ));
    if let Some(ratio) = totals.ratio() {
        line.push_str(&format!(
            " footage={} ratio={}",
            duration_token(totals.ratio_footage_ms),
            ratio_token(ratio)
        ));
    }
    line
}

pub fn queue_batch_starting(
    source_dirs: usize,
    codec: impl Display,
    fps: impl Display,
    max_concurrent: impl Display,
) -> String {
    format!(
        "[render] queue_render_batch starting: {source_dirs} source {}, codec={codec}, fps={fps}, max_concurrent={max_concurrent}",
        plural(source_dirs, "dir", "dirs")
    )
}

pub fn queue_batch_found(
    total: usize,
    added: usize,
    refreshed: usize,
    kept: usize,
    gone: usize,
    gone_queued: usize,
) -> String {
    format!(
        "[render] queue_render_batch: {} found; {added} new, {refreshed} refreshed, {kept} kept, {gone} gone ({gone_queued} of them queued)",
        counted(total, "take", "takes")
    )
}

/// A scan found takes that take cleanup or Delete Take is deleting now, or
/// whose delete ended (done, failed or cancelled) while the scan ran, and left
/// them out of the list (#2022).
pub fn scan_left_out_leaving(count: usize) -> String {
    format!(
        "[render] queue_render_batch: {} left out: being deleted, or a delete ended during the scan (the next scan lists any still on disk)",
        counted(count, "take", "takes")
    )
}

/// Listed takes whose drive wasn't there during a scan, so their rows stayed.
pub fn scan_kept_out_of_reach(count: usize) -> String {
    format!(
        "[render] queue_render_batch: {} kept in the list, {} drive isn't connected (not deleted)",
        counted(count, "take", "takes"),
        plural(count, "its", "their")
    )
}

/// Rows whose take a scan found in another place, and which follow it there.
pub fn scan_followed_moved(count: usize) -> String {
    format!(
        "[render] queue_render_batch: {} found again in another place, on a drive with another letter say, and followed there instead of listed twice",
        counted(count, "row's take", "rows' takes")
    )
}

/// A scan found takes a capture is still writing and left them out of the
/// list.
pub fn scan_left_out_recording(count: usize) -> String {
    format!(
        "[render] queue_render_batch: {} left out: still recording (the next scan lists them once they are done)",
        counted(count, "take", "takes")
    )
}

/// Configuration › Render's "Resumable renders" was turned on or off (#1451).
pub fn resumable_turned(on: bool) -> String {
    format!(
        "[settings] Resumable renders turned {}",
        if on { "on" } else { "off" }
    )
}

/// Configuration › Render's "Colours" was changed (#2128).
pub fn colours_changed(now: RenderColours) -> String {
    format!(
        "[settings] Render colours now {}, from the next render on",
        colours_name(now)
    )
}

/// Configuration › Render's "Max Concurrent Renders" changed; a running batch
/// follows it.
pub fn renders_at_once_changed(renders: usize) -> String {
    format!("[settings] Max Concurrent Renders now {renders}")
}

/// Configuration > Paths' FFmpeg changed (#1658); renders not yet started use
/// it. Whether the file is there is not looked at here (a slow drive would
/// hold up every save): a missing pick is said when a batch starts.
pub fn ffmpeg_setting_changed(path: Option<&str>) -> String {
    match path.map(str::trim).filter(|p| !p.is_empty()) {
        None => "[settings] FFmpeg path now (none: bundled or PATH)".to_string(),
        Some(p) => format!("[settings] FFmpeg path now {p}"),
    }
}

/// A render batch runs a different FFmpeg than the setting held when its
/// takes were queued (#1658).
pub fn ffmpeg_path_refreshed(was: &str, now: &str) -> String {
    format!("[render] FFmpeg changed since the takes were queued: was {was}, now {now}")
}

/// The drive or network address of a missing pick took `took` to say so, so a
/// batch's next renders don't ask it again for `keep` (#2455).
pub fn ffmpeg_pick_slow(
    picked: &str,
    took: std::time::Duration,
    keep: std::time::Duration,
) -> String {
    format!(
        "[render] looking for {picked} took {:.0} s, so this batch's renders don't look for it again for {} minutes",
        took.as_secs_f32(),
        keep.as_secs() / 60
    )
}

/// The FFmpeg picked in Configuration > Paths is not there (#1658): said once
/// per batch and per change. `using` is the FFmpeg renders run instead, none
/// when there is no other.
pub fn ffmpeg_pick_missing(picked: &str, using: Option<&str>) -> String {
    match using {
        Some(using) => format!(
            "[render] the FFmpeg picked in Configuration > Paths isn't there ({picked}); renders use {using}"
        ),
        None => format!(
            "[render] the FFmpeg picked in Configuration > Paths isn't there ({picked}) and no other FFmpeg was found: renders will fail"
        ),
    }
}

pub const START_REJECTED: &str =
    "[render] start_queued_render rejected: a batch is already in progress";

/// A hand-off (Render While Capturing's or the Clips page's Start) found a
/// batch running: that batch's scheduler takes every Queued row, the ones just
/// queued included (#1868). The `queue_render_batch` line before it says what
/// was queued.
pub const HANDED_TO_RUNNING_BATCH: &str =
    "[render] start_queued_render: a batch is already running and takes the rows just queued";

pub fn scheduler_starting(jobs: usize) -> String {
    format!(
        "[render] start_queued_render: starting scheduler on {}",
        counted(jobs, "job", "jobs")
    )
}

pub fn job_codec_set(job_id: impl Display, codec: impl Display) -> String {
    format!("[render] set_render_job_codec {job_id} -> {codec}")
}

pub fn cancel_job_requested(job_id: impl Display) -> String {
    format!("[render] cancel_render_job requested for {job_id}")
}

pub fn job_removed(job_id: impl Display) -> String {
    format!("[render] remove_render_job {job_id} removed")
}

pub fn requeued_into_running_batch(context: impl Display) -> String {
    format!("[render] {context} queued; the running batch picks it up")
}

pub fn requeued_waits_for_start(context: impl Display) -> String {
    format!("[render] {context} queued; waits for Start Render Batch")
}

pub fn job_reset(job_id: impl Display, previous_status: impl Debug) -> String {
    format!("[render] reset_render_job {job_id} (was {previous_status:?}) -> Queued")
}

pub fn ticked_jobs_cancelled(cancelled: usize, ticked: usize) -> String {
    format!(
        "[render] cancel_render_jobs: {cancelled} of {ticked} ticked {} cancelled",
        plural(ticked, "job", "jobs")
    )
}

pub fn queued_jobs_cancelled(cancelled: usize) -> String {
    format!(
        "[render] cancel_queued_render_jobs: {cancelled} queued {} cancelled",
        plural(cancelled, "job", "jobs")
    )
}

pub fn ticked_jobs_reset(reset: usize, ticked: usize) -> String {
    format!(
        "[render] reset_render_jobs: {reset} of {ticked} ticked {} -> Queued",
        plural(ticked, "job", "jobs")
    )
}

pub fn ticked_jobs_removed(removed: usize, ticked: usize) -> String {
    format!(
        "[render] remove_render_jobs: {removed} of {ticked} ticked {} removed",
        plural(ticked, "job", "jobs")
    )
}

/// Clear Queue over a running batch: its recovery file went at once, so a
/// close before the renders stop offers nothing back (#1904).
pub const CLEAR_QUEUE_CANCELLING: &str =
    "[render] clear_render_queue: cancelling the running batch first; its recovery file is removed";

/// Clear Queue could not remove the recovery file (another program holds it
/// open): a close before the next removal would offer the cleared rows back.
pub fn clear_queue_recovery_file_kept(path: &std::path::Path, e: &std::io::Error) -> String {
    format!(
        "[render] clear_render_queue: couldn't remove the recovery file {} ({e}); if Studio closes now, the next start may offer the cleared rows",
        path.display()
    )
}

pub fn queue_cleared(rows: usize) -> String {
    format!(
        "[render] clear_render_queue: {} removed",
        counted(rows, "row", "rows")
    )
}

/// Clear Queue confirmed while a Start checked FFmpeg, and that Start was
/// refused: no render ran, so the list went then (#1885).
pub fn cleared_after_refused_start(rows: usize) -> String {
    format!(
        "[render] clear_render_queue: {} removed once the Start it waited for was refused",
        counted(rows, "row", "rows")
    )
}

/// Clear Queue confirmed while a Start checked FFmpeg, and that Start then
/// passed its check: the list went at once and no batch started (#1885).
pub fn cleared_at_start_commit(rows: usize) -> String {
    format!(
        "[render] clear_render_queue: {} removed as the Start it waited for was about to begin; no batch started",
        counted(rows, "row", "rows")
    )
}

/// Retry or Reset refused while Clear Queue stopped the batch (#1881).
pub const REQUEUE_REFUSED_WHILE_CLEARING: &str =
    "[render] reset refused: Clear Queue is stopping the batch, so the rows stay as they are";

/// How long a hand-off waited for another Start's FFmpeg check before it got its answer (#1881).
pub fn handoff_waited(ms: u128) -> String {
    format!("[render] start_queued_render: waited {ms} ms for the other Start")
}

/// A hand-off gave up waiting for another Start (#1881).
pub fn handoff_wait_gave_up(ms: u128) -> String {
    format!(
        "[render] start_queued_render refused: the other Start was still checking FFmpeg after {ms} ms"
    )
}

/// A scan merged nothing while Clear Queue stopped the batch (#1881).
pub fn scan_refused_while_clearing(found: usize) -> String {
    format!(
        "[render] queue_render_batch refused: Clear Queue is stopping the batch; {} found {} not added",
        counted(found, "take", "takes"),
        plural(found, "was", "were")
    )
}

/// A hand-off found the list empty because a Clear Queue took its rows after
/// they were queued (#2011).
pub const HANDOFF_EMPTIED_BY_CLEAR: &str = "[render] start_queued_render refused: Clear Queue emptied the list after the takes to hand over were queued; the takes are kept";

/// A hand-off found nothing queued because a batch that has ended since its
/// queue took its rows (#2024). Whether that render
/// worked is the row's own to say.
pub const HANDOFF_TAKEN_BY_ENDED_BATCH: &str = "[render] start_queued_render: nothing left to start; a batch that has ended since the takes to hand over were queued took their rows";

/// A hand-off while Clear Queue stopped the batch: its rows go with the rest,
/// and the user is told (#1881).
pub const HANDOFF_REFUSED_WHILE_CLEARING: &str = "[render] start_queued_render refused: Clear Queue is stopping the batch, so the rows just queued are cleared with it";

/// A hand-off found another Start still checking FFmpeg: it waits to see whether that batch starts (#1881). The hand-off line, or
/// its own start or refusal, follows.
pub const HANDOFF_WAITS_FOR_START: &str = "[render] start_queued_render: another Start is still checking FFmpeg; the hand-off waits for it";

#[cfg(test)]
mod tests {
    use super::*;
    use native::hlcr::take_meta::RenderOutcome;

    #[test]
    fn a_recover_says_how_many_rows_came_back_in_which_state() {
        assert_eq!(
            batch_recovered(["Finished", "Queued", "Queued", "Error"].into_iter()),
            "[render] recover_render_batch: 4 rows recovered (2 queued to render, 1 finished, 1 failed)"
        );
        assert_eq!(
            batch_recovered(["Queued"].into_iter()),
            "[render] recover_render_batch: 1 row recovered (1 queued to render)"
        );
    }

    #[test]
    fn render_lines_keep_their_wording() {
        assert_eq!(
            videos_located(3, 1, 1, 9),
            "[render-locate] 3 rendered videos: 1 found again in the export folders, 1 missing (9 ms)"
        );
        assert_eq!(
            autosave_write_failed("denied"),
            "[render_autosave] Failed to write lockfile: denied"
        );
        assert_eq!(
            autosave_read_failed("C:/x", "gone"),
            "Couldn't read C:/x: gone"
        );
        assert_eq!(
            autosave_parse_failed("C:/x", "bad"),
            "Couldn't parse C:/x: bad"
        );
    }

    #[test]
    fn the_scan_lines_go_by_the_count() {
        let kept = scan_kept_out_of_reach;
        assert!(kept(1).contains("1 take kept in the list, its drive isn't"));
        assert!(kept(2).contains("2 takes kept in the list, their drive isn't"));
        assert!(scan_followed_moved(1).contains("1 row's take found again"));
        assert!(scan_followed_moved(2).contains("2 rows' takes found again"));
    }

    #[test]
    fn a_handoff_line_does_not_read_as_a_rejection() {
        assert!(!HANDED_TO_RUNNING_BATCH.contains("rejected"));
        assert!(HANDED_TO_RUNNING_BATCH.contains("already running and takes the rows"));
    }

    #[test]
    fn the_rejection_line_still_says_rejected() {
        assert!(START_REJECTED.contains("rejected"));
    }

    #[test]
    fn queue_lines_keep_their_wording() {
        assert_eq!(
            take_finished("j", Some(7), "D:/t", "b", "c", "x", &RenderStats::default()),
            "[render-take-finished] job j take_key=Some(7) take_folder=D:/t base_name=b clip_type=c codec=x"
        );
        assert_eq!(
            queue_batch_found(5, 1, 2, 3, 4, 5),
            "[render] queue_render_batch: 5 takes found; 1 new, 2 refreshed, 3 kept, 4 gone (5 of them queued)"
        );
        assert_eq!(
            job_reset("j", None::<u8>),
            "[render] reset_render_job j (was None) -> Queued"
        );
        assert_eq!(
            requeued_waits_for_start("reset_render_jobs"),
            "[render] reset_render_jobs queued; waits for Start Render Batch"
        );
        assert_eq!(
            ticked_jobs_cancelled(1, 2),
            "[render] cancel_render_jobs: 1 of 2 ticked jobs cancelled"
        );
        assert_eq!(
            queued_jobs_cancelled(4),
            "[render] cancel_queued_render_jobs: 4 queued jobs cancelled"
        );
        assert_eq!(
            queue_cleared(3),
            "[render] clear_render_queue: 3 rows removed"
        );
    }

    fn stats(took: u64, size: Option<u64>, footage: u64) -> RenderStats {
        RenderStats {
            took_ms: Some(took),
            size_bytes: size,
            footage_ms: Some(footage),
        }
    }

    #[test]
    fn a_finished_line_keeps_its_start_and_adds_codec_time_size_footage_and_ratio() {
        let line = take_finished(
            "j",
            Some(7),
            "D:/t",
            "b",
            "c",
            "prores",
            &stats(107_000, Some(129_400_000), 10_000),
        );
        assert!(line.starts_with(
            "[render-take-finished] job j take_key=Some(7) take_folder=D:/t base_name=b clip_type=c"
        ));
        assert!(
            line.ends_with(" codec=prores took=1m47s size=123.4MB footage=10.0s ratio=10.7x"),
            "{line}"
        );
    }

    #[test]
    fn a_failed_line_has_codec_and_time_and_no_size_and_the_error_last() {
        let line = take_failed("j", "b", "ffmpeg died", "h264", &stats(6_100, None, 2_500));
        assert_eq!(
            line,
            "[render-take-failed] job j base_name=b codec=h264 took=6.1s footage=2.5s ratio=2.4x error=ffmpeg died"
        );
        let unknown = take_failed("j", "b", "e", "h264", &RenderStats::default());
        assert_eq!(
            unknown,
            "[render-take-failed] job j base_name=b codec=h264 error=e"
        );
    }

    #[test]
    fn custom_args_hash_is_stable_and_tells_arguments_apart() {
        let a = custom_args_hash("-c:v libx264 -crf 18");
        assert_eq!(a.len(), 8);
        assert_eq!(a, custom_args_hash("-c:v libx264 -crf 18"));
        assert_eq!(a, custom_args_hash("  -c:v   libx264\n-crf 18 "));
        assert_ne!(a, custom_args_hash("-c:v libx264 -crf 20"));
        assert_ne!(a, custom_args_hash("-crf 18 -c:v libx264"));
        assert_eq!(custom_args_hash(""), custom_args_hash("   "));
        assert_ne!(
            custom_args_hash("-metadata t=\"é\""),
            custom_args_hash("-metadata t=e")
        );
        // Pinned so a change to the hash is a deliberate one.
        assert_eq!(custom_args_hash(""), "811c9dc5");
        assert_eq!(custom_args_hash("abc"), "1a47e90b");
    }

    #[test]
    fn codec_label_adds_the_hash_only_for_custom() {
        assert_eq!(codec_label("prores", "-crf 1"), "prores");
        let label = codec_label("custom", "-crf 1");
        assert_eq!(label, format!("custom args={}", custom_args_hash("-crf 1")));
    }

    #[test]
    fn take_lines_for_custom_keep_codec_first_and_the_error_last() {
        let label = codec_label("custom", "-crf 1");
        let failed = take_failed("j", "b", "boom", &label, &RenderStats::default());
        assert_eq!(
            failed,
            format!(
                "[render-take-failed] job j base_name=b codec=custom args={} error=boom",
                custom_args_hash("-crf 1")
            )
        );
        let done = take_finished(
            "j",
            Some(1),
            "D:/t",
            "b",
            "c",
            &label,
            &stats(1_000, None, 1_000),
        );
        assert!(
            done.contains(&format!(
                " codec=custom args={} took=",
                custom_args_hash("-crf 1")
            )),
            "{done}"
        );
    }

    #[test]
    fn the_definition_line_maps_hash_to_arguments_on_one_line() {
        let line = custom_args_defined("-c:v libx264\n-crf 18");
        assert_eq!(
            line,
            format!(
                "[render] custom codec args={}: -c:v libx264 -crf 18",
                custom_args_hash("-c:v libx264 -crf 18")
            )
        );
        assert!(!line.contains('\n'));
        let long = custom_args_defined(&"x ".repeat(500));
        assert!(long.contains("(cut, 999 characters in all)"), "{long}");
        assert!(long.len() < 500);
    }

    /// #1886: blank arguments say so, and the cut starts past exactly 400
    /// characters, counted in characters, not bytes.
    #[test]
    fn the_definition_line_says_empty_and_cuts_only_past_400_characters() {
        assert!(custom_args_defined("  ").ends_with(": (empty)"));
        let exact = custom_args_defined(&"é".repeat(400));
        assert!(!exact.contains("(cut"), "{exact}");
        assert!(exact.ends_with(&"é".repeat(400)));
        let over = custom_args_defined(&"é".repeat(401));
        assert!(
            over.ends_with(&format!("{} (cut, 401 characters in all)", "é".repeat(400))),
            "{over}"
        );
    }

    #[test]
    fn a_duration_just_under_a_minute_rolls_over_to_the_minute() {
        assert_eq!(duration_token(59_949), "59.9s");
        assert_eq!(duration_token(59_950), "1m00s");
        assert_eq!(duration_token(59_999), "1m00s");
        assert_eq!(duration_token(51_485_000), "14h18m05s");
    }

    #[test]
    fn a_size_picks_its_unit_after_rounding_and_reaches_terabytes() {
        assert_eq!(size_token(1023), "1023B");
        assert_eq!(size_token(1024), "1.0KB");
        assert_eq!(size_token(1_048_575), "1.0MB");
        assert_eq!(size_token(1_073_741_823), "1.00GB");
        assert_eq!(size_token(2_802_000_000), "2.61GB");
        assert_eq!(size_token(1u64 << 40), "1.00TB");
        assert_eq!(size_token(3 << 40), "3.00TB");
    }

    #[test]
    fn a_ratio_has_three_decimals_under_a_tenth_and_two_under_one() {
        assert_eq!(ratio_token(0.04), "0.040x");
        assert_eq!(ratio_token(0.45), "0.45x");
        assert_eq!(ratio_token(10.74), "10.7x");
        let fast = stats(400, Some(1), 10_000);
        assert!(stats_suffix(&fast).ends_with(" ratio=0.040x"));
    }

    #[test]
    fn the_batch_end_line_keeps_its_start_and_says_summed_time_and_wall_time_apart() {
        let empty = scheduler_exiting(&BatchTotals::default(), 5_000);
        assert_eq!(
            empty,
            "[render] scheduler loop exiting: nothing left Rendering or Queued"
        );
        let mut totals = BatchTotals::default();
        totals.add(
            RenderOutcome::Finished,
            &stats(20_000, Some(1_048_576), 10_000),
        );
        totals.add(RenderOutcome::Failed, &stats(5_000, None, 10_000));
        totals.add(RenderOutcome::Cancelled, &stats(1_000, None, 10_000));
        assert_eq!(
            scheduler_exiting(&totals, 15_000),
            "[render] scheduler loop exiting: nothing left Rendering or Queued; finished=1 failed=1 cancelled=1 render_time=26.0s wall=15.0s size=1.0MB footage=10.0s ratio=2.0x"
        );
    }
}
