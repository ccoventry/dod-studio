//! What a take was actually captured at, recorded beside it.
//!
//! Render Studio's FPS is a per-job setting the user picks (the VirtualDub-style
//! model), and nothing ever connected it to the FPS the take was recorded at.
//! `-framerate` before the BMP input tells FFmpeg how to interpret the
//! sequence's timing, so a value disagreeing with the capture produces a wrong
//! computed duration and `-shortest` trims the audio against it: a 120fps take
//! rendered at 300 comes out 2.5x too fast, silently, and the render reports
//! success. Issue #14 has the full diagnosis — it was found
//! by ear, from a render that "sounds like a helicopter".
//!
//! There was no source of truth to check the render setting against. This is it:
//! one small file per take, written into its block folder after the batch has
//! been verified, recording the `mirv_movie_fps` it was produced at.
//!
//! Per take, not per session, so it travels with the take. Two batches at
//! different rates already land in different session folders, so a session-level
//! file would be correct for that — but only until somebody moves a take, at
//! which point it would inherit whatever the folder it landed in says. That is
//! this exact bug reintroduced one level up.
//!
//! **The render follows it.** A frame sequence is read at the rate the take's
//! own file records (`render_fps`); Render Settings' Source FPS is only the
//! fallback for a take without one, and the render row and the activity log
//! say which was used. #14 first kept this advisory, out of worry that a moved
//! or hand-assembled folder would carry the wrong number; the file is per take
//! and the walk stops two folders up, so it describes the frames beside it,
//! and a fixed 300 made every take captured at another rate the wrong speed.

use lock_recover::lock_or_recover;
use std::path::{Path, PathBuf};

/// Bump when the shape changes. A file with an unrecognised format is ignored
/// rather than guessed at — a render that mis-reads a rate is worse than one
/// that falls back to the setting. 2 added `renders` (#438); a format-1 file still reads,
/// with no history.
pub const FORMAT: u32 = 2;

/// The oldest format this build still reads.
const OLDEST_FORMAT: u32 = 1;

/// Lives in the **block** folder — `<capture_dir>/<session>/chain_JJ_bN/` —
/// beside the take it describes, so it travels with the take when the folder is
/// moved or copied.
///
/// The obvious alternative is one file per session folder, and it is worse for
/// exactly the reason it looks tidier: it describes a *location*, not a take.
/// Drag a take into another session's folder and it silently inherits that
/// session's settings, which is the failure this whole feature exists to
/// prevent, reintroduced one level up.
///
/// Putting it in the block folder does collide with `take_folder_has_content`,
/// which decides a take was captured by asking whether that folder is non-empty
/// — so an empty block plus this file would look successful. That is handled by
/// `is_metadata`, which the emptiness check consults, rather than by writing
/// somewhere else and hoping nobody re-runs verification later.
pub const TAKE_FILE: &str = "dodstudio_take.json";

/// Whether a directory entry is one of ours, and so must not be mistaken for
/// captured output. `take_folder_has_content` asks this. OBS mode's take
/// state (`obs::take_state`) sits beside this file and is ours too.
pub fn is_metadata(file_name: &std::ffi::OsStr) -> bool {
    file_name.eq_ignore_ascii_case(TAKE_FILE)
        || file_name.eq_ignore_ascii_case(crate::obs::take_state::FILE)
}

/// How far up from a take folder to look. HLAE nests its own `take0000` inside
/// the block folder, and callers hand out either — Render Studio's scanner
/// admits both — so the file is one level up about as often as it is in the
/// folder given. Two is enough to cover that and stops well short of the
/// session folder, where a file would describe a batch rather than this take.
const MAX_ANCESTOR_DEPTH: usize = 2;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct SessionMeta {
    pub format: u32,
    pub session_id: String,
    /// The `mirv_movie_fps` the batch was captured at. `0` when unknown: a
    /// take captured before this file existed gets one the first time it is
    /// rendered, to hold its history.
    pub capture_fps: i32,
    /// Every render of this take, oldest first (#438). Left out while empty,
    /// so a take that was never rendered keeps the same file as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub renders: Vec<RenderAttempt>,
    /// `CaptureMode::to_str_id` of a take that is not a video — today only
    /// `"agr"`. Absent for the movie modes, so their file is unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture_mode: Option<String>,
    /// The rate an AGR take was recorded at (`host_framerate 1/agr_fps`).
    /// Absent unless `capture_mode` is `"agr"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agr_fps: Option<i32>,
    /// What the batch planned this take to hold (#1084), so its length and
    /// kills can be checked against it later. Absent for a take captured
    /// before it was recorded, or whose demo had no frame times.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<super::take_plan::TakePlan>,
    /// Everything else the capture used, with its hash (part of #1085).
    /// Absent for a take captured before it was recorded: "not recorded",
    /// never a difference. Not a `FORMAT` bump: an older build ignores a
    /// file with a newer format, and would then render a frame sequence at
    /// Source FPS (#14); it reads this file and drops only this field when
    /// it rewrites it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<super::take_settings::CaptureSettings>,
}

impl SessionMeta {
    pub fn new(session_id: impl Into<String>, capture_fps: i32) -> Self {
        Self {
            format: FORMAT,
            session_id: session_id.into(),
            capture_fps,
            renders: Vec::new(),
            capture_mode: None,
            agr_fps: None,
            plan: None,
            settings: None,
        }
    }

    /// An AGR take (#450): the same record, plus the mode and the rate the
    /// `.agr` was recorded at, which is the number the Blender page needs.
    pub fn agr(session_id: impl Into<String>, capture_fps: i32, agr_fps: i32) -> Self {
        Self {
            capture_mode: Some("agr".to_string()),
            agr_fps: Some(agr_fps),
            ..Self::new(session_id, capture_fps)
        }
    }
}

/// How a render attempt ended. `Started` is what an attempt says from the
/// moment it starts until it ends, so a crash mid-render leaves that behind
/// rather than nothing: a `Started` attempt no running job owns was cut off.
/// Files written before #818's fix say `interrupted` for the same thing.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RenderOutcome {
    #[serde(alias = "interrupted")]
    Started,
    Finished,
    Failed,
    Cancelled,
}

/// One render of a take: when, with what, and what came of it (#438).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct RenderAttempt {
    /// When it started; with `stream`, what identifies it.
    pub started_unix_ms: u64,
    /// The stream folder rendered (`all`, the HUD pair's colour half, ...):
    /// one take can be two jobs.
    pub stream: String,
    /// A `RenderCodec` id.
    pub codec: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub custom_codec_args: String,
    pub fps: u32,
    pub outcome: RenderOutcome,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub output_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_size_bytes: Option<u64>,
    /// The first line of the error, for a failed attempt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// When the take it rendered was recorded, as its files told at the
    /// render's start (`take_recorded::recorded_unix_ms`, #2365): the attempt
    /// counts for a take only while the take's files still tell that time.
    /// Absent in attempts older builds wrote, and when the files told none.
    /// Not a `FORMAT` bump: an older build ignores the field, and drops it
    /// only from a file it rewrites, which leaves that attempt to the
    /// start-time check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub take_recorded_unix_ms: Option<u64>,
}

/// Writes a take's capture settings into its block folder at the batch's end,
/// keeping the renders its file already lists: a take can be rendered while
/// the batch runs (#861). One step to the file's other writers and readers.
pub fn write_keeping_renders(block_folder: &Path, meta: SessionMeta) -> std::io::Result<()> {
    with_file_lock(|| {
        let renders = read_unlocked(block_folder)
            .map(|on_disk| on_disk.renders)
            .unwrap_or_default();
        write(block_folder, &SessionMeta { renders, ..meta })
    })
}

/// Writes a take's capture settings into its block folder. The caller holds
/// the file lock ([`with_file_lock`]).
///
/// Best-effort by design: a capture that succeeded must not be reported as
/// failed because a metadata file could not be written, so callers log the
/// error and carry on.
///
/// A block folder Studio already removed with its take (#1527), say one
/// rendered and deleted while its batch ran (#861), has its record kept in
/// app data instead, and that record is the one updated.
pub fn write(block_folder: &Path, meta: &SessionMeta) -> std::io::Result<()> {
    if !block_folder.join(TAKE_FILE).exists() && super::take_record::read(block_folder).is_some() {
        return super::take_record::keep(block_folder, meta);
    }
    let json = serde_json::to_vec_pretty(meta)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(block_folder.join(TAKE_FILE), json)
}

/// Adds what a take was planned to hold, and what it was captured with, to
/// its file while its batch still runs, for a render that starts before the
/// batch's end writes the whole record (Render While Capturing, #861): its
/// kill times come from the plan. The capture rate stays unknown (#2010)
/// and the history as it is. A file that already has a plan keeps it: the
/// batch's end got there first, and knows more (a clip that came up short).
/// Logged, not returned, when it can't be saved: the video then only lacks
/// its kill times.
pub fn note_plan(
    block_folder: &Path,
    plan: Option<super::take_plan::TakePlan>,
    settings: Option<super::take_settings::CaptureSettings>,
) {
    let saved = update_file(block_folder, |meta| {
        if meta.plan.is_none() {
            meta.plan = plan;
            meta.settings = settings;
        }
    });
    if let Err(e) = saved {
        crate::log_markdown(&crate::messages::render::plan_not_noted(
            block_folder.display(),
            e,
        ));
    }
}

/// The capture settings recorded for a take, or `None` when there are none.
///
/// `None` is the normal answer for every take captured before this existed, and
/// for any folder assembled by hand — so it must read as "nothing to say", never
/// as a problem.
///
/// A take whose folder Studio removed (#1527) answers from the record kept in
/// app data, so its history and capture rate outlive the folder.
///
/// Waits for a write in progress: a write empties the file first, and a
/// render that starts at the batch's end reads it just as the end writes it.
/// Never call it inside [`with_file_lock`].
pub fn read_for_take(take_folder: &Path) -> Option<SessionMeta> {
    with_file_lock(|| read_unlocked(take_folder))
}

/// [`read_for_take`] for a caller that holds the file lock.
fn read_unlocked(take_folder: &Path) -> Option<SessionMeta> {
    read_on_disk(take_folder).or_else(|| super::take_record::read_for_take(take_folder))
}

/// What exactly the files in `dirs` say, nearest first: `Ok(None)` when none
/// of them holds a `dodstudio_take.json`, `Err` with the path of one that
/// exists but this build can't read. Unlike `read_for_take`, an unreadable
/// file is never passed over for one further up: a delete that would take
/// it must know (#1527).
pub fn read_exact(dirs: &[&Path]) -> Result<Option<SessionMeta>, PathBuf> {
    let mut found = None;
    for dir in dirs {
        let candidate = dir.join(TAKE_FILE);
        let Ok(bytes) = std::fs::read(&candidate) else {
            if candidate.exists() {
                return Err(candidate);
            }
            continue;
        };
        match serde_json::from_slice::<SessionMeta>(&bytes) {
            Ok(meta) if (OLDEST_FORMAT..=FORMAT).contains(&meta.format) => {
                found.get_or_insert(meta);
            }
            _ => return Err(candidate),
        }
    }
    Ok(found)
}

/// Holds off every other read and write of a take's file while `f` runs, so
/// what `f` reads is whole and not overtaken by a render ending at the same
/// moment. `f` must not call what takes the lock itself: [`read_for_take`]
/// and all that reads through it, or a history write.
pub fn with_file_lock<T>(f: impl FnOnce() -> T) -> T {
    let _guard = lock_or_recover(&TAKE_FILES);
    f()
}

/// The nearest file beside the take, ignoring any kept record.
fn read_on_disk(take_folder: &Path) -> Option<SessionMeta> {
    for dir in search_path(take_folder) {
        let candidate = dir.join(TAKE_FILE);
        let Ok(bytes) = std::fs::read(&candidate) else {
            continue;
        };
        let Ok(meta) = serde_json::from_slice::<SessionMeta>(&bytes) else {
            continue;
        };
        if (OLDEST_FORMAT..=FORMAT).contains(&meta.format) {
            return Some(meta);
        }
    }
    None
}

// ── Render history (#438) ────────────────────────────────────────────────────

/// Serialises the reads and writes of the takes' files: a take's colour and
/// HUD streams render as two jobs at once, and both update the same file.
static TAKE_FILES: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Where a take's history is saved.
enum HistoryTarget {
    /// A `dodstudio_take.json` on disk, existing or to be made.
    File(PathBuf),
    /// The record kept in app data for a block folder Studio removed (#1527).
    Kept(PathBuf),
}

/// Where a take's file is, or would go: the nearest existing one, else the
/// kept record of a removed block folder, else the block folder (the folder
/// given, or its parent for HLAE's nested `take*`). `None` when the nearest
/// file exists but can't be read, so it is never overwritten with a fresh one.
fn history_file(take_folder: &Path) -> Option<(HistoryTarget, SessionMeta)> {
    for dir in search_path(take_folder) {
        let candidate = dir.join(TAKE_FILE);
        let Ok(bytes) = std::fs::read(&candidate) else {
            continue;
        };
        return match serde_json::from_slice::<SessionMeta>(&bytes) {
            Ok(meta) if (OLDEST_FORMAT..=FORMAT).contains(&meta.format) => {
                Some((HistoryTarget::File(candidate), meta))
            }
            _ => None,
        };
    }
    let block = super::take_record::block_folder_of(take_folder)?;
    if let Some(meta) = super::take_record::read_for_take(take_folder) {
        return Some((HistoryTarget::Kept(block.to_path_buf()), meta));
    }
    Some((
        HistoryTarget::File(block.join(TAKE_FILE)),
        SessionMeta::new(String::new(), 0),
    ))
}

/// A take's render history, oldest first; empty when there is none.
pub fn read_history(take_folder: &Path) -> Vec<RenderAttempt> {
    read_for_take(take_folder)
        .map(|meta| meta.renders)
        .unwrap_or_default()
}

/// Applies `change` to a take's history and saves it. Best-effort, like
/// `write`: a render must never fail because its history couldn't be saved.
fn update_history(
    take_folder: &Path,
    change: impl FnOnce(&mut Vec<RenderAttempt>),
) -> std::io::Result<()> {
    update_file(take_folder, |meta| change(&mut meta.renders))
}

/// Applies `change` to a take's record, new when it has none, and saves it.
fn update_file(take_folder: &Path, change: impl FnOnce(&mut SessionMeta)) -> std::io::Result<()> {
    let _guard = lock_or_recover(&TAKE_FILES);
    let Some((target, mut meta)) = history_file(take_folder) else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "the take's dodstudio_take.json is unreadable or from a newer build; left as it is",
        ));
    };
    meta.format = FORMAT;
    change(&mut meta);
    match target {
        HistoryTarget::Kept(block) => super::take_record::keep(&block, &meta),
        HistoryTarget::File(path) => {
            let json = serde_json::to_vec_pretty(&meta)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            std::fs::write(path, json)
        }
    }
}

/// Records an attempt as it starts (outcome `Started`), with the time its
/// take was recorded (`take_recorded_unix_ms`) when the attempt has none.
pub fn record_render_start(take_folder: &Path, attempt: &RenderAttempt) -> std::io::Result<()> {
    let mut attempt = attempt.clone();
    if attempt.take_recorded_unix_ms.is_none() {
        attempt.take_recorded_unix_ms = super::take_recorded::recorded_unix_ms(take_folder);
    }
    update_history(take_folder, |renders| renders.push(attempt))
}

/// Records how the attempt that started at `started_unix_ms` on `stream`
/// ended.
pub fn record_render_end(
    take_folder: &Path,
    started_unix_ms: u64,
    stream: &str,
    outcome: RenderOutcome,
    output_path: &str,
    output_size_bytes: Option<u64>,
    error: Option<String>,
) -> std::io::Result<()> {
    update_history(take_folder, |renders| {
        if let Some(attempt) = renders
            .iter_mut()
            .rev()
            .find(|a| a.started_unix_ms == started_unix_ms && a.stream == stream)
        {
            attempt.outcome = outcome;
            attempt.output_path = output_path.to_string();
            attempt.output_size_bytes = output_size_bytes;
            attempt.error = error;
        }
    })
}

/// The folder itself first, then its parents — nearest wins, so a take carrying
/// its own file is never overruled by one further up.
fn search_path(take_folder: &Path) -> Vec<PathBuf> {
    take_folder
        .ancestors()
        .take(MAX_ANCESTOR_DEPTH + 1)
        .map(PathBuf::from)
        .collect()
}

/// The rate a take was captured at, when its file says (a positive number).
pub fn recorded_fps(take_folder: &Path) -> Option<u32> {
    read_for_take(take_folder)
        .map(|meta| meta.capture_fps)
        .filter(|&fps| fps > 0)
        .map(|fps| fps as u32)
}

/// The rate a render reads a take's frames at, and whether it is the take's
/// own: the recorded capture rate when there is one, else `setting` (Render
/// Settings' Source FPS).
pub fn render_fps(take_folder: &Path, setting: u32) -> (u32, bool) {
    match recorded_fps(take_folder) {
        Some(fps) => (fps, true),
        None => (setting.max(1), false),
    }
}

/// The warning to show when a render is about to interpret a take at a rate it
/// was not captured at, or `None` when there is nothing to say. `render_fps`
/// keeps a render from doing that; this stays for a caller with its own rate.
///
/// Returns a message rather than logging, so the same wording can go to the
/// activity log and to a job's own render log without drifting apart.
pub fn fps_mismatch_warning(take_folder: &Path, render_fps: u32) -> Option<String> {
    let meta = read_for_take(take_folder)?;
    // A non-positive recorded rate is meaningless and would divide by zero, so
    // there is nothing trustworthy to compare against. The cast below is safe
    // only because of this guard.
    if meta.capture_fps <= 0 || meta.capture_fps as u32 == render_fps {
        return None;
    }
    // Frames are interpreted at the render rate, so the output runs fast when
    // the render rate is the higher of the two and slow when it is lower.
    let ratio = render_fps as f32 / meta.capture_fps as f32;
    Some(format!(
        "this take was captured at {} fps but is being rendered at {} — FFmpeg reads the frame \
         sequence at the render rate, so the result will run {:.2}x {} and the audio will be cut \
         to match. Set the render FPS to {} unless this is deliberate.",
        meta.capture_fps,
        render_fps,
        if ratio > 1.0 { ratio } else { 1.0 / ratio },
        if ratio > 1.0 { "fast" } else { "slow" },
        meta.capture_fps,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    /// The real layout: `<capture>/<session>/chain_JJ_bN/take0000/`. Returns the
    /// block folder (where the file goes) and the nested take folder HLAE makes
    /// -- and the guard, which the caller must hold: dropping it here would
    /// delete the tree before the test had looked at it.
    fn block_with_take(name: &str, session: &str, block: &str) -> (Scratch, PathBuf, PathBuf) {
        let root = Scratch::new(format_args!("take_meta_{name}"));
        let block_folder = root.join(session).join(block);
        let take = block_folder.join("take0000");
        std::fs::create_dir_all(&take).expect("take dirs");
        (root, block_folder, take)
    }

    #[test]
    fn a_take_is_found_from_either_folder_render_studio_hands_out() {
        let (_root, block, take) =
            block_with_take("finds", "session_20260827_120000", "dodstudio_chain_01_b0");
        write(&block, &SessionMeta::new("session_20260827_120000", 120)).expect("write");

        // The scanner admits a take at the block folder or at the nested
        // `take0000` inside it, depending on how it was found, so both resolve.
        assert_eq!(read_for_take(&block).map(|m| m.capture_fps), Some(120));
        assert_eq!(read_for_take(&take).map(|m| m.capture_fps), Some(120));
    }

    #[test]
    fn two_batches_at_different_rates_do_not_contaminate_each_other() {
        // The question this design has to answer: capture some highlights at
        // 120, then more at 300. Each batch gets its own session folder and each
        // take carries its own file, so neither can speak for the other.
        let root = Scratch::new("take_meta_two_batches");
        let slow = root
            .join("session_20260827_120000")
            .join("dodstudio_chain_01_b0");
        let fast = root
            .join("session_20260827_130000")
            .join("dodstudio_chain_01_b0");
        std::fs::create_dir_all(&slow).expect("dirs");
        std::fs::create_dir_all(&fast).expect("dirs");
        write(&slow, &SessionMeta::new("session_20260827_120000", 120)).expect("write");
        write(&fast, &SessionMeta::new("session_20260827_130000", 300)).expect("write");

        assert_eq!(read_for_take(&slow).map(|m| m.capture_fps), Some(120));
        assert_eq!(read_for_take(&fast).map(|m| m.capture_fps), Some(300));
        assert_eq!(fps_mismatch_warning(&slow, 120), None);
        assert!(fps_mismatch_warning(&fast, 120).is_some());
    }

    #[test]
    fn a_take_moved_into_another_session_keeps_its_own_settings() {
        // The reason the file is per take rather than per session. Somebody
        // consolidating takes by hand would otherwise silently relabel them with
        // whatever folder they were dropped into — the exact bug this feature
        // exists to catch, one level up.
        let root = Scratch::new("take_meta_moved");
        let origin = root.join("session_A").join("dodstudio_chain_01_b0");
        let elsewhere = root.join("session_B");
        std::fs::create_dir_all(&origin).expect("dirs");
        std::fs::create_dir_all(&elsewhere).expect("dirs");
        write(&origin, &SessionMeta::new("session_A", 120)).expect("write");
        // A neighbour in the destination that says something different.
        let neighbour = elsewhere.join("dodstudio_chain_02_b0");
        std::fs::create_dir_all(&neighbour).expect("dirs");
        write(&neighbour, &SessionMeta::new("session_B", 300)).expect("write");

        let moved = elsewhere.join("dodstudio_chain_01_b0");
        std::fs::rename(&origin, &moved).expect("move the take");

        assert_eq!(
            read_for_take(&moved).map(|m| m.capture_fps),
            Some(120),
            "the take was relabelled by the folder it was moved into"
        );
    }

    #[test]
    fn a_take_with_no_metadata_is_not_a_problem() {
        // Every take captured before this existed, and any folder assembled by
        // hand. Silence is the correct answer, not a warning.
        let (_root, _block, take) = block_with_take("absent", "session_x", "dodstudio_chain_01_b0");
        assert_eq!(read_for_take(&take), None);
        assert_eq!(fps_mismatch_warning(&take, 300), None);
    }

    #[test]
    fn an_unreadable_or_future_format_is_ignored_rather_than_guessed() {
        let (_root, block, take) = block_with_take("garbage", "session_x", "dodstudio_chain_01_b0");
        std::fs::write(block.join(TAKE_FILE), b"{not json").expect("write");
        assert_eq!(read_for_take(&take), None);

        let ahead = format!(
            r#"{{"format":{},"session_id":"s","capture_fps":120}}"#,
            FORMAT + 1
        );
        std::fs::write(block.join(TAKE_FILE), ahead).expect("write");
        assert_eq!(read_for_take(&take), None, "a newer format was read anyway");
        // Nor is it overwritten by a render's history.
        let attempt = attempt_at(1, "all");
        assert!(record_render_start(&take, &attempt).is_err());
        assert!(
            std::fs::read_to_string(block.join(TAKE_FILE))
                .unwrap()
                .contains(&format!("\"format\":{}", FORMAT + 1))
        );
    }

    fn attempt_at(started_unix_ms: u64, stream: &str) -> RenderAttempt {
        RenderAttempt {
            started_unix_ms,
            stream: stream.to_string(),
            codec: "prores".to_string(),
            custom_codec_args: String::new(),
            fps: 300,
            outcome: RenderOutcome::Started,
            output_path: String::new(),
            output_size_bytes: None,
            error: None,
            take_recorded_unix_ms: None,
        }
    }

    /// #438: an attempt reads as started until it ends, both streams of
    /// a take keep their own entries, and capture settings survive.
    #[test]
    fn render_history_records_each_attempt_and_its_outcome() {
        let (_root, block, take) = block_with_take("history", "session_x", "dodstudio_chain_01_b0");
        write(&block, &SessionMeta::new("session_x", 120)).expect("write");

        record_render_start(&take, &attempt_at(10, "all")).expect("start all");
        record_render_start(&take, &attempt_at(10, "hudcolor")).expect("start hud");
        assert_eq!(read_history(&take)[0].outcome, RenderOutcome::Started);

        record_render_end(
            &take,
            10,
            "all",
            RenderOutcome::Finished,
            "D:/out/a.mov",
            Some(42),
            None,
        )
        .expect("end all");
        record_render_end(
            &take,
            10,
            "hudcolor",
            RenderOutcome::Failed,
            "",
            None,
            Some("ffmpeg exited 1".to_string()),
        )
        .expect("end hud");

        let history = read_history(&take);
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].outcome, RenderOutcome::Finished);
        assert_eq!(history[0].output_size_bytes, Some(42));
        assert_eq!(history[1].outcome, RenderOutcome::Failed);
        assert_eq!(history[1].error.as_deref(), Some("ffmpeg exited 1"));
        let meta = read_for_take(&take).expect("meta");
        assert_eq!((meta.capture_fps, meta.format), (120, FORMAT));
    }

    /// #2067: a take rendered while its batch runs has its plan before its
    /// render starts, keeps it through the render's history, and still has no
    /// capture rate of its own.
    #[test]
    fn a_noted_plan_is_there_for_the_render_and_leaves_the_rate_unknown() {
        let (_root, block, take) =
            block_with_take("noted_plan", "session_x", "dodstudio_chain_01_b0");
        let plan = super::super::take_plan::TakePlan {
            length_secs: 10.0,
            kill_offsets_secs: vec![2.0],
            sped_up: Vec::new(),
            lead_secs: None,
            kills: Vec::new(),
        };
        note_plan(&block, Some(plan.clone()), None);
        record_render_start(&take, &attempt_at(5, "all")).expect("start");
        let meta = read_for_take(&take).expect("a record");
        assert_eq!(meta.plan, Some(plan));
        assert_eq!(meta.renders.len(), 1);
        assert_eq!(recorded_fps(&take), None);
    }

    /// A render that starts while the batch's end writes the file reads it
    /// whole, not the half that is there.
    #[test]
    fn a_read_waits_for_a_write_in_progress() {
        let (_root, block, take) =
            block_with_take("read_waits", "session_w", "dodstudio_chain_01_b0");
        let whole = SessionMeta::new("session_w".to_string(), 120);
        let json = serde_json::to_vec(&whole).unwrap();
        let (writing, half_written) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                with_file_lock(|| {
                    std::fs::write(block.join(TAKE_FILE), &json[..json.len() / 2]).unwrap();
                    writing.send(()).unwrap();
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    std::fs::write(block.join(TAKE_FILE), &json).unwrap();
                });
            });
            half_written.recv().unwrap();
            assert_eq!(render_fps(&take, 300), (120, true));
        });
    }

    #[test]
    fn the_batchs_end_keeps_the_renders_made_while_it_ran() {
        let (_root, block, take) =
            block_with_take("keeps_renders", "session_k", "dodstudio_chain_01_b0");
        record_render_start(&take, &attempt_at(5, "all")).expect("start");
        write_keeping_renders(&block, SessionMeta::new("session_k".to_string(), 120)).unwrap();
        let meta = read_for_take(&take).expect("a record");
        assert_eq!(meta.renders.len(), 1);
        assert_eq!(meta.capture_fps, 120);
    }

    /// A `note_plan` that comes after the batch's end (its last clip) changes
    /// nothing: not the rate, and not a plan whose kills the end took out.
    #[test]
    fn a_plan_noted_after_the_batchs_end_leaves_its_record_as_it_is() {
        let (_root, block, _take) =
            block_with_take("noted_late", "session_y", "dodstudio_chain_01_b0");
        let ended = super::super::take_plan::TakePlan {
            length_secs: 10.0,
            kill_offsets_secs: vec![2.0],
            sped_up: Vec::new(),
            lead_secs: None,
            kills: Vec::new(),
        };
        let noted = super::super::take_plan::TakePlan {
            kills: vec![super::super::take_plan::PlannedKill {
                at_secs: 2.0,
                headshot: false,
                weapon: String::new(),
            }],
            ..ended.clone()
        };
        let mut record = SessionMeta::new("session_y".to_string(), 300);
        record.plan = Some(ended.clone());
        write(&block, &record).expect("the batch's end");
        note_plan(&block, Some(noted), None);
        let meta = read_for_take(&block).expect("a record");
        assert_eq!(meta.plan, Some(ended));
        assert_eq!(meta.capture_fps, 300);
    }

    /// A started attempt is written as `started`, and one an older build
    /// wrote as `interrupted` reads as the same thing.
    #[test]
    fn started_outcome_reads_the_old_interrupted_name() {
        assert_eq!(
            serde_json::to_string(&RenderOutcome::Started).unwrap(),
            "\"started\""
        );
        let old: RenderOutcome = serde_json::from_str("\"interrupted\"").unwrap();
        assert_eq!(old, RenderOutcome::Started);
    }

    /// #2365: a render stores the time its take was recorded as it starts.
    /// An attempt an older build wrote, without it, still reads (as `None`),
    /// an attempt without one is written as before, and a field this build
    /// doesn't know is passed over, as an older build passes over this one.
    #[test]
    fn a_render_stores_its_takes_recorded_time_and_older_attempts_still_read() {
        let (_root, _block, take) =
            block_with_take("recorded_time", "session_x", "dodstudio_chain_01_b0");
        std::fs::create_dir_all(take.join("all")).expect("stream");
        let frame = take.join("all").join("00000.bmp");
        std::fs::write(&frame, b"frame").expect("frame");
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_millis(1_234_000);
        filetime::set_file_mtime(&frame, filetime::FileTime::from_system_time(at)).unwrap();
        record_render_start(&take, &attempt_at(2_000_000, "all")).expect("start");
        assert_eq!(
            read_history(&take)[0].take_recorded_unix_ms,
            Some(1_234_000)
        );

        let old = r#"{"started_unix_ms":5,"stream":"all","codec":"prores","fps":120,
            "outcome":"finished","output_path":"D:/out/a.mov"}"#;
        let read: RenderAttempt = serde_json::from_str(old).expect("an older attempt");
        assert_eq!(read.take_recorded_unix_ms, None);
        let written = serde_json::to_string(&read).unwrap();
        assert!(!written.contains("take_recorded_unix_ms"), "{written}");

        let newer = r#"{"started_unix_ms":5,"stream":"all","codec":"prores","fps":120,
            "outcome":"finished","take_recorded_unix_ms":4,"from_a_newer_build":1}"#;
        let read: RenderAttempt = serde_json::from_str(newer).expect("a newer attempt");
        assert_eq!(read.take_recorded_unix_ms, Some(4));
    }

    /// A take captured before the file existed gets one, in its block folder,
    /// and an older format-1 file keeps its capture rate.
    #[test]
    fn history_creates_the_file_and_reads_format_one() {
        let (_root, block, take) =
            block_with_take("history_new", "session_x", "dodstudio_chain_01_b0");
        record_render_start(&take, &attempt_at(5, "all")).expect("start");
        assert!(block.join(TAKE_FILE).is_file());
        assert!(!take.join(TAKE_FILE).exists());
        assert_eq!(read_history(&take).len(), 1);
        assert_eq!(
            fps_mismatch_warning(&take, 300),
            None,
            "an unknown rate scolded"
        );

        let (_root2, block2, take2) =
            block_with_take("format_one", "session_y", "dodstudio_chain_01_b0");
        std::fs::write(
            block2.join(TAKE_FILE),
            r#"{"format":1,"session_id":"session_y","capture_fps":120}"#,
        )
        .expect("write");
        assert!(read_history(&take2).is_empty());
        assert!(fps_mismatch_warning(&take2, 300).is_some());
    }

    #[test]
    fn a_movie_take_file_is_unchanged_and_an_agr_take_says_what_it_is() {
        // The two new fields are left out entirely for a movie take, so a file
        // written today is byte-identical to one written before AGR mode.
        let movie = serde_json::to_value(SessionMeta::new("s", 120)).unwrap();
        assert_eq!(
            movie,
            serde_json::json!({"format": FORMAT, "session_id": "s", "capture_fps": 120})
        );

        let (_root, block, take) = block_with_take("agr", "session_x", "dodstudio_chain_01_b0");
        write(&block, &SessionMeta::agr("s", 300, 60)).expect("write");
        let read = read_for_take(&take).expect("an AGR take reads back");
        assert_eq!(read.capture_mode.as_deref(), Some("agr"));
        assert_eq!(read.agr_fps, Some(60));
    }

    #[test]
    fn a_render_uses_the_takes_own_rate_and_the_setting_only_without_one() {
        let (_root, block, take) =
            block_with_take("render_fps", "session_x", "dodstudio_chain_01_b0");
        assert_eq!(render_fps(&take, 300), (300, false), "no file: the setting");
        write(&block, &SessionMeta::new("s", 0)).expect("write");
        assert_eq!(
            render_fps(&take, 300),
            (300, false),
            "an unknown rate: the setting"
        );
        write(&block, &SessionMeta::new("s", 120)).expect("write");
        assert_eq!(render_fps(&take, 300), (120, true));
        assert_eq!(render_fps(&block, 60), (120, true));
        assert_eq!(recorded_fps(&take), Some(120));
    }

    #[test]
    fn a_matching_rate_says_nothing() {
        let (_root, block, take) = block_with_take("match", "session_x", "dodstudio_chain_01_b0");
        write(&block, &SessionMeta::new("s", 120)).expect("write");
        assert_eq!(fps_mismatch_warning(&take, 120), None);
    }

    #[test]
    fn the_warning_states_the_direction_and_the_factor() {
        let (_root, block, take) =
            block_with_take("mismatch", "session_x", "dodstudio_chain_01_b0");
        write(&block, &SessionMeta::new("s", 120)).expect("write");

        // The bug as it actually happened: captured at 120, rendered at 300.
        let fast = fps_mismatch_warning(&take, 300).expect("a mismatch must be reported");
        assert!(fast.contains("2.50x fast"), "{}", fast);
        assert!(fast.contains("Set the render FPS to 120"), "{}", fast);

        // And the other direction, which is just as wrong and reads differently.
        let slow = fps_mismatch_warning(&take, 60).expect("a mismatch must be reported");
        assert!(slow.contains("2.00x slow"), "{}", slow);
    }

    #[test]
    fn a_nonsense_recorded_rate_is_not_used_to_scold_the_user() {
        // A zero would divide by zero and a negative is meaningless; either way
        // there is nothing trustworthy to compare against.
        let (_root, block, take) = block_with_take("zero", "session_x", "dodstudio_chain_01_b0");
        write(&block, &SessionMeta::new("s", 0)).expect("write");
        assert_eq!(fps_mismatch_warning(&take, 300), None);
    }

    #[test]
    fn the_walk_stops_before_it_reaches_a_capture_drive() {
        // A file this far up describes a batch, or a drive, not this take.
        let root = Scratch::new("take_meta_too_far");
        let deep = root.join("a").join("b").join("c").join("take0000");
        std::fs::create_dir_all(&deep).expect("dirs");
        write(&root, &SessionMeta::new("s", 120)).expect("write");
        assert_eq!(read_for_take(&deep), None);
    }

    #[test]
    fn our_own_file_is_recognisable_so_it_cannot_pass_as_captured_output() {
        // `take_folder_has_content` decides a take landed by asking whether its
        // folder is non-empty. Without this, an empty block plus our file would
        // report a capture that never happened.
        assert!(is_metadata(std::ffi::OsStr::new(TAKE_FILE)));
        assert!(is_metadata(std::ffi::OsStr::new("DODSTUDIO_TAKE.JSON")));
        assert!(is_metadata(std::ffi::OsStr::new(
            crate::obs::take_state::FILE
        )));
        assert!(!is_metadata(std::ffi::OsStr::new("00000.bmp")));
        assert!(!is_metadata(std::ffi::OsStr::new("sound.wav")));
    }

    #[test]
    fn a_takes_capture_settings_survive_a_render_writing_its_history() {
        let (_root, block, take) =
            block_with_take("settings", "session_x", "dodstudio_chain_01_b0");
        let settings = super::super::take_settings::CaptureSettings {
            width: 1920,
            lines: vec!["mirv_fov 90".into()],
            hash: "v1-0123456789abcdef".into(),
            ..Default::default()
        };
        let meta = SessionMeta {
            settings: Some(settings.clone()),
            ..SessionMeta::new("session_x", 120)
        };
        write(&block, &meta).expect("write");
        record_render_start(&take, &attempt_at(10, "all")).expect("start");
        let read = read_for_take(&take).expect("meta");
        assert_eq!(read.settings, Some(settings));
        assert_eq!(read.format, FORMAT);
    }

    #[test]
    fn a_take_file_without_settings_reads_as_not_recorded() {
        let (_root, block, take) =
            block_with_take("no_settings", "session_x", "dodstudio_chain_01_b0");
        std::fs::write(
            block.join(TAKE_FILE),
            r#"{"format":2,"session_id":"s","capture_fps":120}"#,
        )
        .unwrap();
        assert_eq!(read_for_take(&take).expect("meta").settings, None);
    }
}
