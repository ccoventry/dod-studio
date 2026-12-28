//! Trimmed copies of demos the configured engine can't play (#207).
//!
//! Before a capture batch, a Launch Preview or a review plays a demo, Studio checks the
//! most entities any of its snapshots holds (`entity_counts`: counted once per
//! demo, by the trim's read or an analysis) against the engine's
//! `MAX_PACKET_ENTITIES` (`sys::packet_limit`: 256 pre-Anniversary, 1024 on
//! the 25th Anniversary build). A demo over it would close the game the moment
//! it got there, so the game plays a copy trimmed under the limit instead
//! (`patch::entity_trim`), and the original is never touched.
//!
//! Copies live in Studio's own local folder,
//! `%LOCALAPPDATA%\dod-studio\trimmed_demos\<key>\<stem>_trimmed.dem`, never
//! in the game's folders. The key is the demo's size-and-header key and its
//! end (`utils::demo_hasher`), the trim's target and [`TRIM_VERSION`], so a
//! copy is made once per demo and reused by every later batch, preview and
//! review, and a different file under the same name gets its own. Beside each
//! copy, a marker names the map `.bsp` it was made with ([`map_tag`]): when
//! the map changes (or appears, or goes), the copy is made again, since the
//! trim's drop set depends on it. The newest [`KEEP_COPIES`] stay
//! (`copy_cache::prune`), and a copy a running batch plays is never removed,
//! however many it plays (`copy_cache::Pins`). Before a copy is saved, its
//! drive must have room for it with
//! [`FREE_SPACE_HEADROOM_BYTES`](crate::shared::movie_copy::FREE_SPACE_HEADROOM_BYTES)
//! to spare.
//!
//! A new copy gets the original's analyzer cache entry, so the in-game DoD
//! Studio window lists its highlights at once instead of asking Studio to
//! read the copy again. The entry keeps the original's file info, so Studio's
//! list of analysed demos shows the demo once, by its own name.
//!
//! A demo under the limit whose end is zeros plays from a copy too, one
//! without them (`zero_tail_copies`).

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::patch::copy_cache::{mark_used, save_copy, seed_analysis};
use crate::patch::damaged_playable::check_playable_part;
use crate::patch::entity_counts::{EntityCounts, FileId};
use crate::patch::entity_trim::{
    MapProps, Outcome, Step, Tier, TrimError, TrimRequest, Trimmed, target_for, trim_demo,
};
use crate::patch::settled_demo::{CheckedDemos, check_settled};
use crate::patch::zero_tail_copies::copy_without_zeros;
use crate::utils::demo_hasher::key_and_end_text;

/// Under `%LOCALAPPDATA%\dod-studio`.
pub const COPIES_DIR: &str = "trimmed_demos";
/// Bumped when the trim changes what it writes, so older copies are made
/// again rather than reused.
pub const TRIM_VERSION: u32 = 1;
/// Copies kept, newest first by when a batch, preview or review last used them. Each
/// is about the size of its original (40-50 MB for a WSOD25 HLTV half).
pub const KEEP_COPIES: usize = 8;
/// Written beside each copy: the [`map_tag`] of the map it was made with.
const MAP_MARKER: &str = "map";
/// [`map_tag`] when the map's `.bsp` isn't there to read.
pub(super) const NO_MAP_TAG: &str = "none";
/// Each copy's name: the original's stem with this after it.
pub const COPY_SUFFIX: &str = "_trimmed";

/// The engine a demo is going to: its limit, and where its maps are.
#[derive(Debug, Clone)]
pub struct Engine {
    pub limit: u32,
    pub maps_dir: Option<PathBuf>,
}

impl Engine {
    /// The engine beside `game_exe` (`hl.exe`). A `hw.dll` that can't be read
    /// counts as pre-Anniversary, as the Highlights page's warning does.
    pub fn of(game_exe: &Path) -> Self {
        Self {
            limit: crate::sys::packet_limit::packet_entity_limit(game_exe)
                .unwrap_or(crate::sys::packet_limit::PRE_ANNIVERSARY_PACKET_ENTITIES),
            maps_dir: crate::maps::map_check::maps_dir_for_exe(game_exe),
        }
    }

    /// The engine's name in a log line.
    pub fn name(&self) -> &'static str {
        if self.limit <= crate::sys::packet_limit::PRE_ANNIVERSARY_PACKET_ENTITIES {
            "pre-Anniversary"
        } else {
            "25th Anniversary"
        }
    }
}

/// What the game should play for a demo.
#[derive(Debug, Clone, PartialEq)]
pub enum Playable {
    /// The original: no snapshot is over the engine's limit.
    Original,
    /// A trimmed copy at `path`, or one without the zeros the demo ends in. `made` is false when an earlier batch or
    /// preview made it.
    Copy { path: PathBuf, made: bool },
}

/// Where [`prepare_playable`] is, for its status line, with how far through
/// the step it is (0.0-1.0).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Progress {
    /// Reading a demo whose entity count isn't known, to learn whether it
    /// needs a copy at all: most such demos don't.
    Counting(f32),
    /// Reading a damaged demo again, up to its damage (`damaged_playable`).
    CountingReadable(f32),
    /// Reading a demo known to need a copy.
    Reading(f32),
    /// Writing the copy.
    Writing,
    /// Reading the copy back to check it.
    Checking(f32),
}

/// The [`Progress`] of a trim's `step`, for a demo known to be over the limit
/// or not (the read decides).
fn progress_of(known_over: bool, step: Step) -> Progress {
    match step {
        Step::Reading(f) if !known_over => Progress::Counting(f),
        Step::Reading(f) => Progress::Reading(f),
        Step::Writing => Progress::Writing,
        Step::Checking(f) => Progress::Checking(f),
    }
}

/// Where `demo`'s trimmed copy for `limit` goes under `root`, or `None` when
/// the demo can't be read. Named after its key and its end, so a copy of a
/// damaged file isn't played for the whole one (#1972).
pub fn copy_path(root: &Path, demo: &Path, limit: u32) -> Option<PathBuf> {
    let key = key_and_end_text(demo)?;
    let stem = demo.file_stem()?.to_string_lossy();
    Some(
        root.join(format!("v{TRIM_VERSION}-{}-{key}", target_for(limit)))
            .join(format!("{stem}{COPY_SUFFIX}.dem")),
    )
}

/// The folder copies live in.
pub fn copies_root() -> PathBuf {
    crate::shared::paths::get_local_appdata_dir().join(COPIES_DIR)
}

/// Where [`prepare_playable_in`] keeps its files: Studio's own folders, or a
/// test's.
#[derive(Debug, Clone)]
pub struct Folders {
    /// The trimmed copies ([`copies_root`]).
    pub copies: PathBuf,
    /// The analyzer cache the copies' entries go in.
    pub analyzer: PathBuf,
    /// The demos' entity counts.
    pub counts: EntityCounts,
}

impl Folders {
    /// Studio's own.
    pub fn studio() -> Self {
        Self {
            copies: copies_root(),
            analyzer: crate::analyzer_cache_root(),
            counts: EntityCounts::studio(),
        }
    }
}

/// What the game should play for `demo` on `engine`: the original, or a
/// trimmed copy, made now if there is none yet or the one there was made
/// with another map. Reports each step through `progress`; a demo whose
/// entity count is known and under the limit isn't read, and reports none.
/// Writes the copy, its analyzer cache entry and its markers, keeps the count
/// once it is made, and logs what it did to the activity log.
///
/// A demo damaged partway plays as it is when the part before the damage is
/// within the limit (`damaged_playable`); it is read every time.
///
/// `Err` when the demo can't be read, changed meanwhile or is still being
/// written (`settled_demo`), is over the limit and can't be trimmed safely, or
/// its copy has no room on the drive; the caller must not play it then.
///
/// One that would play as it is but ends in zeros (a copy that stopped at full
/// size, #2059) plays from a copy without them (`zero_tail_copies`).
///
/// A demo that plays as it is is added to `originals`, which the caller checks
/// again just before the game is told to play.
pub fn prepare_playable(
    demo: &Path,
    engine: &Engine,
    originals: &mut CheckedDemos,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Playable, TrimError> {
    prepare_playable_in(
        &Folders::studio(),
        demo,
        engine,
        originals,
        cancel,
        progress,
    )
}

/// [`prepare_playable`] with its files under `folders`.
pub fn prepare_playable_in(
    folders: &Folders,
    demo: &Path,
    engine: &Engine,
    originals: &mut CheckedDemos,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Playable, TrimError> {
    // Taken before anything is read, so what is read of a file that changes
    // meanwhile is never believed.
    let id = FileId::of(demo).ok_or_else(|| could_not_be_opened(demo))?;
    let playable = playable_file(folders, demo, &id, engine, cancel, progress)?;
    if playable != Playable::Original {
        return Ok(playable);
    }
    if let Some((path, made)) = copy_without_zeros(folders, demo, &id)? {
        return Ok(Playable::Copy { path, made });
    }
    originals.add(demo, id);
    Ok(Playable::Original)
}

fn could_not_be_opened(demo: &Path) -> TrimError {
    TrimError::Unreadable(format!("{} could not be opened", demo.display()))
}

/// [`prepare_playable_in`] for the demo that is `id` now.
fn playable_file(
    folders: &Folders,
    demo: &Path,
    id: &FileId,
    engine: &Engine,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Playable, TrimError> {
    let known = folders.counts.find(id);
    let check_still_settled = || check_settled(demo, id).map_err(TrimError::NotSettled);
    if known.is_some_and(|count| count <= engine.limit) {
        check_still_settled()?;
        return Ok(Playable::Original);
    }
    let Some(path) = copy_path(&folders.copies, demo, engine.limit) else {
        return Err(could_not_be_opened(demo));
    };
    let map = read_map(demo, engine);
    match copy_state(&path, &map.tag) {
        CopyState::Current => {
            reuse_copy(folders, demo, engine, &path);
            return Ok(Playable::Copy { path, made: false });
        }
        CopyState::MadeWithAnotherMap => {
            crate::log_markdown(&crate::messages::trimmed_copy_map_changed(&file_name(demo)));
        }
        CopyState::Missing => {}
    }
    let started = Instant::now();
    let bytes = std::fs::read(demo)
        .map_err(|e| TrimError::Unreadable(format!("{}: {e}", demo.display())))?;
    let props = map.props(demo);
    let known_over = known.is_some() || analysed_over(&folders.analyzer, demo, engine.limit);
    let outcome = trim_demo(
        &bytes,
        TrimRequest {
            limit: engine.limit,
            target: target_for(engine.limit),
            map: props.as_ref(),
            cancel,
            progress: &mut |step| progress(progress_of(known_over, step)),
        },
    );
    if !matches!(outcome, Err(TrimError::Cancelled)) {
        check_still_settled()?;
    }
    if let Some(count) = counted(&outcome) {
        folders.counts.keep(demo, Some(id), count);
    }
    drop(bytes);
    if let Err(strict @ (TrimError::Unreadable(_) | TrimError::NoFrames)) = outcome {
        if cancel() {
            return Err(TrimError::Cancelled);
        }
        return check_playable_part(demo, id, engine.limit, strict, &mut |f| {
            progress(Progress::CountingReadable(f))
        })
        .map(|()| Playable::Original);
    }
    let trimmed = match outcome? {
        Outcome::Unneeded { .. } => return Ok(Playable::Original),
        Outcome::Trimmed(t) => t,
    };
    check_room(&path, trimmed.bytes.len() as u64)?;
    store_copy(&path, &trimmed.bytes, &map.tag)?;
    seed_analysis(&folders.analyzer, demo, &path, Some(trimmed.peak_after));
    mark_used(&path);
    crate::log_markdown(&made_message(
        demo,
        engine,
        &trimmed,
        &path,
        started.elapsed(),
    ));
    Ok(Playable::Copy { path, made: true })
}

/// The entity count in `demo`'s analyzer cache entry.
fn analysed_peak(analyzer: &Path, demo: &Path) -> Option<u32> {
    let (_, analysis) = analysis::cache::load(analyzer, demo)?;
    analysis.demo_info.peak_packet_entities
}

/// Whether `demo`'s analyzer cache entry says it is over `limit`. Only ever
/// asked for "over", which costs a read at worst: an entry can be of a file
/// since replaced, and its "under" would close the game (`entity_counts`).
fn analysed_over(analyzer: &Path, demo: &Path, limit: u32) -> bool {
    analysed_peak(analyzer, demo).is_some_and(|peak| peak > limit)
}

/// The demo's entity count, when a trim got as far as making it: also when
/// it then found too few entities to leave out, since an engine with a higher
/// limit may play the demo as it is.
fn counted(outcome: &Result<Outcome, TrimError>) -> Option<u32> {
    match outcome {
        Ok(Outcome::Unneeded { peak }) | Err(TrimError::NotEnough { peak, .. }) => Some(*peak),
        Ok(Outcome::Trimmed(trimmed)) => Some(trimmed.peak_before),
        Err(_) => None,
    }
}

/// Plays the copy already at `path`: seeds its cache entry if it has none
/// yet or it names another demo (`copy_cache::needs_seed`), stamps it used,
/// and logs it.
fn reuse_copy(folders: &Folders, demo: &Path, engine: &Engine, path: &Path) {
    // A copy made while the original had no current cache entry gets one
    // now, if the original has one since; one made for a demo since moved,
    // or for an identical file elsewhere, is seeded for this one, keeping
    // the trimmed peak its entry has.
    if crate::patch::copy_cache::needs_seed(&folders.analyzer, demo, path) {
        let peak = analysed_peak(&folders.analyzer, path);
        seed_analysis(&folders.analyzer, demo, path, peak);
    }
    mark_used(path);
    crate::log_markdown(&crate::messages::trimmed_copy_in_use(
        file_name(demo),
        engine.name(),
        engine.limit,
        path.display(),
    ));
}

fn file_name(demo: &Path) -> String {
    demo.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| demo.display().to_string())
}

/// A demo's map as the trim sees it: the `.bsp`'s bytes, when the engine's
/// maps folder has it, and their [`map_tag`].
struct MapFile {
    tag: String,
    /// `Err` says why the `.bsp` couldn't be read; `Ok(None)`: no map to look for.
    bytes: Result<Option<Vec<u8>>, String>,
}

impl MapFile {
    /// The map's props for the trim; `None` (logged) when it isn't there or
    /// doesn't read, which leaves the decorative props out. Logged here, when
    /// a copy is made, not on every use of one already made.
    fn props(&self, demo: &Path) -> Option<MapProps> {
        let parsed = match &self.bytes {
            Ok(bytes) => MapProps::parse(bytes.as_deref()?),
            Err(why) => Err(why.clone()),
        };
        match parsed {
            Ok(props) => Some(props),
            Err(e) => {
                crate::log_markdown(&crate::messages::trimmed_copy_map_unreadable(
                    file_name(demo),
                    e,
                ));
                None
            }
        }
    }
}

/// Reads `demo`'s map from the engine's maps folder. Read on every use, a
/// few milliseconds for a `.bsp`, so a changed map is always noticed.
fn read_map(demo: &Path, engine: &Engine) -> MapFile {
    let bytes = match map_file(demo, engine) {
        None => Ok(None),
        Some(path) => std::fs::read(&path)
            .map(Some)
            .map_err(|e| crate::messages::path_failed(path.display(), e)),
    };
    MapFile {
        tag: map_tag(bytes.as_ref().ok().and_then(|b| b.as_deref())),
        bytes,
    }
}

/// Where `demo`'s map's `.bsp` would be, or `None` when its map name can't be
/// read or used, or the engine has no maps folder.
fn map_file(demo: &Path, engine: &Engine) -> Option<PathBuf> {
    let name = crate::maps::map_check::map_name(demo).ok()?;
    if !crate::maps::map_check::is_safe_map_name(&name) {
        return None;
    }
    Some(crate::maps::map_check::map_path(
        engine.maps_dir.as_ref()?,
        &name,
    ))
}

/// Names a map's `.bsp` by its contents (`None`: no map to read). The trim
/// leaves out decorations only when it has the map, and picks them by where
/// the map puts them, so a copy is only reused with the map it was made with.
pub fn map_tag(bsp: Option<&[u8]>) -> String {
    match bsp {
        Some(bytes) => format!("{:016x}", crate::utils::demo_hasher::fnv1a_hash(bytes)),
        None => NO_MAP_TAG.to_string(),
    }
}

/// Whether the copy at `path` can be played as it is.
#[derive(Debug, PartialEq)]
enum CopyState {
    Missing,
    /// Made with the map `map_tag` names (its marker says so).
    Current,
    /// Made with another map, or before copies carried a map marker: it is
    /// made again.
    MadeWithAnotherMap,
}

fn copy_state(path: &Path, map_tag: &str) -> CopyState {
    if !path.is_file() {
        return CopyState::Missing;
    }
    let marker = path.parent().map(|dir| dir.join(MAP_MARKER));
    match marker.and_then(|m| std::fs::read_to_string(m).ok()) {
        Some(tag) if tag == map_tag => CopyState::Current,
        _ => CopyState::MadeWithAnotherMap,
    }
}

/// Records which map the copy at `path` was made with. Best-effort: a copy
/// whose marker couldn't be written is only made again next time.
fn save_map_marker(path: &Path, map_tag: &str) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::write(dir.join(MAP_MARKER), map_tag);
    }
}

/// Saves the copy made with the map `map_tag` names, and its map marker.
/// The marker is written only when these bytes became the copy: a copy the
/// game held open stays the one made with its own map, and a marker naming
/// the new map beside it would have it reused with the wrong map for good.
pub(super) fn store_copy(path: &Path, bytes: &[u8], map_tag: &str) -> Result<(), TrimError> {
    let saved = save_copy(path, bytes).map_err(|e| {
        TrimError::NotSaved(crate::messages::trimmed_copies::could_not_be_saved(
            path.display(),
            e,
        ))
    })?;
    if saved {
        save_map_marker(path, map_tag);
    }
    Ok(())
}

/// `Err` when the drive `copy` goes on hasn't `needed_bytes` free with
/// [`FREE_SPACE_HEADROOM_BYTES`](crate::shared::movie_copy::FREE_SPACE_HEADROOM_BYTES) to spare. A drive whose free space can't be
/// told is let through: the write itself still fails cleanly.
pub(super) fn check_room(copy: &Path, needed_bytes: u64) -> Result<(), TrimError> {
    // The free-space query wants a folder that exists.
    let Some(folder) = copy.ancestors().skip(1).find(|p| p.is_dir()) else {
        return Ok(());
    };
    room_for(
        folder,
        crate::sys::disk::get_available_bytes(folder),
        needed_bytes,
    )
}

/// [`check_room`]'s rule, for `free` bytes on `folder`'s drive.
fn room_for(folder: &Path, free: Option<u64>, needed_bytes: u64) -> Result<(), TrimError> {
    if crate::shared::movie_copy::fits(needed_bytes, free) {
        return Ok(());
    }
    Err(TrimError::NoRoom {
        folder: folder.to_path_buf(),
        free_bytes: free.unwrap_or(0),
        needed_bytes,
    })
}

/// The activity log's line for a copy just made, `took` after it started.
fn made_message(
    demo: &Path,
    engine: &Engine,
    t: &Trimmed,
    path: &Path,
    took: std::time::Duration,
) -> String {
    format!(
        "✂️ **Trimmed copy** — `{}` has up to {} entities in one snapshot, and the {} engine closes at more than {}. \
         The game plays a copy with {} static entities left out of every snapshot (up to {} now): \
         {} invisible, {} sprites (fog and glows), {} decorations far from where anyone played. \
         Saved as `{}` in {:.1} s; the original is unchanged.",
        file_name(demo),
        t.peak_before,
        engine.name(),
        engine.limit,
        t.dropped.len(),
        t.peak_after,
        t.count_of(Tier::Invisible),
        t.count_of(Tier::Sprite),
        t.count_of(Tier::Decoration),
        path.display(),
        took.as_secs_f64()
    )
}

#[cfg(test)]
#[path = "trimmed_copies_tests.rs"]
mod tests;
