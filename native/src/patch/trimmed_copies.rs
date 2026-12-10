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
//! Copies live in Studio's own local folder, `%LOCALAPPDATA%\dod-studio\
//! trimmed_demos\<key>\<stem>_trimmed.dem`, never in the game's folders. The
//! key is the demo's size-and-header key (`utils::demo_hasher`), the trim's
//! target and [`TRIM_VERSION`], so a copy is made once per demo and reused by
//! every later batch, preview and review, and a different file under the same name
//! gets its own. Beside each copy, a marker names the map `.bsp` it was made
//! with ([`map_tag`]): when the map changes (or appears, or goes), the copy
//! is made again, since the trim's drop set depends on it. The newest
//! [`KEEP_COPIES`] stay (`copy_cache::prune`), and a copy a running batch
//! plays is never removed, however many it plays (`copy_cache::Pins`). Before
//! a copy is saved, its drive must have room for it with
//! [`FREE_SPACE_HEADROOM_BYTES`](crate::shared::movie_copy::FREE_SPACE_HEADROOM_BYTES) to spare.
//!
//! A new copy gets the original's analyzer cache entry, so the in-game DoD
//! Studio window lists its highlights at once instead of asking Studio to
//! read the copy again. The entry keeps the original's file info, so Studio's
//! list of analysed demos shows the demo once, by its own name.

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::patch::copy_cache::{mark_used, save_copy, seed_analysis};
use crate::patch::damaged_playable::check_playable_part;
use crate::patch::entity_counts::{EntityCounts, FileId};
use crate::patch::entity_trim::{
    MapProps, Outcome, Step, Tier, TrimError, TrimRequest, Trimmed, target_for, trim_demo,
};
use crate::patch::settled_demo::{CheckedDemos, check_settled};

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
const NO_MAP_TAG: &str = "none";
/// Each copy's name: the original's stem with this after it.
const COPY_SUFFIX: &str = "_trimmed";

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
    /// A trimmed copy at `path`. `made` is false when an earlier batch or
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
/// the demo can't be read for its key.
pub fn copy_path(root: &Path, demo: &Path, limit: u32) -> Option<PathBuf> {
    let key = crate::utils::demo_hasher::demo_key_text(demo)?;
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
    if playable == Playable::Original {
        originals.add(demo, id);
    }
    Ok(playable)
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
fn store_copy(path: &Path, bytes: &[u8], map_tag: &str) -> Result<(), TrimError> {
    let saved = save_copy(path, bytes).map_err(|e| {
        TrimError::CheckFailed(crate::messages::trimmed_copies::could_not_be_saved(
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
fn check_room(copy: &Path, needed_bytes: u64) -> Result<(), TrimError> {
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
mod tests {
    use super::*;
    use crate::patch::settled_demo::NotSettled;
    use crate::test_support::Scratch;

    #[test]
    fn a_copy_is_named_for_its_demo_key_and_target() {
        let dir = Scratch::new("trimmed_copy_path");
        let demo = dir.join("wsod25_grp3_h1_hltv.dem");
        std::fs::write(&demo, b"HLDEMO\0\0 some bytes").unwrap();
        let path = copy_path(&dir.join("root"), &demo, 256).unwrap();
        let key = crate::utils::demo_hasher::demo_key_text(&demo).unwrap();
        assert_eq!(
            path,
            dir.join("root")
                .join(format!("v{TRIM_VERSION}-246-{key}"))
                .join("wsod25_grp3_h1_hltv_trimmed.dem")
        );
        assert_eq!(
            copy_path(&dir.join("root"), &dir.join("missing.dem"), 256),
            None
        );
    }

    #[test]
    fn a_different_file_under_the_same_name_gets_its_own_copy() {
        let dir = Scratch::new("trimmed_copy_key");
        let demo = dir.join("a.dem");
        std::fs::write(&demo, b"HLDEMO\0\0 first").unwrap();
        let first = copy_path(&dir, &demo, 256).unwrap();
        std::fs::write(&demo, b"HLDEMO\0\0 second, longer").unwrap();
        assert_ne!(copy_path(&dir, &demo, 256).unwrap(), first);
    }

    #[test]
    fn a_copy_made_with_the_same_map_is_reused() {
        let dir = Scratch::new("trimmed_copy_state_current");
        let copy = dir.join("key").join("a_trimmed.dem");
        save_copy(&copy, b"HLDEMO copy").unwrap();
        let tag = map_tag(Some(b"BSP v30"));
        save_map_marker(&copy, &tag);
        assert_eq!(copy_state(&copy, &tag), CopyState::Current);
    }

    #[test]
    fn a_copy_is_made_again_when_its_map_changes_appears_or_goes() {
        let dir = Scratch::new("trimmed_copy_state_map");
        let copy = dir.join("key").join("a_trimmed.dem");
        save_copy(&copy, b"HLDEMO copy").unwrap();
        save_map_marker(&copy, &map_tag(Some(b"BSP v30")));
        assert_eq!(
            copy_state(&copy, &map_tag(Some(b"BSP v30, edited"))),
            CopyState::MadeWithAnotherMap
        );
        assert_eq!(
            copy_state(&copy, &map_tag(None)),
            CopyState::MadeWithAnotherMap
        );
        save_map_marker(&copy, &map_tag(None));
        assert_eq!(
            copy_state(&copy, &map_tag(Some(b"BSP v30"))),
            CopyState::MadeWithAnotherMap
        );
    }

    #[test]
    fn a_copy_with_no_map_marker_is_made_again() {
        let dir = Scratch::new("trimmed_copy_state_unmarked");
        let copy = dir.join("key").join("a_trimmed.dem");
        assert_eq!(copy_state(&copy, NO_MAP_TAG), CopyState::Missing);
        save_copy(&copy, b"HLDEMO copy").unwrap();
        assert_eq!(copy_state(&copy, NO_MAP_TAG), CopyState::MadeWithAnotherMap);
    }

    #[test]
    fn a_new_copy_gets_its_maps_marker() {
        let dir = Scratch::new("trimmed_copy_store");
        let copy = dir.join("key").join("a_trimmed.dem");
        let tag = map_tag(Some(b"BSP v30"));
        store_copy(&copy, b"HLDEMO copy", &tag).unwrap();
        assert_eq!(copy_state(&copy, &tag), CopyState::Current);
    }

    /// The game opens a demo with the C runtime's `fopen`, which shares it
    /// for reading and writing but not deleting, so a rename can't replace it.
    #[cfg(windows)]
    #[test]
    fn a_copy_the_game_holds_open_keeps_its_old_maps_marker() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ_WRITE: u32 = 0x1 | 0x2;
        let dir = Scratch::new("trimmed_copy_store_open");
        let copy = dir.join("key").join("a_trimmed.dem");
        let old_map = map_tag(Some(b"BSP v30"));
        let new_map = map_tag(Some(b"BSP v30, edited"));
        store_copy(&copy, b"HLDEMO old copy", &old_map).unwrap();
        let playing = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ_WRITE)
            .open(&copy)
            .unwrap();
        store_copy(&copy, b"HLDEMO new copy", &new_map).unwrap();
        drop(playing);
        assert_eq!(std::fs::read(&copy).unwrap(), b"HLDEMO old copy");
        assert_eq!(
            copy_state(&copy, &new_map),
            CopyState::MadeWithAnotherMap,
            "the old copy is made again next time, not reused with the new map"
        );
    }

    #[test]
    fn a_copy_that_would_leave_its_drive_too_full_is_refused() {
        let folder = Path::new("C:/copies");
        let copy = 50 * 1024 * 1024;
        let enough = copy + crate::shared::movie_copy::FREE_SPACE_HEADROOM_BYTES;
        assert_eq!(room_for(folder, Some(enough), copy), Ok(()));
        assert_eq!(
            room_for(folder, Some(enough - 1), copy),
            Err(TrimError::NoRoom {
                folder: folder.to_path_buf(),
                free_bytes: enough - 1,
                needed_bytes: copy,
            })
        );
        assert_eq!(room_for(folder, None, copy), Ok(()), "unknown: let through");
    }

    #[test]
    fn reading_a_demo_with_no_known_peak_says_it_is_counting_not_copying() {
        assert_eq!(
            progress_of(false, Step::Reading(0.5)),
            Progress::Counting(0.5)
        );
        assert_eq!(
            progress_of(true, Step::Reading(0.5)),
            Progress::Reading(0.5)
        );
        assert_eq!(progress_of(false, Step::Writing), Progress::Writing);
        assert_eq!(
            progress_of(false, Step::Checking(0.2)),
            Progress::Checking(0.2)
        );
    }

    /// A copy of the CI fixture, and folders of the test's own.
    struct Played {
        dir: Scratch,
        demo: PathBuf,
        folders: Folders,
    }

    impl Played {
        fn new(name: &str) -> Self {
            let dir = Scratch::new(format_args!("trimmed_copy_{name}"));
            let demo = dir.join("a.dem");
            let fixture =
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../test-fixtures/ci_fixture.dem");
            std::fs::copy(fixture, &demo).unwrap();
            let folders = Folders {
                copies: dir.join("copies"),
                counts: EntityCounts::at(&dir.join("counts")),
                analyzer: dir.join("cache"),
            };
            Self { dir, demo, folders }
        }

        /// Prepares the demo for an engine with `limit`: what plays, and
        /// whether the demo was read for it.
        fn prepare(&self, limit: u32) -> (Result<Playable, TrimError>, bool) {
            let (played, read, _) = self.prepare_listing(limit);
            (played, read)
        }

        /// [`prepare`](Self::prepare), and the list a caller checks at
        /// hand-over.
        fn prepare_listing(&self, limit: u32) -> (Result<Playable, TrimError>, bool, CheckedDemos) {
            let engine = Engine {
                limit,
                maps_dir: None,
            };
            let mut read = false;
            let mut originals = CheckedDemos::default();
            let played = prepare_playable_in(
                &self.folders,
                &self.demo,
                &engine,
                &mut originals,
                &|| false,
                &mut |_| read = true,
            );
            (played, read, originals)
        }

        /// The demo plays as it is, and a file put in its place afterwards is
        /// noticed at hand-over. `read`: whether it is read for that.
        fn plays_listed(&self, read: bool) {
            let (played, was_read, originals) = self.prepare_listing(256);
            assert_eq!((played, was_read), (Ok(Playable::Original), read));
            assert_eq!(originals.check_settled(), Ok(()));
            let mut other = std::fs::read(&self.demo).unwrap();
            other.push(0);
            std::fs::write(&self.demo, other).unwrap();
            assert_eq!(
                originals.check_settled(),
                Err((self.demo.as_path(), NotSettled::Changed))
            );
        }
    }

    /// #1962: with no analyzer cache entry at all.
    #[test]
    fn a_demo_under_the_limit_is_read_once_and_never_again() {
        let p = Played::new("counted_once");
        assert_eq!(p.prepare(256), (Ok(Playable::Original), true));
        assert_eq!(p.prepare(256), (Ok(Playable::Original), false));
        assert_eq!(p.prepare(1024), (Ok(Playable::Original), false));
    }

    #[test]
    fn a_demo_read_and_found_under_the_limit_is_checked_again_at_hand_over() {
        Played::new("listed_read").plays_listed(true);
    }

    #[test]
    fn a_demo_with_a_known_count_is_checked_again_at_hand_over() {
        let p = Played::new("listed_known");
        assert_eq!(p.prepare(256).0, Ok(Playable::Original));
        p.plays_listed(false);
    }

    #[test]
    fn a_damaged_demo_that_plays_is_checked_again_at_hand_over() {
        let p = Played::new("listed_damaged");
        p.damage();
        p.plays_listed(true);
    }

    /// The game opens Studio's copy, so what happens to the demo is no reason
    /// to stop it.
    #[test]
    fn a_demo_that_plays_a_copy_or_is_refused_is_not_checked_at_hand_over() {
        let p = Played::new("not_listed");
        let (refused, _, of_refused) = p.prepare_listing(11);
        assert!(refused.is_err());
        let limit = FIXTURE_COUNT - 1;
        let path = copy_path(&p.folders.copies, &p.demo, limit).unwrap();
        store_copy(&path, b"HLDEMO a copy", NO_MAP_TAG).unwrap();
        let (played, _, of_copied) = p.prepare_listing(limit);
        assert_eq!(played, Ok(Playable::Copy { path, made: false }));
        std::fs::remove_file(&p.demo).unwrap();
        assert_eq!(of_refused.check_settled(), Ok(()));
        assert_eq!(of_copied.check_settled(), Ok(()));
    }

    /// The real count of the CI fixture.
    const FIXTURE_COUNT: u32 = 94;
    /// Where the CI fixture is cut to leave frames, but no snapshot.
    const CUT_BEFORE_SNAPSHOTS: usize = 20_000;

    impl Played {
        /// Every step reported while the demo is prepared for `limit`.
        fn steps(&self, limit: u32) -> Vec<Progress> {
            let engine = Engine {
                limit,
                maps_dir: None,
            };
            let mut steps = Vec::new();
            let played = prepare_playable_in(
                &self.folders,
                &self.demo,
                &engine,
                &mut CheckedDemos::default(),
                &|| false,
                &mut |s| steps.push(s),
            );
            assert_eq!(played, Ok(Playable::Original));
            steps
        }

        fn kept(&self) -> Option<u32> {
            self.folders.counts.find(&FileId::of(&self.demo)?)
        }

        /// Whether anything at all is under the counts' folder.
        fn keeps_nothing(&self) -> bool {
            !self.dir.join("counts").exists()
        }

        fn modified(&self) -> std::time::SystemTime {
            std::fs::metadata(&self.demo).unwrap().modified().unwrap()
        }

        /// Writes the demo with the modified time `at`.
        fn write(&self, bytes: &[u8], at: std::time::SystemTime) {
            std::fs::write(&self.demo, bytes).unwrap();
            let file = std::fs::File::options()
                .write(true)
                .open(&self.demo)
                .unwrap();
            file.set_modified(at).unwrap();
        }

        /// Its analyzer cache entry, saying `count`.
        fn analysed(&self, count: u32) {
            let mut analysis = analysis::Analysis::default();
            analysis.demo_info.peak_packet_entities = Some(count);
            let info = analysis::cache::FileInfo::of(&self.demo).unwrap();
            analysis::cache::store(&self.folders.analyzer, &self.demo, &info, &analysis).unwrap();
        }

        /// Cuts the demo off halfway: damaged, its first half readable.
        fn damage(&self) {
            let bytes = std::fs::read(&self.demo).unwrap();
            std::fs::write(&self.demo, &bytes[..bytes.len() / 2]).unwrap();
        }
    }

    #[test]
    fn a_count_at_the_limit_plays_and_one_over_it_does_not() {
        let p = Played::new("boundary");
        assert_eq!(p.prepare(FIXTURE_COUNT).0, Ok(Playable::Original));
        assert_eq!(p.kept(), Some(FIXTURE_COUNT));
        assert_eq!(p.prepare(FIXTURE_COUNT), (Ok(Playable::Original), false));
        assert_ne!(p.prepare(FIXTURE_COUNT - 1).0, Ok(Playable::Original));
    }

    #[test]
    fn a_demo_known_to_be_over_the_limit_is_never_played_as_it_is() {
        let p = Played::new("known_over");
        p.folders
            .counts
            .keep(&p.demo, FileId::of(&p.demo).as_ref(), FIXTURE_COUNT);
        let (played, read) = p.prepare(11);
        assert!(
            matches!(played, Err(TrimError::NotEnough { .. })),
            "{played:?}"
        );
        assert!(read);
    }

    /// The copy is under the limit; the demo it was made from isn't.
    #[test]
    fn a_trimmed_demo_keeps_its_own_count_not_its_copys() {
        let trimmed = Trimmed {
            bytes: Vec::new(),
            peak_before: 300,
            peak_after: 246,
            dropped: Vec::new(),
        };
        assert_eq!(counted(&Ok(Outcome::Trimmed(trimmed))), Some(300));
    }

    /// An entry's stamp is whole seconds, taken after the parse: it can be of
    /// a file since replaced.
    #[test]
    fn an_analysis_never_says_a_demo_is_under_the_limit() {
        let p = Played::new("entry_under");
        p.analysed(5);
        assert_eq!(p.prepare(256), (Ok(Playable::Original), true));
        assert_eq!(p.kept(), Some(FIXTURE_COUNT), "the file's, not the entry's");
        let p = Played::new("entry_wrongly_under");
        p.analysed(5);
        assert_ne!(p.prepare(11).0, Ok(Playable::Original));
    }

    /// "Over" only words the progress line; the read still decides.
    #[test]
    fn an_analysis_over_the_limit_is_believed_only_until_the_demo_is_read() {
        let p = Played::new("entry_over");
        p.analysed(300);
        let engine = Engine {
            limit: 256,
            maps_dir: None,
        };
        let mut steps = Vec::new();
        let played = prepare_playable_in(
            &p.folders,
            &p.demo,
            &engine,
            &mut CheckedDemos::default(),
            &|| false,
            &mut |s| steps.push(s),
        );
        assert_eq!(played, Ok(Playable::Original));
        assert!(steps.iter().all(|s| matches!(s, Progress::Reading(_))));
        assert_eq!(p.kept(), Some(FIXTURE_COUNT));
    }

    #[test]
    fn a_demo_analysed_as_under_the_limit_is_said_to_be_checked_not_copied() {
        let p = Played::new("entry_under_words");
        p.analysed(5);
        let steps = p.steps(256);
        assert!(!steps.is_empty());
        assert!(
            steps.iter().all(|s| matches!(s, Progress::Counting(_))),
            "{steps:?}"
        );
    }

    /// What was read is of neither file: the one the game would open may be
    /// over the limit.
    #[test]
    fn a_demo_that_changes_while_it_is_read_is_refused_and_keeps_no_count() {
        // Over the limit of the second engine, so "can't be trimmed" isn't
        // said of a file that isn't there any more either.
        for limit in [256, 11] {
            let p = Played::new("changed_while_read");
            let engine = Engine {
                limit,
                maps_dir: None,
            };
            let later = p.modified() + std::time::Duration::from_secs(5);
            let mut longer = std::fs::read(&p.demo).unwrap();
            longer.push(0);
            let played = prepare_playable_in(
                &p.folders,
                &p.demo,
                &engine,
                &mut CheckedDemos::default(),
                &|| false,
                &mut |_| p.write(&longer, later),
            );
            assert_eq!(played, Err(TrimError::NotSettled(NotSettled::Changed)));
            assert!(p.keeps_nothing(), "under neither file's name");
        }
    }

    /// A writer that paused, with the file looking whole: read for the first
    /// time, and with its count known.
    #[cfg(windows)]
    #[test]
    fn a_whole_demo_still_open_for_writing_is_refused_until_it_is_closed() {
        let p = Played::new("whole_being_written");
        let open = || std::fs::File::options().append(true).open(&p.demo).unwrap();
        let refused = Err(TrimError::NotSettled(NotSettled::BeingWritten));
        let writer = open();
        assert_eq!(p.prepare(256).0, refused);
        assert!(p.keeps_nothing());
        drop(writer);
        assert_eq!(p.prepare(256), (Ok(Playable::Original), true));
        let _writer = open();
        assert_eq!(p.prepare(256), (refused, false));
    }

    /// A download that set its size first, then filled in under the same
    /// modified time: the same name before and after.
    #[test]
    fn a_demo_whose_tail_is_not_written_yet_keeps_no_count() {
        let p = Played::new("tail_unwritten");
        let (whole, at) = (std::fs::read(&p.demo).unwrap(), p.modified());
        let mut half_written = whole.clone();
        half_written[whole.len() / 2..].fill(0);
        p.write(&half_written, at);
        assert_eq!(p.prepare(256).0, Err(TrimError::NoFrames));
        assert!(p.keeps_nothing());
        p.write(&whole, at);
        assert_eq!(p.prepare(256), (Ok(Playable::Original), true));
        assert_eq!(p.kept(), Some(FIXTURE_COUNT));
    }

    #[test]
    fn a_damaged_demo_within_the_limit_plays_and_is_read_every_time() {
        let p = Played::new("damaged_under");
        p.damage();
        assert_eq!(p.prepare(FIXTURE_COUNT), (Ok(Playable::Original), true));
        assert!(p.keeps_nothing());
        assert_eq!(p.prepare(FIXTURE_COUNT), (Ok(Playable::Original), true));
    }

    #[test]
    fn a_damaged_demo_over_the_limit_before_its_damage_is_refused() {
        let p = Played::new("damaged_over");
        p.damage();
        let (played, _) = p.prepare(FIXTURE_COUNT - 1);
        assert!(
            matches!(
                played,
                Err(TrimError::DamagedOver {
                    peak: FIXTURE_COUNT,
                    ..
                })
            ),
            "{played:?}"
        );
        assert!(p.keeps_nothing());
    }

    /// Still being copied: it reads as damaged, but it isn't the same file
    /// after the second read.
    #[test]
    fn a_damaged_demo_that_changes_between_its_two_reads_is_refused() {
        let p = Played::new("damaged_changed");
        p.damage();
        let engine = Engine {
            limit: 256,
            maps_dir: None,
        };
        let (bytes, later) = (
            std::fs::read(&p.demo).unwrap(),
            p.modified() + std::time::Duration::from_secs(5),
        );
        // `cancel` is asked once between the two reads.
        let between_reads = || {
            p.write(&bytes, later);
            false
        };
        let played = prepare_playable_in(
            &p.folders,
            &p.demo,
            &engine,
            &mut CheckedDemos::default(),
            &between_reads,
            &mut |_| {},
        );
        assert_eq!(played, Err(TrimError::NotSettled(NotSettled::Changed)));
    }

    /// A copy whose writer pauses is cut short at that moment, and the same
    /// file before and after both reads.
    #[cfg(windows)]
    #[test]
    fn a_cut_off_demo_still_open_for_writing_is_not_taken_as_damaged() {
        let p = Played::new("damaged_being_written");
        p.damage();
        let writer = std::fs::File::options().append(true).open(&p.demo).unwrap();
        assert_eq!(
            p.prepare(256).0,
            Err(TrimError::NotSettled(NotSettled::BeingWritten))
        );
        drop(writer);
        assert_eq!(p.prepare(256).0, Ok(Playable::Original));
    }

    #[cfg(windows)]
    #[test]
    fn a_writer_that_opens_a_damaged_demo_between_its_two_reads_is_noticed() {
        let p = Played::new("damaged_writer_between");
        p.damage();
        let engine = Engine {
            limit: 256,
            maps_dir: None,
        };
        let writer = std::cell::RefCell::new(None);
        // `cancel` is asked once between the two reads.
        let between_reads = || {
            *writer.borrow_mut() = std::fs::File::options().append(true).open(&p.demo).ok();
            false
        };
        let played = prepare_playable_in(
            &p.folders,
            &p.demo,
            &engine,
            &mut CheckedDemos::default(),
            &between_reads,
            &mut |_| {},
        );
        assert!(writer.borrow().is_some());
        assert_eq!(played, Err(TrimError::NotSettled(NotSettled::BeingWritten)));
    }

    #[test]
    fn a_demo_damaged_before_its_first_snapshot_is_refused() {
        let p = Played::new("damaged_at_once");
        let bytes = std::fs::read(&p.demo).unwrap();
        std::fs::write(&p.demo, &bytes[..CUT_BEFORE_SNAPSHOTS]).unwrap();
        let info = analysis::Analysis::try_from_bytes_decoding(
            &bytes[..CUT_BEFORE_SNAPSHOTS],
            analysis::Sounds::Skip,
            |_, _| (),
        )
        .unwrap()
        .demo_info;
        assert!(info.damage.is_some(), "damaged, with nothing counted");
        assert_eq!(info.peak_packet_entities, Some(0));
        let (played, _) = p.prepare(256);
        assert!(
            matches!(played, Err(TrimError::Unreadable(_))),
            "{played:?}"
        );
    }

    /// The second read isn't the first one starting over.
    #[test]
    fn a_damaged_demos_second_read_has_a_step_of_its_own() {
        let p = Played::new("damaged_steps");
        p.damage();
        let steps = p.steps(256);
        let second = steps
            .iter()
            .position(|s| matches!(s, Progress::CountingReadable(_)))
            .expect("read again");
        assert!(
            steps[second..]
                .iter()
                .all(|s| matches!(s, Progress::CountingReadable(_))),
            "{steps:?}"
        );
    }

    #[test]
    fn a_demo_replaced_under_the_same_name_is_read_again() {
        let p = Played::new("replaced");
        assert!(p.prepare(256).1);
        let mut bytes = std::fs::read(&p.demo).unwrap();
        bytes.push(0);
        std::fs::write(&p.demo, bytes).unwrap();
        assert!(p.prepare(256).1);
    }

    #[test]
    fn a_damaged_count_is_made_again_and_the_demo_still_plays() {
        let p = Played::new("damaged_count");
        assert!(p.prepare(256).0.is_ok());
        let counts = std::fs::read_dir(p.dir.join("counts").join("v1")).unwrap();
        for file in counts.flatten().filter(|f| f.path().is_file()) {
            std::fs::write(file.path(), b"5").unwrap();
        }
        assert_eq!(p.prepare(256), (Ok(Playable::Original), true));
        assert_eq!(p.prepare(256), (Ok(Playable::Original), false));
    }

    /// Too many entities for one engine, and fine on the other: the count
    /// made for the first answers for the second.
    #[test]
    fn a_demo_that_cannot_be_trimmed_keeps_its_count_for_the_other_engine() {
        let p = Played::new("not_enough");
        let (played, read) = p.prepare(11);
        assert!(
            matches!(played, Err(TrimError::NotEnough { .. })),
            "{played:?}"
        );
        assert!(read);
        assert_eq!(p.prepare(1024), (Ok(Playable::Original), false));
    }

    #[test]
    fn the_engine_is_named_by_its_limit() {
        let pre = Engine {
            limit: 256,
            maps_dir: None,
        };
        let anniversary = Engine {
            limit: 1024,
            maps_dir: None,
        };
        assert_eq!(pre.name(), "pre-Anniversary");
        assert_eq!(anniversary.name(), "25th Anniversary");
    }
}
