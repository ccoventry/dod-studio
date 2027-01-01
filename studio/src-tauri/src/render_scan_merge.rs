// studio/src-tauri/src/render_scan_merge.rs
//
// Scan for Takes merges into the queue (#772) instead of replacing it, so it
// works while a batch is queued or rendering. A child module of
// render_manager (declared there with `#[path]`): it works on the job rows
// that module keeps private. The merge is pure: everything that touches the
// disk (the folder walk, each take's history, whether a folder is gone) is
// done before it, off the jobs lock, and handed in; `merge_into_list` applies
// it to the list.

use super::autosave::{write_autosave_to, write_running_autosave_to};
use super::{
    HistoryEntry, RenderJobRuntime, RenderManager, attempt_stream, history_for,
    last_finished_output, newest_video, requeue, unix_now_ms,
};
use crate::take_leaving::ScanWindow;
use lock_recover::lock_or_recover;
use native::hlcr::config::{RenderCodec, RenderConfig};
use native::hlcr::scanner::ClipData;
use native::hlcr::take_cleanup::folder_key;
use native::hlcr::take_meta::{RenderAttempt, RenderOutcome};
use native::hlcr::take_recorded::{may_be_its_render, recorded_unix_ms};
use native::log_markdown;
use native::shared::paths::take_key;
use native::sys::cloud_file::CloudCheck;
use native::sys::file_presence::{FilePresence, FolderLook};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// One take stream the scan found, with what the disk says about it.
pub(super) struct ScannedTake {
    pub clip: ClipData,
    pub history: Vec<HistoryEntry>,
    /// `last_finished_output` of `history`: the newest finished render of
    /// this stream whose file is still there, a render of this take as it
    /// is now (`take_recorded`, #2365).
    pub finished_output: Option<(String, Option<u64>)>,
    /// The rate the take records it was captured at, if it does.
    pub take_fps: Option<u32>,
    /// When the take was recorded, as its files tell
    /// (`take_recorded::recorded_unix_ms`). Read only for a take whose folder
    /// is listed already, to tell whether its row's render is its own.
    pub recorded_unix_ms: Option<u64>,
    /// When the scan read `history`, ms since 1970: a render started since is
    /// not in it, nor may one started just before be.
    pub history_read_unix_ms: u64,
}

/// A folder to scan, spelled as a batch spells the Destination it captures
/// into (`patch::builder`), so its takes have the spelling their batch gave
/// them: Destinations is a text box, and `D:/Captures` works there.
pub(super) fn source_folder(dir: String) -> PathBuf {
    std::path::absolute(&dir).unwrap_or_else(|_| PathBuf::from(dir))
}

/// The rate a take was captured at: its own file's, else the batch's when the
/// caller knows it (#2010). A take rendered while its batch still runs has no
/// file yet, and its log line would leave the footage and speed ratio out.
pub(super) fn take_rate(recorded: Option<u32>, batch: Option<u32>) -> Option<u32> {
    recorded.or(batch.filter(|&fps| fps > 0))
}

/// The listed take folders that weren't there during a scan.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct MissingFolders {
    /// Deleted or moved, so their rows go.
    pub gone: HashSet<String>,
    /// Can't be reached now, their drive unplugged say: those takes may well
    /// be there, so their rows stay.
    pub out_of_reach: HashSet<String>,
}

/// What the walk found, read off the jobs lock: each take's history and
/// surviving output, and which listed folders (`known_folders`, the rows' take
/// folders when the scan started) weren't there. The merge then only moves
/// rows around under the lock.
pub(super) fn read_scanned(
    clips: Vec<ClipData>,
    known_folders: Vec<String>,
    clip_names: &HashMap<String, String>,
    batch_capture_fps: Option<u32>,
) -> (Vec<ScannedTake>, MissingFolders) {
    let listed: HashSet<String> = known_folders.iter().map(|f| folder_key(f)).collect();
    let mut cloud = CloudCheck::new();
    let scanned: Vec<ScannedTake> = clips
        .into_iter()
        .map(|mut clip| {
            clip.clip_name = take_key(Path::new(&clip.take_folder))
                .and_then(|key| clip_names.get(&key).cloned());
            let history_read_unix_ms = unix_now_ms();
            let history = history_for(&clip.take_folder, &mut cloud);
            // A stream rendered before, with the file still there, comes in
            // as Finished (#70): Start renders what has no render yet, and
            // Retry queues it again.
            let finished_output = last_finished_output(&history, &attempt_stream(&clip));
            let take_fps = take_rate(
                native::hlcr::take_meta::recorded_fps(Path::new(&clip.take_folder)),
                batch_capture_fps,
            );
            let recorded_unix_ms = listed
                .contains(&folder_key(&clip.take_folder))
                .then(|| recorded_unix_ms(Path::new(&clip.take_folder)))
                .flatten();
            ScannedTake {
                clip,
                history,
                finished_output,
                take_fps,
                recorded_unix_ms,
                history_read_unix_ms,
            }
        })
        .collect();
    let mut presence = FilePresence::new();
    let mut missing = MissingFolders::default();
    for folder in &known_folders {
        match presence.look_at_folder(Path::new(folder)) {
            FolderLook::There => {}
            FolderLook::Gone => {
                missing.gone.insert(folder.clone());
            }
            FolderLook::OutOfReach => {
                missing.out_of_reach.insert(folder.clone());
            }
        }
    }
    let scanned = still_on_disk(scanned, &known_folders, &mut missing.gone);
    (scanned, missing)
}

/// The takes whose folder is still there once the histories are read.
/// Reading them takes a while, and a take the walk found can be deleted
/// outside the app meanwhile; its row would point at a folder that is gone
/// (#2022). A listed take dropped here goes into `gone` too, so the merge
/// drops its row: one answer per folder, whichever check saw it go first (not
/// one whose drive went: its row stays as it was). A
/// take deleted by the app is left out by the scan's [`ScanWindow`] instead,
/// whatever is on disk.
fn still_on_disk(
    scanned: Vec<ScannedTake>,
    known_folders: &[String],
    gone: &mut HashSet<String>,
) -> Vec<ScannedTake> {
    let (kept, dropped): (Vec<ScannedTake>, Vec<ScannedTake>) = scanned
        .into_iter()
        .partition(|take| Path::new(&take.clip.take_folder).is_dir());
    let mut presence = FilePresence::new();
    for take in dropped {
        let key = folder_key(&take.clip.take_folder);
        let listed = known_folders.iter().find(|f| folder_key(f) == key);
        if let Some(listed) = listed
            && presence.look_at_folder(Path::new(listed)) == FolderLook::Gone
        {
            gone.insert(listed.clone());
        }
    }
    kept
}

/// What a new row is queued with: the panel's settings at scan time.
pub(super) struct NewJobSettings {
    pub codec: RenderCodec,
    pub custom_codec_args: String,
    pub fps: u32,
}

/// What a scan changed, for the toast and the log, and the counts Render
/// While Capturing's Start compares against (#2011, #2024).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct ScanMergeSummary {
    /// Take streams the scan found.
    pub total: usize,
    /// Rows added for takes the list didn't have.
    pub added: usize,
    /// Finished, failed or cancelled rows re-read from their take, and the
    /// `moved` ones.
    pub refreshed: usize,
    /// Rows whose take was found in another place, under another drive letter
    /// say, and follow it there.
    pub moved: usize,
    /// Rows left exactly as they were: Queued or Rendering (a render whose end
    /// has yet to be recorded included), or not found by this scan while their
    /// folder is still there or out of reach.
    pub kept: usize,
    /// Rows dropped because their take folder is gone.
    pub gone: usize,
    /// How many of `gone` were Queued: a render that will no longer happen.
    pub gone_queued: usize,
    /// Take folders found but left out because take cleanup or Delete Take is
    /// deleting them now, or a delete of them ended since the walk started
    /// (#2022); a HUD pair counts once.
    pub leaving: usize,
    /// Takes found but left out because a capture is still writing them
    /// (`takes_recording`); a HUD pair counts once. Set by the scan, which
    /// takes them out before the merge.
    pub recording: usize,
    /// Listed takes whose drive isn't connected now, so their rows were kept;
    /// a HUD pair counts once.
    pub out_of_reach: usize,
    /// The Clear Queues honoured when these rows went in, so Render While
    /// Capturing's Start can tell that one since took its clip (#2011).
    pub clears: usize,
    /// Rows this scan found that are Queued or Rendering after it: the rows
    /// a running batch can take.
    pub pending: usize,
    /// The batches ended when these rows went in, so Render While
    /// Capturing's Start can tell that one since took its clip (#2024);
    /// `None` when `pending` is 0, as a batch takes only those rows.
    pub batches_ended: Option<usize>,
    /// The cancels and Queued rows taken out (the manager's `cancels`) when
    /// these rows went in: one since may have been the clip's row, which no
    /// batch then took (#2024).
    pub cancels: usize,
}

/// A row's identity across scans: its take folder, however it is spelled
/// (a Destination can be typed `D:/Captures`), and the stream of that take it
/// renders (a take with a HUD pair is two rows).
fn identity(clip: &ClipData) -> (String, String) {
    (folder_key(&clip.take_folder), attempt_stream(clip))
}

/// Whether two clips are in one take folder, however each spells it.
fn is_same_folder(a: &ClipData, b: &ClipData) -> bool {
    folder_key(&a.take_folder) == folder_key(&b.take_folder)
}

/// What a take keeps when its drive comes back under another letter: its take
/// key and its own folder's name, since one block folder can hold several
/// takes. Studio's session folders carry a date and time, so two takes never
/// share it; takes in folders someone named alike on two drives would.
fn take_anywhere(take_folder: &str) -> Option<(String, String)> {
    let folder = Path::new(take_folder);
    let name = folder.file_name()?.to_string_lossy().to_lowercase();
    Some((take_key(folder)?, name))
}

/// The found take that `job`, whose folder is out of reach, is a row of: the
/// same take and stream in another place, with no row of its own (`listed` says
/// which have one). A copy on a second drive stays a row beside this one while
/// both drives are there, as only a row out of reach asks.
fn found_elsewhere(
    job: &RenderJobRuntime,
    slots: &[Option<ScannedTake>],
    listed: &dyn Fn(&ClipData) -> bool,
) -> Option<usize> {
    let take = take_anywhere(&job.clip.take_folder)?;
    slots.iter().position(|slot| {
        slot.as_ref().is_some_and(|found| {
            (is_stub(&job.clip) || attempt_stream(&found.clip) == attempt_stream(&job.clip))
                && !listed(&found.clip)
                && take_anywhere(&found.clip.take_folder).as_ref() == Some(&take)
        })
    })
}

/// A recovered row whose autosave lacked the scanned take (#770): it has no
/// stream yet, so it takes its folder's first stream no other row claimed.
fn is_stub(clip: &ClipData) -> bool {
    clip.img_folder.is_empty() && clip.video_file.is_none() && clip.frame_count == 0
}

/// Whether `job`, a Finished row, was finished by the render of a take that
/// was at its path before the one the scan found there (#2365): the row's
/// newest render to its video can't be the found take's
/// (`take_recorded::may_be_its_render`), as the take's history says, or, when
/// that went with the old take's folder, as the row's own copy of it and the
/// found take's files do. A video that was only moved leaves the row Finished.
fn finished_another_take(job: &RenderJobRuntime, take: &ScannedTake) -> bool {
    if take.finished_output.is_some() {
        return false;
    }
    // A row whose video's name went to another render has no video of its own
    // left to go by (`give_video`), only its stream's newest finished render.
    let stream = attempt_stream(&take.clip);
    let own = job.history.iter().rev().find(|h| {
        h.attempt.outcome == RenderOutcome::Finished
            && if job.output_path.is_empty() {
                h.attempt.stream == stream
            } else {
                h.attempt.output_path == job.output_path
            }
    });
    let Some(own) = own.map(|h| &h.attempt) else {
        return false;
    };
    let listed = take.history.iter().find(|h| {
        h.attempt.started_unix_ms == own.started_unix_ms && h.attempt.stream == own.stream
    });
    !listed.map_or_else(
        || may_be_its_render(own, take.recorded_unix_ms),
        |h| h.may_be_its_render,
    )
}

/// How long after a render starts its start can still be missing from the
/// take's history file: the take is read first, seconds on a slow drive.
const START_WRITTEN_WITHIN_MS: u64 = 60_000;

/// The scan's reading of a take's history, `scanned`, with the renders that
/// ended after it was read as the row's own history, `own`, tells them: the
/// scan reads each take's file before the merge, and would show such a render
/// as interrupted, without how it ended or where its video stops (#2273). Only
/// the end is taken over; whether it is this take's render stays as the files
/// told the scan. A render newer than any the scan read of its stream is added
/// as the row has it when it started since the read, at `read_unix_ms`, or a
/// moment before it ([`START_WRITTEN_WITHIN_MS`]) and can be of the take there
/// now, recorded at `recorded_unix_ms`. Any other one went with the history of
/// a take that was replaced (#2365).
fn with_ends_known(
    mut scanned: Vec<HistoryEntry>,
    read_unix_ms: u64,
    recorded_unix_ms: Option<u64>,
    own: &[HistoryEntry],
) -> Vec<HistoryEntry> {
    for read in &mut scanned {
        if read.attempt.outcome != RenderOutcome::Started {
            continue;
        }
        let ended = own.iter().find(|o| {
            o.attempt.started_unix_ms == read.attempt.started_unix_ms
                && o.attempt.stream == read.attempt.stream
                && o.attempt.outcome != RenderOutcome::Started
        });
        if let Some(ended) = ended {
            let end = ended.attempt.clone();
            read.attempt.outcome = end.outcome;
            read.attempt.output_path = end.output_path;
            read.attempt.output_size_bytes = end.output_size_bytes;
            read.attempt.stops_short = end.stops_short;
            read.attempt.error = end.error;
            read.output_exists = ended.output_exists;
        }
    }
    let is_of_the_take = |attempt: &RenderAttempt| {
        read_unix_ms.saturating_sub(attempt.started_unix_ms) <= START_WRITTEN_WITHIN_MS
            && recorded_unix_ms.is_some()
            && may_be_its_render(attempt, recorded_unix_ms)
    };
    let not_read: Vec<HistoryEntry> = own
        .iter()
        .filter(|o| {
            o.attempt.outcome != RenderOutcome::Started
                && (o.attempt.started_unix_ms >= read_unix_ms || is_of_the_take(&o.attempt))
                && scanned.iter().all(|read| {
                    read.attempt.stream != o.attempt.stream
                        || read.attempt.started_unix_ms < o.attempt.started_unix_ms
                })
        })
        .cloned()
        .collect();
    scanned.extend(not_read);
    scanned
}

/// Merges a scan into the job list (#772):
/// - Rendering rows stay exactly as they are, and so does one whose render has
///   ended but has yet to be recorded: its history holds what the disk doesn't
///   yet, such as that the video stops short (#2273). A Queued row keeps its
///   place, codec, fps and name, and takes the scan's reading of its take (the
///   frames there are now, and the capture rate once it's known): the row
///   can be from before the take was whole. A Queued recovered stub gets its
///   history too.
/// - Finished, Error and Cancelled rows found again are refreshed (take,
///   history, output) and keep their status and id, so the Render tab keeps
///   their tick. A Finished one whose take was replaced by another since
///   (`finished_another_take`) goes back to Queued.
/// - A row whose folder is out of reach (`missing`) takes over the same take
///   found in another place, its drive back under another letter say, as if it
///   had been found where the row has it: no second row beside it. A Rendering
///   one stays as it is, and follows with the next scan once its end is
///   recorded.
///   The Render tab ticks a row that followed, as it does a new one.
/// - Takes the list didn't have are added at the end with fresh ids, staged
///   the way a scan stages them: Finished when rendered before, else Queued.
/// - Rows whose take folder is gone are dropped, unless Rendering or their
///   render's end has yet to be recorded.
/// - A take `leaves_out` names (being deleted now, or deleted since the walk
///   started: its rows have left the list) gets no new row (#2022).
///
/// `next_id` is the next unused job id; it is raised past every id in
/// `existing` first, so a new row never reuses an id the Render tab has seen
/// (its ticks are keyed by id).
pub(super) fn merge_scan(
    existing: Vec<RenderJobRuntime>,
    scanned: Vec<ScannedTake>,
    missing: &MissingFolders,
    leaves_out: &dyn Fn(&str) -> bool,
    settings: &NewJobSettings,
    next_id: &mut usize,
) -> (Vec<RenderJobRuntime>, ScanMergeSummary) {
    let mut summary = ScanMergeSummary {
        total: scanned.len(),
        ..Default::default()
    };
    *next_id = existing
        .iter()
        .filter_map(|j| j.id.parse::<usize>().ok())
        .map(|n| n + 1)
        .fold(*next_id, usize::max);

    // The same take found twice (a folder listed twice, or nested in another
    // listed folder) is one row.
    let mut index: HashMap<(String, String), usize> = HashMap::new();
    let mut slots: Vec<Option<ScannedTake>> = Vec::with_capacity(scanned.len());
    for take in scanned {
        if let std::collections::hash_map::Entry::Vacant(e) = index.entry(identity(&take.clip)) {
            e.insert(slots.len());
            slots.push(Some(take));
        }
    }

    let rows: HashSet<(String, String)> = existing.iter().map(|j| identity(&j.clip)).collect();
    let stubs: HashSet<String> = existing
        .iter()
        .filter(|j| is_stub(&j.clip))
        .map(|j| folder_key(&j.clip.take_folder))
        .collect();
    let listed = |clip: &ClipData| {
        rows.contains(&identity(clip))
            || stubs.contains(&folder_key(&clip.take_folder))
            || leaves_out(&clip.take_folder)
    };

    let mut merged = Vec::with_capacity(existing.len() + slots.len());
    let mut still_out_of_reach: HashSet<String> = HashSet::new();
    for mut job in existing {
        let out_of_reach = missing.out_of_reach.contains(&job.clip.take_folder);
        let slot = index
            .get(&identity(&job.clip))
            .copied()
            .filter(|&i| slots[i].is_some())
            .or_else(|| {
                is_stub(&job.clip)
                    .then(|| {
                        slots.iter().position(|s| {
                            s.as_ref()
                                .is_some_and(|s| is_same_folder(&s.clip, &job.clip))
                        })
                    })
                    .flatten()
            })
            .or_else(|| {
                out_of_reach
                    .then(|| found_elsewhere(&job, &slots, &listed))
                    .flatten()
            });
        let found = slot.and_then(|i| slots[i].take());
        let gone = found.is_none() && missing.gone.contains(&job.clip.take_folder);
        let moved = !job.render_in_progress()
            && found
                .as_ref()
                .is_some_and(|take| !is_same_folder(&take.clip, &job.clip));
        if moved {
            summary.moved += 1;
        } else if out_of_reach {
            still_out_of_reach.insert(job.clip.take_folder.clone());
        }

        if (job.status == "Rendering" || job.status == "Queued") && found.is_some() {
            summary.pending += 1;
        }
        if job.render_in_progress() {
            summary.kept += 1;
            merged.push(job);
        } else if job.status == "Queued" {
            if gone {
                summary.gone += 1;
                summary.gone_queued += 1;
                continue;
            }
            if let Some(take) = found {
                // Of the take as it is now, like the clip below (#2365): a row
                // queued again may stand for one that was replaced since.
                job.history = with_ends_known(
                    take.history,
                    take.history_read_unix_ms,
                    take.recorded_unix_ms,
                    &job.history,
                );
                let clip_name = job.clip.clip_name.take().or(take.clip.clip_name.clone());
                job.clip = ClipData {
                    clip_name,
                    ..take.clip
                };
                job.take_fps = take.take_fps.or(job.take_fps);
            }
            if moved {
                summary.refreshed += 1;
            } else {
                summary.kept += 1;
            }
            merged.push(job);
        } else if let Some(take) = found {
            let replaced = job.status == "Finished" && finished_another_take(&job, &take);
            job.history = with_ends_known(
                take.history,
                take.history_read_unix_ms,
                take.recorded_unix_ms,
                &job.history,
            );
            if replaced {
                requeue(&mut job);
                job.output_path = String::new();
                summary.pending += 1;
            } else if job.status == "Finished"
                && let Some((path, size)) = take.finished_output
            {
                // The row's own video stays when its render ended after the
                // scan read the file, which tells of the one before (#2273).
                let stream = attempt_stream(&take.clip);
                let rendered_since = path != job.output_path
                    && newest_video(&job.history, &stream)
                        .is_some_and(|h| h.attempt.output_path == job.output_path);
                if !rendered_since {
                    job.output_path = path;
                    job.output_size_bytes = size;
                }
            }
            job.clip = take.clip;
            job.take_fps = take.take_fps.or(job.take_fps);
            summary.refreshed += 1;
            merged.push(job);
        } else if gone {
            summary.gone += 1;
        } else {
            summary.kept += 1;
            merged.push(job);
        }
    }

    let mut left_out: HashSet<String> = HashSet::new();
    for take in slots.into_iter().flatten() {
        if leaves_out(&take.clip.take_folder) {
            left_out.insert(take.clip.take_folder);
            continue;
        }
        let (status, progress, output_path, output_size_bytes) = match take.finished_output {
            Some((path, size)) => ("Finished", 100u32, path, size),
            None => ("Queued", 0u32, String::new(), None),
        };
        summary.pending += usize::from(status == "Queued");
        merged.push(RenderJobRuntime {
            id: next_id.to_string(),
            clip: take.clip,
            status: status.to_string(),
            speed: String::new(),
            progress,
            error_log: None,
            output_path,
            output_size_bytes,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            codec: settings.codec,
            custom_codec_args: settings.custom_codec_args.clone(),
            fps: settings.fps,
            take_fps: take.take_fps,
            history: take.history,
            current_attempt: None,
            attempt_clock: None,
            resumed: false,
        });
        *next_id += 1;
        summary.added += 1;
    }
    summary.leaving = left_out.len();
    summary.out_of_reach = still_out_of_reach.len();

    (merged, summary)
}

impl RenderManager {
    /// Applies a scan to the list with [`merge_scan`] and rewrites the
    /// recovery file at `autosave`, returning the summary and whether the
    /// list is now empty. The merge and the rewrite share one jobs lock, so
    /// the scheduler can neither start a row mid-merge nor tear the file down
    /// between the two (see its end check). The merge works on a copy and the
    /// list is swapped only once it returns: taking the list out instead
    /// would leave it empty under a poisoned lock if the merge panicked, and
    /// the next lock_or_recover would read "nothing queued" while a render
    /// still runs. A copy of a few hundred rows per scan is cheap.
    ///
    /// Refused, with nothing changed, while Clear Queue stops the batch: a
    /// row added then would be cancelled and cleared with the rest, which is
    /// how a Render While Capturing clip was lost with no message (#1881).
    /// Checked in the same lock that Clear Queue's mark is set under.
    ///
    /// `scan` is asked under the jobs lock too, from memory only: a delete
    /// marks its take leaving before its rows go, and the scan remembers every
    /// take that stopped leaving since it opened, so a take the walk found
    /// before or during its delete gets no row, whatever its folder holds now
    /// (#2022).
    pub(super) fn merge_into_list(
        &self,
        autosave: &Path,
        scanned: Vec<ScannedTake>,
        missing: &MissingFolders,
        scan: &ScanWindow,
        settings: &NewJobSettings,
        config: &RenderConfig,
    ) -> Result<(ScanMergeSummary, bool), String> {
        let mut guard = lock_or_recover(&self.jobs);
        if self.clearing.load(Ordering::SeqCst) {
            drop(guard);
            log_markdown(&crate::messages::render::scan_refused_while_clearing(
                scanned.len(),
            ));
            return Err(crate::messages::RENDER_QUEUE_CLEARING.to_string());
        }
        let mut next_id = self.next_job_id.load(Ordering::SeqCst);
        let (merged, mut summary) = merge_scan(
            guard.clone(),
            scanned,
            missing,
            &|folder| scan.leaves_out(folder),
            settings,
            &mut next_id,
        );
        summary.clears = self.clears.load(Ordering::SeqCst);
        summary.batches_ended =
            (summary.pending > 0).then(|| self.batches_ended.load(Ordering::SeqCst));
        // A Queued row dropped because its take is gone is withdrawn, as a
        // removed one is; counted before the read, so not against this scan.
        self.cancels
            .fetch_add(summary.gone_queued, Ordering::SeqCst);
        summary.cancels = self.cancels.load(Ordering::SeqCst);
        self.next_job_id.store(next_id, Ordering::SeqCst);
        *guard = merged;
        // The recovery file describes a batch: one running, or one a
        // recovery put back and not yet started (#1690). A scan with neither
        // writes none, or closing Studio after it offered an interrupted
        // batch that never ran (#2356); Start writes it when one begins. A
        // Start still checking FFmpeg holds the run but may yet be refused,
        // which would leave the scan's file behind, so it isn't one yet: a
        // Start that commits writes every row (`write_start_autosave`).
        let runs_batch =
            self.is_rendering.load(Ordering::SeqCst) && !self.starting.load(Ordering::SeqCst);
        let holds_recoverable_batch = runs_batch || lock_or_recover(&self.render_session).is_some();
        if guard.is_empty() || !holds_recoverable_batch {
            // Nothing a recovery could offer.
        } else if runs_batch {
            write_running_autosave_to(autosave, &self.render_session, &guard, config);
        } else {
            write_autosave_to(autosave, &self.render_session, &guard, config);
        }
        let empty = guard.is_empty();
        // Logged once the lock is let go: the log write syncs the file, and
        // the deletes that cause this line wait on the jobs lock (#2022).
        drop(guard);
        if summary.leaving > 0 {
            log_markdown(&crate::messages::render::scan_left_out_leaving(
                summary.leaving,
            ));
        }
        if summary.moved > 0 {
            log_markdown(&crate::messages::render::scan_followed_moved(summary.moved));
        }
        if summary.out_of_reach > 0 {
            log_markdown(&crate::messages::render::scan_kept_out_of_reach(
                summary.out_of_reach,
            ));
        }
        Ok((summary, empty))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use native::hlcr::scanner::ClipType;

    fn clip(take_folder: &str, img_folder: &str) -> ClipData {
        ClipData {
            clip_name: None,
            take_folder: take_folder.to_string(),
            clip_type: ClipType::Single,
            img_folder: img_folder.to_string(),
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

    fn row(id: &str, take_folder: &str, status: &str) -> RenderJobRuntime {
        RenderJobRuntime {
            id: id.to_string(),
            clip: clip(take_folder, "all"),
            status: status.to_string(),
            speed: String::new(),
            progress: 0,
            error_log: None,
            output_path: String::new(),
            output_size_bytes: None,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            codec: RenderCodec::ProRes,
            custom_codec_args: String::new(),
            fps: 300,
            take_fps: None,
            history: Vec::new(),
            current_attempt: None,
            attempt_clock: None,
            resumed: false,
        }
    }

    fn scanned(take_folder: &str, frames: usize) -> ScannedTake {
        let mut c = clip(take_folder, "all");
        c.frame_count = frames;
        ScannedTake {
            clip: c,
            history: Vec::new(),
            finished_output: None,
            take_fps: None,
            recorded_unix_ms: None,
            history_read_unix_ms: u64::MAX,
        }
    }

    fn defaults() -> NewJobSettings {
        NewJobSettings {
            codec: RenderCodec::H264Software,
            custom_codec_args: String::new(),
            fps: 60,
        }
    }

    fn merge(
        existing: Vec<RenderJobRuntime>,
        scan: Vec<ScannedTake>,
        gone: &[&str],
    ) -> (Vec<RenderJobRuntime>, ScanMergeSummary) {
        let missing = MissingFolders {
            gone: gone.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        merge_missing(existing, scan, &missing)
    }

    fn merge_missing(
        existing: Vec<RenderJobRuntime>,
        scan: Vec<ScannedTake>,
        missing: &MissingFolders,
    ) -> (Vec<RenderJobRuntime>, ScanMergeSummary) {
        let mut next_id = 0;
        merge_scan(
            existing,
            scan,
            missing,
            &|_| false,
            &defaults(),
            &mut next_id,
        )
    }

    /// #2024: `pending` counts the rows a running batch can still take: a
    /// found row already listed Queued or Rendering, and a new Queued one;
    /// not a found Finished or Cancelled row, nor a Queued row it did not find.
    #[test]
    fn pending_counts_the_found_rows_a_batch_can_still_take() {
        let existing = vec![
            row("0", "T:/queued", "Queued"),
            row("1", "T:/rendering", "Rendering"),
            row("2", "T:/finished", "Finished"),
            row("3", "T:/cancelled", "Cancelled"),
            row("4", "T:/not-scanned", "Queued"),
        ];
        let scan = [
            "T:/queued",
            "T:/rendering",
            "T:/finished",
            "T:/cancelled",
            "T:/new",
        ]
        .iter()
        .map(|f| scanned(f, 300))
        .collect();
        let (_, summary) = merge(existing, scan, &[]);
        assert_eq!(summary.pending, 3, "queued, rendering and the new row");
    }

    /// A scan walks a Destination under the name its batches capture into.
    #[cfg(windows)]
    #[test]
    fn a_destination_is_scanned_as_its_batches_spell_it() {
        for typed in [
            r"D:\Captures",
            "D:/Captures",
            r"D:\\Captures",
            r"D:\x\..\Captures",
        ] {
            assert_eq!(
                source_folder(typed.to_string()).as_os_str(),
                r"D:\Captures",
                "{typed}"
            );
        }
    }

    /// A Destination typed `D:/Captures` beside takes queued by their batch's
    /// own folder, which Windows spelled `D:\Captures`.
    #[test]
    fn a_take_spelled_another_way_is_the_same_row() {
        let listed = r"D:\Captures\s\b\take0000";
        let typed = r"D:/captures\s\b\take0000";
        for status in ["Rendering", "Queued", "Finished"] {
            let (rows, summary) = merge(
                vec![row("0", listed, status)],
                vec![scanned(typed, 120)],
                &[],
            );
            assert_eq!(rows.len(), 1, "{status}");
            assert_eq!((summary.added, summary.moved), (0, 0), "{status}");
        }
        let (rows, _) = merge(
            Vec::new(),
            vec![scanned(listed, 120), scanned(typed, 120)],
            &[],
        );
        assert_eq!(rows.len(), 1, "found under both");
    }

    #[test]
    fn a_rendering_row_is_left_exactly_as_it_was() {
        let mut rendering = row("3", "T:/a", "Rendering");
        rendering.progress = 42;
        rendering.speed = "31 fps".to_string();
        rendering.current_attempt = Some(77);
        let flag = rendering.cancel_flag.clone();
        let (rows, summary) = merge(vec![rendering], vec![scanned("T:/a", 999)], &[]);
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!(
            (r.id.as_str(), r.status.as_str(), r.progress),
            ("3", "Rendering", 42)
        );
        assert_eq!(r.speed, "31 fps");
        assert_eq!(r.current_attempt, Some(77));
        assert_eq!(
            r.clip.frame_count, 300,
            "the clip it renders is not swapped"
        );
        assert!(Arc::ptr_eq(&r.cancel_flag, &flag));
        assert_eq!(summary.kept, 1);
        assert_eq!(summary.added, 0);
    }

    /// A finished render of `all` that started at `started_unix_ms`, as a
    /// history lists it.
    fn finished_render(
        started_unix_ms: u64,
        output_path: &str,
        may_be_its_render: bool,
    ) -> HistoryEntry {
        HistoryEntry {
            attempt: native::hlcr::take_meta::RenderAttempt {
                started_unix_ms,
                stream: "all".to_string(),
                codec: "prores".to_string(),
                custom_codec_args: String::new(),
                fps: 300,
                outcome: RenderOutcome::Finished,
                output_path: output_path.to_string(),
                output_size_bytes: Some(4),
                stops_short: None,
                error: None,
                take: None,
                take_recorded_unix_ms: None,
            },
            output_exists: true,
            may_be_its_render,
        }
    }

    /// A render sends Finished a moment before the update that records its
    /// end. A scan in between read the take's history from the disk, where this
    /// render doesn't stop short yet, so the video was saved as whole and "After
    /// a clip is finished" could delete its take (#2273).
    #[test]
    fn a_row_whose_render_is_still_ending_keeps_what_its_history_says() {
        let short = native::hlcr::take_meta::StopsShort {
            frames: 100,
            of: 300,
        };
        let mut ending = row("3", "T:/a", "Finished");
        ending.current_attempt = Some(5_000);
        ending.history = vec![finished_render(5_000, "", true)];
        ending.history[0].attempt.stops_short = Some(short);
        let mut take = scanned("T:/a", 300);
        take.history = vec![finished_render(5_000, "", true)];

        let (rows, summary) = merge(vec![ending], vec![take], &[]);

        assert_eq!(rows[0].history[0].attempt.stops_short, Some(short));
        assert_eq!(rows[0].status, "Finished");
        assert_eq!((summary.kept, summary.refreshed), (1, 0));
    }

    /// The same, with the render's end recorded after the scan read the
    /// take's file and before the merge: the row knows how it ended, and the
    /// file as it was read says only that it started (#2273). A render the row
    /// has no end for stays as the file has it.
    #[test]
    fn a_render_that_ended_during_the_scan_keeps_how_it_ended() {
        let short = native::hlcr::take_meta::StopsShort {
            frames: 100,
            of: 300,
        };
        let started = |at| {
            let mut entry = finished_render(at, "", true);
            entry.attempt.outcome = RenderOutcome::Started;
            entry
        };
        let mut ended = row("3", "T:/a", "Finished");
        ended.history = vec![finished_render(5_000, "V:/a.mov", true)];
        ended.history[0].attempt.stops_short = Some(short);
        let mut take = scanned("T:/a", 300);
        take.history = vec![started(1_000), started(5_000)];

        let (rows, _) = merge(vec![ended], vec![take], &[]);

        let told: Vec<_> = rows[0]
            .history
            .iter()
            .map(|h| (h.attempt.outcome, h.attempt.stops_short))
            .collect();
        assert_eq!(
            told,
            [
                (RenderOutcome::Started, None),
                (RenderOutcome::Finished, Some(short))
            ]
        );
    }

    /// The row's video stays too, when the file as it was read tells only of
    /// the one before (#2273).
    #[test]
    fn a_render_that_ended_during_the_scan_keeps_its_video() {
        let read = || {
            let mut take = scanned("T:/a", 300);
            let mut started = finished_render(5_000, "", false);
            started.attempt.outcome = RenderOutcome::Started;
            take.history = vec![finished_render(1_000, "V:/a.mov", true), started];
            take.finished_output = Some(("V:/a.mov".to_string(), Some(4)));
            take
        };
        let scan_of = |status: &str, take: ScannedTake| {
            let mut ended = row("3", "T:/a", status);
            ended.output_path = "V:/a_2.mov".to_string();
            ended.output_size_bytes = Some(7);
            ended.history = vec![
                finished_render(1_000, "V:/a.mov", true),
                finished_render(5_000, "V:/a_2.mov", true),
            ];
            let (mut rows, _) = merge(vec![ended], vec![take], &[]);
            rows.remove(0)
        };
        let mut take = read();
        take.history[1].may_be_its_render = true;
        let kept = scan_of("Finished", take);
        assert_eq!(kept.output_path, "V:/a_2.mov");
        assert_eq!(kept.output_size_bytes, Some(7));

        // Its own video read again: a size the row lacked is filled in.
        let mut take = read();
        take.finished_output = Some(("V:/a_2.mov".to_string(), Some(9)));
        assert_eq!(scan_of("Finished", take).output_size_bytes, Some(9));

        // The files tell that it was another take's render: that stands.
        let turned_down = scan_of("Finished", read());
        assert_eq!(turned_down.output_path, "V:/a.mov");
        assert!(!turned_down.history[1].may_be_its_render);

        // Its take was replaced since, so it is queued again.
        let mut take = read();
        take.finished_output = None;
        let replaced = scan_of("Finished", take);
        assert_eq!(replaced.status, "Queued");
        assert_eq!(replaced.history[1].attempt.outcome, RenderOutcome::Finished);
        assert!(!replaced.history[1].may_be_its_render);

        // Queued again meanwhile: how the last render ended is still told.
        let queued = scan_of("Queued", read());
        assert_eq!(queued.history[1].attempt.outcome, RenderOutcome::Finished);
    }

    /// A render that also started after the scan read the take's file isn't in
    /// what it read at all: the row keeps its video and lists it (#2273), and so
    /// for one started just before, not in the file yet when it was read. One
    /// that can't be of the take there now isn't added (#2365).
    #[test]
    fn a_render_within_the_scan_keeps_its_video_and_its_place_in_the_history() {
        let scan_read_at = |history_read_unix_ms: u64, recorded_unix_ms: Option<u64>| {
            let mut ended = row("3", "T:/a", "Finished");
            ended.output_path = "V:/a_2.mov".to_string();
            ended.output_size_bytes = Some(7);
            ended.history = vec![
                finished_render(1_000, "V:/a.mov", true),
                finished_render(5_000, "V:/a_2.mov", true),
            ];
            let mut take = scanned("T:/a", 300);
            take.history = vec![finished_render(1_000, "V:/a.mov", true)];
            take.finished_output = Some(("V:/a.mov".to_string(), Some(4)));
            take.history_read_unix_ms = history_read_unix_ms;
            take.recorded_unix_ms = recorded_unix_ms;
            let (rows, _) = merge(vec![ended], vec![take], &[]);
            let started: Vec<u64> = rows[0]
                .history
                .iter()
                .map(|h| h.attempt.started_unix_ms)
                .collect();
            (rows[0].output_path.clone(), started)
        };
        let kept = ("V:/a_2.mov".to_string(), vec![1_000, 5_000]);
        let left_out = ("V:/a.mov".to_string(), vec![1_000]);
        assert_eq!(scan_read_at(4_000, None), kept);
        assert_eq!(scan_read_at(5_010, Some(500)), kept);
        assert_eq!(scan_read_at(6_000, Some(5_500)), left_out);
        assert_eq!(scan_read_at(6_000, None), left_out, "nothing tells");
        // Its start was long written by then: the take that had it is gone,
        // replaced by one recorded before it.
        let much_later = 5_000 + START_WRITTEN_WITHIN_MS + 1;
        assert_eq!(scan_read_at(much_later, Some(500)), left_out);
        // Read before either: the one it did read is not listed twice.
        assert_eq!(scan_read_at(500, Some(500)), kept);
    }

    /// #2365: a take rendered in this session, deleted outside Studio and
    /// recorded again at the same path before the next scan has never been
    /// rendered, so its row is queued again rather than left Finished. A row
    /// whose own render is still the take's stays, its video there or not.
    #[test]
    fn a_finished_row_whose_take_was_replaced_is_queued_again() {
        // The row's own render started at 5000 and wrote V:/a.mov, a path an
        // older render of it had used too.
        let scan_with = |history: Vec<HistoryEntry>, recorded_unix_ms: Option<u64>| {
            let mut finished = row("7", "T:/a", "Finished");
            finished.output_path = "V:/a.mov".to_string();
            finished.output_size_bytes = Some(4);
            finished.progress = 100;
            finished.history = vec![
                finished_render(1000, "V:/a.mov", true),
                finished_render(5000, "V:/a.mov", true),
            ];
            let mut found = scanned("T:/a", 999);
            found.history = history;
            found.recorded_unix_ms = recorded_unix_ms;
            let (rows, summary) = merge(vec![finished], vec![found], &[]);
            assert_eq!((rows.len(), summary.refreshed), (1, 1));
            assert_eq!(rows[0].id, "7");
            assert_eq!(rows[0].clip.frame_count, 999);
            let r = &rows[0];
            (r.status.clone(), r.output_path.clone(), summary.pending)
        };
        let queued = ("Queued".to_string(), String::new(), 1);
        let kept = ("Finished".to_string(), "V:/a.mov".to_string(), 0);
        let older = || finished_render(1000, "V:/a.mov", false);

        let replaced = vec![older(), finished_render(5000, "V:/a.mov", false)];
        assert_eq!(scan_with(replaced, Some(9000)), queued);
        // Its video was moved, so the scan found no finished output for it;
        // the older render at that path was another take's.
        let own = vec![older(), finished_render(5000, "V:/a.mov", true)];
        assert_eq!(scan_with(own, Some(4000)), kept);
        // The history went with the old take's folder: the files tell.
        assert_eq!(scan_with(Vec::new(), Some(9000)), queued);
        assert_eq!(scan_with(Vec::new(), Some(4000)), kept);
        assert_eq!(scan_with(Vec::new(), None), kept);
    }

    /// The same for a row whose video's name another render took (#2539), so
    /// it has no video of its own left: its stream's newest finished render
    /// tells, not an older one or another stream's.
    #[test]
    fn a_finished_row_without_its_video_is_queued_when_its_take_was_replaced() {
        let scan_with = |own_is_the_takes: bool| {
            let mut other_stream = finished_render(6000, "V:/hud.mov", !own_is_the_takes);
            other_stream.attempt.stream = "hud:hudcolor".to_string();
            let mut finished = row("7", "T:/a", "Finished");
            finished.history = vec![
                finished_render(1000, "V:/a.mov", !own_is_the_takes),
                finished_render(5000, "V:/b.mov", own_is_the_takes),
                other_stream,
            ];
            let mut found = scanned("T:/a", 999);
            found.history = finished.history.clone();
            let (rows, _) = merge(vec![finished], vec![found], &[]);
            rows[0].status.clone()
        };
        assert_eq!(scan_with(false), "Queued");
        assert_eq!(scan_with(true), "Finished");
    }

    #[test]
    fn a_queued_row_keeps_its_own_codec_and_id() {
        let mut queued = row("5", "T:/a", "Queued");
        queued.codec = RenderCodec::SourceCopy;
        queued.fps = 120;
        let (rows, summary) = merge(vec![queued], vec![scanned("T:/a", 999)], &[]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "5");
        assert_eq!(rows[0].status, "Queued");
        assert_eq!(rows[0].codec, RenderCodec::SourceCopy);
        assert_eq!(rows[0].fps, 120);
        assert_eq!(summary.kept, 1);
    }

    /// A row staged from a shorter take, before its rate was known: the next
    /// scan brings it up to the take on disk, or it renders cut short or at
    /// Render Settings' rate.
    #[test]
    fn a_queued_row_takes_the_frames_and_rate_a_later_scan_reads() {
        let mut queued = row("5", "T:/a", "Queued");
        queued.clip.clip_name = Some("ace".to_string());
        let mut whole = scanned("T:/a", 9000);
        whole.take_fps = Some(120);
        whole.clip.clip_name = Some("another name".to_string());
        let (rows, summary) = merge(vec![queued], vec![whole], &[]);
        assert_eq!(rows[0].clip.frame_count, 9000);
        assert_eq!(rows[0].take_fps, Some(120));
        assert_eq!(rows[0].clip.clip_name.as_deref(), Some("ace"));
        assert_eq!(rows[0].codec, RenderCodec::ProRes);
        assert_eq!((summary.kept, summary.pending), (1, 1));
    }

    /// Else, cancelled, it would read as a take whose clip was finished.
    #[test]
    fn a_queued_row_whose_take_was_replaced_drops_the_old_renders_mark() {
        let mut queued = row("5", "T:/a", "Queued");
        queued.history = vec![finished_render(5000, "V:/ace.mov", true)];
        let mut found = scanned("T:/a", 999);
        found.history = vec![finished_render(5000, "V:/ace.mov", false)];
        let (rows, _) = merge(vec![queued], vec![found], &[]);
        assert_eq!(rows[0].status, "Queued");
        assert!(!rows[0].history[0].may_be_its_render);
    }

    #[test]
    fn a_finished_row_is_refreshed_and_keeps_its_id_and_status() {
        let mut finished = row("2", "T:/a", "Finished");
        finished.output_path = "E:/out/old.mov".to_string();
        let mut take = scanned("T:/a", 450);
        take.finished_output = Some(("E:/out/new.mov".to_string(), Some(9)));
        take.take_fps = Some(120);
        let (rows, summary) = merge(vec![finished], vec![take], &[]);
        assert_eq!(rows[0].id, "2");
        assert_eq!(rows[0].status, "Finished");
        assert_eq!(rows[0].clip.frame_count, 450);
        assert_eq!(rows[0].output_path, "E:/out/new.mov");
        assert_eq!(rows[0].output_size_bytes, Some(9));
        assert_eq!(rows[0].codec, RenderCodec::ProRes, "its own codec stays");
        assert_eq!(rows[0].take_fps, Some(120), "the take's rate is re-read");
        assert_eq!(summary.refreshed, 1);
    }

    /// #2010: a scan with no capture rate, over a row that has the batch's.
    #[test]
    fn a_rescan_without_a_rate_keeps_the_rows_batch_rate() {
        let mut failed = row("1", "T:/a", "Error");
        failed.take_fps = Some(120);
        let (rows, _) = merge(vec![failed], vec![scanned("T:/a", 450)], &[]);
        assert_eq!(rows[0].take_fps, Some(120));
        let mut queued = row("2", "T:/b", "Queued");
        queued.clip.img_folder = String::new();
        queued.clip.frame_count = 0;
        queued.take_fps = Some(120);
        let (rows, _) = merge(vec![queued], vec![scanned("T:/b", 450)], &[]);
        assert_eq!(rows[0].take_fps, Some(120));
    }

    #[test]
    fn a_take_rate_is_its_files_else_the_batchs() {
        assert_eq!(take_rate(None, Some(120)), Some(120));
        assert_eq!(take_rate(Some(60), Some(120)), Some(60), "the file wins");
        assert_eq!(take_rate(None, None), None);
        assert_eq!(take_rate(None, Some(0)), None, "0 is no rate");
    }

    #[test]
    fn a_failed_row_stays_failed_when_refreshed() {
        let mut failed = row("1", "T:/a", "Error");
        failed.error_log = Some("boom".to_string());
        let (rows, summary) = merge(vec![failed], vec![scanned("T:/a", 450)], &[]);
        assert_eq!(rows[0].status, "Error");
        assert_eq!(rows[0].error_log.as_deref(), Some("boom"));
        assert_eq!(rows[0].clip.frame_count, 450);
        assert_eq!(summary.refreshed, 1);
    }

    #[test]
    fn a_new_take_is_added_after_the_rest_with_an_unused_id() {
        let existing = vec![row("0", "T:/a", "Rendering"), row("7", "T:/b", "Queued")];
        let mut rendered = scanned("T:/d", 100);
        rendered.finished_output = Some(("E:/out/d.mov".to_string(), Some(5)));
        let (rows, summary) = merge(
            existing,
            vec![
                scanned("T:/c", 100),
                scanned("T:/a", 100),
                rendered,
                scanned("T:/b", 100),
            ],
            &[],
        );
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["0", "7", "8", "9"]);
        assert_eq!(rows[2].clip.take_folder, "T:/c");
        assert_eq!(rows[2].status, "Queued");
        assert_eq!(
            rows[2].codec,
            RenderCodec::H264Software,
            "the panel's settings"
        );
        assert_eq!(rows[2].fps, 60);
        assert_eq!(
            rows[3].status, "Finished",
            "rendered before: staged Finished"
        );
        assert_eq!(rows[3].output_path, "E:/out/d.mov");
        assert_eq!(summary.added, 2);
        assert_eq!(summary.kept, 2);
        assert_eq!(summary.total, 4);
    }

    #[test]
    fn a_take_whose_folder_is_gone_is_dropped() {
        let existing = vec![
            row("0", "T:/finished", "Finished"),
            row("1", "T:/queued", "Queued"),
            row("2", "T:/kept", "Cancelled"),
        ];
        let (rows, summary) = merge(existing, vec![], &["T:/finished", "T:/queued"]);
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            ["2"],
            "a row not found whose folder is still there stays"
        );
        assert_eq!(summary.gone, 2);
        assert_eq!(summary.gone_queued, 1);
        assert_eq!(summary.kept, 1);
    }

    #[test]
    fn a_rendering_row_whose_folder_is_gone_is_kept() {
        let (rows, summary) = merge(vec![row("0", "T:/a", "Rendering")], vec![], &["T:/a"]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].status, "Rendering");
        assert_eq!(summary.gone, 0);
        assert_eq!(summary.kept, 1);
    }

    #[test]
    fn rows_are_matched_by_take_and_stream_not_by_position() {
        let mut hud = row("1", "T:/a", "Finished");
        hud.clip.clip_type = ClipType::HudOnly;
        hud.clip.img_folder = "hudcolor".to_string();
        let existing = vec![row("0", "T:/a", "Cancelled"), hud];
        let mut hud_scan = scanned("T:/a", 10);
        hud_scan.clip.clip_type = ClipType::HudOnly;
        hud_scan.clip.img_folder = "hudcolor".to_string();
        let (rows, summary) = merge(existing, vec![hud_scan, scanned("T:/a", 20)], &[]);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].id.as_str(), rows[0].clip.frame_count), ("0", 20));
        assert_eq!((rows[1].id.as_str(), rows[1].clip.frame_count), ("1", 10));
        assert_eq!(summary.refreshed, 2);
        assert_eq!(summary.added, 0);
    }

    #[test]
    fn a_take_found_twice_is_one_row() {
        let (rows, summary) = merge(vec![], vec![scanned("T:/a", 1), scanned("T:/a", 1)], &[]);
        assert_eq!(rows.len(), 1);
        assert_eq!(summary.added, 1);
    }

    #[test]
    fn a_queued_recovered_stub_gets_its_take_filled_in() {
        let mut stub = row("0", "T:/a", "Queued");
        stub.clip.img_folder = String::new();
        stub.clip.frame_count = 0;
        stub.codec = RenderCodec::DnxHr;
        let (rows, summary) = merge(vec![stub], vec![scanned("T:/a", 300)], &[]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].clip.img_folder, "all");
        assert_eq!(rows[0].codec, RenderCodec::DnxHr);
        assert_eq!(summary.added, 0);
    }

    #[test]
    fn new_ids_continue_past_the_counter_when_it_is_higher() {
        let mut next_id = 20;
        let (rows, _) = merge_scan(
            vec![row("3", "T:/a", "Finished")],
            vec![scanned("T:/b", 1)],
            &MissingFolders::default(),
            &|_| false,
            &defaults(),
            &mut next_id,
        );
        assert_eq!(rows[1].id, "20");
        assert_eq!(next_id, 21);
    }

    /// #2022: a take being deleted (its rows already out of the list) is
    /// found by a scan that walked it mid-delete; it gets no row back, and
    /// the takes beside it are added as usual.
    #[test]
    fn a_take_being_deleted_gets_no_row() {
        let mut next_id = 0;
        let (rows, summary) = merge_scan(
            Vec::new(),
            vec![scanned("T:/going", 300), scanned("T:/kept", 300)],
            &MissingFolders::default(),
            &|folder| folder == "T:/going",
            &defaults(),
            &mut next_id,
        );
        let folders: Vec<&str> = rows.iter().map(|r| r.clip.take_folder.as_str()).collect();
        assert_eq!(folders, ["T:/kept"]);
        assert_eq!((summary.added, summary.leaving), (1, 1));
    }

    /// #2022: a take deleted outside the app while the scan read the others'
    /// histories is dropped before the merge, off the jobs lock; one on disk
    /// is kept.
    #[test]
    fn a_take_deleted_during_the_walk_is_dropped() {
        let dir = crate::test_support::Scratch::new("still_on_disk_2022");
        let kept = dir.path().join("take0000");
        std::fs::create_dir_all(&kept).expect("make take");
        let deleted = dir.path().join("take0001");
        let mut gone = HashSet::new();
        let left = still_on_disk(
            vec![
                scanned(&kept.to_string_lossy(), 1),
                scanned(&deleted.to_string_lossy(), 1),
            ],
            &[],
            &mut gone,
        );
        let folders: Vec<String> = left.into_iter().map(|t| t.clip.take_folder).collect();
        assert_eq!(folders, [kept.to_string_lossy().into_owned()]);
        assert!(gone.is_empty(), "not listed, so no row to drop");
    }

    /// #2022 (review 3, finding 16): the scan's read drops a take whose folder
    /// went, keeps one on disk, and names a listed folder that went as gone.
    #[test]
    fn read_scanned_drops_a_take_whose_folder_went() {
        let dir = crate::test_support::Scratch::new("read_scanned_2022");
        let kept = dir.path().join("take0000");
        std::fs::create_dir_all(&kept).expect("make take");
        let kept = kept.to_string_lossy().into_owned();
        let went = dir.path().join("take0001").to_string_lossy().into_owned();
        let (scanned, missing) = read_scanned(
            vec![clip(&kept, "all"), clip(&went, "all")],
            vec![went.clone()],
            &HashMap::new(),
            None,
        );
        let folders: Vec<&str> = scanned
            .iter()
            .map(|t| t.clip.take_folder.as_str())
            .collect();
        assert_eq!(folders, [kept.as_str()]);
        assert_eq!(missing.gone, [went].into_iter().collect());
        assert!(missing.out_of_reach.is_empty());
    }

    /// A scan that finds `clips`, looking for the rows' own folders as it does.
    fn scan_disk(
        rows: Vec<RenderJobRuntime>,
        clips: Vec<ClipData>,
    ) -> (Vec<RenderJobRuntime>, ScanMergeSummary) {
        let known = rows.iter().map(|r| r.clip.take_folder.clone()).collect();
        let (found, missing) = read_scanned(clips, known, &HashMap::new(), None);
        merge_missing(rows, found, &missing)
    }

    /// The list's row goes whichever way the scan spelled its folder.
    #[test]
    fn a_take_deleted_mid_scan_is_gone_under_the_lists_spelling() {
        let dir = crate::test_support::Scratch::new("still_on_disk_spelled");
        let folder = dir.join("take0000").display().to_string();
        let known = vec![format!("{folder}/")];
        let mut gone = HashSet::new();
        let left = still_on_disk(vec![scanned(&folder, 300)], &known, &mut gone);
        assert!(left.is_empty());
        assert_eq!(gone, HashSet::from([known[0].clone()]));
    }

    /// A scan while the take's drive is unplugged keeps its row as it is; one
    /// with the drive back fills that row in, with no second one beside it.
    /// The drive is a junction's target, so the test can take it away.
    #[test]
    fn a_queued_row_outlives_its_drive_being_unplugged() {
        let dir = crate::test_support::Scratch::new("scan_drive_unplugged");
        let (drive, unplugged) = (dir.path().join("drive"), dir.path().join("unplugged"));
        let captures = dir.path().join("captures");
        std::fs::create_dir_all(drive.join("take0000")).expect("make take");
        native::sys::junction::create(&captures, &drive).expect("make link");
        let folder = captures.join("take0000").to_string_lossy().into_owned();
        let mut queued = row("5", &folder, "Queued");
        queued.codec = RenderCodec::DnxHr;

        std::fs::rename(&drive, &unplugged).expect("unplug");
        // Unplugged before the walk, then between the walk and the look.
        let (rows, summary) = scan_disk(vec![queued], Vec::new());
        assert_eq!(
            (summary.kept, summary.gone, summary.out_of_reach),
            (1, 0, 1)
        );
        let (rows, summary) = scan_disk(rows, vec![clip(&folder, "all")]);
        assert_eq!((rows.len(), summary.kept, summary.gone), (1, 1, 0));

        std::fs::rename(&unplugged, &drive).expect("plug back in");
        let mut whole = clip(&folder, "all");
        whole.frame_count = 9000;
        let (rows, summary) = scan_disk(rows, vec![whole]);
        assert_eq!((rows.len(), summary.added, summary.out_of_reach), (1, 0, 0));
        assert_eq!(
            (rows[0].id.as_str(), rows[0].status.as_str()),
            ("5", "Queued")
        );
        assert_eq!(
            (rows[0].clip.frame_count, rows[0].codec),
            (9000, RenderCodec::DnxHr)
        );
    }

    /// #2365: a new recording at the path of a take that was rendered reads
    /// that render in its history, but it started before the new take was
    /// recorded, so the scan stages the take to render (no finished output);
    /// a render started after the take was recorded stages it Finished.
    #[test]
    fn a_new_take_at_a_rendered_takes_path_is_staged_to_render() {
        use native::hlcr::take_meta::{self, RenderAttempt, SessionMeta};
        let dir = crate::test_support::Scratch::new("read_scanned_new_take_2365");
        let folder = dir.path().join("X");
        let take = folder.join("take0000");
        std::fs::create_dir_all(take.join("all")).expect("make take");
        std::fs::write(take.join("all").join("00000.bmp"), b"frame").expect("frame");
        std::fs::write(take.join("sound.wav"), b"sound").expect("sound");
        let recorded = recorded_unix_ms(&take).expect("recorded");
        let video = dir.path().join("X_take0000_all_ab12.mp4");
        std::fs::write(&video, b"clip").expect("video");
        let finished_at = |started_unix_ms: u64| RenderAttempt {
            started_unix_ms,
            stream: "all".to_string(),
            codec: "prores".to_string(),
            custom_codec_args: String::new(),
            fps: 120,
            outcome: RenderOutcome::Finished,
            output_path: video.to_string_lossy().into_owned(),
            output_size_bytes: Some(4),
            stops_short: None,
            error: None,
            take: None,
            take_recorded_unix_ms: None,
        };
        let staged = |started_unix_ms: u64| {
            let meta = SessionMeta {
                renders: vec![finished_at(started_unix_ms)],
                ..SessionMeta::new(String::new(), 0)
            };
            take_meta::write(&folder, &meta).expect("write history");
            let folder = take.to_string_lossy().into_owned();
            let (scanned, _) = read_scanned(
                vec![clip(&folder, "all")],
                vec![folder.clone()],
                &HashMap::new(),
                None,
            );
            assert_eq!(scanned.len(), 1);
            assert_eq!(scanned[0].recorded_unix_ms, Some(recorded), "listed");
            assert_eq!(scanned[0].history.len(), 1, "its row still lists it");
            // What the page's "Select finished" goes by.
            let counts = scanned[0].history[0].may_be_its_render;
            (counts, scanned[0].finished_output.clone())
        };

        assert_eq!(staged(recorded - 1), (false, None));
        assert_eq!(
            staged(recorded + 1),
            (true, Some((video.to_string_lossy().into_owned(), Some(4))))
        );
    }

    /// A drive that comes back under another letter (another link here) brings
    /// its take back as the row it had, not as a second one.
    #[test]
    fn a_queued_row_follows_its_drive_to_another_letter() {
        let dir = crate::test_support::Scratch::new("scan_drive_letter");
        let at = |name: &str| dir.path().join(name);
        let take = Path::new("session_1").join("block").join("take0000");
        std::fs::create_dir_all(at("drive").join(&take)).expect("make take");
        native::sys::junction::create(&at("e"), &at("drive")).expect("make link");
        std::fs::rename(at("drive"), at("same_drive")).expect("unplug");
        native::sys::junction::create(&at("f"), &at("same_drive")).expect("make link");
        let was = at("e").join(&take).to_string_lossy().into_owned();
        let is = at("f").join(&take).to_string_lossy().into_owned();

        let mut queued = row("5", &was, "Queued");
        queued.codec = RenderCodec::DnxHr;
        let (rows, summary) = scan_disk(vec![queued], vec![clip(&is, "all")]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].clip.take_folder, is);
        assert_eq!(
            (rows[0].id.as_str(), rows[0].codec),
            ("5", RenderCodec::DnxHr)
        );
        assert_eq!((summary.moved, summary.out_of_reach), (1, 0));
    }

    fn away(folders: &[&str]) -> MissingFolders {
        MissingFolders {
            out_of_reach: folders.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    /// The takes of a drive that went from E: to F:, one row per status: each
    /// keeps its place, id, status and codec, and a HUD video goes to its own.
    #[test]
    fn rows_follow_a_moved_drive_in_place() {
        let hud = |mut c: ClipData| {
            c.clip_type = ClipType::HudOnly;
            c.img_folder = "hudcolor".to_string();
            c
        };
        let (one, two) = ("E:/caps/s/b0/take0000", "E:/caps/s/b1/take0000");
        let mut named = row("4", one, "Queued");
        named.clip.clip_name = Some("ace".to_string());
        let mut hud_row = row("5", one, "Queued");
        hud_row.clip = hud(hud_row.clip);
        let mut failed = row("7", two, "Error");
        failed.error_log = Some("boom".to_string());
        let other = row("6", "G:/x/b9/take0000", "Finished");
        let three = "E:/caps/s/b2/take0000";
        let mut done = row("8", three, "Finished");
        done.output_path = "C:/clips/b2.mov".to_string();

        let mut hud_take = scanned("F:/caps/s/b0/take0000", 10);
        hud_take.clip = hud(hud_take.clip);
        let scan = vec![
            scanned("F:/caps/s/b1/take0000", 30),
            hud_take,
            scanned("F:/caps/s/b0/take0000", 20),
            scanned("F:/caps/s/b2/take0000", 40),
        ];
        let (rows, summary) = merge_missing(
            vec![named, hud_row, other, failed, done],
            scan,
            &away(&[one, two, three]),
        );
        let got: Vec<(&str, &str, &str, usize)> = rows
            .iter()
            .map(|r| {
                (
                    r.id.as_str(),
                    r.status.as_str(),
                    r.clip.take_folder.as_str(),
                    r.clip.frame_count,
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("4", "Queued", "F:/caps/s/b0/take0000", 20),
                ("5", "Queued", "F:/caps/s/b0/take0000", 10),
                ("6", "Finished", "G:/x/b9/take0000", 300),
                ("7", "Error", "F:/caps/s/b1/take0000", 30),
                ("8", "Finished", "F:/caps/s/b2/take0000", 40),
            ]
        );
        assert!(rows.iter().all(|r| r.codec == RenderCodec::ProRes));
        assert_eq!(rows[0].clip.clip_name.as_deref(), Some("ace"));
        assert_eq!(rows[3].error_log.as_deref(), Some("boom"));
        assert_eq!(
            rows[4].output_path, "C:/clips/b2.mov",
            "its video stays its own"
        );
        assert_eq!((summary.added, summary.moved, summary.refreshed), (0, 4, 4));
        assert_eq!((summary.kept, summary.out_of_reach), (1, 0));
        assert_eq!(summary.pending, 2, "a running batch can take both");
    }

    /// Only a row out of reach follows, and only to the same take with no row
    /// of its own.
    #[test]
    fn a_row_follows_no_copy_nor_another_take() {
        let here = "E:/caps/s/b0/take0000";
        let copy = "F:/caps/s/b0/take0000";
        let folders = |rows: &[RenderJobRuntime]| -> Vec<String> {
            rows.iter().map(|r| r.clip.take_folder.clone()).collect()
        };
        // Both drives there: two rows, as before.
        let (rows, summary) = merge(vec![row("0", here, "Queued")], vec![scanned(copy, 1)], &[]);
        assert_eq!(folders(&rows), [here, copy]);
        assert_eq!((summary.added, summary.moved), (1, 0));
        // The copy has a row already.
        let listed = vec![row("0", here, "Queued"), row("1", copy, "Finished")];
        let (rows, summary) = merge_missing(listed, vec![scanned(copy, 1)], &away(&[here]));
        assert_eq!(folders(&rows), [here, copy]);
        assert_eq!((summary.moved, summary.out_of_reach), (0, 1));
        // The next take of the same block folder, and a rendering row.
        let next = "F:/caps/s/b0/take0001";
        let (rows, _) = merge_missing(
            vec![row("0", here, "Queued")],
            vec![scanned(next, 1)],
            &away(&[here]),
        );
        assert_eq!(folders(&rows), [here, next]);
        let rendering = vec![row("0", here, "Rendering")];
        let (rows, summary) = merge_missing(rendering, vec![scanned(copy, 1)], &away(&[here]));
        assert_eq!(folders(&rows), [here], "it follows once it has ended");
        assert_eq!((summary.moved, summary.kept), (0, 1));
        // Its render sent Finished, with its end not recorded yet (#2273).
        let mut ending = row("0", here, "Finished");
        ending.current_attempt = Some(5_000);
        let (rows, summary) = merge_missing(vec![ending], vec![scanned(copy, 1)], &away(&[here]));
        assert_eq!(
            folders(&rows),
            [here],
            "it follows once its end is recorded"
        );
        assert_eq!((summary.moved, summary.out_of_reach), (0, 1));
        // One being deleted there.
        let (rows, summary) = merge_scan(
            vec![row("0", here, "Queued")],
            vec![scanned(copy, 1)],
            &away(&[here]),
            &|folder| folder == copy,
            &defaults(),
            &mut 0,
        );
        assert_eq!(folders(&rows), [here]);
        assert_eq!((summary.moved, summary.leaving), (0, 1));
    }

    /// A recovered row without its take knows no stream, only the folder: that
    /// alone says the copy is its, so the row out of reach leaves it there.
    #[test]
    fn a_row_follows_no_copy_a_recovered_row_holds_however_it_is_spelled() {
        let here = "E:/caps/s/b0/take0000";
        let copy = r"F:\caps\s\b0\take0000";
        let mut stub = row("1", copy, "Queued");
        stub.clip.img_folder = String::new();
        stub.clip.frame_count = 0;
        let (rows, summary) = merge_missing(
            vec![row("0", here, "Queued"), stub],
            vec![scanned("F:/Caps/s/b0/take0000", 7)],
            &away(&[here]),
        );
        let got: Vec<(&str, usize)> = rows
            .iter()
            .map(|r| (r.clip.take_folder.as_str(), r.clip.frame_count))
            .collect();
        assert_eq!(got, [(here, 300), ("F:/Caps/s/b0/take0000", 7)]);
        assert_eq!((summary.moved, summary.out_of_reach), (0, 1));
    }

    /// #2022 (review 3, finding 17): a listed take whose folder goes after
    /// the gone check but before the disk filter is gone for the merge too,
    /// so its row is dropped rather than kept for a missing folder.
    #[test]
    fn a_listed_take_dropped_from_the_scan_is_gone() {
        let dir = crate::test_support::Scratch::new("dropped_gone_2022");
        let take = dir.path().join("take0000");
        std::fs::create_dir_all(&take).expect("make take");
        let folder = take.to_string_lossy().into_owned();
        let known = vec![folder.clone()];
        let mut gone: HashSet<String> = known
            .iter()
            .filter(|f| !Path::new(f).is_dir())
            .cloned()
            .collect();
        assert!(gone.is_empty(), "still there at the gone check");
        std::fs::remove_dir_all(&take).expect("remove take");
        let left = still_on_disk(vec![scanned(&folder, 300)], &known, &mut gone);
        let mut next_id = 0;
        let (rows, summary) = merge_scan(
            vec![row("1", &folder, "Queued")],
            left,
            &MissingFolders {
                gone,
                ..Default::default()
            },
            &|_| false,
            &defaults(),
            &mut next_id,
        );
        assert!(rows.is_empty());
        assert_eq!((summary.gone, summary.gone_queued), (1, 1));
    }

    /// #2022 (review 2, finding 10): a listed take whose folder went while
    /// the scan ran loses its row: its scanned entry is dropped with the
    /// folder, so the row is not refreshed and kept.
    #[test]
    fn a_listed_take_gone_since_the_walk_loses_its_row() {
        let dir = crate::test_support::Scratch::new("listed_gone_2022");
        let folder = dir.path().join("take0000").to_string_lossy().into_owned();
        let gone: HashSet<String> = [folder.clone()].into_iter().collect();
        let mut next_id = 0;
        let (rows, summary) = merge_scan(
            vec![row("1", &folder, "Finished")],
            still_on_disk(vec![scanned(&folder, 300)], &[], &mut HashSet::new()),
            &MissingFolders {
                gone,
                ..Default::default()
            },
            &|_| false,
            &defaults(),
            &mut next_id,
        );
        assert!(rows.is_empty());
        assert_eq!((summary.gone, summary.refreshed), (1, 0));
    }

    /// #2022: a HUD pair is one take, counted once.
    #[test]
    fn a_left_out_hud_pair_counts_as_one_take() {
        let mut next_id = 0;
        let mut pair = scanned("T:/going", 300);
        pair.clip.img_folder = "hud".to_string();
        let (rows, summary) = merge_scan(
            Vec::new(),
            vec![scanned("T:/going", 300), pair],
            &MissingFolders::default(),
            &|_| true,
            &defaults(),
            &mut next_id,
        );
        assert!(rows.is_empty());
        assert_eq!(summary.leaving, 1);
    }
}
