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
//! own file records (`render_fps`). Its batch's rate when Studio knows it,
//! then Render Settings' Source FPS, stand in for a take without one, and the
//! render row and the activity log say which was used. #14 first kept this advisory, out of worry that a moved
//! or hand-assembled folder would carry the wrong number; the file is per take
//! and the walk stops two folders up, so it describes the frames beside it,
//! and a fixed 300 made every take captured at another rate the wrong speed.

use crate::sys::file_in_use::{rename_over, retry_while_in_use};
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

/// Where a new [`TAKE_FILE`] is written before it is renamed over the old
/// one (`take_record::partial_path` of it). Only a crash or a power cut
/// mid-write leaves one behind, and the next write replaces it.
pub const TAKE_FILE_PARTIAL: &str = "dodstudio_take.json.partial";

/// Whether a directory entry is one of ours, and so must not be mistaken for
/// captured output. `take_folder_has_content` asks this. OBS mode's take
/// state (`obs::take_state`) sits beside this file and is ours too.
pub fn is_metadata(file_name: &std::ffi::OsStr) -> bool {
    file_name.eq_ignore_ascii_case(TAKE_FILE)
        || file_name.eq_ignore_ascii_case(TAKE_FILE_PARTIAL)
        || file_name.eq_ignore_ascii_case(crate::obs::take_state::FILE)
        || file_name.eq_ignore_ascii_case(crate::obs::take_state::FILE_PARTIAL)
}

/// How far up from a take folder to look. HLAE nests its own `take0000` inside
/// the block folder, and callers hand out either — Render Studio's scanner
/// admits both — so the file is one level up about as often as it is in the
/// folder given. Two is enough to cover that. From a block folder two up is
/// the capture folder itself, whose file is that of a take captured there by
/// hand, so what knows a clip's block folder looks in it alone.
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

    /// Whether this build can read its format: a newer one's may say what
    /// this one would lose.
    pub(super) fn has_known_format(&self) -> bool {
        (OLDEST_FORMAT..=FORMAT).contains(&self.format)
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

/// A video that ends before its take does: the frames it holds, `of` how
/// many it should. FFmpeg ends the picture at the first frame it can't read
/// and exits with success, so only the count tells.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct StopsShort {
    pub frames: usize,
    pub of: usize,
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
    /// Set on a finished attempt whose video ends before its take does: the
    /// take could not be read further. Automatic take cleanup keeps such a
    /// take. Absent for a whole video, and in attempts written before it
    /// existed, which read as whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stops_short: Option<StopsShort>,
    /// The first line of the error, for a failed attempt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The take folder rendered, as a path below the folder holding the
    /// file (`take0001`), when the file is not the take's own (#2316): HLAE
    /// numbers takes it records into the same folder `take0000`, `take0001`,
    /// ..., and they all share the one file above them. Set by
    /// `record_render_start`; absent in the take's own file, in attempts
    /// written before it existed, and once a build before it rewrites the
    /// file (it drops what it doesn't know).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub take: Option<String>,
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
/// the batch runs (#861). Only its own file's: one further up is another
/// take's. One step to the file's other writers and readers. Fails, writing
/// nothing, when its file or kept record is there and can't be read or
/// understood.
pub fn write_keeping_renders(block_folder: &Path, meta: SessionMeta) -> std::io::Result<()> {
    with_file_lock(|| {
        let renders = read_own(block_folder)?
            .map(|own| own.renders)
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
    if !holds_file(block_folder) && super::take_record::read(block_folder).is_some() {
        return super::take_record::keep(block_folder, meta);
    }
    save(&block_folder.join(TAKE_FILE), meta)
}

/// Puts `meta` in place as the take file `path`, whole or not at all: the
/// capture drive is the one a batch fills, and a file cut off by a full disk
/// or a crash loses the take's capture rate (#14) and history for good. A
/// read-only file is refused, as a write into it would be. One another
/// program has open is waited for, about 2 s; past that the old one stands.
fn save(path: &Path, meta: &SessionMeta) -> std::io::Result<()> {
    let json = serde_json::to_vec_pretty(meta)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    if std::fs::metadata(path).is_ok_and(|m| m.permissions().readonly()) {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    super::take_record::replace_whole(path, &json, rename_over)
}

/// The bytes of the take file `path`, or its [`whole_partial`]'s when it is
/// missing. Waited for, about 2 s, while another program lets nobody read it,
/// a backup or sync program say.
fn read_file(path: &Path) -> std::io::Result<Vec<u8>> {
    retry_while_in_use(|| std::fs::read(path)).or_else(|e| {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e);
        }
        whole_partial(path).ok_or(e)
    })
}

/// [`read_file`], with `None` for a file that isn't there. An error is then
/// one that is there and can't be read, which a write must leave as it is.
fn read_file_if_there(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    match read_file(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// What a clip's block folder says of it by itself: its own file, else the
/// record kept of it (#1527), never a file further up, which is another
/// take's. An error is one of the two that is there and can't be read or
/// understood. The caller holds the file lock.
fn read_own(block_folder: &Path) -> std::io::Result<Option<SessionMeta>> {
    match read_file_if_there(&block_folder.join(TAKE_FILE))? {
        Some(bytes) => parse(&bytes).map(Some).ok_or_else(not_understood),
        None => super::take_record::read_if_there(block_folder),
    }
}

/// What a take file's `bytes` say, when this build can read them.
fn parse(bytes: &[u8]) -> Option<SessionMeta> {
    serde_json::from_slice::<SessionMeta>(bytes)
        .ok()
        .filter(SessionMeta::has_known_format)
}

/// The error of a write that would take the place of a take's file or kept
/// record this build can't understand.
pub(super) fn not_understood() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        "the take's dodstudio_take.json, or the record Studio kept of it, is unreadable or from a newer build; left as it is",
    )
}

/// The bytes of the partial beside the take file `path`, when it is whole: it
/// answers for a missing file, since a drive without a journal (exFAT) can
/// lose the old name to a power cut before the new one is there.
pub(super) fn whole_partial(path: &Path) -> Option<Vec<u8>> {
    std::fs::read(super::take_record::partial_path(path))
        .ok()
        .filter(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).is_ok())
}

/// Whether `dir` holds a take file, or a [`whole_partial`] that answers for
/// one.
pub(super) fn holds_file(dir: &Path) -> bool {
    let file = dir.join(TAKE_FILE);
    file.exists() || whole_partial(&file).is_some()
}

/// Adds what a take was planned to hold, and what it was captured with, to
/// its file while its batch still runs, for a render that starts before the
/// batch's end writes the whole record (Render While Capturing, #861): its
/// kill times come from the plan. Never into a file further up, which is
/// another take's. The capture rate stays unknown (#2010)
/// and the history as it is. A file that already has a plan keeps it: the
/// batch's end got there first, and knows more (a clip that came up short).
/// Logged, not returned, when it can't be saved: the video then only lacks
/// its kill times.
pub fn note_plan(
    block_folder: &Path,
    plan: Option<super::take_plan::TakePlan>,
    settings: Option<super::take_settings::CaptureSettings>,
) {
    let saved = update_file(block_folder, &[block_folder.to_path_buf()], |meta, _| {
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
/// Waits for a write in progress: a render that starts at the batch's end
/// reads the file just as the end writes it, and must get what it says.
/// Never call it inside [`with_file_lock`].
pub fn read_for_take(take_folder: &Path) -> Option<SessionMeta> {
    with_file_lock(|| read_unlocked(take_folder))
}

/// [`read_for_take`] for a caller that holds the file lock.
fn read_unlocked(take_folder: &Path) -> Option<SessionMeta> {
    read_located(take_folder).map(|(_, meta)| meta)
}

/// What `read_unlocked` reads, with the folder the record describes: the
/// folder holding the file, or the block folder of a kept record. The caller
/// holds the file lock.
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
        let Ok(bytes) = read_file(&candidate) else {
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
/// moment. `f` must not call what takes the lock itself: [`read_for_take`],
/// [`read_take_history`] and all that reads through them, or a history write.
pub fn with_file_lock<T>(f: impl FnOnce() -> T) -> T {
    let _guard = lock_or_recover(&TAKE_FILES);
    f()
}

/// The nearest file beside the take, ignoring any kept record, and the
/// folder holding it.
fn read_on_disk(take_folder: &Path) -> Option<(PathBuf, SessionMeta)> {
    for dir in search_path(take_folder) {
        let candidate = dir.join(TAKE_FILE);
        let Ok(bytes) = read_file(&candidate) else {
            continue;
        };
        if let Some(meta) = parse(&bytes) {
            return Some((dir, meta));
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

/// Where a take's file is, or would go: the first one in `dirs`, else the
/// kept record of a removed block folder, else the block folder (the folder
/// given, or its parent for HLAE's nested `take*`). `None` when the first
/// file, or the kept record, exists but can't be read, so a fresh one never
/// takes its place.
fn history_file(take_folder: &Path, dirs: &[PathBuf]) -> Option<(HistoryTarget, SessionMeta)> {
    for dir in dirs {
        let candidate = dir.join(TAKE_FILE);
        let bytes = match read_file_if_there(&candidate) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => continue,
            Err(_) => return None,
        };
        return parse(&bytes).map(|meta| (HistoryTarget::File(candidate), meta));
    }
    let block = super::take_record::block_folder_of(take_folder)?;
    match super::take_record::read_if_there(block) {
        Ok(Some(meta)) => Some((HistoryTarget::Kept(block.to_path_buf()), meta)),
        Ok(None) => Some((
            HistoryTarget::File(block.join(TAKE_FILE)),
            SessionMeta::new(String::new(), 0),
        )),
        Err(_) => None,
    }
}

/// A take's render history, oldest first; empty when there is none. Only
/// this take's attempts, when its file is shared with takes beside it
/// (#2316, `TakeInRecord`).
pub fn read_history(take_folder: &Path) -> Vec<RenderAttempt> {
    read_take_history(take_folder).own
}

/// A take's render history, split for automatic take cleanup (#2316).
#[derive(Debug, Default, PartialEq)]
pub struct TakeHistory {
    /// This take's attempts, oldest first: what `read_history` reads, and
    /// what its rows show.
    pub own: Vec<RenderAttempt>,
    /// `own` without the attempts it holds only because the take is the
    /// only one beside the record today (`Claim::OnlyTakeHere`): what
    /// automatic take cleanup counts a take finished by. Such an attempt
    /// may be the render of a take beside it that was since deleted or
    /// moved, so a take is cleaned only on a render saved under its name,
    /// one whose video Studio named for it, or one in its own file.
    pub counted: Vec<RenderAttempt>,
    /// Attempts that may be this take's but can't be told to be: the ones
    /// `own` holds only because the take is the only one there, and the
    /// ones no take owns (`Claim::Unclaimed`). Automatic take cleanup keeps
    /// the take while one of them is as new as its last counted attempt or
    /// newer, as it may be a later Retry of it.
    pub uncertain: Vec<RenderAttempt>,
}

/// `read_history`, split for automatic take cleanup.
pub fn read_take_history(take_folder: &Path) -> TakeHistory {
    let Some((dir, meta)) = with_file_lock(|| read_located(take_folder)) else {
        return TakeHistory::default();
    };
    history_in(take_folder, &dir, meta)
}

/// The render history of a clip Studio captured, oldest first, whether its
/// folder is there or gone: what its block folder's own file says, else the
/// record kept of it (#1527), never a file further up, which is another
/// take's. Empty when there is neither, or it can't be read.
pub fn read_clip_history(take_folder: &Path) -> Vec<RenderAttempt> {
    let Some(block) = super::take_record::block_folder_of(take_folder) else {
        return Vec::new();
    };
    with_file_lock(|| read_own(block))
        .ok()
        .flatten()
        .map(|meta| history_in(take_folder, block, meta).own)
        .unwrap_or_default()
}

/// The history of the take at `take_folder` in `meta`, the record of `dir`.
fn history_in(take_folder: &Path, dir: &Path, meta: SessionMeta) -> TakeHistory {
    let take = TakeInRecord::of(take_folder, dir);
    let mut history = TakeHistory::default();
    for attempt in meta.renders {
        match take.claim(&attempt) {
            Claim::Sure => {
                history.counted.push(attempt.clone());
                history.own.push(attempt);
            }
            Claim::OnlyTakeHere => {
                history.uncertain.push(attempt.clone());
                history.own.push(attempt);
            }
            Claim::Unclaimed => history.uncertain.push(attempt),
            Claim::Another => {}
        }
    }
    history
}

/// Where one take stands in a record above it (#2316). Takes HLAE recorded
/// side by side (`take0000`, `take0001`, ... in one folder, as a recording
/// started by hand makes them) share the file in that folder, so its history
/// holds all of theirs, and one take's finished render must not read as
/// another's.
enum TakeInRecord {
    /// The record is the take's own: every attempt in it is the take's.
    Own,
    /// The record sits above the take.
    Below {
        /// The take folder's path below the record's folder, `/`-separated
        /// (`take0001`).
        path: String,
        /// The take folder's name: `path`'s last part.
        name: String,
        /// The name of the folder holding the take, which Studio's default
        /// video name starts with (`renderer::OutputNaming`).
        parent: String,
        /// Whether a folder on the way down from the record holds another
        /// take beside this one, as listed now.
        shared: bool,
        /// Whether a take of this name could sit in another folder below
        /// the record with the same name as the one holding it (`parent_twice`),
        /// so Studio's default name can't tell the two apart.
        parent_twice: bool,
        /// The take folder, for the wavs a default name can name.
        folder: PathBuf,
    },
}

/// Whose an attempt in a take's record is, as that take sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Claim {
    /// This take's for sure: in its own file, saved under its name, or
    /// with a video Studio named for it.
    Sure,
    /// This take's only because it is the only take beside the record
    /// today: saved without a take's name, with a video naming no take or
    /// no video. A take beside it then may have been deleted or moved, so
    /// its rows show the attempt and cleanup never counts it.
    OnlyTakeHere,
    /// No take's: beside other takes with a video naming no take or no
    /// video, a video naming a take in a way Studio's default name
    /// doesn't (`VideoNames::Unsure`), or Studio's default name for this
    /// take where another folder below the record can be named like the
    /// one holding it (`parent_twice`).
    Unclaimed,
    /// Another take's.
    Another,
}

impl TakeInRecord {
    /// Reads the listings on the way down when the record sits above the
    /// take.
    fn of(take_folder: &Path, record_dir: &Path) -> Self {
        let parts: Vec<String> = take_folder
            .strip_prefix(record_dir)
            .map(|rest| {
                rest.components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        let Some(name) = parts.last().cloned() else {
            return Self::Own;
        };
        let mut dir = record_dir.to_path_buf();
        let mut shared = false;
        for part in &parts {
            shared |= holds_another_take(&dir, part);
            dir.push(part);
        }
        let parent = take_folder
            .parent()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        Self::Below {
            path: parts.join("/"),
            name,
            parent_twice: parent_twice(record_dir, &parts, &parent),
            parent,
            shared,
            folder: take_folder.to_path_buf(),
        }
    }

    /// The name an attempt of this take is saved under: none in its own
    /// file.
    fn tag(&self) -> Option<&str> {
        match self {
            Self::Own => None,
            Self::Below { path, .. } => Some(path),
        }
    }

    /// Whether `attempt` is this take's, for its rows (`Claim`).
    fn owns(&self, attempt: &RenderAttempt) -> bool {
        matches!(self.claim(attempt), Claim::Sure | Claim::OnlyTakeHere)
    }

    /// Whose `attempt` is. One saved with a take's name is that take's.
    /// One saved without (written before #2316, or by an older build
    /// rewriting the file) goes by its video's name, which Studio's default
    /// name makes `<folder>_take0001_all_<hash>`: one that names a take
    /// that way is that take's and never another's, whatever the folder
    /// holds today, since the take it names may have been deleted or moved;
    /// one that names a take any other way is no take's; one that names
    /// none, or has no video, is the take's only while it is the only take
    /// there, and cleanup never counts it. So a take never rendered never
    /// reads as rendered by another's render.
    fn claim(&self, attempt: &RenderAttempt) -> Claim {
        let Self::Below {
            path,
            name,
            parent,
            shared,
            parent_twice,
            folder,
        } = self
        else {
            return Claim::Sure;
        };
        let mine = |yes: bool| if yes { Claim::Sure } else { Claim::Another };
        if let Some(take) = &attempt.take {
            return mine(super::take_record::same_folder(
                Path::new(take),
                Path::new(path),
            ));
        }
        let wavs = || super::scanner::collect_wav_files(folder);
        match video_names(&attempt.output_path, parent, name, wavs) {
            VideoNames::Take(take) if !take.eq_ignore_ascii_case(name) => Claim::Another,
            VideoNames::Take(_) if *parent_twice => Claim::Unclaimed,
            VideoNames::Take(_) => Claim::Sure,
            VideoNames::Unsure => Claim::Unclaimed,
            VideoNames::NoTake if *shared => Claim::Unclaimed,
            VideoNames::NoTake => Claim::OnlyTakeHere,
        }
    }
}

/// Whether another folder below `record_dir` than the one holding the take
/// can be named like it (`parent`), with a take of the same name in it, so
/// Studio's default name, `<parent>_<take>_...`, may be either take's: a
/// record in `A` with takes `A/take0000` and `A/A/take0000`. `parts` is the
/// take's path below the record. A take is at most `MAX_ANCESTOR_DEPTH`
/// below its record, so the other folder is the record's own (seen from the
/// take two down), or one in it named like the record and holding a folder
/// of the take's name (seen from the take right in it; listed now, so one
/// since removed isn't seen). A folder named like the record without one
/// (`movies/movies` with no `take0000` in it, or `take0000/take0000` beside
/// `take0000/take0001`) holds no such take, and the take's own folder
/// (`clip1/clip1`) is never its own namesake, as a take holds no takes.
fn parent_twice(record_dir: &Path, parts: &[String], parent: &str) -> bool {
    let named_parent = |n: &std::ffi::OsStr| n.to_string_lossy().eq_ignore_ascii_case(parent);
    let [above @ .., _, _] = parts else {
        let own = parts.last().map(String::as_str).unwrap_or_default();
        return std::fs::read_dir(record_dir).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                let name = entry.file_name();
                named_parent(&name)
                    && !name.eq_ignore_ascii_case(own)
                    && entry.path().join(own).is_dir()
            })
        });
    };
    record_dir.file_name().is_some_and(named_parent)
        || above.iter().any(|p| p.eq_ignore_ascii_case(parent))
}

/// Whether `dir` holds a take folder (`take_record::is_take_number_folder`)
/// other than `own`, the entry the take itself sits in.
fn holds_another_take(dir: &Path, own: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name();
        super::take_record::is_take_number_folder(&name)
            && !name.eq_ignore_ascii_case(own)
            && entry.file_type().is_ok_and(|t| t.is_dir())
    })
}

/// What a video's file name says about the take it was rendered from.
#[derive(Debug, PartialEq, Eq)]
enum VideoNames {
    /// Studio's default name for a take: `<parent>_<take>_...`, `parent`
    /// being the folder holding the take. The take's name, lowercased.
    /// For the take asked about, only with what Studio puts after its name
    /// (`_all_`, `_hud_`, or the name of the wav it is rendered with first),
    /// so a take whose name starts another's (`take0000` beside
    /// `take0000_old`) never reads as the other's.
    Take(String),
    /// A take's number (`take` and digits) anywhere else: a take renamed or
    /// copied by hand (`take0001 - Copy`), or one in another folder below
    /// the record, may be the one, so it is no take's.
    Unsure,
    /// No take's number: a clip name, or no video.
    NoTake,
}

/// What a video's file name says about its take (`VideoNames`). Case is
/// ignored. The folder holding the take can itself be named like a take
/// (`take0000/take0001` gives `take0000_take0001_all_<hash>`): Studio's
/// default name is read past it, and when the name doesn't start with it,
/// its words don't count.
///
/// `wavs` lists the take's wavs (`scanner::collect_wav_files`), read only
/// when a name goes on past the take's name otherwise than `_all_`/`_hud_`.
fn video_names(
    output_path: &str,
    parent: &str,
    own: &str,
    wavs: impl FnOnce() -> Vec<String>,
) -> VideoNames {
    let file_name = output_path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(output_path)
        .to_ascii_lowercase();
    let parent = parent.to_ascii_lowercase();
    let own = own.to_ascii_lowercase();
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };
    let after_parent = (!parent.is_empty())
        .then(|| file_name.strip_prefix(&format!("{parent}_")))
        .flatten();
    let (rest, left_out) = match after_parent {
        Some(rest) => {
            if let Some(tail) = rest.strip_prefix(&format!("{own}_")) {
                return if follows_take_name(tail, wavs) {
                    VideoNames::Take(own)
                } else {
                    VideoNames::Unsure
                };
            }
            if let Some((first, _)) = rest.split_once('_')
                && is_take_number(first)
            {
                return VideoNames::Take(first.to_string());
            }
            (rest, Vec::new())
        }
        None => (file_name.as_str(), words(&parent)),
    };
    if words(rest)
        .iter()
        .any(|w| is_take_number(w) && !left_out.contains(w))
    {
        VideoNames::Unsure
    } else {
        VideoNames::NoTake
    }
}

/// Whether `tail`, what follows `<parent>_<take>_` in a video's lowercased
/// name, is what Studio's default name puts there (`renderer::OutputNaming`):
/// the stream (`all_`, `hud_`), after the wav's name when the wav isn't
/// `sound.wav` (`renderer::wav_part`), for the wav the take is rendered with
/// (`scanner::chosen_wav` of `wavs`), so another wav in it never names it.
fn follows_take_name(tail: &str, wavs: impl FnOnce() -> Vec<String>) -> bool {
    let stream_first = |t: &str| t.starts_with("all_") || t.starts_with("hud_");
    stream_first(tail)
        || super::scanner::chosen_wav(&wavs()).is_some_and(|wav| {
            let stem = Path::new(&wav)
                .file_stem()
                .map(|s| s.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            stem != "sound"
                && tail
                    .strip_prefix(&stem)
                    .and_then(|t| t.strip_prefix('_'))
                    .is_some_and(stream_first)
        })
}

/// Whether a word is `take` and digits, as HLAE numbers takes.
fn is_take_number(word: &str) -> bool {
    word.strip_prefix("take")
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// Applies `change` to a take's history and saves it. Best-effort, like
/// `write`: a render must never fail because its history couldn't be saved.
fn update_history(
    take_folder: &Path,
    change: impl FnOnce(&mut Vec<RenderAttempt>, &TakeInRecord),
) -> std::io::Result<()> {
    update_file(
        take_folder,
        &search_path(take_folder),
        |meta, record_dir| {
            change(
                &mut meta.renders,
                &TakeInRecord::of(take_folder, record_dir),
            )
        },
    )
}

/// Applies `change` to a take's record, the first in `dirs`, new when it has
/// none, and saves it.
/// `change` is given the folder the record describes too, as `read_located`
/// returns it.
fn update_file(
    take_folder: &Path,
    dirs: &[PathBuf],
    change: impl FnOnce(&mut SessionMeta, &Path),
) -> std::io::Result<()> {
    let _guard = lock_or_recover(&TAKE_FILES);
    let Some((target, mut meta)) = history_file(take_folder, dirs) else {
        return Err(not_understood());
    };
    meta.format = FORMAT;
    let record_dir = match &target {
        HistoryTarget::Kept(block) => block.clone(),
        HistoryTarget::File(path) => path.parent().map(Path::to_path_buf).unwrap_or_default(),
    };
    change(&mut meta, &record_dir);
    match target {
        HistoryTarget::Kept(block) => super::take_record::keep(&block, &meta),
        HistoryTarget::File(path) => save(&path, &meta),
    }
}

/// Records an attempt as it starts (outcome `Started`), saved under the
/// take's name when the file sits above the take (#2316), and with the time
/// its take was recorded (`take_recorded_unix_ms`) when the attempt has none.
pub fn record_render_start(take_folder: &Path, attempt: &RenderAttempt) -> std::io::Result<()> {
    let recorded = super::take_recorded::recorded_unix_ms(take_folder);
    update_history(take_folder, |renders, take| {
        renders.push(RenderAttempt {
            take: take.tag().map(str::to_string),
            take_recorded_unix_ms: attempt.take_recorded_unix_ms.or(recorded),
            ..attempt.clone()
        });
    })
}

/// Records how an attempt ended: `ended` takes the place of the one
/// [`record_render_start`] wrote (same start, same stream), and keeps the take
/// and the recorded time that one was saved with. One whose start couldn't be
/// saved is added as it ends, so the render still counts.
pub fn record_render_end(take_folder: &Path, ended: &RenderAttempt) -> std::io::Result<()> {
    update_history(take_folder, |renders, take| {
        // Renders an older build started at once can share a start (#2316).
        let started = renders.iter_mut().rev().find(|a| {
            a.started_unix_ms == ended.started_unix_ms && a.stream == ended.stream && take.owns(a)
        });
        match started {
            Some(attempt) => {
                *attempt = RenderAttempt {
                    take: attempt.take.take(),
                    take_recorded_unix_ms: attempt.take_recorded_unix_ms,
                    ..ended.clone()
                };
            }
            None => renders.push(RenderAttempt {
                take: take.tag().map(str::to_string),
                take_recorded_unix_ms: ended
                    .take_recorded_unix_ms
                    .or_else(|| super::take_recorded::recorded_unix_ms(take_folder)),
                ..ended.clone()
            }),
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
/// own: the recorded capture rate when there is one, else `setting` (the rate
/// the render is given: its batch's when known, else Render Settings' Source
/// FPS).
pub fn render_fps(take_folder: &Path, setting: u32) -> (u32, bool) {
    match recorded_fps(take_folder) {
        Some(fps) => (fps, true),
        None => (setting.max(1), false),
    }
}

#[cfg(test)]
#[path = "take_meta_save_tests.rs"]
mod save_tests;

#[cfg(test)]
#[path = "take_meta_tests.rs"]
mod tests;
