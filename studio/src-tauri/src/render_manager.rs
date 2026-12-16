// studio/src-tauri/src/render_manager.rs
//
// Calls into native::hlcr's real render pipeline (renderer.rs/config.rs/
// autosave.rs/scanner.rs — byte-identical to dev, previously orphaned, see
// docs/archive/tauri_parity_audit.md Area 5) instead of the from-scratch
// reimplementation this module used to carry. Owns the Tauri-side
// orchestration dev's now-deleted `hlcr/ui.rs` used to provide: concurrent
// job scheduling, a JIT multi-drive export pool, per-job progress/state,
// a `.render_autosave.json` crash-recovery lockfile, and a wake lock held
// for the batch's duration.

use crate::render_custom_args_log::{log_custom_args_once, take_codec};
use crate::render_export_dirs::LiveExportDirs;
use crate::render_live_ffmpeg::{FfmpegInUse, LiveFfmpegPath, path_for_setting};
use crate::render_live_resumable::LiveResumable;
use crate::render_log_stats::{self, BatchTotals, RenderStats};
use lock_recover::{lock_or_recover, read_or_recover, write_or_recover};
use native::hlcr::autosave::RenderSessionData;
use native::hlcr::clip_id::{ClipTag, StreamTagFailures, stamp_new_render};
use native::hlcr::config::{RenderCodec, RenderConfig};
use native::hlcr::renderer::segment_runners::SegmentRunners;
use native::hlcr::renderer::thread_share::{Game, LiveThreadShare};
use native::hlcr::renderer::{
    RenderUpdate, RenderWakeLock, hold_render_wake_lock, job_peak_reservation_estimate,
    job_reservation_estimate, run_render_job,
};
use native::hlcr::scanner::{ClipData, ClipType, clip_is_skip_eligible, scan_folder_background};
use native::hlcr::take_cleanup::attempt_stream;
use native::hlcr::take_meta::{RenderAttempt, RenderOutcome};
use native::log_markdown;
use native::shared::paths::take_key;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

#[path = "render_scan_merge.rs"]
mod scan_merge;
pub use scan_merge::ScanMergeSummary;
use scan_merge::{NewJobSettings, ScannedTake, take_rate};

#[path = "render_autosave.rs"]
mod autosave;
#[path = "render_clear.rs"]
mod clear;
#[path = "render_job_codec.rs"]
mod job_codec;
#[path = "render_start.rs"]
mod start;
pub use autosave::RenderAutosaveSummary;
use autosave::{
    RecoverySettings, autosave_path, mark_finished_in_autosave_to, recovered_config, recovered_jobs,
};
use clear::ClearOutcome;

#[path = "render_slots.rs"]
mod slots;
use slots::{RunnerBook, ShareFor, concurrency_cap, share_for, start_order};

/// Codec is a string id ("prores" (HQ) | "prores_422" | "prores_lt" |
/// "prores_4444" | "dnxhr" | "h264" | "h264_nvenc" | ...) mapped
/// to `RenderCodec` via `RenderCodec::from_str_id` — see
/// docs/archive/tauri_parity_audit.md Area 5 for why `h264`/software libx264 exists
/// alongside dev's NVENC-only H.264 variant.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderBatchPayload {
    pub render_directories: Vec<String>,
    pub codec: String,
    /// Raw FFmpeg args, only read when `codec == "custom"`. Defaulted for
    /// backward compat with a frontend build that predates the Custom codec.
    #[serde(default)]
    pub custom_codec_args: String,
    pub fps: u32,
    /// The rate the batch captured these takes at, from a caller that knows
    /// it (a render started while the batch still runs, Finish Clips): a take
    /// whose own `dodstudio_take.json` is not written yet is logged at it
    /// (#2010).
    #[serde(default)]
    pub capture_fps: Option<u32>,
    /// Only the FFmpeg for a state before Settings load; Settings' own is
    /// followed from Start on (#1658).
    pub ffmpeg_path: Option<String>,
    /// JIT multi-drive export pool, priority order — `run_render_job` picks
    /// the first entry with 20 GiB+ free.
    pub export_directories: Vec<String>,
    pub max_concurrent_renders: usize,
    /// Clip names by take key (#441), from the loaded project: the finished
    /// file of each of those takes is named after its highlight.
    #[serde(default)]
    pub clip_names: std::collections::HashMap<String, String>,
}

// ── Per-job runtime state ───────────────────────────────────────────────────

/// `Clone` is for `scan_and_merge`, which merges from a copy so a panic
/// mid-merge leaves the list as it was; a clone shares `cancel_flag` with the
/// row it came from.
#[derive(Clone)]
struct RenderJobRuntime {
    id: String,
    clip: ClipData,
    status: String, // "Queued" | "Rendering" | "Finished" | "Error" | "Cancelled"
    speed: String,
    progress: u32,
    error_log: Option<String>,
    /// Absolute path to the encoded file, populated once the job finishes
    /// successfully (empty until then, and for recovered jobs — the autosave
    /// snapshot doesn't persist it).
    output_path: String,
    /// Real size of the encoded file, stat'd once at the moment `output_path`
    /// is set (never re-stat'd afterward, so a file deleted later still
    /// shows what it was). `None` until then — the frontend shows a dash
    /// rather than an estimate for anything not yet Finished; see
    /// `job_reservation_estimate`'s own doc comment for why a per-row
    /// estimate isn't shown instead.
    output_size_bytes: Option<u64>,
    cancel_flag: Arc<AtomicBool>,
    // Snapshotted onto the job itself (VirtualDub-style job queue, not one
    // shared live config) so Reset to Queued always re-renders with exactly
    // what this job was queued with — never silently picks up a codec/fps
    // change made to the panel afterward, and never silently ignores one
    // either: the Settings column shows precisely what's about to run.
    codec: RenderCodec,
    /// Raw FFmpeg args this job renders with when `codec == RenderCodec::Custom`
    /// — snapshotted alongside `codec` for the same reason: Reset always
    /// re-runs with exactly what the job was queued with.
    custom_codec_args: String,
    /// Render Settings' Source FPS when queued: used only for a take with no
    /// recorded capture rate (`take_fps`).
    fps: u32,
    /// The rate the take was captured at: from its `dodstudio_take.json`
    /// (`take_meta::recorded_fps`), else the batch's capture rate when the
    /// take is rendered while its batch still runs and has no file yet
    /// (#2010); read when the row is made. A render reads the frames at this
    /// rate when there is one (#14).
    take_fps: Option<u32>,
    /// This take's render history (#438), read from its `dodstudio_take.json`
    /// when the job is queued and kept current as attempts start and end.
    history: Vec<HistoryEntry>,
    /// When the attempt in progress started, to find it again when it ends.
    current_attempt: Option<u64>,
    /// A monotonic clock for the same attempt, so the render time in the log
    /// ignores the system clock being set mid-render (#1864). `None` for a
    /// row that has not started here.
    attempt_clock: Option<std::time::Instant>,
    /// Whether the render in progress kept segments an earlier one finished
    /// (#2006), as the renderer reports it; reset as each attempt starts.
    resumed: bool,
}

/// One past attempt as the job table shows it: the recorded attempt, and
/// whether its output file was still there when last looked at.
#[derive(Clone, Serialize)]
pub struct HistoryEntry {
    #[serde(flatten)]
    attempt: RenderAttempt,
    output_exists: bool,
}

pub(crate) fn history_for(take_folder: &str) -> Vec<HistoryEntry> {
    native::hlcr::take_meta::read_history(std::path::Path::new(take_folder))
        .into_iter()
        .map(|attempt| HistoryEntry {
            output_exists: !attempt.output_path.is_empty()
                && std::path::Path::new(&attempt.output_path).is_file(),
            attempt,
        })
        .collect()
}

/// The newest finished render of this job's stream whose file is still
/// there (#438): `(output_path, size)`. A scan stages such a job as Finished
/// rather than Queued (#70), so Start Render Batch renders only what has no
/// render yet; Retry queues it again.
fn last_finished_output(history: &[HistoryEntry], stream: &str) -> Option<(String, Option<u64>)> {
    history
        .iter()
        .rev()
        .find(|h| {
            h.attempt.stream == stream
                && h.attempt.outcome == RenderOutcome::Finished
                && h.output_exists
        })
        .map(|h| {
            let size = h.attempt.output_size_bytes.or_else(|| {
                std::fs::metadata(&h.attempt.output_path)
                    .ok()
                    .map(|m| m.len())
            });
            (h.attempt.output_path.clone(), size)
        })
}

/// The drives this batch's stream tags couldn't be written to (#1442),
/// cleared when the batch ends.
static STREAM_TAG_FAILURES: std::sync::LazyLock<Mutex<StreamTagFailures>> =
    std::sync::LazyLock::new(|| Mutex::new(StreamTagFailures::default()));

/// Tags the video a render just finished (#1442): its stream tag, beside the
/// in-file tag FFmpeg wrote, and its fingerprint, returned for the project to
/// keep. `attempt.output_path` is the final name (the one `OutputPath`
/// reported). A stream that can't be written (a FAT/exFAT export drive) is
/// logged once per drive per batch; the in-file tag and the fingerprint
/// still find the clip.
fn stamp_finished_render(attempt: &RenderAttempt, take_key: &str) -> Option<String> {
    let path = std::path::Path::new(&attempt.output_path);
    let stamp = stamp_new_render(
        path,
        &ClipTag::new(take_key, attempt.started_unix_ms, &attempt.stream),
    );
    if let Some(error) = &stamp.stream_error {
        let first = lock_or_recover(&STREAM_TAG_FAILURES).first_on_drive(path);
        if let Some(drive) = first {
            log_markdown(&crate::messages::clip_relink::stream_tag_not_written(
                &drive,
                path.display(),
                error,
            ));
        }
    }
    stamp.content_hash
}

/// The first non-empty line of an FFmpeg error log, cut to a readable
/// length, for a failed attempt's history line.
fn first_error_line(log: &str) -> Option<String> {
    let line = log.lines().map(str::trim).find(|l| !l.is_empty())?;
    Some(line.chars().take(200).collect())
}

#[derive(Clone, Serialize)]
pub struct RenderJobView {
    pub id: String,
    pub name: String,
    pub stream: String,
    /// The stream folder inside `take_folder` this job renders from (`all`,
    /// or `hudColor` for a HUD pair): what the take preview (#1069) shows.
    pub stream_folder: String,
    pub frames: usize,
    pub date: String,
    pub status: String,
    pub speed: String,
    pub progress: u32,
    pub error_log: Option<String>,
    /// e.g. "ProRes @ 300fps" — this job's own settings, not the panel's
    /// current ones. A single summary string rather than separate
    /// codec/fps columns so a future new setting doesn't need its own
    /// column too.
    pub settings_summary: String,
    /// Encoded output file, once finished. Empty until then.
    pub output_path: String,
    /// Real size of the encoded file, once finished. `None` otherwise — the
    /// frontend shows a dash rather than a per-row estimate for anything not
    /// yet Finished.
    pub output_size_bytes: Option<u64>,
    /// Source take folder (captured BMPs/WAV) — always known, even before
    /// this job has rendered, so "reveal in Explorer" works pre- and
    /// post-render.
    pub take_folder: String,
    /// The take's key in the project's take index (`session/block`, as
    /// `render_take_finished` sends it), so the frontend can tell whose
    /// highlight a clip is (#429's nameplates). Empty for a take outside a
    /// session folder.
    pub take_key: String,
    /// This job's codec as a `RenderCodec::to_str_id()` value — what
    /// `set_render_job_codec` expects back, and what the frontend checks
    /// against `"source_copy"` to show the Skip toggle as checked.
    pub codec_id: String,
    /// This job's raw custom-codec args, when `codec_id == "custom"` —
    /// empty otherwise. The frontend carries this forward across a Skip
    /// toggle the same way it already does `codec_id`, so unchecking Skip
    /// restores the actual args, not just the fact that the codec was Custom.
    pub custom_codec_args: String,
    /// Whether "Skip (keep original)" is an offerable choice for this job —
    /// only true for an OBS-shaped clip (its own muxed-in audio, not HUD/alpha,
    /// a captured video). `set_render_job_codec` enforces the same rule; this
    /// is what lets the frontend decide whether to show the toggle at all.
    pub skip_available: bool,
    /// Every recorded render of this job's stream of the take, oldest first
    /// (#438).
    pub history: Vec<HistoryEntry>,
    /// When the attempt rendering now started: the history's `started` entry
    /// with this time is in progress, any other `started` one was cut off.
    pub current_attempt: Option<u64>,
}

impl RenderJobRuntime {
    fn to_view(&self) -> RenderJobView {
        let is_source_copy = self.codec == RenderCodec::SourceCopy;
        // Custom's `label()` is just the fixed word "Custom" -- the actual
        // args live in `custom_codec_args`, so the summary has to build them
        // in specially rather than through `label()` alone.
        let codec_label = if self.codec == RenderCodec::Custom {
            format!("Custom ({})", self.custom_codec_args)
        } else {
            self.codec.label().to_string()
        };
        RenderJobView {
            id: self.id.clone(),
            name: self
                .clip
                .clip_name
                .clone()
                .unwrap_or_else(|| self.clip.base_name.clone()),
            stream: if self.clip.clip_type == ClipType::HudOnly {
                "HUD ONLY".to_string()
            } else {
                self.clip.img_folder.clone()
            },
            stream_folder: self.clip.img_folder.clone(),
            frames: self.clip.frame_count,
            date: self.clip.date.clone(),
            status: self.status.clone(),
            speed: self.speed.clone(),
            progress: self.progress,
            error_log: self.error_log.clone(),
            // Skip mode never reads `fps` — showing it would imply a setting
            // that has no effect on a plain file copy. Nor does a captured
            // video, which carries its own rate.
            settings_summary: if is_source_copy || self.clip.video_file.is_some() {
                codec_label
            } else {
                match self.take_fps {
                    Some(fps) => format!("{} @ {}fps (as captured)", codec_label, fps),
                    None => format!("{} @ {}fps (Render Settings)", codec_label, self.fps),
                }
            },
            output_path: self.output_path.clone(),
            output_size_bytes: self.output_size_bytes,
            take_folder: self.clip.take_folder.clone(),
            take_key: take_key(std::path::Path::new(&self.clip.take_folder)).unwrap_or_default(),
            codec_id: self.codec.to_str_id().to_string(),
            custom_codec_args: self.custom_codec_args.clone(),
            skip_available: clip_is_skip_eligible(&self.clip),
            history: {
                let stream = attempt_stream(&self.clip);
                self.history
                    .iter()
                    .filter(|h| h.attempt.stream == stream)
                    .cloned()
                    .collect()
            },
            current_attempt: self.current_attempt,
        }
    }
}

// ── Manager state ────────────────────────────────────────────────────────────

pub struct RenderManager {
    jobs: Arc<Mutex<Vec<RenderJobRuntime>>>,
    /// A Start holds the run, from its claim until the batch's end or that
    /// Start's refusal. Written only under `jobs`.
    is_rendering: Arc<AtomicBool>,
    /// The Start holding the run may still be refused (#1881): a hand-off
    /// waits (`render_start.rs`).
    starting: AtomicBool,
    /// Clear Queue (#70) while a batch holds the run: the scheduler cancels
    /// every row and the list is emptied once the renders have stopped, as a
    /// Rendering row can't be removed under a live FFmpeg; the recovery file
    /// goes at once and nothing writes it while set (#1904). Set and cleared
    /// only under `jobs` (`render_clear.rs`, #1885).
    clearing: Arc<AtomicBool>,
    /// Every Clear Queue that emptied the list (at once, at a batch's end, or
    /// at a Start's commit or refusal), counted under `jobs`, so a hand-off
    /// that waited says why its row is gone (`render_start.rs`).
    clears: Arc<AtomicUsize>,
    /// Every batch that ended (`end_batch_if_idle`), counted under `jobs`, so
    /// a hand-off that finds nothing queued can tell that a batch which has
    /// since ended took its clip (#2024).
    batches_ended: Arc<AtomicUsize>,
    /// Every cancel request that caught a Queued or Rendering row, and every
    /// Queued row taken out of the list (Remove, Delete Take, a scan that
    /// finds its take gone), counted under `jobs`: such a row since a
    /// hand-off's queue may be its clip's, so a batch that ended since did
    /// not take that clip (#2024). Clear Queue is counted by `clears`.
    cancels: AtomicUsize,
    wake_lock: Arc<Mutex<Option<RenderWakeLock>>>,
    render_session: Arc<Mutex<Option<RenderSessionData>>>,
    /// Persisted so Start can run the existing job list again (after a
    /// Reset) without a fresh scan+payload.
    last_config: Arc<Mutex<Option<RenderConfig>>>,
    /// Why a recovered batch has no `last_config` (#770): what Start says
    /// instead of "nothing queued" until a scan replaces the batch.
    recovery_gap: Arc<Mutex<Option<String>>>,
    /// JIT export-drive reservation ledger — bytes each concurrently-running
    /// `run_render_job` has provisionally claimed per drive, so one job's
    /// drive check accounts for what other in-flight jobs have already
    /// claimed instead of only seeing the drive's live free-space number
    /// (which several jobs starting in the same scheduler tick would all
    /// see as identical).
    export_reservations: Arc<Mutex<HashMap<PathBuf, u64>>>,
    /// A Scan for Takes is walking the folders (#772): a second one waits.
    scanning: AtomicBool,
    /// The next unused job id: a scan merges into the list (#772), so new
    /// rows take ids no earlier row had. Read and written under `jobs`.
    next_job_id: AtomicUsize,
    /// Render While Capturing (#861): set while a capture batch runs with it
    /// on. Renders then start up to [`Self::renders_while_capturing`] at a
    /// time, and each take whose clip finished goes at once rather than when
    /// the render batch ends.
    while_capturing: Arc<AtomicBool>,
    /// How many renders run at once beside that capture (Render While
    /// Capturing's "Renders at once"), set when the batch starts.
    renders_while_capturing: Arc<AtomicUsize>,
    /// The capture is held between clips for space (#861): nothing records,
    /// so renders started now get the machine as they would without a capture.
    capture_held: Arc<AtomicBool>,
    /// The volume a held capture waits on for room (#1438): queued renders
    /// of takes there start first, since only they free it.
    room_volume: Arc<RwLock<Option<String>>>,
    /// The export folders as Settings saved them last (#1430).
    export_dirs: LiveExportDirs,
    /// "Resumable renders" as Settings saved it last (#1451).
    resumable: LiveResumable,
    ffmpeg: LiveFfmpegPath,
}

/// One render job of a take, for Render While Capturing's space check (#861).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TakeRender {
    pub status: String,
    pub output_path: String,
    pub output_size_bytes: Option<u64>,
}

struct SchedulerHandles {
    jobs: Arc<Mutex<Vec<RenderJobRuntime>>>,
    is_rendering: Arc<AtomicBool>,
    clearing: Arc<AtomicBool>,
    clears: Arc<AtomicUsize>,
    batches_ended: Arc<AtomicUsize>,
    wake_lock: Arc<Mutex<Option<RenderWakeLock>>>,
    render_session: Arc<Mutex<Option<RenderSessionData>>>,
    export_reservations: Arc<Mutex<HashMap<PathBuf, u64>>>,
    while_capturing: Arc<AtomicBool>,
    renders_while_capturing: Arc<AtomicUsize>,
    capture_held: Arc<AtomicBool>,
    room_volume: Arc<RwLock<Option<String>>>,
    export_dirs: LiveExportDirs,
    resumable: LiveResumable,
}

/// What one job's config takes from the moment it starts rather than from
/// the batch's: the export folders (#1430) and "Resumable renders" (#1451)
/// as Settings has them now, its share of the threads (and the live one its
/// segments recount from, #1512), the runners its segments may use (#1512),
/// and its clip tag.
struct PerJob {
    export_directories: Vec<PathBuf>,
    thread_share: usize,
    clip_tag: Option<String>,
    resumable: bool,
    live_thread_share: LiveThreadShare,
    segment_runners: SegmentRunners,
}

/// The config `job` renders with: codec and fps from the job itself, not
/// the batch's shared config (see the comment on `RenderJobRuntime`), and
/// `per_job`. The rest (FFmpeg path, source folder) is the batch's: the
/// scheduler keeps its FFmpeg current each pass (`FfmpegInUse`).
fn job_config(config: &RenderConfig, job: &RenderJobRuntime, per_job: PerJob) -> RenderConfig {
    RenderConfig {
        export_directories: per_job.export_directories,
        target_codec: job.codec,
        custom_codec_args: job.custom_codec_args.clone(),
        fps: job.fps,
        max_concurrent_renders: per_job.thread_share,
        clip_tag: per_job.clip_tag,
        resumable_renders: per_job.resumable,
        live_thread_share: per_job.live_thread_share,
        segment_runners: per_job.segment_runners,
        ..config.clone()
    }
}

/// Back to Queued with the run's leftovers cleared, keeping the job's own
/// codec/fps (see `reset_render_job`).
fn requeue(job: &mut RenderJobRuntime) {
    job.status = "Queued".to_string();
    job.progress = 0;
    job.speed = String::new();
    job.error_log = None;
    job.output_size_bytes = None;
    job.cancel_flag = Arc::new(AtomicBool::new(false));
}

impl RenderManager {
    pub fn new() -> Self {
        Self {
            jobs: Arc::new(Mutex::new(Vec::new())),
            is_rendering: Arc::new(AtomicBool::new(false)),
            starting: AtomicBool::new(false),
            clearing: Arc::new(AtomicBool::new(false)),
            clears: Arc::new(AtomicUsize::new(0)),
            batches_ended: Arc::new(AtomicUsize::new(0)),
            cancels: AtomicUsize::new(0),
            wake_lock: Arc::new(Mutex::new(None)),
            render_session: Arc::new(Mutex::new(None)),
            last_config: Arc::new(Mutex::new(None)),
            recovery_gap: Arc::new(Mutex::new(None)),
            export_reservations: Arc::new(Mutex::new(HashMap::new())),
            scanning: AtomicBool::new(false),
            next_job_id: AtomicUsize::new(0),
            while_capturing: Arc::new(AtomicBool::new(false)),
            renders_while_capturing: Arc::new(AtomicUsize::new(1)),
            capture_held: Arc::new(AtomicBool::new(false)),
            room_volume: Arc::new(RwLock::new(None)),
            export_dirs: LiveExportDirs::default(),
            resumable: LiveResumable::default(),
            ffmpeg: LiveFfmpegPath::default(),
        }
    }

    /// What the exports running now have claimed on `volume`
    /// (`export_reservations`): room a capture clip sent to that drive
    /// would compete for (#1489).
    pub(crate) fn exports_reserved_on(&self, volume: &str) -> u64 {
        lock_or_recover(&self.export_reservations)
            .iter()
            .filter(|(path, _)| native::hlcr::take_cleanup::volume_of(path) == volume)
            .map(|(_, &bytes)| bytes)
            .sum()
    }

    /// Render While Capturing (#861): a capture batch with it on started
    /// (true) or ended (false), with `renders` running at once beside it.
    pub(crate) fn set_while_capturing(&self, on: bool, renders: usize) {
        self.renders_while_capturing
            .store(renders.max(1), Ordering::SeqCst);
        self.while_capturing.store(on, Ordering::SeqCst);
        self.capture_held.store(false, Ordering::SeqCst);
    }

    /// The capture holds between clips (true) or records again (false).
    pub(crate) fn set_capture_held(&self, held: bool) {
        self.capture_held.store(held, Ordering::SeqCst);
    }

    /// The export folders as Settings has them (#1430), which settings
    /// loading and `save_settings` update: a running batch's next renders go
    /// to them, and so does Start Render Batch on the rows already listed.
    pub(crate) fn export_dirs(&self) -> LiveExportDirs {
        self.export_dirs.clone()
    }

    /// "Resumable renders" as Settings has it (#1451), which settings loading
    /// and `save_settings` update: each render reads it as it starts.
    pub(crate) fn resumable(&self) -> LiveResumable {
        self.resumable.clone()
    }

    /// FFmpeg as Settings has it (#1658), read again by Start and each render.
    pub(crate) fn ffmpeg(&self) -> LiveFfmpegPath {
        self.ffmpeg.clone()
    }

    /// The volume (`volume_of`) a capture holds for room on, whose takes'
    /// renders start first (#1438), or `None` once it has room again.
    pub(crate) fn set_room_volume(&self, volume: Option<String>) {
        *write_or_recover(&self.room_volume) = volume;
    }

    /// The render jobs of the take(s) under `folder`, a capture block's
    /// folder: HLAE writes the take into a `take0000` folder inside it.
    pub(crate) fn renders_under(&self, folder: &str) -> Vec<TakeRender> {
        let key = native::hlcr::take_cleanup::folder_key(folder);
        lock_or_recover(&self.jobs)
            .iter()
            .filter(|j| {
                let job = native::hlcr::take_cleanup::folder_key(&j.clip.take_folder);
                job == key || job.starts_with(&format!("{key}\\"))
            })
            .map(|j| TakeRender {
                status: j.status.clone(),
                output_path: j.output_path.clone(),
                output_size_bytes: j.output_size_bytes,
            })
            .collect()
    }

    /// Whether any render is queued or running.
    pub(crate) fn has_pending_renders(&self) -> bool {
        lock_or_recover(&self.jobs)
            .iter()
            .any(|j| j.status == "Queued" || j.status == "Rendering")
    }

    /// The statuses of the jobs rendering from `take_folder`: two for a take
    /// with a HUD pair, none for a take not in the list. Delete Take (#644)
    /// refuses on these.
    pub(crate) fn take_statuses(&self, take_folder: &str) -> Vec<String> {
        lock_or_recover(&self.jobs)
            .iter()
            .filter(|j| j.clip.take_folder == take_folder)
            .map(|j| j.status.clone())
            .collect()
    }

    /// The automatic take cleanup's (#644) `remove_take_rows`: refuses, under
    /// the same lock the scheduler starts jobs under, while any row of the
    /// take is queued or rendering, rather than dropping a queued row.
    pub(crate) fn remove_idle_take_rows(
        &self,
        app: &AppHandle,
        take_folder: &str,
    ) -> Result<(), String> {
        {
            let mut jobs = lock_or_recover(&self.jobs);
            let statuses: Vec<&str> = jobs
                .iter()
                .filter(|j| j.clip.take_folder == take_folder)
                .map(|j| j.status.as_str())
                .collect();
            if let Some(refusal) = crate::take_cleanup_manager::busy_refusal(take_folder, &statuses)
            {
                return Err(refusal);
            }
            jobs.retain(|j| j.clip.take_folder != take_folder);
        }
        settle_batch_state(self);
        emit_jobs_snapshot(app, &self.jobs);
        Ok(())
    }

    /// Take folders with a job queued or rendering, as `folder_key`s: the
    /// automatic take cleanup (#644) never touches one.
    pub(crate) fn busy_take_keys(&self) -> std::collections::HashSet<String> {
        lock_or_recover(&self.jobs)
            .iter()
            .filter(|j| j.status == "Queued" || j.status == "Rendering")
            .map(|j| native::hlcr::take_cleanup::folder_key(&j.clip.take_folder))
            .collect()
    }

    /// The Render tab's own spelling of a take folder, found by `folder_key`:
    /// the scanner and the list can spell one folder differently, and the
    /// rows are matched by their exact text.
    pub(crate) fn listed_take_folder(&self, key: &str) -> Option<String> {
        lock_or_recover(&self.jobs)
            .iter()
            .find(|j| native::hlcr::take_cleanup::folder_key(&j.clip.take_folder) == key)
            .map(|j| j.clip.take_folder.clone())
    }

    /// The queued jobs' takes and settings, for [`first_wave_pieces`]: copied
    /// out so the estimates, which read take headers, run without the lock.
    pub(crate) fn queued_takes(&self) -> Vec<QueuedTake> {
        lock_or_recover(&self.jobs)
            .iter()
            .filter(|j| j.status == "Queued")
            .map(|j| QueuedTake {
                clip: j.clip.clone(),
                codec: j.codec,
                custom_args: j.custom_codec_args.clone(),
                // The scheduler hands each job its own fps snapshot.
                fps: j.fps,
            })
            .collect()
    }

    /// Takes these takes' rows out of the list before their folders go to the
    /// Recycle Bin (#644), checking under the same lock that none is rendering,
    /// so a Reset can't start one in between. A queued row goes with the rest:
    /// the scheduler starts jobs under this lock too, so a job removed here
    /// never starts, which is how Delete Take pulls a take from the queue.
    pub(crate) fn remove_take_rows(
        &self,
        app: &AppHandle,
        take_folders: &[String],
    ) -> Result<(), String> {
        {
            let mut jobs = lock_or_recover(&self.jobs);
            for folder in take_folders {
                let statuses: Vec<&str> = jobs
                    .iter()
                    .filter(|j| &j.clip.take_folder == folder)
                    .map(|j| j.status.as_str())
                    .collect();
                if let Some(refusal) = crate::take_delete_manager::refusal(folder, &statuses) {
                    return Err(refusal);
                }
            }
            self.remove_rows(&mut jobs, |j| take_folders.contains(&j.clip.take_folder));
        }
        settle_batch_state(self);
        emit_jobs_snapshot(app, &self.jobs);
        Ok(())
    }

    /// Whether this process already holds a batch (#771): a page reload
    /// over it is not an interruption to recover from.
    fn holds_batch(&self) -> bool {
        self.is_rendering.load(Ordering::SeqCst) || !lock_or_recover(&self.jobs).is_empty()
    }

    fn views(&self) -> Vec<RenderJobView> {
        lock_or_recover(&self.jobs)
            .iter()
            .map(RenderJobRuntime::to_view)
            .collect()
    }

    /// What Start runs with, and how many rows it starts. A recovered batch
    /// that couldn't rebuild its config says what a scan has to fill in.
    /// `jobs` is the list, which the caller holds locked.
    fn start_config(&self, jobs: &[RenderJobRuntime]) -> Result<(RenderConfig, usize), String> {
        let starting = jobs.iter().filter(|j| j.status == "Queued").count();
        if starting == 0 {
            return Err(crate::messages::NOTHING_QUEUED_TO_RENDER.to_string());
        }
        let queued = lock_or_recover(&self.last_config).clone();
        match queued {
            Some(mut config) => {
                // The folders Settings has now, not the ones the last scan
                // brought (#1430).
                let live = self.export_dirs.dirs();
                if !live.is_empty() {
                    config.export_directories = live;
                }
                Ok((config, starting))
            }
            None => Err(lock_or_recover(&self.recovery_gap)
                .clone()
                .unwrap_or_else(|| crate::messages::NOTHING_QUEUED_TO_RENDER.to_string())),
        }
    }

    /// Puts an autosaved batch back as the job list (#770), with the config
    /// Start needs rebuilt from the autosave and the current settings.
    fn install_recovered(
        &self,
        session: RenderSessionData,
        settings: &RecoverySettings,
    ) -> Vec<RenderJobView> {
        let jobs = recovered_jobs(&session);
        match recovered_config(&session, settings) {
            Ok(config) => {
                *lock_or_recover(&self.last_config) = Some(config);
                *lock_or_recover(&self.recovery_gap) = None;
            }
            Err(gap) => {
                log_markdown(&crate::messages::render::recover_gap(&gap));
                *lock_or_recover(&self.last_config) = None;
                *lock_or_recover(&self.recovery_gap) = Some(gap);
            }
        }
        *lock_or_recover(&self.jobs) = jobs;
        *lock_or_recover(&self.render_session) = Some(session);
        self.views()
    }

    fn handles(&self) -> SchedulerHandles {
        SchedulerHandles {
            jobs: self.jobs.clone(),
            is_rendering: self.is_rendering.clone(),
            clearing: self.clearing.clone(),
            clears: self.clears.clone(),
            batches_ended: self.batches_ended.clone(),
            wake_lock: self.wake_lock.clone(),
            render_session: self.render_session.clone(),
            export_reservations: self.export_reservations.clone(),
            while_capturing: self.while_capturing.clone(),
            renders_while_capturing: self.renders_while_capturing.clone(),
            capture_held: self.capture_held.clone(),
            room_volume: self.room_volume.clone(),
            export_dirs: self.export_dirs.clone(),
            resumable: self.resumable.clone(),
        }
    }
}

fn emit_jobs_snapshot(app: &AppHandle, jobs: &Arc<Mutex<Vec<RenderJobRuntime>>>) {
    let views: Vec<RenderJobView> = lock_or_recover(jobs)
        .iter()
        .map(RenderJobRuntime::to_view)
        .collect();
    let _ = app.emit("render_jobs_snapshot", views);
}

/// What the log says about a render that just ended (#1864). `took_ms` is
/// measured by the caller. Footage is the take's frames over the rate it was
/// captured at: a video take carries its own rate and ignores Render
/// Settings' Source FPS, so without a recorded rate its footage is left out.
/// It is left out too when this render resumed an earlier one: a resumed
/// render reuses the segments that attempt finished and times only the rest,
/// so time against the whole take would flatter the ratio. The renderer says
/// so itself (`RenderUpdate::Resumed`, #2006), as it alone knows whether it
/// kept segments: a guess from the history missed a resume at another
/// rate and claimed one when the segments were thrown away. The file's size
/// is only for a render that finished.
fn ended_render_stats(job: &RenderJobRuntime, success: bool, took_ms: Option<u64>) -> RenderStats {
    let rate = if job.clip.video_file.is_some() {
        job.take_fps
    } else {
        Some(job.take_fps.unwrap_or(job.fps))
    };
    RenderStats {
        took_ms,
        size_bytes: if success { job.output_size_bytes } else { None },
        footage_ms: if job.resumed {
            None
        } else {
            rate.and_then(|fps| render_log_stats::footage_ms(job.clip.frame_count, fps))
        },
    }
}

/// Notes whether row `id`'s render in progress kept segments an earlier one
/// finished, as the renderer reports it (#2006).
fn note_resumed(jobs: &Mutex<Vec<RenderJobRuntime>>, id: &str, kept: bool) {
    if let Some(job) = lock_or_recover(jobs).iter_mut().find(|j| j.id == id) {
        job.resumed = kept;
    }
}

impl RenderJobRuntime {
    /// Records that an attempt started at `started` (Unix ms): what the next
    /// update finds it by, its monotonic clock, and no kept segments yet, so
    /// a retry that renders in one piece never inherits the last attempt's
    /// resume (#2006).
    fn begin_attempt(&mut self, started: u64) {
        self.current_attempt = Some(started);
        self.attempt_clock = Some(std::time::Instant::now());
        self.resumed = false;
    }
}

/// Milliseconds since the Unix epoch, 0 when the clock reads before it.
fn unix_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Applies one update from a running job. Returns the take folder of a job
/// that just finished successfully, for the automatic take cleanup (#644).
fn apply_render_update(
    app: &AppHandle,
    jobs: &Arc<Mutex<Vec<RenderJobRuntime>>>,
    render_session: &Arc<Mutex<Option<RenderSessionData>>>,
    totals: &mut BatchTotals,
    update: RenderUpdate,
) -> Option<String> {
    match update {
        RenderUpdate::Progress(id, pct) => {
            if let Some(job) = lock_or_recover(jobs).iter_mut().find(|j| j.id == id) {
                job.progress = pct;
            }
            None
        }
        RenderUpdate::Speed(id, speed) => {
            if let Some(job) = lock_or_recover(jobs).iter_mut().find(|j| j.id == id) {
                job.speed = speed;
            }
            None
        }
        RenderUpdate::Resumed(id, kept) => {
            note_resumed(jobs, &id, kept);
            None
        }
        RenderUpdate::Status(id, status) => {
            if let Some(job) = lock_or_recover(jobs).iter_mut().find(|j| j.id == id) {
                job.status = status;
            }
            None
        }
        RenderUpdate::OutputPath(id, path) => {
            if let Some(job) = lock_or_recover(jobs).iter_mut().find(|j| j.id == id) {
                // Stat'd once, here, rather than on every `to_view()` call —
                // this only ever arrives once per job, right after the file
                // has been fully written (see run_render_job), so this is
                // both the one moment the size is knowable and the only
                // moment it needs computing.
                job.output_size_bytes = std::fs::metadata(&path).ok().map(|m| m.len());
                job.output_path = path;
            }
            None
        }
        RenderUpdate::Finished(id, success, err_log) => {
            // `just_finished` is keyed on `success` alone, deliberately not
            // on the `job.status == "Rendering"` guard below: on the real
            // completion path run_render_job sends Status("Finished") *then*
            // Finished(true, None), so by the time this arrives job.status
            // already reads "Finished" and that guard has already tripped —
            // it exists to stop this generic transition from clobbering a
            // more specific status a preceding Status update already set
            // (e.g. never overwrite "Cancelled" with "Error"), not to gate
            // "is this the one authoritative completion". Each run_render_job
            // invocation sends exactly one Finished, at its single return
            // point, so success=true can't double-fire this within one run;
            // recover_render_batch separately can't trigger it at all, since
            // it repopulates already-Finished jobs by constructing them
            // directly rather than replaying this update.
            let mut just_finished = None;
            let mut just_failed = None;
            let mut attempt_ended = None;
            // The finished attempt as the take's history now holds it, sent
            // with `render_take_finished` so the project records the video
            // (#1264).
            let mut finished_attempt: Option<RenderAttempt> = None;
            // How long it took, how big the file is and how long the footage
            // plays, for the log lines and the batch's totals (#1864).
            let mut stats = RenderStats::default();
            let mut outcome_seen: Option<RenderOutcome> = None;
            let (mut codec_label, mut custom_args) = (String::new(), None::<String>);
            {
                let mut guard = lock_or_recover(jobs);
                if let Some(job) = guard.iter_mut().find(|j| j.id == id) {
                    // #438: how this attempt ended, for the take's history.
                    // Status updates have already run, so "Cancelled" is
                    // already set for a cancelled job.
                    let took_ms = job
                        .attempt_clock
                        .take()
                        .map(|clock| clock.elapsed().as_millis() as u64);
                    stats = ended_render_stats(job, success, took_ms);
                    (codec_label, custom_args) = take_codec(&job.codec, &job.custom_codec_args);
                    if let Some(started) = job.current_attempt.take() {
                        let outcome = if success {
                            RenderOutcome::Finished
                        } else if job.status == "Cancelled" {
                            RenderOutcome::Cancelled
                        } else {
                            RenderOutcome::Failed
                        };
                        outcome_seen = Some(outcome);
                        let error = (outcome == RenderOutcome::Failed)
                            .then(|| err_log.as_deref().and_then(first_error_line))
                            .flatten();
                        let path = if success {
                            job.output_path.clone()
                        } else {
                            String::new()
                        };
                        let size = if success { job.output_size_bytes } else { None };
                        if let Some(entry) = job
                            .history
                            .iter_mut()
                            .rev()
                            .find(|h| h.attempt.started_unix_ms == started)
                        {
                            entry.attempt.outcome = outcome;
                            entry.attempt.output_path = path.clone();
                            entry.attempt.output_size_bytes = size;
                            entry.attempt.error = error.clone();
                            entry.output_exists = success;
                            if success {
                                finished_attempt = Some(entry.attempt.clone());
                            }
                        }
                        attempt_ended = Some((
                            job.clip.take_folder.clone(),
                            started,
                            attempt_stream(&job.clip),
                            outcome,
                            path,
                            size,
                            error,
                        ));
                    }
                    if job.status == "Rendering" {
                        job.status = if err_log.is_some() {
                            "Error".to_string()
                        } else {
                            "Finished".to_string()
                        };
                        if job.status == "Finished" {
                            job.progress = 100;
                        }
                    }
                    if success {
                        just_finished = Some((
                            job.clip.take_folder.clone(),
                            job.clip.base_name.clone(),
                            job.clip.clip_type,
                            job.output_path.clone(),
                        ));
                    } else {
                        just_failed = Some((job.clip.base_name.clone(), err_log.clone()));
                    }
                    job.error_log = err_log;
                }
            }
            if let Some(outcome) = outcome_seen {
                totals.add(outcome, &stats);
            }
            if let Some((take_folder, started, stream, outcome, path, size, error)) = attempt_ended
                && let Err(e) = native::hlcr::take_meta::record_render_end(
                    std::path::Path::new(&take_folder),
                    started,
                    &stream,
                    outcome,
                    &path,
                    size,
                    error,
                )
            {
                log_markdown(&crate::messages::render::history_end_not_recorded(
                    &take_folder,
                    &e,
                ));
            }
            log_custom_args_once(custom_args.as_deref());
            if let Some((take_folder, base_name, clip_type, _)) = &just_finished {
                let key = take_key(std::path::Path::new(take_folder));
                let content_hash = finished_attempt
                    .as_ref()
                    .zip(key.as_deref())
                    .and_then(|(attempt, key)| stamp_finished_render(attempt, key));
                log_markdown(&crate::messages::render::take_finished(
                    &id,
                    &key,
                    take_folder,
                    base_name,
                    clip_type,
                    &codec_label,
                    &stats,
                ));
                let _ = app.emit(
                    "render_take_finished",
                    serde_json::json!({
                        "job_id": id.clone(),
                        "take_key": key,
                        "take_folder": take_folder,
                        "base_name": base_name,
                        "clip_type": clip_type,
                        "render": finished_attempt,
                        "content_hash": content_hash,
                    }),
                );
            }
            if let Some((base_name, err_log)) = &just_failed {
                log_markdown(&crate::messages::render::take_failed(
                    &id,
                    base_name,
                    err_log.as_deref().unwrap_or("(no error log)"),
                    &codec_label,
                    &stats,
                ));
            }
            // Autosave only tracks success; the row is checked under the jobs
            // lock, so a Retry that just put it back is not marked done.
            if success {
                mark_finished_in_autosave_to(&autosave_path(), jobs, render_session, &id);
            }
            just_finished.map(|(take_folder, _, _, _)| take_folder)
        }
    }
}

/// Concurrent job scheduler — ports dev's `HlcrState::update_channels`
/// per-frame scheduling loop (`hlcr/ui.rs`, deleted at HEAD) to a periodic
/// async poll: starts queued jobs up to `max_concurrent_renders` FFmpegs,
/// gives the runners no queued job needs to running segmented renders'
/// segments (`RunnerBook`, #1512), sharing the CPU threads between the
/// FFmpegs running (`share_for`, so a lone one gets them all) and keeping
/// that share current for the segments (#1512), and tears down (wake lock,
/// autosave lockfile) once nothing is Rendering or Queued. Only a committed
/// Start runs one (`_committed`).
fn spawn_scheduler(
    app: AppHandle,
    handles: SchedulerHandles,
    mut config: RenderConfig,
    mut ffmpeg: FfmpegInUse,
    _committed: start::Committed,
) {
    tokio::spawn(async move {
        let (tx, rx) = std::sync::mpsc::channel::<RenderUpdate>();
        // Takes with a job that finished in this run, for the automatic take
        // cleanup (#644) once the run ends.
        let mut finished_takes: Vec<String> = Vec::new();
        // What this run's renders add up to, for its end line (#1864).
        let mut totals = BatchTotals::default();
        let batch_started = std::time::Instant::now();
        // The export pool follows Settings while the batch runs (#1430):
        // Render While Capturing keeps one batch going for days.
        let mut export_dirs = handles.export_dirs.follow(&config.export_directories);
        // So does the FFmpeg (#1658): a Retry after fixing the setting runs it.
        // Each take folder's volume, looked up once (it asks Windows): the
        // start order reads it under the jobs lock every pass while a capture
        // holds (#1438).
        let mut take_volumes: HashMap<String, String> = HashMap::new();
        // The thread share every job of this run follows (#1512), set at the
        // end of each pass.
        let live_thread_share = LiveThreadShare::new(config.max_concurrent_renders.max(1));
        // Each running job's runners (#1512), regranted at the end of each pass.
        let mut runner_book = RunnerBook::default();

        loop {
            // Studio is closing (#1439): its way out has stopped the renders
            // and removes their files. The loop stops at once, so nothing new
            // starts, no stopped render is recorded as failed, and the
            // autosave stays for the recovery offer at the next start.
            if native::hlcr::renderer::is_exiting() {
                return;
            }
            handles.cancel_rows_if_clearing();

            // Read every pass: a capture starting or ending changes it (#861).
            let while_capturing = handles.while_capturing.load(Ordering::SeqCst);
            // Held between clips, nothing records: renders starting now run
            // as they would with no capture (measured on #861: a lone ProRes
            // render is 3x faster on every core than on a quarter of them).
            let game_busy = while_capturing && !handles.capture_held.load(Ordering::SeqCst);
            let max_concurrent = concurrency_cap(
                config.max_concurrent_renders,
                game_busy.then(|| handles.renders_while_capturing.load(Ordering::SeqCst)),
            );
            let game = Game::recording_if(game_busy);
            let mut dirty = false;
            let mut rendered_now: Vec<String> = Vec::new();
            while let Ok(update) = rx.try_recv() {
                if let Some(take_folder) = apply_render_update(
                    &app,
                    &handles.jobs,
                    &handles.render_session,
                    &mut totals,
                    update,
                ) {
                    // A HUD pair's two jobs can finish in one pass: the take
                    // is looked at once.
                    if while_capturing && !rendered_now.contains(&take_folder) {
                        rendered_now.push(take_folder.clone());
                    }
                    if !finished_takes.contains(&take_folder) {
                        finished_takes.push(take_folder);
                    }
                }
                dirty = true;
            }
            // While a capture runs, a take goes as soon as its clip is
            // finished (#861), so the batch gets the space back; the rest
            // still wait for the batch's end below.
            if !rendered_now.is_empty() {
                if dirty {
                    emit_jobs_snapshot(&app, &handles.jobs);
                }
                finished_takes.retain(|t| !rendered_now.contains(t));
                crate::take_cleanup_manager::after_takes_rendered(&app, rendered_now);
            }

            let mut attempts_started: Vec<(String, RenderAttempt)> = Vec::new();
            let (exports_now, exports_changed) = export_dirs.current();
            let exports_now = exports_now.to_vec();
            if exports_changed {
                log_markdown(&crate::messages::render::export_dirs_changed(&exports_now));
            }
            // Once a pass, before the jobs lock: every job of it runs the same.
            ffmpeg.apply_for(&app, &mut config, handles.resumable.is_on());
            let started_any = {
                let mut guard = lock_or_recover(&handles.jobs);
                // FFmpegs, not rows: a segmented render may run several (#1512).
                runner_book.forget_ended(&guard);
                let active_count = runner_book.occupied(&guard);
                let mut started = 0usize;
                // Checked again under the lock: the way out or a Clear Queue
                // may have begun since the top of this pass.
                if handles.may_start_rows(
                    active_count,
                    max_concurrent,
                    native::hlcr::renderer::is_exiting(),
                ) {
                    let limit = max_concurrent - active_count;
                    let queued_count = guard.iter().filter(|j| j.status == "Queued").count();
                    let jobs_starting = queued_count.min(limit);
                    // The renders running once these start, so a lone job
                    // gets every thread instead of only 1/max of them; while
                    // a capture runs (#861), one usual render's share.
                    let rendering = guard.iter().filter(|j| j.status == "Rendering").count();
                    let starting_share = share_for(
                        rendering + jobs_starting,
                        config.max_concurrent_renders,
                        game,
                    );
                    // Before any job starts: one spawned in this pass must
                    // not read the share of the pass before (#1512).
                    live_thread_share.set(starting_share);

                    let room_volume = read_or_recover(&handles.room_volume).clone();
                    let order = start_order(
                        guard
                            .iter()
                            .enumerate()
                            .filter(|(_, j)| j.status == "Queued")
                            .map(|(i, j)| {
                                let on = room_volume.as_ref().is_some_and(|v| {
                                    *take_volumes
                                        .entry(j.clip.take_folder.clone())
                                        .or_insert_with(|| {
                                            native::hlcr::take_cleanup::volume_of(Path::new(
                                                &j.clip.take_folder,
                                            ))
                                        })
                                        == *v
                                });
                                (i, on)
                            }),
                    );
                    for index in order {
                        let job = &mut guard[index];
                        if started >= limit {
                            break;
                        }
                        if job.status == "Queued" {
                            job.status = "Rendering".to_string();
                            // #438: recorded as Started before
                            // FFmpeg runs, written once the lock is released.
                            let attempt = RenderAttempt {
                                started_unix_ms: unix_now_ms(),
                                stream: attempt_stream(&job.clip),
                                codec: job.codec.to_str_id().to_string(),
                                custom_codec_args: if job.codec == RenderCodec::Custom {
                                    job.custom_codec_args.clone()
                                } else {
                                    String::new()
                                },
                                fps: job.take_fps.unwrap_or(job.fps),
                                outcome: RenderOutcome::Started,
                                output_path: String::new(),
                                output_size_bytes: None,
                                error: None,
                            };
                            job.begin_attempt(attempt.started_unix_ms);
                            // #1442: the tag the project finds this video by.
                            let clip_tag = take_key(std::path::Path::new(&job.clip.take_folder))
                                .map(|key| {
                                    ClipTag::new(&key, attempt.started_unix_ms, &attempt.stream)
                                        .to_string()
                                });
                            job.history.push(HistoryEntry {
                                attempt: attempt.clone(),
                                output_exists: false,
                            });
                            attempts_started.push((job.clip.take_folder.clone(), attempt));
                            let job_id = job.id.clone();
                            let clip = job.clip.clone();
                            let cancel_flag = job.cancel_flag.clone();
                            let job_config = job_config(
                                &config,
                                job,
                                PerJob {
                                    export_directories: exports_now.to_vec(),
                                    thread_share: starting_share,
                                    clip_tag,
                                    resumable: handles.resumable.is_on(),
                                    live_thread_share: live_thread_share.clone(),
                                    segment_runners: runner_book.link(&job_id),
                                },
                            );
                            let tx2 = tx.clone();
                            let reservations = handles.export_reservations.clone();
                            tokio::spawn(async move {
                                run_render_job(
                                    job_id,
                                    clip,
                                    job_config,
                                    tx2,
                                    cancel_flag,
                                    reservations,
                                )
                                .await;
                            });
                            started += 1;
                        }
                    }
                }
                // Every pass, not only when a job starts: with nothing
                // queued, free runners go to running segmented renders, and
                // a segment's threads follow the FFmpegs running (#1512), or
                // keep the batch's share while a capture runs.
                runner_book.regrant(
                    &guard,
                    max_concurrent,
                    ShareFor {
                        live: &live_thread_share,
                        batch_renders: config.max_concurrent_renders,
                        game,
                    },
                );
                started > 0
            };
            for (take_folder, attempt) in attempts_started {
                if let Err(e) = native::hlcr::take_meta::record_render_start(
                    std::path::Path::new(&take_folder),
                    &attempt,
                ) {
                    log_markdown(&crate::messages::render::history_start_not_recorded(
                        &take_folder,
                        &e,
                    ));
                }
            }

            if dirty || started_any {
                emit_jobs_snapshot(&app, &handles.jobs);
            }

            // The check and the teardown happen under one jobs lock: a scan
            // merging Queued rows in (#772) either lands before it, and the
            // loop keeps going for them, or after it, and writes its own
            // autosave once this one is gone.
            if native::hlcr::renderer::is_exiting() {
                return;
            }
            if handles.end_batch_if_idle(&autosave_path()) {
                break;
            }

            tokio::time::sleep(Duration::from_millis(150)).await;
        }

        log_markdown(&crate::messages::render::scheduler_exiting(
            &totals,
            batch_started.elapsed().as_millis() as u64,
        ));
        emit_jobs_snapshot(&app, &handles.jobs);
        let _ = app.emit("render_batch_finished", serde_json::json!({}));
        // After the batch's own end, so its summary and the finish step
        // (#440) count these rows before they leave the list.
        crate::take_cleanup_manager::after_render_batch(&app, finished_takes);
    });
}

impl SchedulerHandles {
    /// Ends the batch when no row is Rendering or Queued: the wake lock, the
    /// recovery file and its session, `is_rendering` and the rest go in the
    /// same jobs lock as the check. A scan, a Retry or a Reset (which write the
    /// file under that lock) either land before it, and the loop keeps going
    /// for their rows, or after it, and find no batch running.
    fn end_batch_if_idle(&self, autosave: &Path) -> bool {
        let mut guard = lock_or_recover(&self.jobs);
        if guard
            .iter()
            .any(|j| j.status == "Rendering" || j.status == "Queued")
        {
            return false;
        }
        *lock_or_recover(&self.wake_lock) = None; // Drop releases the wake lock.
        let _ = std::fs::remove_file(autosave);
        *lock_or_recover(&self.render_session) = None;
        // Clear Queue (#70) asked while this batch ran: every render has
        // stopped by now, so the whole list can go.
        if self.clearing.swap(false, Ordering::SeqCst) {
            guard.clear();
            self.clears.fetch_add(1, Ordering::SeqCst);
            log_markdown(crate::messages::render::CLEAR_QUEUE_EMPTIED);
        }
        self.is_rendering.store(false, Ordering::SeqCst);
        self.batches_ended.fetch_add(1, Ordering::SeqCst);
        lock_or_recover(&STREAM_TAG_FAILURES).clear();
        true
    }
}

/// Scans and stages a batch as `Queued` jobs — real rows in the job table,
/// each with its own settings snapshot and (for an OBS-shaped take) a
/// Skip toggle — without starting the scheduler. Split from starting so a
/// batch has a genuine "queued, not yet running" window: the previous
/// single Start action queued and launched the scheduler in the same call,
/// which for a small batch (especially Skip jobs, which are a plain file
/// copy) left no realistic time to review or toggle anything before it was
/// already done.
///
/// A scan merges into the list rather than replacing it (#772), so it works
/// while rows are Queued or Rendering and renders keep running: see
/// `merge_scan` for what happens to each row. A second scan while one runs
/// is refused.
#[tauri::command]
pub async fn queue_render_batch(
    app: AppHandle,
    state: tauri::State<'_, RenderManager>,
    payload: RenderBatchPayload,
) -> Result<ScanMergeSummary, String> {
    if state.scanning.swap(true, Ordering::SeqCst) {
        return Err(crate::messages::RENDER_SCAN_ALREADY_RUNNING.to_string());
    }
    let result = scan_and_merge(&app, &state, payload).await;
    state.scanning.store(false, Ordering::SeqCst);
    result
}

/// Scan for Takes' count of takes found, sent at most every ~33 ms (#954,
/// CLAUDE.md's telemetry throttle): a folder of hundreds of takes used to
/// send an event per take.
#[derive(Default)]
struct ScanCountThrottle {
    found: u32,
    sent: u32,
    last_sent: Option<std::time::Instant>,
}

impl ScanCountThrottle {
    /// One more take found at `now`: the count to send now, if any.
    fn found_one(&mut self, now: std::time::Instant) -> Option<u32> {
        self.found += 1;
        let due = self
            .last_sent
            .is_none_or(|t| now.duration_since(t) >= std::time::Duration::from_millis(33));
        if !due {
            return None;
        }
        self.last_sent = Some(now);
        self.sent = self.found;
        Some(self.found)
    }

    /// The count once the scan is done, when the last one sent was short.
    fn last(&self) -> Option<u32> {
        (self.found != self.sent).then_some(self.found)
    }
}

async fn scan_and_merge(
    app: &AppHandle,
    state: &RenderManager,
    payload: RenderBatchPayload,
) -> Result<ScanMergeSummary, String> {
    log_markdown(&crate::messages::render::queue_batch_starting(
        payload.render_directories.len(),
        &payload.codec,
        payload.fps,
        payload.max_concurrent_renders,
    ));

    // The folders of the rows already listed, to tell a take that is gone
    // from one this scan just didn't reach. Checked with the walk below, off
    // the jobs lock.
    let mut known_folders: Vec<String> = lock_or_recover(&state.jobs)
        .iter()
        .map(|j| j.clip.take_folder.clone())
        .collect();
    known_folders.sort();
    known_folders.dedup();

    let scan_app = app.clone();
    let clip_names = payload.clip_names.clone();
    let batch_capture_fps = payload.capture_fps;
    let (scanned, gone_folders): (Vec<ScannedTake>, HashSet<String>) =
        crate::messages::spawn_blocking_result(tokio::task::spawn_blocking({
            let dirs = payload.render_directories.clone();
            move || {
                let source_folders: Vec<PathBuf> = dirs.into_iter().map(PathBuf::from).collect();
                let (clip_tx, clip_rx) = std::sync::mpsc::channel();
                let (status_tx, status_rx) = std::sync::mpsc::channel::<String>();

                // scan_folder_background sends one status line per take it finds
                // (blocking, on this thread); drain it concurrently on its own
                // thread so the frontend gets live progress instead of the whole
                // batch arriving at once when the scan finishes. Exits on its own
                // once status_tx drops (scan_folder_background returns below).
                // The line wants the count, not the names (#954): sent at most
                // every ~33 ms, and once more at the end.
                let status_thread = std::thread::spawn(move || {
                    let mut throttle = ScanCountThrottle::default();
                    while status_rx.recv().is_ok() {
                        if let Some(found) = throttle.found_one(std::time::Instant::now()) {
                            let _ = scan_app
                                .emit("render_scan_status", serde_json::json!({ "found": found }));
                        }
                    }
                    if let Some(found) = throttle.last() {
                        let _ = scan_app
                            .emit("render_scan_status", serde_json::json!({ "found": found }));
                    }
                });

                // scan_folder_background is blocking and exhausts sends before returning.
                // try_recv is therefore race-free here.
                scan_folder_background(source_folders, clip_tx, status_tx);
                let _ = status_thread.join();

                let mut clips: Vec<ClipData> = Vec::new();
                while let Ok(clip) = clip_rx.try_recv() {
                    clips.push(clip);
                }
                // Each take's history and surviving output are read here too,
                // so the merge below only moves rows around under the lock.
                let scanned: Vec<ScannedTake> = clips
                    .into_iter()
                    .map(|mut clip| {
                        clip.clip_name = take_key(std::path::Path::new(&clip.take_folder))
                            .and_then(|key| clip_names.get(&key).cloned());
                        let history = history_for(&clip.take_folder);
                        // A stream rendered before, with the file still
                        // there, comes in as Finished (#70): Start renders
                        // what has no render yet, and Retry queues it again.
                        let finished_output =
                            last_finished_output(&history, &attempt_stream(&clip));
                        let take_fps = take_rate(
                            native::hlcr::take_meta::recorded_fps(std::path::Path::new(
                                &clip.take_folder,
                            )),
                            batch_capture_fps,
                        );
                        ScannedTake {
                            clip,
                            history,
                            finished_output,
                            take_fps,
                        }
                    })
                    .collect();
                let gone: HashSet<String> = known_folders
                    .into_iter()
                    .filter(|f| !std::path::Path::new(f).is_dir())
                    .collect();
                (scanned, gone)
            }
        }))
        .await?;

    let ffmpeg_path = path_for_setting(&payload.ffmpeg_path);
    let export_directories: Vec<PathBuf> = payload
        .export_directories
        .iter()
        .map(PathBuf::from)
        .collect();
    let config = RenderConfig {
        ffmpeg_path,
        source_folder: payload
            .render_directories
            .first()
            .cloned()
            .unwrap_or_default(),
        export_directories,
        fps: payload.fps.max(1),
        target_codec: RenderCodec::from_str_id(&payload.codec),
        custom_codec_args: payload.custom_codec_args.clone(),
        max_concurrent_renders: payload.max_concurrent_renders.max(1),
        clip_tag: None,
        resumable_renders: true,
        live_thread_share: Default::default(),
        segment_runners: Default::default(),
    };
    let new_job_settings = NewJobSettings {
        codec: config.target_codec,
        custom_codec_args: config.custom_codec_args.clone(),
        fps: config.fps,
    };

    let (summary, empty) = state.merge_into_list(
        &autosave_path(),
        scanned,
        &gone_folders,
        &new_job_settings,
        &config,
    )?;
    log_markdown(&crate::messages::render::queue_batch_found(
        summary.total,
        summary.added,
        summary.refreshed,
        summary.kept,
        summary.gone,
        summary.gone_queued,
    ));

    if empty {
        settle_batch_state(state);
    } else {
        // What the next Start runs with; a batch already rendering keeps the
        // config it started with.
        *lock_or_recover(&state.last_config) = Some(config);
        *lock_or_recover(&state.recovery_gap) = None;
    }

    emit_jobs_snapshot(app, &state.jobs);

    Ok(summary)
}

/// One queued job's take and settings, as [`first_wave_pieces`] reads them.
pub(crate) struct QueuedTake {
    clip: ClipData,
    codec: RenderCodec,
    custom_args: String,
    fps: u32,
}

/// What room the cleanup before a batch makes for each render (#1451).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PieceRoom {
    /// A long take's segments and clip together, else the clip alone, as
    /// the render itself falls back (`SpaceNeed::fallback_pieces`).
    SegmentsFirst,
    /// The clip alone, with no fallback, so no take is deleted for segment
    /// room: "Resumable renders" is off, or no export folder's path is short
    /// enough for a segment folder (`renderer::segments_fit_under`).
    ClipAlone,
}

impl PieceRoom {
    /// The room for a batch starting with `resumable` on or off and
    /// `export_dirs`.
    fn for_batch(resumable: bool, export_dirs: &[PathBuf]) -> Self {
        let fits = export_dirs
            .iter()
            .any(|dir| native::hlcr::renderer::segments_fit_under(dir));
        if resumable && fits {
            Self::SegmentsFirst
        } else {
            Self::ClipAlone
        }
    }
}

/// What the first jobs to start need on the export drives, one figure per
/// job, since each job writes to one drive: the largest `max_concurrent`
/// estimates among the `queued` takes ([`RenderManager::queued_takes`]),
/// which is what `run_render_job`'s drive routing checks as they start
/// together, with room as `room` says. Later jobs reserve from what
/// finished renders actually wrote (#120). Reads take headers: run it off
/// the async worker.
fn first_wave_pieces(
    queued: &[QueuedTake],
    max_concurrent: usize,
    room: PieceRoom,
) -> (Vec<u64>, Option<Vec<u64>>) {
    let largest = |mut estimates: Vec<u64>| {
        estimates.sort_unstable_by(|a, b| b.cmp(a));
        estimates.truncate(max_concurrent.max(1));
        estimates
    };
    let one_piece = largest(
        queued
            .iter()
            .map(|t| job_reservation_estimate(&t.clip, t.codec, &t.custom_args))
            .collect(),
    );
    if room == PieceRoom::ClipAlone {
        return (one_piece, None);
    }
    let peak = queued
        .iter()
        .map(|t| job_peak_reservation_estimate(&t.clip, t.codec, &t.custom_args, t.fps))
        .collect();
    (largest(peak), Some(one_piece))
}

/// Starts the scheduler on whatever `queue_render_batch` already staged.
/// Takes no settings of its own — a queued job carries its own
/// codec/fps snapshot (including any Skip toggle applied while it sat
/// Queued); concurrency and the source folder come from the queue payload
/// via `last_config`, while the FFmpeg and the export folders are Settings' as
/// they are at Start (#1658, #1430) and are followed while the batch runs.
///
/// Every Queued row renders (#70): the tick boxes scope Cancel, Retry,
/// Remove and Delete, not Start. A row to leave out is cancelled or removed.
///
/// `handoff` is Render While Capturing's: it queues each clip and calls this,
/// and a batch that already runs takes the clip, so that is a success
/// (#1868); it waits out another Start's FFmpeg check, and is refused while
/// Clear Queue stops the batch (#1881, `claim_start`). Any other Start while
/// a batch runs is refused. `clears_seen` is the `clears` of the queue's
/// summary, so a Clear Queue that took the clip just before this Start is
/// refused in its own words too (#2011, `cleared_since_queue`); "Finish clips
/// automatically" sends it too, with `handoff` off (#2023). A hand-off's
/// `ends_seen` and `cancels_seen` are the summary's `batches_ended` and
/// `cancels`, so a batch that took the clip and ended before this Start is
/// no failure (#2024, `taken_by_ended_batch`).
#[tauri::command]
pub async fn start_queued_render(
    app: AppHandle,
    state: tauri::State<'_, RenderManager>,
    handoff: Option<bool>,
    clears_seen: Option<usize>,
    ends_seen: Option<usize>,
    cancels_seen: Option<usize>,
) -> Result<(), String> {
    let autosave = autosave_path();
    let send_list = || emit_jobs_snapshot(&app, &state.jobs);
    let by = start::StartBy::from_command(handoff, clears_seen, ends_seen, cancels_seen);
    let Some((claim, config, starting)) =
        state.claim_start_settled(by, &autosave, &send_list).await?
    else {
        return Ok(());
    };
    // The FFmpeg Settings has now (#1658). A missing pick is never refused
    // here: it falls back or is announced, and a render with none fails on
    // its own. This fails only when its blocking task panicked or was
    // cancelled (a JoinError); `claim` then gives the run back as it drops.
    let (config, ffmpeg) = state.ffmpeg().start_for(&app, config).await?;
    let committed = claim.commit()?;
    // "Resumable renders" (#1451) as Settings has it now. Each render reads
    // it again as it starts (`job_config`), so a change reaches a running
    // batch's next renders; this is the value for the room made up front and
    // the batch's first log line.
    let resumable = state.resumable().is_on();

    // #644: with "Only when space is needed", finished takes make room on the
    // export drives before the first jobs reserve theirs there; not for a
    // batch Clear Queue stops, which also stops a cleanup already running.
    let makes_room = crate::take_cleanup_manager::makes_room(&app);
    if state.makes_room_for_start(makes_room, &config.export_directories) {
        let stop = state.make_room_stop();
        let queued = state.queued_takes();
        let targets = config.export_directories.clone();
        let max_concurrent = config.max_concurrent_renders;
        let room = PieceRoom::for_batch(resumable, &config.export_directories);
        let cleanup_app = app.clone();
        let _ = crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
            let (pieces, fallback_pieces) = first_wave_pieces(&queued, max_concurrent, room);
            let need = native::hlcr::take_cleanup::SpaceNeed {
                targets,
                pieces,
                fallback_pieces,
                headroom_bytes: native::hlcr::renderer::EXPORT_SAFETY_MARGIN_BYTES,
            };
            crate::take_cleanup_manager::make_room(
                &cleanup_app,
                crate::take_cleanup_manager::RoomFor::Finish,
                need,
                Some(&stop),
                crate::take_cleanup_manager::ShortReport::Report,
                |_, _, _| {},
            );
        }))
        .await;
    }

    log_markdown(&crate::messages::render::scheduler_starting(starting));
    // Which FFmpeg this batch runs and whether renders are resumable, once,
    // off the async worker (#1451); the batch doesn't wait for it.
    let ffmpeg_path = config.ffmpeg_path.clone();
    tokio::task::spawn_blocking(move || {
        log_markdown(&native::hlcr::renderer::render_batch_start_line(
            &ffmpeg_path,
            resumable,
        ));
    });
    // The last step that can still be refused is behind us: the recovery file
    // is written only for a batch that really starts (#1690).
    state.write_start_autosave(&config);
    *lock_or_recover(&state.wake_lock) = hold_render_wake_lock();
    spawn_scheduler(app, state.handles(), config, ffmpeg, committed);

    Ok(())
}

/// Changes one Queued job's codec — the VirtualDub-style per-job setting
/// `RenderJobRuntime` already carries, exposed here specifically so a job can
/// be flipped to/from `SourceCopy` ("Skip, keep original") before it starts.
/// Refused once a job is no longer Queued: a running or finished job's
/// settings are fixed, matching `reset_render_job`'s own doc comment on why
/// per-job settings never change out from under a job in flight.
#[tauri::command]
pub async fn set_render_job_codec(
    app: AppHandle,
    state: tauri::State<'_, RenderManager>,
    job_id: String,
    codec: String,
    custom_codec_args: Option<String>,
) -> Result<(), String> {
    state.set_job_codec(
        &autosave_path(),
        &job_id,
        RenderCodec::from_str_id(&codec),
        custom_codec_args.unwrap_or_default(),
    )?;
    emit_jobs_snapshot(&app, &state.jobs);
    Ok(())
}

impl RenderManager {
    /// Cancels one row, under the jobs lock its caller holds: a Rendering
    /// row is told to stop and a Queued one becomes Cancelled, and either is
    /// counted in `cancels` for the hand-off's check (#2024). `None` for a
    /// row that is neither, left alone; else whether its status changed.
    fn cancel_row(&self, job: &mut RenderJobRuntime) -> Option<bool> {
        if job.status != "Queued" && job.status != "Rendering" {
            return None;
        }
        job.cancel_flag.store(true, Ordering::Relaxed);
        self.cancels.fetch_add(1, Ordering::SeqCst);
        let queued = job.status == "Queued";
        if queued {
            job.status = "Cancelled".to_string();
        }
        Some(queued)
    }

    /// Takes the rows `remove` picks out of the list, under the jobs lock
    /// its caller holds, counting each Queued one in `cancels` as a cancel
    /// is counted (#2024). Returns how many went.
    fn remove_rows(
        &self,
        jobs: &mut Vec<RenderJobRuntime>,
        remove: impl Fn(&RenderJobRuntime) -> bool,
    ) -> usize {
        let before = jobs.len();
        let queued = jobs
            .iter()
            .filter(|j| j.status == "Queued" && remove(j))
            .count();
        self.cancels.fetch_add(queued, Ordering::SeqCst);
        jobs.retain(|j| !remove(j));
        before - jobs.len()
    }
}

#[tauri::command]
pub async fn cancel_render_job(
    app: AppHandle,
    state: tauri::State<'_, RenderManager>,
    job_id: String,
) -> Result<(), String> {
    log_markdown(&crate::messages::render::cancel_job_requested(&job_id));
    let mut jobs = lock_or_recover(&state.jobs);
    let mutated = jobs
        .iter_mut()
        .find(|j| j.id == job_id)
        .and_then(|job| state.cancel_row(job))
        .unwrap_or(false);
    drop(jobs);
    if mutated {
        state.sync_idle_autosave();
    }
    // A Queued job's status just changed here, directly — not from inside
    // the scheduler loop, which is what every other snapshot emission relies
    // on and isn't running at all if Start Render Batch hasn't been clicked
    // yet. Without this, the row silently stays "Queued" in the UI until
    // something unrelated happens to trigger the next snapshot. See #121.
    if mutated {
        emit_jobs_snapshot(&app, &state.jobs);
    }
    Ok(())
}

/// Once a removal empties the job list entirely, there's nothing left to
/// Reset against — clear the batch-scoped state
/// (the old whole-batch cancel wiped it unconditionally), so a stale `last_config`/autosave file
/// doesn't linger describing a batch that no longer has any rows.
fn settle_batch_state(state: &RenderManager) {
    settle_batch_state_to(state, &autosave_path());
}

/// [`settle_batch_state`] with the recovery file at `autosave`. The empty
/// check and the resets share one jobs lock, so a scan merging rows in can't
/// land between them and lose its config and file (#1905 review).
fn settle_batch_state_to(state: &RenderManager, autosave: &Path) {
    let jobs = lock_or_recover(&state.jobs);
    if !jobs.is_empty() {
        drop(jobs);
        // Rows left: the recovery file offers only the ones still to render.
        state.sync_idle_autosave_to(autosave);
        return;
    }
    *lock_or_recover(&state.last_config) = None;
    *lock_or_recover(&state.recovery_gap) = None;
    let _ = std::fs::remove_file(autosave);
    *lock_or_recover(&state.render_session) = None;
}

/// Deletes one row outright — unlike Cancel, there's no Reset back from this.
/// Refused for a Rendering job: pulling its row out from under a live ffmpeg
/// process (still writing to `export_reservations`) has no defined outcome.
/// The frontend never shows the button in that state either; this is the
/// defense-in-depth backstop, matching `set_render_job_codec`'s own guard.
#[tauri::command]
pub async fn remove_render_job(
    app: AppHandle,
    state: tauri::State<'_, RenderManager>,
    job_id: String,
) -> Result<(), String> {
    let mut jobs = lock_or_recover(&state.jobs);
    let Some(idx) = jobs.iter().position(|j| j.id == job_id) else {
        return Err(crate::messages::no_such_job(&job_id));
    };
    if jobs[idx].status == "Rendering" {
        return Err(crate::messages::job_still_rendering(&job_id));
    }
    state.remove_rows(&mut jobs, |j| j.id == job_id);
    drop(jobs);
    log_markdown(&crate::messages::render::job_removed(&job_id));
    settle_batch_state(&state);
    emit_jobs_snapshot(&app, &state.jobs);
    Ok(())
}

/// Resets a Finished/Error/Cancelled job back to Queued (#70): it joins a
/// batch that is rendering, and otherwise waits for Start Render Batch like
/// every other Queued row. Reset never starts rendering on its own; doing so
/// started every other Queued row with it.
///
/// Deliberately does not touch `codec`/`fps` — a reset job re-renders with
/// exactly the settings it already carries (VirtualDub-style: each job owns
/// its settings, the panel is only ever a template for *new* jobs), never
/// whatever the panel currently shows.
fn log_requeued(state: &RenderManager, context: &str) {
    if state.is_rendering.load(Ordering::SeqCst) {
        log_markdown(&crate::messages::render::requeued_into_running_batch(
            context,
        ));
    } else {
        log_markdown(&crate::messages::render::requeued_waits_for_start(context));
    }
}

#[tauri::command]
pub async fn reset_render_job(
    app: AppHandle,
    state: tauri::State<'_, RenderManager>,
    job_id: String,
) -> Result<(), String> {
    let previous_status = state
        .requeue_rows(&autosave_path(), |j| j.id == job_id)?
        .into_iter()
        .next();
    log_markdown(&crate::messages::render::job_reset(
        &job_id,
        &previous_status,
    ));
    emit_jobs_snapshot(&app, &state.jobs);
    log_requeued(&state, &format!("reset_render_job {}", job_id));
    Ok(())
}

/// Cancelled, Finished or Error: a run that ended, which a reset can start
/// over.
fn is_terminal(job: &RenderJobRuntime) -> bool {
    job.status == "Cancelled" || job.status == "Finished" || job.status == "Error"
}

// ── Bulk actions on the Render tab's ticked rows (#70) ───────────────────────

/// `cancel_render_job` for several rows at once: a Rendering job stops, a
/// Queued one becomes Cancelled. Ids that are neither are left alone.
#[tauri::command]
pub async fn cancel_render_jobs(
    app: AppHandle,
    state: tauri::State<'_, RenderManager>,
    job_ids: Vec<String>,
) -> Result<(), String> {
    let mut cancelled = 0usize;
    let mut mutated = false;
    {
        let mut jobs = lock_or_recover(&state.jobs);
        for job in jobs.iter_mut().filter(|j| job_ids.contains(&j.id)) {
            if let Some(changed) = state.cancel_row(job) {
                cancelled += 1;
                mutated |= changed;
            }
        }
    }
    log_markdown(&crate::messages::render::ticked_jobs_cancelled(
        cancelled,
        job_ids.len(),
    ));
    // A Queued job changed status outside the scheduler loop, which may not
    // be running at all; the loop handles a Rendering one's own update.
    if mutated {
        state.sync_idle_autosave();
        emit_jobs_snapshot(&app, &state.jobs);
    }
    Ok(())
}

/// Cancels every job that is Queued right now and leaves a Rendering one
/// running. The status check and the change happen under one lock, so a job
/// the scheduler starts a moment earlier is never caught.
#[tauri::command]
pub async fn cancel_queued_render_jobs(
    app: AppHandle,
    state: tauri::State<'_, RenderManager>,
) -> Result<usize, String> {
    let mut cancelled = 0usize;
    {
        let mut jobs = lock_or_recover(&state.jobs);
        for job in jobs.iter_mut().filter(|j| j.status == "Queued") {
            state.cancel_row(job);
            cancelled += 1;
        }
    }
    log_markdown(&crate::messages::render::queued_jobs_cancelled(cancelled));
    if cancelled > 0 {
        state.sync_idle_autosave();
        emit_jobs_snapshot(&app, &state.jobs);
    }
    Ok(cancelled)
}

/// `reset_render_job` for several rows at once; only a Cancelled, Finished
/// or Error job goes back to Queued.
#[tauri::command]
pub async fn reset_render_jobs(
    app: AppHandle,
    state: tauri::State<'_, RenderManager>,
    job_ids: Vec<String>,
) -> Result<(), String> {
    let reset_count = state
        .requeue_rows(&autosave_path(), |j| {
            job_ids.contains(&j.id) && is_terminal(j)
        })?
        .len();
    if reset_count == 0 {
        return Ok(());
    }
    log_markdown(&crate::messages::render::ticked_jobs_reset(
        reset_count,
        job_ids.len(),
    ));
    emit_jobs_snapshot(&app, &state.jobs);
    log_requeued(&state, "reset_render_jobs");
    Ok(())
}

/// `remove_render_job` for several rows at once. A Rendering row stays, for
/// the reason `remove_render_job` gives; the rest of the ids still go.
#[tauri::command]
pub async fn remove_render_jobs(
    app: AppHandle,
    state: tauri::State<'_, RenderManager>,
    job_ids: Vec<String>,
) -> Result<usize, String> {
    let removed_count = {
        let mut jobs = lock_or_recover(&state.jobs);
        state.remove_rows(&mut jobs, |j| {
            j.status != "Rendering" && job_ids.contains(&j.id)
        })
    };
    if removed_count == 0 {
        return Ok(0);
    }
    log_markdown(&crate::messages::render::ticked_jobs_removed(
        removed_count,
        job_ids.len(),
    ));
    settle_batch_state(&state);
    emit_jobs_snapshot(&app, &state.jobs);
    Ok(removed_count)
}

/// Clear Queue (#70): every row goes. With a batch running, the renders are
/// cancelled first and the list is emptied once they have stopped
/// (`render_clear.rs`); the frontend confirms before asking for that.
#[tauri::command]
pub async fn clear_render_queue(
    app: AppHandle,
    state: tauri::State<'_, RenderManager>,
) -> Result<(), String> {
    let ClearOutcome::Cleared(count) = state.clear_or_defer(&autosave_path()) else {
        log_markdown(crate::messages::render::CLEAR_QUEUE_CANCELLING);
        return Ok(());
    };
    log_markdown(&crate::messages::render::queue_cleared(count));
    settle_batch_state(&state);
    emit_jobs_snapshot(&app, &state.jobs);
    Ok(())
}

/// Summed required-bytes estimate across every job still ahead of the
/// export pool — Queued and Rendering, not Finished/Error/Cancelled, which
/// have either already landed on disk or never will. Exposed so the Render
/// footer can show a "Required (Estimated)" figure mirroring Capture's own
/// Free+Required pair (issue #119).
///
/// Deliberately whole-queue, not just `export_reservations` (the JIT ledger,
/// which only ever holds bytes for jobs *currently* rendering) — a figure
/// that only reflects what's already in flight can't answer "will my batch
/// fit," which is the question this exists to answer. And deliberately a
/// loose upper bound, not a tight prediction, unlike Capture's figure — see
/// `job_reservation_estimate`'s own doc comment and #116's PR description
/// for real-vs-estimated size ratios observed live (~70-160x for
/// h264_nvenc). The frontend's label says so explicitly rather than implying
/// a number this loose is a real prediction.
#[tauri::command]
pub fn get_render_required_estimate_gb(state: tauri::State<'_, RenderManager>) -> f64 {
    let total: u64 = lock_or_recover(&state.jobs)
        .iter()
        .filter(|j| j.status == "Queued" || j.status == "Rendering")
        .map(|j| job_reservation_estimate(&j.clip, j.codec, &j.custom_codec_args))
        .sum();
    total as f64 / 1_073_741_824.0
}

/// On the blocking pool (#853): a disk-space cache miss re-lists every
/// volume, which can wait on a sleeping or network drive.
#[tauri::command]
pub async fn get_export_pool_free_gb(directories: Vec<String>) -> Result<f64, String> {
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        export_pool_free_gb(&directories)
    }))
    .await
}

fn export_pool_free_gb(directories: &[String]) -> f64 {
    let paths: Vec<PathBuf> = directories.iter().map(PathBuf::from).collect();
    native::sys::disk::pool_free_bytes(&paths) as f64 / 1_073_741_824.0
}

#[tauri::command(async)]
pub fn check_render_autosave(
    state: tauri::State<'_, RenderManager>,
) -> Option<RenderAutosaveSummary> {
    // A render can legitimately still be running when this fires: pressing
    // F5 reloads the frontend only, not this Rust process, so the autosave
    // file (written continuously as jobs finish, not just at batch end)
    // genuinely exists on disk even though nothing was actually interrupted
    // — the "recovery" prompt was firing on every reload of an active batch.
    // Only treat it as a real interruption when nothing is actively running,
    // and nothing is queued either (#771): a reload over a staged batch
    // leaves the file there too, and Recover would replace the live queue.
    state.recovery_offer_in(&autosave_path())
}

#[tauri::command(async)]
pub fn discard_render_autosave() -> Result<(), String> {
    match std::fs::remove_file(autosave_path()) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(crate::messages::failed_to_discard_render_autosave(e)),
    }
}

/// Repopulates the job table from `.render_autosave.json` — Completed jobs
/// show as "Finished"/100%, Pending ones as "Queued"/0%, both via stub
/// `ClipData` (the snapshot stores take_folder/name/status and the job's
/// codec/fps, not the full scanner output). Matches dev's own recovery flow exactly
/// (`main.rs`'s render-recovery modal rebuilds the same kind of stub with
/// blank stream/frames/date — dev never had richer data to recover either).
/// Does not auto-start rendering; the user still clicks Start Render, which
/// runs with the config rebuilt here (#770).
#[tauri::command(async)]
pub fn recover_render_batch(
    state: tauri::State<'_, RenderManager>,
    settings: tauri::State<'_, crate::settings_manager::SettingsManager>,
) -> Result<Vec<RenderJobView>, String> {
    let recovery_settings = RecoverySettings::from(&*lock_or_recover(&settings.inner));
    state.recover_from(&autosave_path(), &recovery_settings)
}

/// The job list as this process holds it (#771). The page asks for it on
/// load, since a webview reload (F5, HMR) keeps the queue here but the page
/// otherwise only learns of it from the next `render_jobs_snapshot`.
#[tauri::command(async)]
pub fn get_render_jobs(state: tauri::State<'_, RenderManager>) -> Vec<RenderJobView> {
    state.views()
}

#[cfg(test)]
#[path = "render_manager_tests.rs"]
mod tests;
