//! Running a render in segments (#1451): the render's segment folder (what a
//! stopped render finished is reused, segments of the same take under other
//! settings are thrown away), rendering the segments still missing, joining
//! them into the clip, and removing them. Also the room a segmented render
//! asks of the export drives, and the sweeps that remove segments nothing
//! will join. Which renders are segmented, and the FFmpeg commands, are
//! `segment_plan`'s.
//!
//! Segments live in `<export folder>/.dodstudio-segments/<take>_<settings>/`
//! as `0000.seg`, `0001.seg`, ...: no video extension, so Find Moved Videos'
//! folder walk never takes one for a clip. Each is written under its partial
//! name (`0003.partial.seg`) and renamed once FFmpeg has finished it and its
//! frames are counted, so a file under a finished name is always whole. They
//! survive Studio closing or crashing, which is the point; a cancel, a
//! failure or the join removes them. Beside them, `take.txt` names the take,
//! so a folder whose take was deleted is found and removed by the next
//! render.
//!
//! A segment that comes out short (the take's pictures or sound end early
//! there) ends the segments and the take renders in one piece, which trims
//! to what is there as it always did.

use lock_recover::lock_or_recover;
use std::collections::HashSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Poll;

use super::clip_frames::count_frames;
use super::ffmpeg_args::{Encode, encode_settings};
use super::ffmpeg_run::{ProgressTo, RunEnd, name_output, run_to_end, send_named};
use super::partial_output::{self, Reserved};
use super::segment_board::{CombinedProgress, SegmentBoard};
use super::segment_plan::{
    FrameRate, KeySettings, Pictures, SEGMENT_EXT, Segment, SegmentArgs, SegmentKey, SegmentPlan,
    TakeFacts, concat_list, join_args, peak_bytes, resume_clip_bytes, segment_key, take_key,
};
use super::thread_share::SegmentThreads;
use super::{LEARNED_RATE_MARGIN, RenderJob, RenderUpdate, RoomAsk, remove_partial_output};
use crate::hlcr::config::RenderCodec;
use crate::hlcr::scanner::ClipData;
use crate::messages::render as msg;

/// The folder in each export folder that holds renders' segments.
pub(super) const SEGMENTS_DIR: &str = ".dodstudio-segments";

/// The concat demuxer's list, written beside the segments for the join. The
/// join runs in the segment folder and names the list and the segments by
/// these bare names: FFmpeg reads the list's path as a URL, where a `#` in
/// an export folder's path would start a fragment.
const JOIN_LIST: &str = "join.txt";

/// The file in each segment folder that holds its take folder's path.
const TAKE_FILE: &str = "take.txt";

/// What `segment_plan::plan` decides from, read off `clip`'s take: the
/// picture's shape and rate (`fps_used` for a BMP sequence, an AVI's own
/// header rate) and the wav's length.
pub(super) fn take_facts(clip: &ClipData, codec: RenderCodec, fps_used: u32) -> TakeFacts {
    let take_folder = Path::new(&clip.take_folder);
    let pictures = match clip.video_file.as_deref() {
        None if fps_used > 0 => Some((
            Pictures::Sequence,
            FrameRate {
                num: fps_used,
                den: 1,
            },
        )),
        None => None,
        Some(video)
            if Path::new(video)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("avi")) =>
        {
            let path = take_folder.join(&clip.img_folder).join(video);
            crate::hlcr::scanner::avi_frame_rate(&path).map(|(rate, scale)| {
                (
                    Pictures::Video,
                    FrameRate {
                        num: rate,
                        den: scale,
                    },
                )
            })
        }
        // An OBS MP4 or MKV: its rate isn't in a header this cheap to read.
        Some(_) => None,
    };
    let wav_seconds = clip
        .wav_file
        .as_deref()
        .and_then(|wav| crate::hlcr::take_length::wav_seconds(&take_folder.join(wav)));
    TakeFacts {
        codec,
        is_hud: clip.clip_type == "hud_only",
        frame_count: clip.frame_count,
        pictures,
        wav_seconds,
    }
}

/// The segment folders renders running now have claimed, or a sweep is
/// removing, by name: two renders of one take and stream never write one
/// folder, and no sweep removes one a render is about to use.
fn folders_in_use() -> &'static Mutex<HashSet<String>> {
    static IN_USE: std::sync::OnceLock<Mutex<HashSet<String>>> = std::sync::OnceLock::new();
    IN_USE.get_or_init(|| Mutex::new(HashSet::new()))
}

/// The set stays valid after a panic mid-update: one insert or remove.
fn lock_in_use() -> std::sync::MutexGuard<'static, HashSet<String>> {
    lock_or_recover(folders_in_use())
}

/// A segment folder name claimed in [`folders_in_use`] until dropped.
struct NameClaim(String);

impl NameClaim {
    /// Claims `name`, or `None` when a render or a sweep has it.
    fn take(name: String) -> Option<Self> {
        // The guard goes before a claim is made: a claim that drops (not
        // inserted) takes the lock itself, and must not remove the holder's.
        let inserted = lock_in_use().insert(name.clone());
        inserted.then(|| Self(name))
    }
}

impl Drop for NameClaim {
    fn drop(&mut self) {
        lock_in_use().remove(&self.0);
    }
}

/// One render's segment folder. Its name is claimed by the render's
/// [`Prepared`], which outlives it.
pub(super) struct SegmentFolder {
    dir: PathBuf,
}

impl SegmentFolder {
    /// Where segment `index`'s finished file goes.
    fn segment_file(&self, index: usize) -> PathBuf {
        self.dir.join(segment_name(index))
    }

    /// Removes the folder and every segment in it, off the async worker.
    /// Returns how many finished segments went.
    async fn remove(&self) -> usize {
        let dir = self.dir.clone();
        tokio::task::spawn_blocking(move || remove_segment_dir(&dir))
            .await
            // Only a panic in the removal ends the task without a count.
            .unwrap_or(0)
    }

    /// Removes the segments of a render that ended without its clip, and
    /// logs it.
    async fn remove_for(&self, job: &RenderJob, why: &str) {
        let removed = self.remove().await;
        if removed > 0 {
            crate::log_markdown(&msg::segments_removed(&job.job_id, removed, why));
        }
    }
}

/// Removes segment folder `dir` and everything in it, and the segments root
/// when that leaves it empty. Returns how many finished segments went.
fn remove_segment_dir(dir: &Path) -> usize {
    let finished = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| is_finished_segment(&e.path()))
                .count()
        })
        .unwrap_or(0);
    if let Err(e) = std::fs::remove_dir_all(dir)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        crate::log_markdown(&msg::segments_left(dir.display(), e));
    }
    remove_root_if_empty(dir);
    finished
}

/// Removes the segments root above segment folder `dir` if nothing is left
/// in it.
fn remove_root_if_empty(dir: &Path) {
    if let Some(root) = dir.parent() {
        // Fails, as it should, while other renders' segments are there.
        let _ = std::fs::remove_dir(root);
    }
}

/// `0003.seg`.
fn segment_name(index: usize) -> String {
    format!("{index:04}.{SEGMENT_EXT}")
}

/// Whether `path` is a finished segment, not one still being written.
fn is_finished_segment(path: &Path) -> bool {
    path.extension()
        .is_some_and(|x| x.eq_ignore_ascii_case(SEGMENT_EXT))
        && !path.file_stem().is_some_and(|stem| {
            stem.to_string_lossy()
                .ends_with(partial_output::PARTIAL_MARK)
        })
}

/// The take's wav and video sizes and modified times, for the segment key:
/// a take written over in place changes them, even a BMP take captured again
/// at the same length, whose frames aren't in the key but whose wav is
/// written again with them.
fn source_stamp(clip: &ClipData) -> String {
    let take_folder = Path::new(&clip.take_folder);
    let stamp = |path: PathBuf| {
        std::fs::metadata(path).map_or_else(
            |_| "-".to_string(),
            |meta| {
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos());
                format!("{}@{modified}", meta.len())
            },
        )
    };
    let wav = clip
        .wav_file
        .as_deref()
        .map_or_else(String::new, |wav| stamp(take_folder.join(wav)));
    let video = clip
        .video_file
        .as_deref()
        .map_or_else(String::new, |video| {
            stamp(take_folder.join(&clip.img_folder).join(video))
        });
    format!("{wav};{video}")
}

/// Each export folder's segments root.
fn segment_roots(job: &RenderJob) -> Vec<PathBuf> {
    job.config
        .export_directories
        .iter()
        .map(|dir| dir.join(SEGMENTS_DIR))
        .collect()
}

/// A render of `job` that would run in segments, decided before any room is
/// reserved: its plan, its segment key, the segments a stopped render of the
/// same key left, if any, and the claim on the key's folder name, held from
/// here so no other render's sweep removes those segments while this one
/// reserves its room (#1451 review).
pub(super) struct Prepared {
    pub(super) plan: SegmentPlan,
    pub(super) key: SegmentKey,
    stopped: Option<Stopped>,
    _claim: NameClaim,
}

/// Segments a stopped render left: the export folder they are in, how many
/// of the take's frames they hold, and what they weigh.
#[derive(Debug, PartialEq)]
struct Stopped {
    export_dir: PathBuf,
    frames_on_disk: usize,
    bytes_on_disk: u64,
}

/// `job` as a segmented render, or `None` when it renders in one piece:
/// "Resumable renders" is off, `segment_plan::plan` says so, FFmpeg isn't
/// given settings for the codec, or another render (or a sweep) has this
/// key's folder, which is logged.
pub(super) fn prepare(job: &RenderJob, fps_used: u32) -> Option<Prepared> {
    if !job.config.resumable_renders {
        return None;
    }
    let plan =
        super::segment_plan::plan(&take_facts(&job.clip, job.config.target_codec, fps_used))?;
    // The one-piece path refuses a codec without settings, with its reason.
    let encode = encode_settings(job.is_hud, &job.config).ok()?;
    let key = key_for(job, &plan, &encode);
    let Some(claim) = NameClaim::take(key.folder_name()) else {
        crate::log_markdown(&msg::segments_busy(&job.job_id));
        return None;
    };
    let stopped = find_stopped(&job.config.export_directories, &key, &plan);
    Some(Prepared {
        plan,
        key,
        stopped,
        _claim: claim,
    })
}

/// `job`'s segment key under `plan` and `encode`.
fn key_for(job: &RenderJob, plan: &SegmentPlan, encode: &Encode) -> SegmentKey {
    let stamp = source_stamp(&job.clip);
    segment_key(
        &job.clip,
        &KeySettings {
            encode,
            plan,
            ffmpeg_path: &job.config.ffmpeg_path,
            source_stamp: &stamp,
        },
    )
}

/// The first export folder holding finished segments of `key`, with the
/// frames they cover and their size.
fn find_stopped(export_dirs: &[PathBuf], key: &SegmentKey, plan: &SegmentPlan) -> Option<Stopped> {
    let name = key.folder_name();
    export_dirs.iter().find_map(|export_dir| {
        let dir = export_dir.join(SEGMENTS_DIR).join(&name);
        let (frames_on_disk, bytes_on_disk) = plan
            .segments()
            .iter()
            .filter_map(|s| {
                let meta = std::fs::metadata(dir.join(segment_name(s.index))).ok()?;
                meta.is_file().then_some((s.frames, meta.len()))
            })
            .fold((0, 0), |(frames, bytes), (f, b)| (frames + f, bytes + b));
        (frames_on_disk > 0).then(|| Stopped {
            export_dir: export_dir.clone(),
            frames_on_disk,
            bytes_on_disk,
        })
    })
}

impl Prepared {
    /// What this render asks of the export drives, in order of preference,
    /// for a clip estimated at `clip_bytes`: a resume on the drive its
    /// segments are on (the clip plus the segments still to render, sized
    /// from what the finished ones weigh, since right after a restart the
    /// estimate has learned nothing), then a fresh start on any (twice the
    /// clip). Only export folders short enough for a segment folder
    /// ([`segments_fit_under`]) are asked; none when no folder is. The
    /// caller adds the one-piece ask after these.
    pub(super) fn room_asks(&self, export_dirs: &[PathBuf], clip_bytes: u64) -> Vec<RoomAsk> {
        let mut asks = Vec::new();
        let fitting: Vec<PathBuf> = export_dirs
            .iter()
            .filter(|dir| segments_fit_under(dir))
            .cloned()
            .collect();
        if fitting.is_empty() {
            return asks;
        }
        if let Some(stopped) = self
            .stopped
            .as_ref()
            .filter(|stopped| segments_fit_under(&stopped.export_dir))
        {
            let clip = resume_clip_bytes(
                clip_bytes,
                &self.plan,
                stopped.frames_on_disk,
                stopped.bytes_on_disk,
                LEARNED_RATE_MARGIN,
            );
            asks.push(RoomAsk {
                dirs: vec![stopped.export_dir.clone()],
                amount: peak_bytes(clip, &self.plan, stopped.frames_on_disk),
            });
        }
        asks.push(RoomAsk {
            dirs: fitting,
            amount: peak_bytes(clip_bytes, &self.plan, 0),
        });
        asks
    }
}

/// Makes this render's segment folder in `output_folder`, the export folder
/// its room was reserved in: a stopped render's segments of the same key are
/// used there, and thrown away in any other export folder (nothing was
/// reserved on that drive for the segments still to render). Throws away,
/// and logs, segments of this take and stream under other settings that no
/// running render is using. `None`, and a log line, when the folder can't be
/// made: the render then runs in one piece.
pub(super) async fn claim_folder(
    job: &RenderJob,
    prepared: &Prepared,
    output_folder: &Path,
) -> Option<SegmentFolder> {
    let folder = SegmentFolder {
        dir: output_folder
            .join(SEGMENTS_DIR)
            .join(prepared.key.folder_name()),
    };
    let mut roots = segment_roots(job);
    let own_root = output_folder.join(SEGMENTS_DIR);
    if !roots.contains(&own_root) {
        roots.push(own_root);
    }
    let setup = FolderSetup {
        roots,
        key: prepared.key.clone(),
        dir: folder.dir.clone(),
        take_folder: job.clip.take_folder.clone(),
    };
    let made = tokio::task::spawn_blocking(move || setup.run())
        .await
        .unwrap_or_else(|e| Err(std::io::Error::other(e)));
    if let Err(e) = made {
        crate::log_markdown(&msg::segments_folder_failed(
            &job.job_id,
            folder.dir.display(),
            e,
        ));
        return None;
    }
    Some(folder)
}

/// The longest segment folder path used, in UTF-16 units: 242. Its longest
/// file, `\NNNN.partial.seg` (1 + 16 units), then ends at 259, within
/// Windows' `MAX_PATH` (260 with the terminating null), which FFmpeg
/// builds before 5.1 need (they don't add the long-path prefix); and the
/// folder is well within the 258 Windows takes as a working folder, where
/// the join runs (a longer one fails it with os error 267).
pub(super) const MAX_SEGMENT_DIR_UNITS: usize = 242;

/// A segment folder's name: two 16-digit hashes and the `_` between them
/// (`SegmentKey::folder_name`).
const SEGMENT_FOLDER_NAME_UNITS: usize = 33;

/// Whether a segment folder in export folder `export_dir`
/// (`<export_dir>\.dodstudio-segments\<key>`) is at most
/// [`MAX_SEGMENT_DIR_UNITS`] long: an export folder of up to 188 units.
pub(super) fn segments_fit_under(export_dir: &Path) -> bool {
    let units = export_dir
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .count()
        + 1
        + SEGMENTS_DIR.len()
        + 1
        + SEGMENT_FOLDER_NAME_UNITS;
    units <= MAX_SEGMENT_DIR_UNITS
}

/// The disk work of making a segment folder, run off the async worker.
struct FolderSetup {
    roots: Vec<PathBuf>,
    key: SegmentKey,
    dir: PathBuf,
    take_folder: String,
}

impl FolderSetup {
    /// Throws away other settings' segments of this take and this key's
    /// folder in other export folders, then makes the folder and writes its
    /// take file.
    fn run(self) -> std::io::Result<()> {
        let key = &self.key;
        remove_unclaimed(&self.roots, |name, _| {
            key.is_other_settings(name)
                .then_some(msg::LEFTOVER_OTHER_SETTINGS)
        });
        // This render holds the name, so no sweep or render is in these.
        for root in &self.roots {
            let elsewhere = root.join(key.folder_name());
            if elsewhere != self.dir && elsewhere.is_dir() {
                remove_logged(&elsewhere, msg::LEFTOVER_OTHER_FOLDER);
                remove_root_if_empty(&elsewhere);
            }
        }
        std::fs::create_dir_all(&self.dir)?;
        std::fs::write(self.dir.join(TAKE_FILE), &self.take_folder)
    }
}

/// Removes every segment folder whose take is gone (its take file names a
/// folder that isn't there, on a drive that is), in any export folder, and
/// logs each. Run as every render starts, so a deleted take's segments
/// don't stay.
pub(super) async fn remove_orphans(job: &RenderJob) {
    let roots = segment_roots(job);
    let _ = tokio::task::spawn_blocking(move || {
        remove_unclaimed(&roots, |_, path| {
            take_is_gone(path).then_some(msg::LEFTOVER_TAKE_GONE)
        });
    })
    .await;
}

/// Whether segment folder `dir`'s take file names a folder that isn't
/// there. A folder without one (being made, or unreadable) is kept, and so
/// is one whose take is on a drive or share that isn't there now (unplugged,
/// offline): its take may well be.
fn take_is_gone(dir: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(dir.join(TAKE_FILE)) else {
        return false;
    };
    let take = Path::new(text.trim());
    !text.trim().is_empty() && !take.is_dir() && root_of(take).is_some_and(|root| root.is_dir())
}

/// The drive or share `path` is on (`D:\`, `\\server\share\`), or `None` for
/// a relative path.
fn root_of(path: &Path) -> Option<PathBuf> {
    use std::path::Component;
    let root: PathBuf = path
        .components()
        .take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
        .collect();
    root.has_root().then_some(root)
}

/// Removes every segment folder of `job`'s take and stream, under any
/// settings, that no running render is using: the take is rendering in one
/// piece, so nothing will join them.
pub(super) async fn remove_take_segments(job: &RenderJob) {
    let roots = segment_roots(job);
    let take = take_key(&job.clip);
    let _ = tokio::task::spawn_blocking(move || {
        remove_unclaimed(&roots, |name, _| {
            name.strip_prefix(&take)
                .is_some_and(|rest| rest.starts_with('_'))
                .then_some(msg::LEFTOVER_ONE_PIECE)
        });
    })
    .await;
}

/// Removes every segment folder under `roots` that `pick` gives a reason
/// for and no render is using, and logs each with that reason. Blocking:
/// run it off the async worker. The folders are listed without the in-use
/// lock and claimed under it while they are removed, so a render starting
/// meanwhile renders in one piece rather than writing into one.
fn remove_unclaimed(roots: &[PathBuf], pick: impl Fn(&str, &Path) -> Option<&'static str>) {
    let mut picked: Vec<(String, PathBuf, &'static str)> = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            if let Some(why) = pick(&name, &path) {
                picked.push((name, path, why));
            }
        }
    }
    // Held until every pick is removed.
    let mut claims: Vec<NameClaim> = Vec::new();
    for (name, path, why) in &picked {
        // A name seen twice (one key in two export folders) is claimed once.
        if !claims.iter().any(|c| &c.0 == name) {
            let Some(claim) = NameClaim::take(name.clone()) else {
                continue;
            };
            claims.push(claim);
        }
        remove_logged(path, why);
        remove_root_if_empty(path);
    }
}

/// Removes segment folder `path`, logging that it went and why, or why not.
fn remove_logged(path: &Path, why: &str) {
    match std::fs::remove_dir_all(path) {
        Ok(()) => crate::log_markdown(&msg::leftover_segments_removed(path.display(), why)),
        Err(e) => crate::log_markdown(&msg::segments_left(path.display(), e)),
    }
}

/// Segment numbers as the log shows them, counted from 1 and run together:
/// `1-4, 6`.
fn segment_ranges(indexes: &[usize]) -> String {
    let mut ranges: Vec<String> = Vec::new();
    let mut iter = indexes.iter().copied().peekable();
    while let Some(first) = iter.next() {
        let mut last = first;
        while iter.peek() == Some(&(last + 1)) {
            last += 1;
            iter.next();
        }
        ranges.push(if first == last {
            format!("{}", first + 1)
        } else {
            format!("{}-{}", first + 1, last + 1)
        });
    }
    ranges.join(", ")
}

/// What a finished file's frame count says against the frames it should
/// hold. The container's own count comes first; FFmpeg's last `frame=` is
/// the fallback (6.1 and 7.0 print none for a stream copy).
#[derive(Debug, PartialEq, Eq)]
pub(super) enum FrameCheck {
    Whole,
    Short(usize),
    /// Neither count could be read: nothing to hold the file against.
    Unknown,
}

pub(super) fn check_frames(
    container: Option<usize>,
    progress: Option<usize>,
    expected: usize,
) -> FrameCheck {
    match container.or(progress) {
        Some(frames) if frames >= expected => FrameCheck::Whole,
        Some(frames) => FrameCheck::Short(frames),
        None => FrameCheck::Unknown,
    }
}

/// Everything a segmented render needs beyond the job.
pub(super) struct SegmentedRender<'a> {
    pub(super) plan: &'a SegmentPlan,
    pub(super) folder: SegmentFolder,
    pub(super) encode: &'a Encode<'a>,
    /// The clip's reserved name: the join writes its partial file.
    pub(super) output: &'a Reserved<'a>,
}

/// How a segmented render ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum SegmentedEnd {
    /// The job's last updates are sent (or Studio is closing).
    Ended,
    /// A segment came out short; its segments are gone, and the take is to
    /// render in one piece.
    RenderWhole,
}

/// Renders `job` in segments and sends every update up to its `Finished`,
/// like `ffmpeg_run::run_ffmpeg`: the segments a stopped render finished are
/// kept, the rest rendered with one progress bar across them, then all
/// joined into `render.output` and removed. A cancel or a failure removes
/// them too; Studio closing leaves the finished ones for the next start's
/// recovery to resume from. `RenderWhole`, with nothing sent, when a segment
/// comes out short.
///
/// Up to as many segments run at once as the scheduler grants the job
/// runners (`segment_runners`, #1512): one, unless no other render is
/// queued and "renders at once" leaves runners free. A free runner takes the
/// first segment not started yet. One segment failing, or coming out short,
/// stops the others; Cancel stops them all; either way every FFmpeg has
/// ended before the segments are removed. The join waits until every
/// segment is finished. Each segment counts its FFmpeg threads as it
/// starts, from the share the scheduler keeps current (#1512); how the
/// count changed is logged once, as the segments end.
pub(super) async fn run_segmented(job: &RenderJob, render: SegmentedRender<'_>) -> SegmentedEnd {
    let began = std::time::Instant::now();
    job.send(RenderUpdate::Status(
        job.job_id.clone(),
        "Rendering".to_string(),
    ));
    let plan = render.plan;
    let segments = plan.segments();
    let finished: Vec<usize> = segments
        .iter()
        .map(|s| s.index)
        .filter(|&i| render.folder.segment_file(i).is_file())
        .collect();
    let reused = if finished.is_empty() {
        String::new()
    } else {
        msg::segments_reused(&segment_ranges(&finished), finished.len(), segments.len())
    };
    let mut threads = SegmentThreads::new(
        super::available_threads(),
        job.config.max_concurrent_renders,
        job.config.live_thread_share.clone(),
        segments.len(),
    );
    crate::log_markdown(&msg::segments_started(
        &job.job_id,
        segments.len(),
        plan.segment_frames,
        threads.threads_now(),
        render.folder.dir.display(),
        reused,
    ));
    let progress = CombinedProgress::new(plan.total_frames, &segments, &finished);
    let mut board = SegmentBoard::new(segments.len(), &finished);
    let ran = run_segments(
        job,
        &render,
        &segments,
        &mut board,
        &mut threads,
        &progress,
    )
    .await;
    log_thread_changes(job, &threads);
    match ran.first_end {
        _ if super::is_exiting() => SegmentedEnd::Ended,
        Some((_, Step::Exiting)) | Some((_, Step::Next)) => SegmentedEnd::Ended,
        Some((index, Step::Short(frames))) => {
            crate::log_markdown(&msg::segment_short(
                &job.job_id,
                index + 1,
                frames,
                segments[index].frames,
            ));
            render.folder.remove_for(job, msg::SEGMENTS_SHORT).await;
            SegmentedEnd::RenderWhole
        }
        Some((_, Step::Ended(end))) => {
            end_without_clip(job, &render, end).await;
            SegmentedEnd::Ended
        }
        None if board.ready_to_join() => {
            let rendered = Rendered {
                frames: ran.rendered_frames,
                began,
            };
            join_segments(job, &render, segments.len(), rendered).await;
            SegmentedEnd::Ended
        }
        // Cancel came between segments: none was running to say so.
        None => {
            end_without_clip(job, &render, RunEnd::Cancelled).await;
            SegmentedEnd::Ended
        }
    }
}

/// How often a segmented render looks for a runner the scheduler freed for
/// it, and for Cancel between its segments.
const RUNNER_POLL: std::time::Duration = std::time::Duration::from_millis(200);

/// One segment running: its index and how it went, once it has.
type Running<'a> = Pin<Box<dyn Future<Output = (usize, Step)> + Send + 'a>>;

/// How [`run_segments`] went: the frames its segments rendered, and the
/// first segment that ended other than finished, with its index.
struct Ran {
    rendered_frames: usize,
    first_end: Option<(usize, Step)>,
}

/// Renders the segments `board` has not finished, as many at once as the
/// job's runners allow, until none is left or one ends other than finished
/// (or Cancel is seen), and returns once none is running. A segment that
/// ends Studio's way returns at once: the way out has ended every FFmpeg.
async fn run_segments(
    job: &RenderJob,
    render: &SegmentedRender<'_>,
    segments: &[Segment],
    board: &mut SegmentBoard,
    threads: &mut SegmentThreads,
    progress: &CombinedProgress,
) -> Ran {
    let runners = job.config.segment_runners.for_render();
    // Set when a segment fails or comes out short: the others stop too.
    let siblings = AtomicBool::new(false);
    let mut running: Vec<Running<'_>> = Vec::new();
    let mut ran = Ran {
        rendered_frames: 0,
        first_end: None,
    };
    let mut most_at_once = 1;
    let mut poll = tokio::time::interval(RUNNER_POLL);
    loop {
        let stopping = ran.first_end.is_some()
            || job.cancel.load(Ordering::Relaxed)
            || super::is_exiting();
        if !stopping {
            while let Some(index) = board.next_to_start() {
                let Some(slot) = runners.try_start() else {
                    break;
                };
                board.start(index);
                let segment = segments[index];
                let threads_now = threads.for_segment(index);
                let siblings = &siblings;
                running.push(Box::pin(async move {
                    let step =
                        render_segment(job, render, segment, threads_now, progress, siblings).await;
                    drop(slot);
                    (index, step)
                }));
            }
            if board.running() > most_at_once {
                most_at_once = board.running();
                crate::log_markdown(&msg::segments_at_once(
                    &job.job_id,
                    most_at_once,
                    board.unstarted(),
                ));
            }
        }
        // A render stopping starts nothing more: it asks for no runner.
        runners.set_unstarted(if stopping { 0 } else { board.unstarted() });
        if running.is_empty() {
            return ran;
        }
        tokio::select! {
            (index, step) = next_to_end(&mut running) => match step {
                Step::Next => {
                    board.finish(index);
                    progress.finished(index);
                    ran.rendered_frames += segments[index].frames;
                }
                Step::Exiting => {
                    ran.first_end = Some((index, Step::Exiting));
                    return ran;
                }
                end => {
                    progress.dropped(index);
                    // The segments stopped for it end Cancelled: only the
                    // first end says how the render went.
                    if ran.first_end.is_none() {
                        siblings.store(true, Ordering::Relaxed);
                        ran.first_end = Some((index, end));
                    }
                }
            },
            _ = poll.tick() => {}
        }
    }
}

/// The first of `running` to end, taken out of it: its index and how it
/// went. Never ends while `running` is empty.
fn next_to_end<'r, 'a>(
    running: &'r mut Vec<Running<'a>>,
) -> impl Future<Output = (usize, Step)> + 'r
where
    'a: 'r,
{
    std::future::poll_fn(move |cx| {
        for i in 0..running.len() {
            if let Poll::Ready(ended) = running[i].as_mut().poll(cx) {
                drop(running.swap_remove(i));
                return Poll::Ready(ended);
            }
        }
        Poll::Pending
    })
}

/// Logs how a segmented render's FFmpeg threads changed between its
/// segments, if they did; nothing once Studio is closing.
fn log_thread_changes(job: &RenderJob, threads: &SegmentThreads) {
    if super::is_exiting() {
        return;
    }
    if let Some(line) = threads.changes_line(&job.job_id) {
        crate::log_markdown(&line);
    }
}

/// What this run of a segmented render rendered itself (segments a stopped
/// render left are not counted), and when it started, for the speed the
/// row shows once it is joined.
pub(super) struct Rendered {
    pub(super) frames: usize,
    pub(super) began: std::time::Instant,
}

/// The Render tab row's speed cell once a segmented render is joined
/// (#1512): the frames this run rendered over the time it took, joining
/// included, and that against the take's rate, as FFmpeg's `speed=` is (the
/// output's time over the time taken; a render's output runs at the take's
/// rate). Empty when it rendered nothing itself (every segment was left by
/// a stopped render) or took no measurable time.
pub(super) fn whole_render_speed(
    frames: usize,
    took: std::time::Duration,
    rate: FrameRate,
) -> String {
    let seconds = took.as_secs_f64();
    if frames == 0 || seconds <= 0.0 || rate.num == 0 || rate.den == 0 {
        return String::new();
    }
    let fps = frames as f64 / seconds;
    let take_fps = f64::from(rate.num) / f64::from(rate.den);
    msg::whole_render_speed(fps, fps / take_fps)
}

/// How rendering one segment went.
#[derive(Debug)]
enum Step {
    /// It is on disk under its finished name.
    Next,
    /// It holds only this many frames: the take ends early there.
    Short(usize),
    /// Studio is closing: nothing is sent, the finished segments stay.
    Exiting,
    /// It ended without a segment (cancelled, stopped beside a failed one,
    /// failed, or its file couldn't be named), its partial file removed.
    Ended(RunEnd),
}

/// Renders one segment into its file with `threads` FFmpeg threads, its
/// progress shown with the render's others (`progress`), and counts its
/// frames. `siblings` stops it when another segment of the render failed.
async fn render_segment(
    job: &RenderJob,
    render: &SegmentedRender<'_>,
    segment: Segment,
    threads: usize,
    progress: &CombinedProgress,
    siblings: &AtomicBool,
) -> Step {
    let held = partial_output::in_flight().hold(render.folder.segment_file(segment.index));
    let args = SegmentArgs {
        clip: &job.clip,
        plan: render.plan,
        segment,
        encode: render.encode,
        threads,
        out_file: &held.partial,
    }
    .to_args();
    let to = ProgressTo::Segment {
        combined: progress,
        index: segment.index,
    };
    match run_to_end(job, args, &job.take_folder, Some(to), Some(siblings)).await {
        RunEnd::Succeeded { last_frame } => {
            let container = count_frames(&held.partial, render.encode.file_ext);
            if let FrameCheck::Short(frames) = check_frames(container, last_frame, segment.frames) {
                remove_partial_output(&held.partial).await;
                return Step::Short(frames);
            }
            flush_to_disk(&held.partial).await;
            match partial_output::in_flight().finish(&held) {
                Ok(_) => Step::Next,
                Err(e) => {
                    let message =
                        msg::rename_failed(held.partial.display(), held.out_file.display(), e);
                    remove_partial_output(&held.partial).await;
                    Step::Ended(RunEnd::Failed(message))
                }
            }
        }
        // The finished segments stay; Studio's way out removes this one.
        RunEnd::Exiting => Step::Exiting,
        end => {
            remove_partial_output(&held.partial).await;
            Step::Ended(end)
        }
    }
}

/// Ends a render that stopped before its clip was joined: removes its
/// segments and sends the job's last updates for how `end` went.
async fn end_without_clip(job: &RenderJob, render: &SegmentedRender<'_>, end: RunEnd) {
    match end {
        RunEnd::Cancelled => {
            render.folder.remove_for(job, msg::SEGMENTS_CANCELLED).await;
            job.finish_cancelled();
        }
        RunEnd::NotStarted(reason) => {
            render.folder.remove_for(job, msg::SEGMENTS_FAILED).await;
            job.refuse(reason);
        }
        RunEnd::Failed(message) | RunEnd::Lost(message) => {
            render.folder.remove_for(job, msg::SEGMENTS_FAILED).await;
            job.finish_error(message);
        }
        RunEnd::Succeeded { .. } | RunEnd::Exiting => {}
    }
}

/// A finished segment's bytes, written to the disk before it takes its
/// finished name, off the async worker (a segment can be gigabytes): a power
/// cut after the rename would otherwise leave a finished name over data that
/// never reached the disk, and the resume would join it.
async fn flush_to_disk(path: &Path) {
    let path = path.to_path_buf();
    // Best effort: a segment that can't be flushed is still whole as far as
    // FFmpeg is concerned, and it only matters across a power cut.
    let _ = tokio::task::spawn_blocking(move || {
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(path) {
            let _ = file.sync_all();
        }
    })
    .await;
}

/// Joins every segment into the clip's partial file by stream copy, checks
/// it holds every frame, gives it its name, removes the segments and sends
/// the job's last updates. FFmpeg runs in the segment folder, given the list
/// and the segments by bare name (see [`JOIN_LIST`]). The row's speed cell
/// then shows the whole render's speed ([`whole_render_speed`]).
async fn join_segments(
    job: &RenderJob,
    render: &SegmentedRender<'_>,
    count: usize,
    rendered: Rendered,
) {
    job.send(RenderUpdate::Speed(
        job.job_id.clone(),
        msg::joining_segments(count),
    ));
    let names: Vec<String> = (0..count).map(segment_name).collect();
    let list = render.folder.dir.join(JOIN_LIST);
    if let Err(e) = std::fs::write(&list, concat_list(&names)) {
        render.folder.remove_for(job, msg::SEGMENTS_FAILED).await;
        job.finish_error(msg::join_list_failed(list.display(), e));
        return;
    }
    let output = render.output;
    let args = join_args(
        Path::new(JOIN_LIST),
        &output.partial,
        render.encode.file_ext,
        job.config.clip_tag.as_deref(),
    );
    let began = std::time::Instant::now();
    let end = run_to_end(job, args, &render.folder.dir, None, None).await;
    // The row's speed cell said it was joining; that is over. A join that
    // failed shows no speed; one that holds every frame shows the whole
    // render's, as a one-piece row keeps FFmpeg's last (#1512).
    let clear_speed = || job.send(RenderUpdate::Speed(job.job_id.clone(), String::new()));
    if !matches!(end, RunEnd::Exiting | RunEnd::Succeeded { .. }) {
        clear_speed();
    }
    match end {
        RunEnd::Succeeded { last_frame } => {
            let container = count_frames(&output.partial, render.encode.file_ext);
            let check = check_frames(container, last_frame, render.plan.total_frames);
            if matches!(check, FrameCheck::Short(_)) {
                clear_speed();
            } else {
                let speed =
                    whole_render_speed(rendered.frames, rendered.began.elapsed(), render.plan.rate);
                job.send(RenderUpdate::Speed(job.job_id.clone(), speed));
            }
            match check {
                FrameCheck::Short(frames) => {
                    let message = msg::join_short(frames, render.plan.total_frames);
                    crate::log_markdown(&msg::join_failed(&job.job_id, &message));
                    remove_partial_output(&output.partial).await;
                    render.folder.remove_for(job, msg::SEGMENTS_FAILED).await;
                    job.finish_error(message);
                    return;
                }
                FrameCheck::Unknown => {
                    crate::log_markdown(&msg::join_uncounted(&job.job_id));
                }
                FrameCheck::Whole => {}
            }
            crate::log_markdown(&msg::segments_joined(&job.job_id, count, began.elapsed()));
            // Named before the segments go: Studio closing in between leaves
            // the clip, or the segments to join again, never neither. The
            // job's `Finished` waits for the removal.
            let named = name_output(job, output);
            render.folder.remove().await;
            send_named(job, named);
        }
        // The segments stay for the resume; Studio's way out removes the
        // half-joined clip.
        RunEnd::Exiting => {}
        RunEnd::Failed(message) => {
            crate::log_markdown(&msg::join_failed(&job.job_id, &message));
            remove_partial_output(&output.partial).await;
            end_without_clip(job, render, RunEnd::Failed(message)).await;
        }
        end => {
            remove_partial_output(&output.partial).await;
            end_without_clip(job, render, end).await;
        }
    }
}

#[cfg(test)]
#[path = "segmented_tests.rs"]
mod tests;
