// messages/render.rs
// Activity-log lines of the render queue (`render_manager.rs`) and the render
// history's helpers (`capture_history_manager.rs`, `render_autosave.rs`)
// (#237).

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

pub fn take_finished(
    job_id: impl Display,
    key: impl Debug,
    take_folder: impl Display,
    base_name: impl Display,
    clip_type: impl Display,
) -> String {
    format!(
        "[render-take-finished] job {job_id} take_key={key:?} take_folder={take_folder} base_name={base_name} clip_type={clip_type}"
    )
}

pub fn take_failed(job_id: impl Display, base_name: impl Display, error: impl Display) -> String {
    format!("[render-take-failed] job {job_id} base_name={base_name} error={error}")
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

pub const SCHEDULER_EXITING: &str =
    "[render] scheduler loop exiting: nothing left Rendering or Queued";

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

/// Render While Capturing queued a clip while a batch was running; that
/// batch renders it (#1868).
pub const HANDED_TO_RUNNING_BATCH: &str =
    "[render] a clip from Render While Capturing was added to the running render batch";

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
    fn a_handoff_line_does_not_read_as_a_rejection() {
        assert!(!HANDED_TO_RUNNING_BATCH.contains("rejected"));
        assert!(HANDED_TO_RUNNING_BATCH.contains("added to the running render batch"));
        assert!(START_REJECTED.contains("rejected"));
    }

    #[test]
    fn queue_lines_keep_their_wording() {
        assert_eq!(
            take_finished("j", Some(7), "D:/t", "b", "c"),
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
}
