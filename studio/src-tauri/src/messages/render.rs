// messages/render.rs
// Activity-log lines of the render queue (`render_manager.rs`) and the render
// history's helpers (`capture_history_manager.rs`, `render_autosave.rs`)
// (#237).

use crate::render_log_stats::{BatchTotals, RenderStats};
use std::fmt::{Debug, Display};

/// A lookup of rendered videos that had to search the export folders.
pub fn videos_located(total: usize, moved: usize, missing: usize, ms: u128) -> String {
    format!(
        "[render-locate] {total} rendered video(s): {moved} found again in the export folders, {missing} missing ({ms} ms)"
    )
}

pub fn autosave_write_failed(err: impl Display) -> String {
    format!("[render_autosave] Failed to write lockfile: {err}")
}

pub fn autosave_read_failed(path: impl Display, err: impl Display) -> String {
    format!("Couldn't read {path}: {err}")
}

pub fn autosave_parse_failed(path: impl Display, err: impl Display) -> String {
    format!("Couldn't parse {path}: {err}")
}

pub fn recover_gap(gap: impl Display) -> String {
    format!("[render] recover_render_batch: {gap}")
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
        out.push_str(&format!(" took={}", duration_text(ms)));
    }
    if let Some(bytes) = stats.size_bytes {
        out.push_str(&format!(" size={}", size_text(bytes)));
    }
    if let Some(ms) = stats.footage_ms {
        out.push_str(&format!(" footage={}", duration_text(ms)));
    }
    if let Some(ratio) = stats.ratio() {
        out.push_str(&format!(" ratio={ratio:.1}x"));
    }
    out
}

/// `6.1s` under a minute, `1m05s` under an hour, `14h18m05s` beyond.
fn duration_text(ms: u64) -> String {
    let secs = ms / 1000;
    if secs < 60 {
        return format!("{:.1}s", ms as f64 / 1000.0);
    }
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    if h == 0 {
        format!("{m}m{s:02}s")
    } else {
        format!("{h}h{m:02}m{s:02}s")
    }
}

/// `912B`, `12.3KB`, `123.4MB`, `2.61GB` (1024-based, the way Explorer shows it).
fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes}B")
    } else if b < KB * KB {
        format!("{:.1}KB", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1}MB", b / (KB * KB))
    } else {
        format!("{:.2}GB", b / (KB * KB * KB))
    }
}

pub fn take_finished(
    job_id: impl Display,
    key: impl Debug,
    take_folder: impl Display,
    base_name: impl Display,
    clip_type: impl Display,
    stats: &RenderStats,
) -> String {
    format!(
        "[render-take-finished] job {job_id} take_key={key:?} take_folder={take_folder} base_name={base_name} clip_type={clip_type}{}",
        stats_suffix(stats)
    )
}

/// A render that failed or was cancelled still says how long it ran, with no
/// size. The error stays last.
pub fn take_failed(
    job_id: impl Display,
    base_name: impl Display,
    error: impl Display,
    stats: &RenderStats,
) -> String {
    format!(
        "[render-take-failed] job {job_id} base_name={base_name}{} error={error}",
        stats_suffix(stats)
    )
}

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
/// (#1864): counts and sums, never a list.
pub fn scheduler_exiting(totals: &BatchTotals) -> String {
    let mut line =
        String::from("[render] scheduler loop exiting: nothing left Rendering or Queued");
    if totals.is_empty() {
        return line;
    }
    line.push_str(&format!(
        "; finished={} failed_or_cancelled={} took={} size={}",
        totals.finished,
        totals.failed_or_cancelled,
        duration_text(totals.took_ms),
        size_text(totals.size_bytes),
    ));
    if let Some(ratio) = totals.ratio() {
        line.push_str(&format!(
            " footage={} ratio={ratio:.1}x",
            duration_text(totals.ratio_footage_ms)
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
        "[render] queue_render_batch starting: {source_dirs} source dir(s), codec={codec}, fps={fps}, max_concurrent={max_concurrent}"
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
        "[render] queue_render_batch: {total} take(s) found; {added} new, {refreshed} refreshed, {kept} kept, {gone} gone ({gone_queued} of them queued)"
    )
}

/// Configuration › Render's "Resumable renders" was turned on or off (#1451).
pub fn resumable_turned(on: bool) -> String {
    format!(
        "[settings] Resumable renders turned {}",
        if on { "on" } else { "off" }
    )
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

pub fn scheduler_starting(jobs: usize) -> String {
    format!("[render] start_queued_render: starting scheduler on {jobs} job(s)")
}

pub const CANCEL_BATCH_REQUESTED: &str = "[render] cancel_render_batch requested";

pub fn job_codec_set(job_id: impl Display, codec: impl Display) -> String {
    format!("[render] set_render_job_codec {job_id} -> {codec}")
}

pub fn cancel_job_requested(job_id: impl Display) -> String {
    format!("[render] cancel_render_job requested for {job_id}")
}

pub fn job_removed(job_id: impl Display) -> String {
    format!("[render] remove_render_job {job_id} removed")
}

pub fn non_rendering_removed(count: usize) -> String {
    format!("[render] remove_non_rendering_render_jobs removed {count} job(s)")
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

pub fn all_jobs_reset(count: usize) -> String {
    format!("[render] reset_all_render_jobs: {count} job(s) -> Queued")
}

pub fn ticked_jobs_cancelled(cancelled: usize, ticked: usize) -> String {
    format!("[render] cancel_render_jobs: {cancelled} of {ticked} ticked job(s) cancelled")
}

pub fn queued_jobs_cancelled(cancelled: usize) -> String {
    format!("[render] cancel_queued_render_jobs: {cancelled} queued job(s) cancelled")
}

pub fn ticked_jobs_reset(reset: usize, ticked: usize) -> String {
    format!("[render] reset_render_jobs: {reset} of {ticked} ticked job(s) -> Queued")
}

pub fn ticked_jobs_removed(removed: usize, ticked: usize) -> String {
    format!("[render] remove_render_jobs: {removed} of {ticked} ticked job(s) removed")
}

pub const CLEAR_QUEUE_CANCELLING: &str =
    "[render] clear_render_queue: cancelling the running batch first";

pub fn queue_cleared(rows: usize) -> String {
    format!("[render] clear_render_queue: {rows} row(s) removed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_lines_keep_their_wording() {
        assert_eq!(
            videos_located(3, 1, 1, 9),
            "[render-locate] 3 rendered video(s): 1 found again in the export folders, 1 missing (9 ms)"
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
    fn queue_lines_keep_their_wording() {
        assert_eq!(
            take_finished("j", Some(7), "D:/t", "b", "c", &RenderStats::default()),
            "[render-take-finished] job j take_key=Some(7) take_folder=D:/t base_name=b clip_type=c"
        );
        assert_eq!(
            queue_batch_found(5, 1, 2, 3, 4, 5),
            "[render] queue_render_batch: 5 take(s) found; 1 new, 2 refreshed, 3 kept, 4 gone (5 of them queued)"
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
            "[render] cancel_render_jobs: 1 of 2 ticked job(s) cancelled"
        );
        assert_eq!(
            queued_jobs_cancelled(4),
            "[render] cancel_queued_render_jobs: 4 queued job(s) cancelled"
        );
        assert_eq!(
            queue_cleared(3),
            "[render] clear_render_queue: 3 row(s) removed"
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
    fn a_finished_line_keeps_its_start_and_adds_time_size_footage_and_ratio() {
        let line = take_finished(
            "j",
            Some(7),
            "D:/t",
            "b",
            "c",
            &stats(107_000, Some(129_400_000), 10_000),
        );
        assert!(line.starts_with(
            "[render-take-finished] job j take_key=Some(7) take_folder=D:/t base_name=b clip_type=c"
        ));
        assert!(
            line.ends_with(" took=1m47s size=123.4MB footage=10.0s ratio=10.7x"),
            "{line}"
        );
    }

    #[test]
    fn a_failed_line_has_the_time_and_no_size_and_the_error_last() {
        let line = take_failed("j", "b", "ffmpeg died", &stats(6_100, None, 0));
        assert_eq!(
            line,
            "[render-take-failed] job j base_name=b took=6.1s footage=0.0s error=ffmpeg died"
        );
        let unknown = take_failed("j", "b", "e", &RenderStats::default());
        assert_eq!(unknown, "[render-take-failed] job j base_name=b error=e");
    }

    #[test]
    fn durations_and_sizes_read_at_every_scale() {
        assert_eq!(duration_text(0), "0.0s");
        assert_eq!(duration_text(59_949), "59.9s");
        assert_eq!(duration_text(65_000), "1m05s");
        assert_eq!(duration_text(51_485_000), "14h18m05s");
        assert_eq!(size_text(912), "912B");
        assert_eq!(size_text(12_595), "12.3KB");
        assert_eq!(size_text(2_802_000_000), "2.61GB");
    }

    #[test]
    fn the_batch_end_line_keeps_its_start_and_adds_totals_only_when_renders_ran() {
        let empty = scheduler_exiting(&BatchTotals::default());
        assert_eq!(
            empty,
            "[render] scheduler loop exiting: nothing left Rendering or Queued"
        );
        let mut totals = BatchTotals::default();
        totals.add(true, &stats(20_000, Some(1_048_576), 10_000));
        totals.add(false, &stats(5_000, None, 10_000));
        assert_eq!(
            scheduler_exiting(&totals),
            "[render] scheduler loop exiting: nothing left Rendering or Queued; finished=1 failed_or_cancelled=1 took=25.0s size=1.0MB footage=10.0s ratio=2.0x"
        );
    }
}
