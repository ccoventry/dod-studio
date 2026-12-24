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
    /// The take folder rendered, as a path below the folder holding the
    /// file (`take0001`), when the file is not the take's own (#2316): HLAE
    /// numbers takes it records into the same folder `take0000`, `take0001`,
    /// ..., and they all share the one file above them. Set by
    /// `record_render_start`; empty in the take's own file and in attempts
    /// written before it existed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub take: String,
}

/// Writes a take's capture settings into its block folder.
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

/// The capture settings recorded for a take, or `None` when there are none.
///
/// `None` is the normal answer for every take captured before this existed, and
/// for any folder assembled by hand — so it must read as "nothing to say", never
/// as a problem.
///
/// A take whose folder Studio removed (#1527) answers from the record kept in
/// app data, so its history and capture rate outlive the folder.
pub fn read_for_take(take_folder: &Path) -> Option<SessionMeta> {
    read_located(take_folder).map(|(_, meta)| meta)
}

/// What `read_for_take` reads, with the folder the record describes: the
/// folder holding the file, or the block folder of a kept record.
fn read_located(take_folder: &Path) -> Option<(PathBuf, SessionMeta)> {
    read_on_disk(take_folder).or_else(|| {
        let block = super::take_record::block_folder_of(take_folder)?;
        super::take_record::read_for_take(take_folder).map(|meta| (block.to_path_buf(), meta))
    })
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

/// Holds off every history write while `f` runs, so what `f` reads is not
/// overtaken by a render ending at the same moment.
pub fn with_history_lock<T>(f: impl FnOnce() -> T) -> T {
    let _guard = lock_or_recover(&HISTORY_WRITE);
    f()
}

/// The nearest file beside the take, ignoring any kept record, and the
/// folder holding it.
fn read_on_disk(take_folder: &Path) -> Option<(PathBuf, SessionMeta)> {
    for dir in search_path(take_folder) {
        let candidate = dir.join(TAKE_FILE);
        let Ok(bytes) = std::fs::read(&candidate) else {
            continue;
        };
        let Ok(meta) = serde_json::from_slice::<SessionMeta>(&bytes) else {
            continue;
        };
        if (OLDEST_FORMAT..=FORMAT).contains(&meta.format) {
            return Some((dir, meta));
        }
    }
    None
}

// ── Render history (#438) ────────────────────────────────────────────────────

/// Serialises history writes: a take's colour and HUD streams render as two
/// jobs at once, and both update the same file.
static HISTORY_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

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

/// A take's render history, oldest first; empty when there is none. Only
/// this take's attempts, when its file is shared with takes beside it
/// (#2316, `TakeInRecord`).
pub fn read_history(take_folder: &Path) -> Vec<RenderAttempt> {
    let Some((dir, meta)) = read_located(take_folder) else {
        return Vec::new();
    };
    let take = TakeInRecord::of(take_folder, &dir);
    meta.renders
        .into_iter()
        .filter(|attempt| take.owns(attempt))
        .collect()
}

/// Where one take stands in a record above it (#2316). Takes HLAE recorded
/// side by side (`take0000`, `take0001`, ... in one folder, as a recording
/// started by hand makes them) share the file in that folder, so its history
/// holds all of theirs, and one take's finished render must not read as
/// another's.
struct TakeInRecord {
    /// The take folder's path below the record's folder, `/`-separated
    /// (`take0001`); `None` when the record is the take's own.
    below: Option<String>,
    /// Whether the record's folder holds another take beside this one.
    shared: bool,
}

impl TakeInRecord {
    /// Reads `record_dir`'s listing when the record sits above the take.
    fn of(take_folder: &Path, record_dir: &Path) -> Self {
        let Ok(rest) = take_folder.strip_prefix(record_dir) else {
            return Self {
                below: None,
                shared: false,
            };
        };
        let parts: Vec<String> = rest
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let Some(first) = parts.first() else {
            return Self {
                below: None,
                shared: false,
            };
        };
        let shared = holds_another_take(record_dir, first);
        Self {
            below: Some(parts.join("/")),
            shared,
        }
    }

    /// The name an attempt of this take is saved under: empty in its own
    /// file.
    fn tag(&self) -> &str {
        self.below.as_deref().unwrap_or_default()
    }

    /// Whether `attempt` is this take's. An attempt saved with a take's name
    /// is that take's. One saved without (written before #2316) is the
    /// take's when the folder holds no other take, as before; beside other
    /// takes it can't be told apart, except by its video's name, which
    /// carries the take folder's (`<folder>_take0001_all_<hash>`): one
    /// without such a name is no take's, so a take never rendered reads as
    /// never rendered rather than as another's render.
    fn owns(&self, attempt: &RenderAttempt) -> bool {
        let Some(below) = &self.below else {
            return true;
        };
        if !attempt.take.is_empty() {
            return same_take_path(&attempt.take, below);
        }
        if !self.shared {
            return true;
        }
        let name = below.rsplit('/').next().unwrap_or(below);
        output_names_take(&attempt.output_path, name)
    }
}

/// Whether two `TakeInRecord::below` paths name the same take: any case,
/// either slash, as Windows reads them.
fn same_take_path(a: &str, b: &str) -> bool {
    let normal = |s: &str| s.replace('\\', "/").to_ascii_lowercase();
    normal(a) == normal(b)
}

/// Whether `dir` holds a `take*` folder (the rule `take_record::block_folder_of`
/// uses) other than `own`, the entry the take itself sits in.
fn holds_another_take(dir: &Path, own: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        name.starts_with("take")
            && !name.eq_ignore_ascii_case(own)
            && entry.file_type().is_ok_and(|t| t.is_dir())
    })
}

/// Whether a video's file name holds `take_name` as one of its words
/// (split at anything but a letter or digit), as Render Studio's default
/// name does.
fn output_names_take(output_path: &str, take_name: &str) -> bool {
    let file_name = output_path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(output_path);
    file_name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word.eq_ignore_ascii_case(take_name))
}

/// Applies `change` to a take's history and saves it. Best-effort, like
/// `write`: a render must never fail because its history couldn't be saved.
fn update_history(
    take_folder: &Path,
    change: impl FnOnce(&mut Vec<RenderAttempt>, &TakeInRecord),
) -> std::io::Result<()> {
    let _guard = lock_or_recover(&HISTORY_WRITE);
    let Some((target, mut meta)) = history_file(take_folder) else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "the take's dodstudio_take.json is unreadable or from a newer build; left as it is",
        ));
    };
    meta.format = FORMAT;
    let record_dir = match &target {
        HistoryTarget::Kept(block) => block.clone(),
        HistoryTarget::File(path) => path.parent().map(Path::to_path_buf).unwrap_or_default(),
    };
    change(
        &mut meta.renders,
        &TakeInRecord::of(take_folder, &record_dir),
    );
    match target {
        HistoryTarget::Kept(block) => super::take_record::keep(&block, &meta),
        HistoryTarget::File(path) => {
            let json = serde_json::to_vec_pretty(&meta)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            std::fs::write(path, json)
        }
    }
}

/// Records an attempt as it starts (outcome `Started`), saved under the
/// take's name when the file sits above the take (#2316).
pub fn record_render_start(take_folder: &Path, attempt: &RenderAttempt) -> std::io::Result<()> {
    update_history(take_folder, |renders, take| {
        renders.push(RenderAttempt {
            take: take.tag().to_string(),
            ..attempt.clone()
        });
    })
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
    update_history(take_folder, |renders, take| {
        // Takes beside each other can start in the same millisecond (#2316).
        if let Some(attempt) = renders
            .iter_mut()
            .rev()
            .find(|a| a.started_unix_ms == started_unix_ms && a.stream == stream && take.owns(a))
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
#[path = "take_meta_tests.rs"]
mod tests;
