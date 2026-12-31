// studio/src-tauri/src/render_autosave.rs
//
// The render batch's crash-recovery lockfile (`.render_autosave.json`): where
// it lives, how the batch is written to it, and how a saved batch comes back
// as job rows and a Start config (#770, #1178). A child module of
// `render_manager`, which owns the job list these functions read and write.

use super::{HistoryEntry, RenderJobRuntime, RenderJobView, RenderManager, history_for, take_rate};
use crate::project_folders::ProjectKey;
use crate::render_export_dirs::{JobExportDirs, LiveExportDirs};
use crate::render_live_ffmpeg::path_for_setting;
use lock_recover::lock_or_recover;
use native::hlcr::autosave::{
    EndedRow, RenderJob as AutosaveJob, RenderJobStatus as AutosaveJobStatus, RenderSessionData,
};
use native::hlcr::config::{RenderCodec, RenderColours, RenderConfig};
use native::hlcr::scanner::{ClipData, ClipType};
use native::hlcr::take_cleanup::attempt_stream;
use native::log_markdown;
use native::sys::cloud_file::CloudCheck;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The app's recovery file in the app data folder. A test build panics here:
/// tests pass their own scratch path to the `_to` functions, and one that
/// reached the real file would delete a user's unfinished batch (#1881 review).
pub(super) fn autosave_path() -> PathBuf {
    #[cfg(test)]
    panic!("tests pass their own recovery file path, never the app data folder's");
    #[cfg(not(test))]
    native::shared::paths::get_appdata_dir().join(".render_autosave.json")
}

/// Writes the recovery file for `jobs` to `path`: `autosave_path()` in the
/// app, a scratch file in a test, so a test never touches the app data folder.
pub(super) fn write_autosave_to(
    path: &Path,
    render_session: &Arc<Mutex<Option<RenderSessionData>>>,
    jobs: &[RenderJobRuntime],
    config: &RenderConfig,
) {
    let head = RenderSessionData {
        source_folder: config.source_folder.clone(),
        fps: config.fps,
        target_codec: config.target_codec.to_str_id().to_string(),
        target_custom_codec_args: config.custom_codec_args.clone(),
        jobs: Vec::new(),
    };
    let mut held = lock_or_recover(render_session);
    let session = session_of_rows(head, jobs, held.as_ref());
    save_autosave_to(path, &session);
    *held = Some(session);
}

/// `head` (the batch's own settings) with the rows as its jobs. A recovery
/// queues what was left to render and brings the other rows back as they
/// were (#1730): see `ended_row`. `held` is the session the rows were last
/// saved in.
fn session_of_rows(
    head: RenderSessionData,
    jobs: &[RenderJobRuntime],
    held: Option<&RenderSessionData>,
) -> RenderSessionData {
    RenderSessionData {
        jobs: jobs
            .iter()
            .map(|j| AutosaveJob {
                ended: ended_row(j, held),
                ..autosave_job_of(j)
            })
            .collect(),
        ..head
    }
}

/// How the row `j` had ended, for one a recovery must not queue: one the
/// user cancelled, or one that had failed before this batch started. A row
/// that failed in this batch is offered again (#1916): it was left to render
/// when the batch began, so `held` still has it as that.
fn ended_row(j: &RenderJobRuntime, held: Option<&RenderSessionData>) -> Option<EndedRow> {
    if is_cancelled(j) {
        return Some(EndedRow::Cancelled);
    }
    let failed_in_this_batch = || {
        held.is_some_and(|s| {
            s.jobs
                .iter()
                .any(|rj| rj.is_left_to_render() && is_entry_for(rj, &j.clip))
        })
    };
    (j.status == "Error" && !failed_in_this_batch()).then(|| EndedRow::Error {
        log: j.error_log.clone(),
    })
}

/// A row the user cancelled: Cancelled, or Rendering with its stop asked
/// for (`cancel_row`) and not landed yet. Only a cancel sets a row's flag,
/// and a requeue gives the row a fresh one, so a running row with its flag
/// set is always on its way to Cancelled (or Finished, had it just ended).
/// Read under the jobs lock the flag is set under.
fn is_cancelled(j: &RenderJobRuntime) -> bool {
    j.status == "Cancelled" || (j.status == "Rendering" && j.cancel_flag.load(Ordering::Relaxed))
}

/// The row `j`'s entry as one left to render, or Completed for a Finished one.
fn autosave_job_of(j: &RenderJobRuntime) -> AutosaveJob {
    AutosaveJob {
        take_folder: j.clip.take_folder.clone(),
        output_path: j.output_path.clone(),
        // A take staged as Finished from its history (#70) comes back as
        // Finished after a recovery too.
        status: if j.status == "Finished" {
            AutosaveJobStatus::Completed
        } else {
            AutosaveJobStatus::Pending
        },
        ended: None,
        name: j.clip.base_name.clone(),
        codec: Some(j.codec.to_str_id().to_string()),
        custom_codec_args: Some(j.custom_codec_args.clone()),
        fps: Some(j.fps),
        take_fps: j.take_fps,
        export_directories: Some(
            j.export_dirs
                .dirs()
                .iter()
                .map(|d| d.to_string_lossy().into_owned())
                .collect(),
        ),
        export_project: j.export_dirs.project().map(str::to_string),
        capture_directory: j
            .capture_dir
            .as_ref()
            .map(|d| d.to_string_lossy().into_owned()),
        // A stub from an older file stays a stub, so a recovery after this
        // write still asks for a scan instead of failing at the audio check.
        clip: (!is_stub_clip(&j.clip)).then(|| j.clip.clone()),
    }
}

/// The blank clip `recovered_jobs` makes for an entry saved without one.
pub(super) fn is_stub_clip(clip: &ClipData) -> bool {
    clip.img_folder.is_empty() && clip.video_file.is_none() && clip.frame_count == 0
}

/// Brings the file in line with `jobs` while no batch runs: rewritten when a
/// Queued row is left to render, removed (with the session) when none is, as
/// the end of a batch does. The batch's own settings come from the session
/// the file was written from. Without one no batch is held (a scan's rows
/// that were never started, #2356): no file is made for them, and one on
/// disk is left as it is. It isn't this process's, as every path that drops
/// the session removes the file with it, so it is an earlier run's crashed
/// batch whose recovery prompt hasn't been answered yet.
pub(super) fn sync_idle_autosave_to(
    path: &Path,
    render_session: &Arc<Mutex<Option<RenderSessionData>>>,
    jobs: &[RenderJobRuntime],
) {
    let mut held = lock_or_recover(render_session);
    let head = match held.as_ref() {
        Some(s) => RenderSessionData {
            jobs: Vec::new(),
            ..s.clone()
        },
        None => return,
    };
    if !jobs.iter().any(|j| j.status == "Queued") {
        let _ = std::fs::remove_file(path);
        *held = None;
        return;
    }
    let session = session_of_rows(head, jobs, held.as_ref());
    save_autosave_to(path, &session);
    *held = Some(session);
}

/// A render of the row `id` finished: marks its entry Completed and writes
/// the file, but only while the row still reads Finished. A Retry that
/// landed between the job's own status and this update put it back to
/// Queued, and a Completed entry would recover it as done. The row check, the
/// mark and the write share one jobs lock, the order `requeue_rows` takes.
/// The entry may read Cancelled by then, when a Cancel reached the render as
/// FFmpeg ended (#1916). A row with no entry gets a Completed one, so a
/// recovery still lists the finished take.
pub(super) fn mark_finished_in_autosave_to(
    path: &Path,
    jobs: &Arc<Mutex<Vec<RenderJobRuntime>>>,
    render_session: &Arc<Mutex<Option<RenderSessionData>>>,
    id: &str,
) {
    let guard = lock_or_recover(jobs);
    let Some(job) = guard.iter().find(|j| j.id == id && j.status == "Finished") else {
        return;
    };
    if let Some(session) = lock_or_recover(render_session).as_mut() {
        if let Some(rj) = autosave_entry(session, &job.clip) {
            rj.status = AutosaveJobStatus::Completed;
            rj.ended = None;
            rj.output_path = job.output_path.clone();
        } else {
            session.jobs.push(autosave_job_of(job));
        }
        save_autosave_to(path, session);
    }
}

/// While a batch runs, marks the entries of the rows the user cancelled
/// (`is_cancelled`) as Cancelled and takes those of removed rows out of the
/// recovery file, so Studio closing or crashing before the batch ends does
/// not queue either again (#1916, #1730, #2248); the batch's end removes the
/// file as before. Only a cancelled row's entry that was left to render is
/// marked: a Completed stub of the same folder (matched on the folder alone)
/// is left. A removed row (Remove, Delete Take, take cleanup) leaves no row
/// for its entries, which go as the file written with no batch running leaves
/// them out. An entry saved without its clip stays while any row of its take
/// is listed, so of an older file's two Completed stubs for a HUD pair, both
/// stay while either row does. The caller holds the jobs lock, as every writer
/// of the file does. Nothing is written with no session kept (a Clear Queue
/// dropped it, #1904) or no entry changed.
pub(super) fn settle_unwanted_in_autosave_to(
    path: &Path,
    render_session: &Arc<Mutex<Option<RenderSessionData>>>,
    jobs: &[RenderJobRuntime],
) {
    let mut guard = lock_or_recover(render_session);
    let Some(session) = guard.as_mut() else {
        return;
    };
    let before = session.jobs.len();
    let mut marked = false;
    for job in jobs.iter().filter(|j| is_cancelled(j)) {
        if let Some(rj) = session
            .jobs
            .iter_mut()
            .find(|rj| rj.is_left_to_render() && is_entry_for(rj, &job.clip))
        {
            rj.ended = Some(EndedRow::Cancelled);
            marked = true;
        }
    }
    session
        .jobs
        .retain(|rj| jobs.iter().any(|j| is_entry_for(rj, &j.clip)));
    if marked || session.jobs.len() < before {
        save_autosave_to(path, session);
    }
}

/// The project `from` is named `to` now: every entry of its says so, in the
/// session the file was written from, or in the file itself while its batch
/// has not been recovered. Nothing is written when no entry is of `from`. The
/// caller holds the jobs lock, as every writer of the file does.
fn rename_project_in_autosave_to(
    path: &Path,
    render_session: &Arc<Mutex<Option<RenderSessionData>>>,
    from: &ProjectKey,
    to: &ProjectKey,
) {
    let mut guard = lock_or_recover(render_session);
    let mut on_disk = None;
    if guard.is_none() {
        on_disk = read_autosave(path);
    }
    let Some(session) = guard.as_mut().or(on_disk.as_mut()) else {
        return;
    };
    let mut renamed = false;
    for job in &mut session.jobs {
        if job.export_project.as_deref().map(ProjectKey::of).as_ref() == Some(from) {
            job.export_project = Some(to.as_str().to_string());
            renamed = true;
        }
    }
    if renamed {
        save_autosave_to(path, session);
    }
}

/// The recovery file at `path`; `None` when there is none, or none this
/// build reads.
fn read_autosave(path: &Path) -> Option<RenderSessionData> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// The capture folders of projects' own that the takes of `session` are in.
pub(super) fn capture_directories(session: &RenderSessionData) -> Vec<String> {
    let jobs = session.jobs.iter();
    jobs.filter_map(|j| j.capture_directory.clone()).collect()
}

/// The autosave's entry for the row rendering `clip`, found by take folder
/// and stream rather than by job id: a scan merges into the list (#772), so
/// an id is not the row's place in the autosave. A recovered stub saved
/// without its clip matches on the folder alone.
pub(super) fn autosave_entry<'a>(
    session: &'a mut RenderSessionData,
    clip: &ClipData,
) -> Option<&'a mut AutosaveJob> {
    session.jobs.iter_mut().find(|rj| is_entry_for(rj, clip))
}

/// Whether the autosave entry `rj` is the one of the row rendering `clip`
/// (`autosave_entry`).
fn is_entry_for(rj: &AutosaveJob, clip: &ClipData) -> bool {
    let stream = attempt_stream(clip);
    rj.take_folder == clip.take_folder
        && rj.clip.as_ref().is_none_or(|c| attempt_stream(c) == stream)
}

/// Writes `session` to the recovery file at `path` (`autosave_path()` in the
/// app, a scratch file in a test).
pub(super) fn save_autosave_to(path: &Path, session: &RenderSessionData) {
    let Ok(json) = serde_json::to_string_pretty(session) else {
        return;
    };
    // Through a temp file and a rename: the file is rewritten at every Start,
    // Retry and finish now, and a crash mid-write must not leave a cut-off
    // file that the recovery check reads as no file at all (#1690).
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    if let Err(e) = std::fs::write(&temp, json).and_then(|_| std::fs::rename(&temp, path)) {
        let _ = std::fs::remove_file(&temp);
        log_markdown(&crate::messages::render::autosave_write_failed(e));
    }
}

impl RenderManager {
    /// The project `from` is named `to` now (`project_folders::rename_project`):
    /// its folders, its rows and the recovery file. Returns how many rows.
    pub(crate) fn rename_project(&self, from: &ProjectKey, to: &ProjectKey) -> usize {
        self.rename_project_in(&autosave_path(), from, to)
    }

    pub(super) fn rename_project_in(
        &self,
        path: &Path,
        from: &ProjectKey,
        to: &ProjectKey,
    ) -> usize {
        if from == to {
            return 0;
        }
        // Before the jobs lock: a scan that merges from here on renames its
        // own rows (`follow_project`), and one that merged before is below.
        self.project_folders.rename(from, to);
        let mut jobs = lock_or_recover(&self.jobs);
        let rows = jobs
            .iter_mut()
            .map(|j| usize::from(j.export_dirs.follow_rename(&self.project_folders)))
            .sum();
        rename_project_in_autosave_to(path, &self.render_session, from, to);
        rows
    }

    /// Reads the recovery file and installs its batch. The file stays: the
    /// batch is still unfinished, so closing Studio before Start offers it
    /// again, and the end of the batch removes it (#1690).
    pub(super) fn recover_from(
        &self,
        path: &Path,
        settings: &RecoverySettings,
    ) -> Result<Vec<RenderJobView>, String> {
        let json = std::fs::read_to_string(path)
            .map_err(|e| crate::messages::render::autosave_read_failed(path.display(), e))?;
        let session: RenderSessionData = serde_json::from_str(&json)
            .map_err(|e| crate::messages::render::autosave_parse_failed(path.display(), e))?;
        Ok(self.install_recovered(session, settings))
    }

    /// What a start's recovery check offers from the file at `path`: nothing
    /// while this process still holds a batch (an F5 reload, #771), when
    /// there is no readable file, or when it has nothing left to render.
    pub(super) fn recovery_offer_in(&self, path: &Path) -> Option<RenderAutosaveSummary> {
        if self.holds_batch() {
            return None;
        }
        recovery_summary(read_autosave(path)?)
    }
}

#[derive(Serialize)]
pub struct RenderAutosaveSummary {
    pub source_folder: String,
    pub pending_count: usize,
    pub completed_count: usize,
}

/// What the recovery prompt offers, or `None` when no job is left to render
/// (cancelled rows and ones that had failed before are not, #1730):
/// a scan into a recovered batch (and any scan of an older build, #2356)
/// writes the autosave too, so one whose takes were all rendered before
/// leaves a file with nothing left to render, and the prompt said "didn't
/// finish cleanly" over "Pending: 0".
fn recovery_summary(session: RenderSessionData) -> Option<RenderAutosaveSummary> {
    let pending_count = session
        .jobs
        .iter()
        .filter(|j| j.is_left_to_render())
        .count();
    if pending_count == 0 {
        return None;
    }
    let completed_count = session
        .jobs
        .iter()
        .filter(|j| j.status == AutosaveJobStatus::Completed)
        .count();
    Some(RenderAutosaveSummary {
        source_folder: session.source_folder,
        pending_count,
        completed_count,
    })
}

/// The batch-wide settings a recovered batch takes from Settings, the same
/// ones the Render tab puts in a scan's payload. The autosave doesn't hold
/// them, but for a project's own folders, which each job carries
/// (`JobExportDirs::recovered`, `RenderJobRuntime::capture_dir`).
pub(super) struct RecoverySettings {
    ffmpeg_path: Option<String>,
    export_directories: Vec<String>,
    max_concurrent_renders: i32,
}

impl From<&crate::settings_manager::AppSettings> for RecoverySettings {
    fn from(s: &crate::settings_manager::AppSettings) -> Self {
        Self {
            ffmpeg_path: s.ffmpeg_path.clone(),
            export_directories: s.render_export_dirs.clone(),
            max_concurrent_renders: s.render_max_concurrent,
        }
    }
}

/// What Start says while the row `name`, saved without its scanned take, is
/// Queued.
pub(super) fn stub_needs_scan(name: &str) -> String {
    crate::messages::recovered_batch_needs_scan(&format!("the frames and audio of {name}"))
}

/// The `RenderConfig` Start needs for a recovered batch (#770): codec and
/// fps from the autosave (each job also carries its own), FFmpeg, export
/// pool (each job has its own there too) and concurrency from current settings. A Queued job the autosave
/// stored without its scanned take can't render, so that one needs a scan.
pub(super) fn recovered_config(
    session: &RenderSessionData,
    settings: &RecoverySettings,
) -> Result<RenderConfig, String> {
    if let Some(stub) = session
        .jobs
        .iter()
        .find(|j| j.is_left_to_render() && j.clip.is_none())
    {
        return Err(stub_needs_scan(&stub.name));
    }
    Ok(RenderConfig {
        ffmpeg_path: path_for_setting(&settings.ffmpeg_path),
        source_folder: session.source_folder.clone(),
        export_directories: settings
            .export_directories
            .iter()
            .filter(|d| !d.trim().is_empty())
            .map(PathBuf::from)
            .collect(),
        fps: session.fps.max(1),
        target_codec: RenderCodec::from_str_id(&session.target_codec),
        custom_codec_args: session.target_custom_codec_args.clone(),
        // Each job takes the setting as it starts (`job_config`).
        colours: RenderColours::Untagged,
        // The Render tab's own range for this field.
        max_concurrent_renders: settings.max_concurrent_renders.clamp(1, 8) as usize,
        clip_tag: None,
        resumable_renders: true,
        live_thread_share: Default::default(),
        segment_runners: Default::default(),
        stall_limit: Default::default(),
    })
}

/// Whether the file at `output_path` isn't the video of the newest render
/// `history` has there. A path it doesn't know (no history left) isn't judged,
/// nor is one with no file: its drive may only be unplugged.
fn name_was_taken(history: &[HistoryEntry], output_path: &str) -> bool {
    !output_path.is_empty()
        && history
            .iter()
            .rev()
            .find(|h| h.attempt.output_path == output_path)
            .is_some_and(|h| !h.output_exists)
        && Path::new(output_path).is_file()
}

/// The autosave's jobs as rows: Completed ones Finished, Pending ones Queued,
/// or Cancelled or Error as they were (`EndedRow`, #1730).
/// Each job recovers with its own codec/fps (#85): the snapshot records them
/// per job, and `set_render_job_codec` updates it when a job's Skip toggle
/// changes. A snapshot from before that falls back to the batch's. Its export
/// folders come back the same way ([`JobExportDirs::recovered`]). A finished
/// job comes back without its video when its take's history says the file there
/// isn't that video: another row's render may have taken its name since.
pub(super) fn recovered_jobs(
    session: &RenderSessionData,
    recovery: &RecoverySettings,
    live: &LiveExportDirs,
) -> Vec<RenderJobRuntime> {
    let mut cloud = CloudCheck::new();
    session
        .jobs
        .iter()
        .enumerate()
        .map(|(i, rj)| {
            let settings = session.job_settings(rj);
            let (status, progress, error_log) = match (&rj.status, &rj.ended) {
                (AutosaveJobStatus::Completed, _) => ("Finished", 100u32, None),
                (AutosaveJobStatus::Pending, None) => ("Queued", 0, None),
                (AutosaveJobStatus::Pending, Some(EndedRow::Cancelled)) => ("Cancelled", 0, None),
                (AutosaveJobStatus::Pending, Some(EndedRow::Error { log })) => {
                    ("Error", 0, log.clone())
                }
            };
            let history = history_for(&rj.take_folder, &mut cloud);
            let output_path = if name_was_taken(&history, &rj.output_path) {
                String::new()
            } else {
                rj.output_path.clone()
            };
            // Only worth a stat for a job that actually finished and has a real
            // path recorded — a re-queued job has neither yet.
            let output_size_bytes = (rj.status == AutosaveJobStatus::Completed
                && !output_path.is_empty())
            .then(|| std::fs::metadata(&output_path).ok().map(|m| m.len()))
            .flatten();
            RenderJobRuntime {
                id: i.to_string(),
                // The scanned clip when the autosave has it; otherwise a stub
                // that a re-scan fills in.
                clip: rj.clip.clone().unwrap_or_else(|| ClipData {
                    clip_name: None,
                    take_folder: rj.take_folder.clone(),
                    clip_type: ClipType::Single,
                    img_folder: String::new(),
                    // The autosave snapshot stores take_folder/name/status only, so
                    // this reconstruction cannot know which kind of take it was —
                    // wav-and-frames or OBS-shaped — the same reason `img_folder`
                    // and `video_file` are blank below. Guessing `Some("sound.wav")`
                    // here used to be harmless when every take had one; now that an
                    // OBS take legitimately has none, guessing would misrepresent
                    // it. `None` matches the rest of this stub's "unknown, a
                    // re-scan is what fills it in" treatment, and fails at
                    // `run_render_job`'s clear "no audio source" guard instead of a
                    // misleading "sound.wav not found" if resumed without a rescan.
                    wav_file: None,
                    base_name: rj.name.clone(),
                    frame_count: 0,
                    width: 0,
                    height: 0,
                    date: String::new(),
                    video_file: None,
                    alpha_folder: None,
                    partial: None,
                    has_no_sound: false,
                }),
                status: status.to_string(),
                speed: String::new(),
                progress,
                error_log,
                output_path,
                output_size_bytes,
                cancel_flag: Arc::new(AtomicBool::new(false)),
                codec: RenderCodec::from_str_id(&settings.codec),
                custom_codec_args: settings.custom_codec_args,
                fps: settings.fps,
                take_fps: take_rate(
                    native::hlcr::take_meta::recorded_fps(std::path::Path::new(&rj.take_folder)),
                    rj.take_fps,
                ),
                export_dirs: JobExportDirs::recovered(
                    rj.export_directories.as_deref(),
                    rj.export_project.as_deref(),
                    &recovery.export_directories,
                    live,
                ),
                capture_dir: rj.capture_directory.as_ref().map(PathBuf::from),
                history,
                current_attempt: None,
                attempt_clock: None,
                resumed: false,
            }
        })
        .collect()
}

#[cfg(test)]
pub(super) mod fixtures {
    use super::*;

    pub fn clip(take_folder: &str) -> ClipData {
        ClipData {
            clip_name: None,
            take_folder: take_folder.to_string(),
            clip_type: ClipType::Single,
            img_folder: "all".to_string(),
            wav_file: Some("sound.wav".to_string()),
            base_name: "take".to_string(),
            frame_count: 300,
            width: 1920,
            height: 1080,
            date: String::new(),
            video_file: None,
            alpha_folder: None,
            partial: None,
            has_no_sound: false,
        }
    }

    pub fn autosave_job(name: &str, status: AutosaveJobStatus, with_clip: bool) -> AutosaveJob {
        let take_folder = format!("Z:/no-such-takes/{}", name);
        AutosaveJob {
            output_path: String::new(),
            status,
            ended: None,
            name: name.to_string(),
            codec: Some("h264".to_string()),
            custom_codec_args: Some(String::new()),
            fps: Some(60),
            take_fps: None,
            export_directories: None,
            export_project: None,
            capture_directory: None,
            clip: with_clip.then(|| clip(&take_folder)),
            take_folder,
        }
    }

    pub fn session(jobs: Vec<AutosaveJob>) -> RenderSessionData {
        RenderSessionData {
            source_folder: "Z:/no-such-takes".to_string(),
            fps: 300,
            target_codec: "prores".to_string(),
            target_custom_codec_args: String::new(),
            jobs,
        }
    }

    /// `jobs` recovered from a file into rows.
    pub fn rows_of(jobs: Vec<AutosaveJob>) -> Vec<RenderJobRuntime> {
        recovered_jobs(&session(jobs), &settings(), &LiveExportDirs::default())
    }

    pub fn settings() -> RecoverySettings {
        RecoverySettings {
            ffmpeg_path: None,
            export_directories: vec!["E:/exports".to_string(), "  ".to_string()],
            max_concurrent_renders: 3,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;

    #[test]
    fn the_recovery_prompt_needs_a_job_left_to_render() {
        let done = session(vec![
            autosave_job("a", AutosaveJobStatus::Completed, true),
            autosave_job("b", AutosaveJobStatus::Completed, true),
        ]);
        assert!(recovery_summary(done).is_none());
        let summary = recovery_summary(session(vec![
            autosave_job("a", AutosaveJobStatus::Completed, true),
            autosave_job("b", AutosaveJobStatus::Pending, true),
        ]))
        .expect("a pending job is worth recovering");
        assert_eq!((summary.pending_count, summary.completed_count), (1, 1));
    }

    /// An autosave with HUD rows, as the old text-typed build wrote it: it
    /// loads into the same rows (clip types, pending and finished) and saves
    /// back the same JSON, so a batch recovered after an update is the one
    /// that was saved (#1811).
    #[test]
    fn an_autosave_with_hud_rows_loads_and_saves_back_unchanged() {
        let mut hud = autosave_job("hud", AutosaveJobStatus::Pending, true);
        if let Some(clip) = hud.clip.as_mut() {
            clip.clip_type = ClipType::HudOnly;
            clip.img_folder = "hudcolor".to_string();
            clip.alpha_folder = Some("hudalpha".to_string());
        }
        let session = session(vec![
            autosave_job("plain", AutosaveJobStatus::Pending, true),
            hud,
            autosave_job("done", AutosaveJobStatus::Completed, true),
        ]);
        let saved = serde_json::to_string(&session).unwrap();
        // The spelling the old build wrote, taken from the text itself.
        assert!(saved.contains(r#""clip_type":"hud_only""#));
        assert!(saved.contains(r#""clip_type":"single""#));

        let loaded: RenderSessionData = serde_json::from_str(&saved).unwrap();
        assert_eq!(serde_json::to_string(&loaded).unwrap(), saved);
        let rows = recovered_jobs(&loaded, &settings(), &LiveExportDirs::default());
        let kinds: Vec<_> = rows
            .iter()
            .map(|j| (j.clip.clip_type, j.status.as_str()))
            .collect();
        assert_eq!(
            kinds,
            [
                (ClipType::Single, "Queued"),
                (ClipType::HudOnly, "Queued"),
                (ClipType::Single, "Finished"),
            ]
        );
    }
}
