//! Delete Take (#644): sends a finished take's folder to the Recycle Bin.
//!
//! Takes are big (a 120 fps frame sequence is gigabytes) and only needed again
//! to re-render. The Render tab's Delete Take button lands here, and so does
//! the automatic mode (`take_cleanup`), with the same check.
//!
//! Two rules shape this module:
//!
//! - **Only a take folder is ever deleted.** The path comes from the frontend,
//!   so it is checked against what the scanner itself would hand out as a
//!   take, inside a Destinations folder, before anything moves.
//!   A wrong path must fail with a message, never delete a session, a block
//!   holding several takes, or a drive.
//! - **The take's history survives, and no empty-looking folder stays.**
//!   `dodstudio_take.json` (render history, #438, the capture FPS) is kept as
//!   a record in app data (`take_record`) and the whole block folder goes
//!   (#1527), when the block holds nothing but the take and our own files.
//!   A block holding anything else keeps its file where it is, as before: in
//!   the block above a `take0000`, which this then never touches, or in the
//!   take folder, by sending everything else and leaving the file. So does a
//!   file this build can't read, which no record could copy. A session folder
//!   left empty goes too.

use std::path::{Path, PathBuf};

use crate::hlcr::take_frames::PREVIEW_DIR;
use crate::hlcr::take_meta::{self, SessionMeta};
use crate::hlcr::{scanner, take_record};
use crate::shared::paths::take_key;
use crate::sys::file_in_use::{IN_USE_PAUSE, IN_USE_TRIES, open_to_delete, retry_while_in_use};
use crate::sys::file_presence::{FilePresence, FolderLook};

/// One take, checked and measured, ready to go to the Recycle Bin.
#[derive(Debug, Clone, PartialEq)]
pub struct TakeDeletion {
    pub take_folder: PathBuf,
    /// `<session>/<block>`, the key the take index and the clip names use.
    pub take_key: String,
    /// What goes to the Recycle Bin: the whole block folder when it holds
    /// only the take and our own files; else the take folder (and the OBS
    /// state file beside it), or everything in it but `dodstudio_take.json`
    /// when the folder holds that file.
    pub recycle: Vec<PathBuf>,
    /// The size on disk of everything in `recycle`.
    pub size_bytes: u64,
    /// How much of `size_bytes` is Studio's own pictures of the take.
    pub preview_bytes: u64,
    /// Whether the whole block folder goes (#1527).
    pub removes_block: bool,
    /// The block folder and what its `dodstudio_take.json` says, kept in app
    /// data before the folder goes. `None` when there's no file, or it stays.
    pub record: Option<(PathBuf, SessionMeta)>,
    /// The session folder above a block that goes, removed afterwards if
    /// nothing is left in it. Only ever one strictly inside a Destinations
    /// folder.
    pub session_folder: Option<PathBuf>,
}

/// What a run of deletes tidied (#1527), for one activity-log line of counts.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Tidied {
    /// Block folders that went whole.
    pub folders_removed: usize,
    /// Records kept in app data.
    pub records_kept: usize,
    /// Session folders removed once emptied (`remove_emptied_session`).
    pub sessions_removed: usize,
}

impl Tidied {
    /// Counts one take that went.
    pub fn add(&mut self, deletion: &TakeDeletion) {
        self.folders_removed += usize::from(deletion.removes_block);
        self.records_kept += usize::from(deletion.record.is_some());
    }
}

/// What deleting one take moves, before it is measured.
struct Removal {
    recycle: Vec<PathBuf>,
    removes_block: bool,
    record: Option<(PathBuf, SessionMeta)>,
    session_folder: Option<PathBuf>,
}

/// Checks that `take_folder` is a take folder inside one of `capture_dirs`,
/// and works out what deleting it moves and how much space that frees.
pub fn plan_take_deletion(
    take_folder: &Path,
    capture_dirs: &[PathBuf],
) -> Result<TakeDeletion, String> {
    let key = check_take_folder(take_folder, capture_dirs)?;
    let removal = match whole_block_removal(take_folder, capture_dirs)? {
        Some(removal) => removal,
        None => Removal {
            recycle: recycle_list(take_folder)?,
            removes_block: false,
            record: None,
            session_folder: None,
        },
    };
    let size_bytes = removal.recycle.iter().map(|p| size_on_disk(p)).sum();
    Ok(TakeDeletion {
        take_folder: take_folder.to_path_buf(),
        take_key: key,
        recycle: removal.recycle,
        size_bytes,
        preview_bytes: preview_bytes_of(take_folder),
        removes_block: removal.removes_block,
        record: removal.record,
        session_folder: removal.session_folder,
    })
}

/// The whole block folder, record kept (#1527), when nothing in it but the
/// take and our own files would go with it, it is a real folder strictly
/// inside a Destinations folder, and any `dodstudio_take.json` it holds reads.
/// `None` means delete the take the old way.
fn whole_block_removal(
    take_folder: &Path,
    capture_dirs: &[PathBuf],
) -> Result<Option<Removal>, String> {
    let Some(block) = take_record::block_folder_of(take_folder) else {
        return Ok(None);
    };
    let nested = block != take_folder;
    if nested
        && (is_link(block)
            || !strictly_inside(block, capture_dirs)
            || !holds_only_our_files_besides(block, take_folder)?)
    {
        return Ok(None);
    }
    // Exactly the files that would go: a file further up stays, and one this
    // build can't read keeps the old way, which leaves it in place.
    let record = match take_meta::read_exact(&[take_folder, block]) {
        Ok(meta) => meta.map(|meta| (block.to_path_buf(), meta)),
        Err(_) => return Ok(None),
    };
    let session_folder = block
        .parent()
        .filter(|session| {
            !is_link(session)
                && strictly_inside(session, capture_dirs)
                && !is_a_capture_dir(session, capture_dirs)
        })
        .map(Path::to_path_buf);
    Ok(Some(Removal {
        recycle: vec![block.to_path_buf()],
        removes_block: true,
        record,
        session_folder,
    }))
}

/// Whether everything in `block` but `take_folder` is a file of ours
/// (`take_meta::is_metadata`): then deleting the take leaves nothing a user
/// put there.
fn holds_only_our_files_besides(block: &Path, take_folder: &Path) -> Result<bool, String> {
    let take_name = take_folder.file_name();
    let entries = std::fs::read_dir(block)
        .map_err(|e| crate::messages::take_delete::cant_be_listed(block.display(), e))?;
    for entry in entries {
        let entry =
            entry.map_err(|e| crate::messages::take_delete::cant_be_listed(block.display(), e))?;
        let name = entry.file_name();
        if Some(name.as_os_str()) == take_name {
            continue;
        }
        let is_file = entry.file_type().map(|t| t.is_file()).unwrap_or(false);
        if !(is_file && take_meta::is_metadata(&name)) {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(true)
}

/// Whether `path` resolves to a folder strictly inside one of
/// `capture_dirs`. Canonical on both sides, so `..`, a different case or a
/// junction in the capture path can't place it somewhere it isn't.
pub(crate) fn strictly_inside(path: &Path, capture_dirs: &[PathBuf]) -> bool {
    let Ok(canonical) = path.canonicalize() else {
        return false;
    };
    capture_dirs
        .iter()
        .filter_map(|dir| dir.canonicalize().ok())
        .any(|dir| canonical != dir && canonical.starts_with(&dir))
}

/// Whether `path` is itself one of `capture_dirs`: a Destinations folder
/// configured inside another is never removed as a session folder.
pub(crate) fn is_a_capture_dir(path: &Path, capture_dirs: &[PathBuf]) -> bool {
    let Ok(canonical) = path.canonicalize() else {
        return true;
    };
    capture_dirs
        .iter()
        .filter_map(|dir| dir.canonicalize().ok())
        .any(|dir| canonical == dir)
}

/// The safety check: `Ok` with the take's key only for a real take folder
/// strictly inside a Destinations folder.
pub fn check_take_folder(take_folder: &Path, capture_dirs: &[PathBuf]) -> Result<String, String> {
    if !take_folder.is_absolute() {
        return Err(crate::messages::take_delete::not_a_full_path(
            take_folder.display(),
        ));
    }
    let meta = std::fs::symlink_metadata(take_folder)
        .map_err(|e| crate::messages::take_delete::cant_be_read(take_folder.display(), e))?;
    // A link or junction would send its target's contents, which may be
    // anywhere, so only a real folder is accepted.
    if meta.file_type().is_symlink() {
        return Err(crate::messages::take_delete::is_a_link(
            take_folder.display(),
        ));
    }
    if !meta.is_dir() {
        return Err(crate::messages::take_delete::not_a_folder(
            take_folder.display(),
        ));
    }

    take_folder
        .canonicalize()
        .map_err(|e| crate::messages::take_delete::cant_be_resolved(take_folder.display(), e))?;
    if !strictly_inside(take_folder, capture_dirs) {
        return Err(crate::messages::take_delete::outside_destinations(
            take_folder.display(),
        ));
    }

    if !scanner::is_take_folder(take_folder) {
        return Err(crate::messages::take_delete::no_captured_streams(
            take_folder.display(),
        ));
    }
    // One take per delete, as the confirm said: a folder that also holds
    // another take would take that one with it.
    let holds_another_take = std::fs::read_dir(take_folder)
        .map_err(|e| crate::messages::take_delete::cant_be_listed(take_folder.display(), e))?
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .any(|e| scanner::is_take_folder(&e.path()));
    if holds_another_take {
        return Err(crate::messages::take_delete::holds_other_takes(
            take_folder.display(),
        ));
    }
    take_key(take_folder)
        .ok_or_else(|| crate::messages::take_delete::not_in_a_session_folder(take_folder.display()))
}

/// The folder itself, unless it holds the take's `dodstudio_take.json`: then
/// everything in it but that file, so the history stays (#438). OBS mode's
/// per-take state file goes with the take either way: it is state about the
/// recording, not history, and it sits in the block folder beside
/// `take0000`, so a `take0000` also takes the block's copy, unless another
/// take in the block is left with it: it says that one is partial too.
fn recycle_list(take_folder: &Path) -> Result<Vec<PathBuf>, String> {
    let entries: Vec<_> = std::fs::read_dir(take_folder)
        .map_err(|e| crate::messages::take_delete::cant_be_listed(take_folder.display(), e))?
        .flatten()
        .collect();
    let keeps_history = entries
        .iter()
        .any(|e| e.file_name().eq_ignore_ascii_case(take_meta::TAKE_FILE));
    let mut list: Vec<PathBuf> = if keeps_history {
        entries
            .into_iter()
            .filter(|e| !e.file_name().eq_ignore_ascii_case(take_meta::TAKE_FILE))
            .map(|e| e.path())
            .collect()
    } else {
        vec![take_folder.to_path_buf()]
    };
    if !keeps_history
        && let Some(block) = take_folder.parent()
        && !holds_another_take(block, take_folder)
    {
        let state = block.join(crate::obs::take_state::FILE);
        if state.is_file() {
            list.push(state);
        }
    }
    Ok(list)
}

/// Whether `block` holds a take besides `take_folder`; also when it can't be
/// listed.
fn holds_another_take(block: &Path, take_folder: &Path) -> bool {
    std::fs::read_dir(block).map_or(true, |entries| {
        entries
            .flatten()
            .filter(|entry| Some(entry.file_name().as_os_str()) != take_folder.file_name())
            .any(|entry| scanner::is_take_folder(&entry.path()))
    })
}

/// The total size of the files at or under `path`. Links are not followed,
/// matching what the Recycle Bin moves.
pub fn size_on_disk(path: &Path) -> u64 {
    walkdir::WalkDir::new(path)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

/// Sends a checked take to the Recycle Bin, its record kept first. A path the
/// shell refuses is tried again, as a permanent delete's file in use is
/// (`retry_while_in_use`, #2013): the shell's error doesn't say why it
/// refused, and trying a path again is safe, since one already gone counts as
/// done. Blocking.
pub fn recycle_take(deletion: &TakeDeletion) -> Result<(), String> {
    recycle_take_by(deletion, |paths| {
        crate::sys::recycle_bin::recycle(paths, |_| {})
    })
}

/// [`recycle_take`] with what moves the files, which says for each why it
/// didn't go.
fn recycle_take_by(
    deletion: &TakeDeletion,
    mut to_bin: impl FnMut(Vec<PathBuf>) -> Vec<Option<String>>,
) -> Result<(), String> {
    keep_record(deletion)?;
    // The state file says that a take is partial: one that stays keeps it.
    let (state, take): (Vec<PathBuf>, Vec<PathBuf>) =
        deletion.recycle.iter().cloned().partition(|path| {
            path.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(crate::obs::take_state::FILE))
        });
    recycle_all(deletion, take, &mut to_bin)?;
    recycle_all(deletion, state, &mut to_bin)
}

/// Moves `pending` with `to_bin`, those refused again a few times.
fn recycle_all(
    deletion: &TakeDeletion,
    mut pending: Vec<PathBuf>,
    mut to_bin: impl FnMut(Vec<PathBuf>) -> Vec<Option<String>>,
) -> Result<(), String> {
    let mut tries = 1;
    loop {
        let outcome = to_bin(pending.clone());
        let (failed, errors): (Vec<PathBuf>, Vec<String>) = pending
            .into_iter()
            .zip(outcome)
            .filter_map(|(path, error)| error.map(|e| (path, e)))
            .unzip();
        if failed.is_empty() {
            return Ok(());
        }
        if tries >= IN_USE_TRIES {
            return Err(crate::messages::take_delete::could_not_recycle(
                deletion.take_folder.display(),
                why_not_recycled(&failed, errors.join("; ")),
            ));
        }
        tries += 1;
        std::thread::sleep(IN_USE_PAUSE);
        pending = failed;
    }
}

/// The size on disk of the pictures Studio keeps in the take.
fn preview_bytes_of(take_folder: &Path) -> u64 {
    size_on_disk(&take_folder.join(PREVIEW_DIR))
}

/// Whether a take whose delete failed still has all of itself: it can be
/// rendered and holds no less than it did, Studio's own pictures of it aside
/// (a few frames and the sound alone can be rendered too), or its drive can't
/// be asked now. Measures the take. Blocking.
pub fn lost_nothing(deletion: &TakeDeletion) -> bool {
    let take = &deletion.take_folder;
    let captured = || {
        let left: u64 = deletion.recycle.iter().map(|p| size_on_disk(p)).sum();
        left.saturating_sub(preview_bytes_of(take))
    };
    FilePresence::new().look_at_folder(take) == FolderLook::OutOfReach
        || (scanner::is_renderable_take(take)
            && captured() >= deletion.size_bytes.saturating_sub(deletion.preview_bytes))
}

/// Keeps the take's record in app data before its folder goes. A record that
/// can't be kept stops the delete: the history must never go with the folder.
///
/// The file is read again here, with history writes held off, rather than
/// trusting what the plan read: a render that ended since (its job marked
/// Finished just before its history says so) must be kept as finished.
fn keep_record(deletion: &TakeDeletion) -> Result<(), String> {
    let Some((block, planned)) = &deletion.record else {
        return Ok(());
    };
    let take_folder = deletion.take_folder.as_path();
    take_meta::with_file_lock(|| {
        let meta = match take_meta::read_exact(&[take_folder, block]) {
            Ok(Some(meta)) => meta,
            // Gone since the plan: what the plan read is the last word.
            Ok(None) => planned.clone(),
            Err(unreadable) => {
                return Err(crate::messages::take_delete::could_not_keep_record(
                    take_folder.display(),
                    crate::messages::take_delete::became_unreadable(unreadable.display()),
                ));
            }
        };
        take_record::keep(block, &meta).map_err(|e| {
            crate::messages::take_delete::could_not_keep_record(take_folder.display(), e)
        })
    })
}

/// Removes the session folder once its last block folder has gone, after a
/// delete; `true` when it went. Only an empty real folder: `remove_dir`
/// refuses one holding anything, so nothing goes with it, and there is
/// nothing to send to the Recycle Bin. Best effort: a session folder left
/// behind is only untidy.
///
/// `in_use` is asked, once the folder is found empty, whether a capture
/// batch may still write into it: a batch's session folder is the target of
/// the game's session link, and its next block is written into it, so it must
/// stay while the batch runs even when it is empty (#861 deletes takes
/// mid-batch). Only the caller knows that (a batch of this Studio's, a game
/// left running from before a restart, a manifest still "planned").
pub fn remove_emptied_session(deletion: &TakeDeletion, in_use: impl FnOnce(&Path) -> bool) -> bool {
    let Some(session) = &deletion.session_folder else {
        return false;
    };
    remove_emptied_folder(session, in_use)
}

/// Removes `folder` when it is an empty real folder and `in_use` (asked only
/// once it is found empty) says nothing may still write into it; `true` when
/// it went. `remove_dir` refuses a folder holding anything, so nothing goes
/// with it. The caller decides which folder may go at all: this only checks
/// it is empty, real and unused.
pub fn remove_emptied_folder(folder: &Path, in_use: impl FnOnce(&Path) -> bool) -> bool {
    if is_link(folder) {
        return false;
    }
    let empty = std::fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_none());
    empty && !in_use(folder) && std::fs::remove_dir(folder).is_ok()
}

/// Deletes a take for good: the automatic mode's permanent choice (#644). The
/// Recycle Bin frees no space until it is emptied, so "only when space is
/// needed" has to delete outright.
///
/// Same check and same file list as `recycle_take`, so the render history
/// stays (beside the take or kept in app data) and nothing outside a take's
/// block folder goes. It plans again here, right
/// before anything is removed, rather than trusting a plan made earlier: the
/// disk may have changed, and a wrong path must still fail with a message.
pub fn delete_take_permanently(
    take_folder: &Path,
    capture_dirs: &[PathBuf],
) -> Result<TakeDeletion, String> {
    let plan = plan_take_deletion(take_folder, capture_dirs)?;
    keep_record(&plan)?;
    contents_in_delete_order(&plan.recycle)
        .and_then(|contents| {
            check_none_held(&contents)?;
            remove_all(&plan.recycle, &contents)
        })
        .map_err(|(path, e)| crate::messages::take_delete::could_not_delete(path.display(), e))?;
    Ok(plan)
}

/// A path of a take that couldn't be listed or removed, and why.
type Refused = (PathBuf, std::io::Error);

/// Every file and link in `paths` (`TakeDeletion::recycle`: a take's block
/// folder, its take folder, or that one's entries), then every folder, each
/// after what it holds. The files are in `removal_turn`'s order, from the
/// last name back across the streams: a delete that stops partway (a file
/// opened after `check_none_held`, Studio closing) then leaves a take the
/// scan lists and a delete accepts, its streams cut at the same frame with
/// no gap. The `dodstudio_take.json` of a block goes last, so a retry keeps
/// a record of the real file, not a blank one.
fn contents_in_delete_order(paths: &[PathBuf]) -> Result<Vec<PathBuf>, Refused> {
    let mut files = Vec::new();
    let mut folders = Vec::new();
    for path in paths {
        let walk = walkdir::WalkDir::new(path)
            .follow_root_links(false)
            .contents_first(true);
        for entry in walk {
            let entry = entry.map_err(|e| (path.clone(), e.into()))?;
            if entry.file_type().is_dir() {
                folders.push(entry.into_path());
            } else {
                files.push(entry.into_path());
            }
        }
    }
    files.sort_by(|a, b| {
        let turns = removal_turn(a).cmp(&removal_turn(b));
        turns.then_with(|| (b.file_name(), b).cmp(&(a.file_name(), a)))
    });
    files.extend(folders);
    Ok(files)
}

/// Fails with the first of `contents` another program holds, before any is
/// removed: a take cut down to some of its frames would still pass for a
/// whole one, to render or to judge a finished clip by.
fn check_none_held(contents: &[PathBuf]) -> Result<(), Refused> {
    for path in contents {
        #[cfg(test)]
        held_for_test(path).map_err(|e| (path.clone(), e))?;
        retry_while_in_use(|| open_to_delete(path)).map_err(|e| (path.clone(), e))?;
    }
    Ok(())
}

/// Why `paths` are still there after the Recycle Bin's last try: the first
/// file in them that can't be removed now ([`first_kept`]), with the reason,
/// as a permanent delete names it. Windows' own words (`shell_error`) name no
/// file, so they only stand when none is found.
fn why_not_recycled(paths: &[PathBuf], shell_error: String) -> String {
    match paths.iter().find_map(first_kept) {
        Some((path, e)) => crate::messages::take_delete::kept_by_a_file(path.display(), e),
        None => shell_error,
    }
}

/// The first file at or under `path` that can't be removed now, or `path`
/// when it can't be listed. `None` for a path that has gone meanwhile.
fn first_kept(path: &PathBuf) -> Option<Refused> {
    let contents = match contents_in_delete_order(std::slice::from_ref(path)) {
        Ok(contents) => contents,
        Err((_, e)) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(refused) => return Some(refused),
    };
    contents.into_iter().find_map(|path| {
        #[cfg(test)]
        if let Err(e) = held_for_test(&path) {
            return Some((path, e));
        }
        open_to_delete(&path).err().map(|e| (path, e))
    })
}

/// Removes `contents`, what `paths` hold, for good ([`remove_contents`]). A
/// drive that goes meanwhile leaves nothing to find at any of them, as if all
/// had gone, so the folder above each is asked for at the end.
fn remove_all(paths: &[PathBuf], contents: &[PathBuf]) -> Result<(), Refused> {
    remove_contents(contents)?;
    let mut presence = FilePresence::new();
    let is_out_of_reach = |path: &&PathBuf| {
        path.parent()
            .is_some_and(|above| presence.look_at_folder(above) == FolderLook::OutOfReach)
    };
    match paths.iter().find(is_out_of_reach) {
        Some(path) => Err((
            path.clone(),
            std::io::Error::other(crate::messages::take_delete::OUT_OF_REACH),
        )),
        None => Ok(()),
    }
}

/// Removes `contents` for good, in order. Fails with the path that couldn't
/// go.
fn remove_contents(contents: &[PathBuf]) -> Result<(), Refused> {
    for path in contents {
        remove_path(path).map_err(|e| (path.clone(), e))?;
    }
    Ok(())
}

/// Which turn a take's file goes in: its pictures and all else first, then
/// the sound, while every stream still has the first frame it is known by,
/// then those frames, then Studio's own files, the take file last. A video
/// goes with the pictures: it is the bulk of its take, and one that stays
/// keeps its sound.
fn removal_turn(file: &Path) -> u8 {
    let name = file.file_name().unwrap_or_default();
    if name.eq_ignore_ascii_case(take_meta::TAKE_FILE) {
        4
    } else if take_meta::is_metadata(name) {
        3
    } else if name.eq_ignore_ascii_case(scanner::FIRST_FRAME) {
        2
    } else if file
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
    {
        1
    } else {
        0
    }
}

/// Removes one file, link or folder of a take; one already gone is done. A
/// link is removed as a link, never followed: `remove_dir_all` doesn't follow
/// links inside a folder, and a link at the top is unlinked here rather than
/// walked.
fn remove_path(path: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    held_for_test(path)?;
    let file_type = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta.file_type(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if file_type.is_symlink() {
        // A directory link or junction on Windows needs `remove_dir`.
        return std::fs::remove_file(path).or_else(|_| std::fs::remove_dir(path));
    }
    if file_type.is_dir() {
        retry_while_in_use(|| std::fs::remove_dir_all(path))
    } else {
        retry_while_in_use(|| std::fs::remove_file(path))
    }
}

#[cfg(test)]
thread_local! {
    /// A file this test thread can't delete, as one another program has open.
    static HELD: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn held_for_test(path: &Path) -> std::io::Result<()> {
    if HELD.with(|held| held.borrow().as_deref() == Some(path)) {
        return Err(std::io::Error::other("held open for a test"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "take_delete_stopped_tests.rs"]
mod stopped_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use std::time::Duration;

    /// `<capture>/<session>/<block>/take0000` with a wav and one BMP stream,
    /// the shape a frame-sequence capture leaves. Returns the capture dir and
    /// the take folder.
    fn capture_with_take(tag: &str) -> (Scratch, PathBuf) {
        let capture = Scratch::new(format_args!("take_delete_{tag}"));
        let take = capture
            .join("session_20261011_120000")
            .join("dodstudio_chain_01_b0")
            .join("take0000");
        std::fs::create_dir_all(take.join("all")).unwrap();
        std::fs::write(take.join("sound.wav"), b"wavdata").unwrap();
        std::fs::write(take.join("all").join("00000.bmp"), b"bmp").unwrap();
        std::fs::write(take.join("all").join("00001.bmp"), b"bmp").unwrap();
        (capture, take)
    }

    fn dirs(capture: &Scratch) -> Vec<PathBuf> {
        vec![capture.path().to_path_buf()]
    }

    /// Points the kept records at a scratch folder of the test's own.
    fn records(tag: &str) -> Scratch {
        let store = Scratch::new(format_args!("take_delete_records_{tag}"));
        take_record::use_store_for_test(store.path());
        store
    }

    /// Something of the user's in the block folder, so the block stays.
    fn add_user_file(block: &Path) {
        std::fs::write(block.join("notes.txt"), b"mine").unwrap();
    }

    #[test]
    fn a_take_inside_a_capture_folder_is_planned_whole_with_its_size() {
        let (capture, take) = capture_with_take("whole");
        let plan = plan_take_deletion(&take, &dirs(&capture)).expect("a real take");
        assert_eq!(
            plan.take_key,
            "session_20261011_120000/dodstudio_chain_01_b0"
        );
        assert_eq!(plan.recycle, vec![take.parent().unwrap().to_path_buf()]);
        assert!(plan.removes_block);
        assert_eq!(plan.record, None, "no history file to keep");
        assert_eq!(plan.size_bytes, 7 + 3 + 3);
    }

    /// The take's own history keeps its folder, so its parts go one by one: a
    /// HUD stream gone, with the game's frames and the sound still there, is no
    /// whole take.
    #[test]
    fn a_take_that_lost_a_part_is_not_whole() {
        let (capture, take) = capture_with_take("lost_a_part");
        add_user_file(take.parent().unwrap());
        take_meta::write(&take, &take_meta::SessionMeta::new("s", 120)).unwrap();
        std::fs::create_dir_all(take.join("hudcolor")).unwrap();
        std::fs::write(take.join("hudcolor").join("00000.bmp"), b"bmp").unwrap();
        let plan = plan_take_deletion(&take, &dirs(&capture)).unwrap();
        assert!(lost_nothing(&plan));
        std::fs::remove_dir_all(take.join("hudcolor")).unwrap();
        assert!(scanner::is_renderable_take(&take));
        assert!(!lost_nothing(&plan));
    }

    /// The delete stopped partway through a stream: the first frame and the
    /// sound can still be rendered, as a shorter clip.
    #[test]
    fn a_take_that_lost_frames_is_not_whole() {
        let (capture, take) = capture_with_take("lost_frames");
        let plan = plan_take_deletion(&take, &dirs(&capture)).unwrap();
        assert!(lost_nothing(&plan));
        std::fs::remove_file(take.join("all").join("00001.bmp")).unwrap();
        assert!(scanner::is_renderable_take(&take));
        assert!(!lost_nothing(&plan));
    }

    #[test]
    fn a_take_that_lost_only_studios_pictures_is_whole() {
        let (capture, take) = capture_with_take("lost_pictures");
        add_user_file(take.parent().unwrap());
        take_meta::write(&take, &take_meta::SessionMeta::new("s", 120)).unwrap();
        let pictures = take.join(PREVIEW_DIR).join("all");
        std::fs::create_dir_all(&pictures).unwrap();
        std::fs::write(pictures.join("0.jpg"), b"picture").unwrap();
        let plan = plan_take_deletion(&take, &dirs(&capture)).unwrap();
        std::fs::remove_dir_all(take.join(PREVIEW_DIR)).unwrap();
        assert!(lost_nothing(&plan));
    }

    #[test]
    fn a_block_holding_only_the_take_and_its_history_goes_whole_with_its_record() {
        let (capture, take) = capture_with_take("block_history");
        let block = take.parent().unwrap().to_path_buf();
        let meta = take_meta::SessionMeta::new("s", 120);
        take_meta::write(&block, &meta).unwrap();
        std::fs::write(block.join(crate::obs::take_state::FILE), b"{}").unwrap();
        let plan = plan_take_deletion(&take, &dirs(&capture)).unwrap();
        assert_eq!(plan.recycle, vec![block.clone()]);
        assert_eq!(plan.record, Some((block.clone(), meta)));
        assert_eq!(plan.session_folder.as_deref(), block.parent());
    }

    #[test]
    fn a_block_holding_anything_else_keeps_the_history_file_beside_it() {
        let (capture, take) = capture_with_take("block_other");
        let block = take.parent().unwrap().to_path_buf();
        take_meta::write(&block, &take_meta::SessionMeta::new("s", 120)).unwrap();
        add_user_file(&block);
        let plan = plan_take_deletion(&take, &dirs(&capture)).unwrap();
        assert_eq!(plan.recycle, vec![take.clone()]);
        assert!(!plan.removes_block);
        assert_eq!(plan.record, None);
    }

    #[test]
    fn a_block_holding_a_second_take_stays() {
        let (capture, take) = capture_with_take("block_two_takes");
        let block = take.parent().unwrap().to_path_buf();
        let second = block.join("take0001");
        std::fs::create_dir_all(second.join("all")).unwrap();
        std::fs::write(second.join("all").join("00000.bmp"), b"b").unwrap();
        let plan = plan_take_deletion(&take, &dirs(&capture)).unwrap();
        assert_eq!(plan.recycle, vec![take.clone()]);
        assert!(!plan.removes_block);
    }

    /// The block's one OBS state file says of each take in it that it is
    /// partial, so it stays while another is there.
    #[test]
    fn a_partial_take_beside_a_deleted_one_stays_partial() {
        let (capture, take) = capture_with_take("state_of_two");
        let block = take.parent().unwrap().to_path_buf();
        let state = block.join(crate::obs::take_state::FILE);
        std::fs::write(&state, br#"{"started_late_ms":400}"#).unwrap();
        let copy = block.join("take0000 - Copy");
        std::fs::create_dir_all(copy.join("all")).unwrap();
        std::fs::write(copy.join("sound.wav"), b"wavdata").unwrap();
        std::fs::write(copy.join("all").join("00000.bmp"), b"b").unwrap();
        delete_take_permanently(&take, &dirs(&capture)).unwrap();
        assert!(!take.exists());
        assert!(crate::obs::take_state::partial_take(&copy).is_some());
        // The last take in it takes the file along.
        add_user_file(&block);
        delete_take_permanently(&copy, &dirs(&capture)).unwrap();
        assert!(!state.exists());
    }

    /// The video is open in a player: the take stays, and so must what says
    /// that it is partial, or clean-up would delete it as a whole one.
    #[test]
    fn a_partial_take_the_recycle_bin_refused_stays_partial() {
        let (capture, take) = capture_with_take("state_refused");
        let block = take.parent().unwrap().to_path_buf();
        let state = block.join(crate::obs::take_state::FILE);
        std::fs::write(&state, br#"{"started_late_ms":400}"#).unwrap();
        add_user_file(&block);
        let plan = plan_take_deletion(&take, &dirs(&capture)).unwrap();
        assert_eq!(plan.recycle, vec![take.clone(), state.clone()]);
        let mut moved = Vec::new();
        let refused = recycle_take_by(&plan, |paths| {
            let held = |path: &PathBuf| (*path == take).then(|| "in use".to_string());
            let outcome: Vec<_> = paths.iter().map(held).collect();
            moved.extend(paths.into_iter().filter(|path| *path != take));
            outcome
        });
        assert!(refused.is_err());
        assert_eq!(moved, Vec::<PathBuf>::new());

        recycle_take_by(&plan, |paths| {
            moved.extend(paths.iter().cloned());
            vec![None; paths.len()]
        })
        .unwrap();
        assert_eq!(moved, vec![take, state]);
    }

    #[test]
    fn a_take_folder_holding_the_history_file_keeps_it_when_its_block_stays() {
        let (capture, take) = capture_with_take("own_history");
        take_meta::write(&take, &take_meta::SessionMeta::new("s", 120)).unwrap();
        add_user_file(take.parent().unwrap());
        let plan = plan_take_deletion(&take, &dirs(&capture)).unwrap();
        let mut recycle = plan.recycle.clone();
        recycle.sort();
        assert_eq!(recycle, vec![take.join("all"), take.join("sound.wav")]);
        assert_eq!(plan.size_bytes, 7 + 3 + 3, "the history file was counted");
    }

    #[test]
    fn a_history_file_this_build_cannot_read_stays_with_its_block() {
        let (capture, take) = capture_with_take("unreadable_history");
        let block = take.parent().unwrap().to_path_buf();
        std::fs::write(block.join(take_meta::TAKE_FILE), b"{not json").unwrap();
        let plan = plan_take_deletion(&take, &dirs(&capture)).unwrap();
        assert_eq!(plan.recycle, vec![take.clone()]);
        assert_eq!(plan.record, None);
    }

    #[test]
    fn a_block_straight_inside_the_capture_folder_never_takes_the_capture_folder() {
        let capture = Scratch::new("take_delete_flat");
        let take = capture.join("dodstudio_chain_01_b0").join("take0000");
        std::fs::create_dir_all(take.join("all")).unwrap();
        std::fs::write(take.join("sound.wav"), b"wavdata").unwrap();
        std::fs::write(take.join("all").join("00000.bmp"), b"bmp").unwrap();
        let plan = plan_take_deletion(&take, &dirs(&capture)).unwrap();
        assert_eq!(plan.recycle, vec![take.parent().unwrap().to_path_buf()]);
        assert_eq!(
            plan.session_folder, None,
            "the capture folder is not a session"
        );
    }

    #[test]
    fn a_deleted_take_s_history_reads_from_its_kept_record() {
        let _records = records("reads_back");
        let (capture, take) = capture_with_take("reads_back");
        let block = take.parent().unwrap().to_path_buf();
        take_meta::write(&block, &take_meta::SessionMeta::new("s", 120)).unwrap();
        delete_take_permanently(&take, &dirs(&capture)).unwrap();
        assert!(!block.exists(), "the block folder is gone");
        assert_eq!(take_meta::recorded_fps(&take), Some(120));
        assert_eq!(take_meta::recorded_fps(&block), Some(120));
    }

    #[test]
    fn the_emptied_session_folder_goes_and_one_with_another_block_stays() {
        let _records = records("session");
        let (capture, take) = capture_with_take("session");
        let block = take.parent().unwrap().to_path_buf();
        let session = block.parent().unwrap().to_path_buf();
        let other = session.join("dodstudio_chain_02_b0");
        std::fs::create_dir_all(&other).unwrap();
        let plan = delete_take_permanently(&take, &dirs(&capture)).unwrap();
        assert!(!remove_emptied_session(&plan, |_| false));
        assert!(session.is_dir(), "another block is still in it");
        std::fs::remove_dir(&other).unwrap();

        let (capture, take) = capture_with_take("session_last");
        let session = take.parent().unwrap().parent().unwrap().to_path_buf();
        let plan = delete_take_permanently(&take, &dirs(&capture)).unwrap();
        assert!(
            session.is_dir(),
            "the delete itself leaves the session folder"
        );
        assert!(remove_emptied_session(&plan, |_| false));
        assert!(!session.exists(), "its last block went");
        assert!(capture.path().is_dir(), "the capture folder stays");
    }

    #[test]
    fn an_emptied_session_a_batch_may_still_use_stays() {
        let (capture, take) = capture_with_take("session_in_use");
        let session = take.parent().unwrap().parent().unwrap().to_path_buf();
        let plan = delete_take_permanently(&take, &dirs(&capture)).unwrap();
        let mut asked = None;
        assert!(!remove_emptied_session(&plan, |s| {
            asked = Some(s.to_path_buf());
            true
        }));
        assert_eq!(asked.as_deref(), Some(session.as_path()));
        assert!(session.is_dir());
    }

    #[test]
    fn a_session_folder_that_is_itself_a_destinations_folder_stays() {
        let (capture, take) = capture_with_take("session_is_capture");
        let session = take.parent().unwrap().parent().unwrap().to_path_buf();
        let both = vec![capture.path().to_path_buf(), session.clone()];
        let plan = plan_take_deletion(&take, &both).unwrap();
        assert!(plan.removes_block);
        assert_eq!(plan.session_folder, None);
    }

    #[test]
    fn an_unreadable_file_in_the_take_keeps_the_old_way_despite_a_readable_one_above() {
        let (capture, take) = capture_with_take("unreadable_nearest");
        let block = take.parent().unwrap().to_path_buf();
        take_meta::write(&block, &take_meta::SessionMeta::new("s", 120)).unwrap();
        std::fs::write(take.join(take_meta::TAKE_FILE), b"{not json").unwrap();
        let plan = plan_take_deletion(&take, &dirs(&capture)).unwrap();
        assert!(!plan.removes_block);
        assert!(
            plan.recycle
                .iter()
                .all(|p| !p.ends_with(take_meta::TAKE_FILE)),
            "the unreadable file stays: {:?}",
            plan.recycle
        );
    }

    /// A render that ends between the plan and the delete (its job marked
    /// Finished before its history says so) is kept as finished.
    #[test]
    fn the_record_kept_is_what_the_file_says_at_delete_time() {
        let _records = records("reread");
        let (capture, take) = capture_with_take("reread");
        let block = take.parent().unwrap().to_path_buf();
        let attempt = take_meta::RenderAttempt {
            started_unix_ms: 7,
            stream: "all".to_string(),
            codec: "x264".to_string(),
            custom_codec_args: String::new(),
            fps: 120,
            outcome: take_meta::RenderOutcome::Started,
            output_path: String::new(),
            output_size_bytes: None,
            stops_short: None,
            may_stop_short: false,
            error: None,
            take: None,
            take_recorded_unix_ms: None,
        };
        take_meta::write(
            &block,
            &take_meta::SessionMeta {
                renders: vec![attempt.clone()],
                ..take_meta::SessionMeta::new("s", 120)
            },
        )
        .unwrap();
        let plan = plan_take_deletion(&take, &dirs(&capture)).unwrap();
        let ended = take_meta::RenderAttempt {
            outcome: take_meta::RenderOutcome::Finished,
            output_path: "D:/out.mp4".to_string(),
            ..attempt
        };
        take_meta::record_render_end(&take, &ended).unwrap();
        keep_record(&plan).unwrap();
        let kept = take_record::read(&block).unwrap();
        assert_eq!(kept.renders[0].outcome, take_meta::RenderOutcome::Finished);
    }

    /// A frame held open by another program stops a permanent delete partway:
    /// the take's file is still beside what is left, so the rate holds, and
    /// the record kept first is the real file's.
    #[cfg(windows)]
    #[test]
    fn a_delete_stopped_by_a_locked_frame_keeps_the_take_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let _records = records("locked");
        let (capture, take) = capture_with_take("locked");
        let block = take.parent().unwrap().to_path_buf();
        take_meta::write(&block, &take_meta::SessionMeta::new("s", 120)).unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(take.join("all").join("00001.bmp"))
            .unwrap();
        assert!(delete_take_permanently(&take, &dirs(&capture)).is_err());
        assert!(
            block.join(take_meta::TAKE_FILE).is_file(),
            "the file goes last"
        );
        assert_eq!(take_meta::recorded_fps(&take), Some(120));
        drop(held);
        assert_eq!(take_record::read(&block).map(|m| m.capture_fps), Some(120));
    }

    /// The Recycle Bin's error for a file in use names none, so the message
    /// says which it is; its own words stand when no file is held.
    #[test]
    fn a_take_the_recycle_bin_refuses_names_the_file_that_is_held() {
        let (_capture, take) = capture_with_take("recycle_names_held");
        let paths = [take.parent().unwrap().to_path_buf()];
        let windows_words = || "Some operations were aborted".to_string();
        assert_eq!(why_not_recycled(&paths, windows_words()), windows_words());
        let frame = take.join("all").join("00001.bmp");
        HELD.with(|held| *held.borrow_mut() = Some(frame.clone()));
        let why = why_not_recycled(&paths, windows_words());
        // One path gone since the last try doesn't hide the held one.
        let some_gone = [take.join("gone.wav"), take.join("all")];
        let why_with_one_gone = why_not_recycled(&some_gone, windows_words());
        HELD.with(|held| *held.borrow_mut() = None);
        assert_eq!(why, format!("{}: held open for a test", frame.display()));
        assert_eq!(why_with_one_gone, why);
        assert_eq!(
            why_not_recycled(&some_gone[..1], windows_words()),
            windows_words()
        );
        // A path that can't be listed is named with its reason: no file name
        // holds a NUL, so this one is refused on every system.
        let unlistable = PathBuf::from("a\0b");
        let why = why_not_recycled(std::slice::from_ref(&unlistable), windows_words());
        let named = format!("{}: ", unlistable.display());
        assert!(why.starts_with(&named), "{why:?}");
    }

    /// The same through Windows. Only the held frame is handed over, so
    /// nothing of the test can end up in the bin.
    #[cfg(windows)]
    #[test]
    fn a_recycle_stopped_by_a_locked_frame_names_it() {
        use std::os::windows::fs::OpenOptionsExt;
        let _records = records("recycle_locked");
        let (capture, take) = capture_with_take("recycle_locked");
        let mut plan = plan_take_deletion(&take, &dirs(&capture)).unwrap();
        let frame = take.join("all").join("00001.bmp");
        plan.recycle = vec![frame.clone()];
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&frame)
            .unwrap();
        let why = recycle_take(&plan).unwrap_err();
        drop(held);
        assert!(why.contains(&frame.display().to_string()), "{why}");
    }

    /// #2013: a frame another program has open for a moment (a virus scan,
    /// a thumbnail reader) is deleted once it lets go, not reported failed.
    #[cfg(windows)]
    #[test]
    fn a_delete_waits_for_a_frame_held_open_for_a_moment() {
        use std::os::windows::fs::OpenOptionsExt;
        let _records = records("held_briefly");
        let (capture, take) = capture_with_take("held_briefly");
        let block = take.parent().unwrap().to_path_buf();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(take.join("all").join("00001.bmp"))
            .unwrap();
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            drop(held);
        });
        let deleted = delete_take_permanently(&take, &dirs(&capture));
        letting_go.join().unwrap();
        assert!(deleted.is_ok(), "{deleted:?}");
        assert!(!block.exists(), "the block folder is gone");
    }

    /// #2017 review: the Recycle Bin twin of the test above. What it recycled
    /// is purged from the Recycle Bin at the end, so the test leaves nothing
    /// there.
    #[cfg(windows)]
    #[test]
    fn a_recycle_waits_for_a_frame_held_open_for_a_moment() {
        use std::os::windows::fs::OpenOptionsExt;
        let _records = records("recycle_held_briefly");
        let (capture, take) = capture_with_take("recycle_held_briefly");
        let block = take.parent().unwrap().to_path_buf();
        let session = block.parent().unwrap().to_path_buf();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(take.join("all").join("00001.bmp"))
            .unwrap();
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            drop(held);
        });
        let plan = plan_take_deletion(&take, &dirs(&capture)).unwrap();
        let recycled = recycle_take(&plan);
        letting_go.join().unwrap();
        purge_recycled_from(&session);
        assert!(recycled.is_ok(), "{recycled:?}");
        assert!(!block.exists(), "the block folder went");
    }

    /// Empties out of the Recycle Bin whatever was recycled from `folder`.
    #[cfg(windows)]
    fn purge_recycled_from(folder: &Path) {
        let folder = folder.to_path_buf();
        // On its own thread, as `recycle` does: the shell wants its own COM
        // apartment.
        std::thread::spawn(move || {
            let ours: Vec<_> = trash::os_limited::list()
                .unwrap()
                .into_iter()
                .filter(|item| Path::new(&item.original_parent) == folder)
                .collect();
            if !ours.is_empty() {
                trash::os_limited::purge_all(ours).unwrap();
            }
        })
        .join()
        .unwrap();
    }

    #[test]
    fn a_record_that_cannot_be_kept_stops_the_delete() {
        let store = Scratch::new("take_delete_records_blocked");
        // A file where the store's folder would go: nothing can be kept.
        let blocked = store.join("not_a_folder");
        std::fs::write(&blocked, b"x").unwrap();
        take_record::use_store_for_test(&blocked);
        let (capture, take) = capture_with_take("record_blocked");
        let block = take.parent().unwrap().to_path_buf();
        take_meta::write(&block, &take_meta::SessionMeta::new("s", 120)).unwrap();
        let err = delete_take_permanently(&take, &dirs(&capture)).unwrap_err();
        assert!(err.contains("Couldn't keep the record"), "{err}");
        assert!(
            block.join(take_meta::TAKE_FILE).is_file(),
            "nothing removed"
        );
        assert!(take.join("sound.wav").is_file(), "nothing removed");
    }

    #[test]
    fn the_capture_folder_session_and_block_are_refused() {
        let (capture, take) = capture_with_take("parents");
        let block = take.parent().unwrap().to_path_buf();
        let session = block.parent().unwrap().to_path_buf();
        for folder in [capture.path().to_path_buf(), session, block] {
            let err = check_take_folder(&folder, &dirs(&capture)).unwrap_err();
            assert!(
                err.contains("not deleted"),
                "{folder:?} was accepted: {err}"
            );
        }
    }

    #[test]
    fn a_take_outside_every_capture_folder_is_refused() {
        let (_capture, take) = capture_with_take("outside");
        let elsewhere = Scratch::new("take_delete_outside_other");
        let err = check_take_folder(&take, &dirs(&elsewhere)).unwrap_err();
        assert!(err.contains("isn't inside a Destinations folder"), "{err}");
        assert!(
            check_take_folder(&take, &[]).is_err(),
            "no capture folders at all"
        );
    }

    #[test]
    fn dot_dot_cannot_walk_a_path_into_a_capture_folder() {
        let (_capture, take) = capture_with_take("dotdot_take");
        let other = Scratch::new("take_delete_dotdot_capture");
        // Starts with the capture folder as text, resolves outside it.
        let sneaky = other
            .join("..")
            .join(take.strip_prefix(std::env::temp_dir()).unwrap());
        assert!(sneaky.starts_with(other.path()));
        let err = check_take_folder(&sneaky, &dirs(&other)).unwrap_err();
        assert!(err.contains("isn't inside a Destinations folder"), "{err}");
    }

    #[test]
    fn a_folder_with_no_captured_streams_is_refused() {
        let (capture, take) = capture_with_take("no_streams");
        std::fs::remove_dir_all(take.join("all")).unwrap();
        let err = check_take_folder(&take, &dirs(&capture)).unwrap_err();
        assert!(err.contains("isn't a take folder"), "{err}");
    }

    #[test]
    fn a_folder_holding_another_take_is_refused() {
        let (capture, take) = capture_with_take("nested");
        let inner = take.join("take0001");
        std::fs::create_dir_all(inner.join("all")).unwrap();
        std::fs::write(inner.join("sound.wav"), b"w").unwrap();
        std::fs::write(inner.join("all").join("00000.bmp"), b"b").unwrap();
        let err = check_take_folder(&take, &dirs(&capture)).unwrap_err();
        assert!(err.contains("holds other takes"), "{err}");
    }

    #[test]
    fn a_permanent_delete_removes_the_block_and_keeps_its_history_in_app_data() {
        let _records = records("permanent_whole");
        let (capture, take) = capture_with_take("permanent_whole");
        let block = take.parent().unwrap().to_path_buf();
        let meta = take_meta::SessionMeta::new("s", 120);
        take_meta::write(&block, &meta).unwrap();
        let plan = delete_take_permanently(&take, &dirs(&capture)).expect("a real take");
        assert!(plan.size_bytes > 7 + 3 + 3, "the history file was counted");
        assert!(!block.exists(), "the block folder is gone");
        assert_eq!(take_record::read(&block), Some(meta), "history kept");
    }

    #[test]
    fn deleting_a_take_removes_its_obs_state_and_keeps_the_history() {
        let _records = records("obs_state");
        let (capture, take) = capture_with_take("obs_state");
        let block = take.parent().unwrap().to_path_buf();
        take_meta::write(&block, &take_meta::SessionMeta::new("s", 120)).unwrap();
        std::fs::write(block.join(crate::obs::take_state::FILE), b"{}").unwrap();
        delete_take_permanently(&take, &dirs(&capture)).unwrap();
        assert!(!block.exists());
        assert!(take_record::read(&block).is_some(), "history kept");
    }

    /// The take file's partial, left by a crash mid-write, is Studio's own
    /// file: the block still goes whole.
    #[test]
    fn a_partial_take_file_does_not_keep_the_block() {
        let _records = records("partial");
        let (capture, take) = capture_with_take("partial");
        let block = take.parent().unwrap().to_path_buf();
        take_meta::write(&block, &take_meta::SessionMeta::new("s", 120)).unwrap();
        std::fs::write(block.join(take_meta::TAKE_FILE_PARTIAL), b"{\"form").unwrap();
        delete_take_permanently(&take, &dirs(&capture)).unwrap();
        assert!(!block.exists());
        assert_eq!(take_record::read(&block).map(|m| m.capture_fps), Some(120));
    }

    #[test]
    fn deleting_a_take_in_a_block_that_stays_removes_its_obs_state_and_keeps_the_file() {
        let (capture, take) = capture_with_take("obs_state_stays");
        let block = take.parent().unwrap().to_path_buf();
        take_meta::write(&block, &take_meta::SessionMeta::new("s", 120)).unwrap();
        std::fs::write(block.join(crate::obs::take_state::FILE), b"{}").unwrap();
        add_user_file(&block);
        delete_take_permanently(&take, &dirs(&capture)).unwrap();
        assert!(!take.exists());
        assert!(!block.join(crate::obs::take_state::FILE).exists());
        assert!(block.join(take_meta::TAKE_FILE).is_file(), "history kept");
    }

    #[test]
    fn a_permanent_delete_of_a_folder_holding_its_history_keeps_the_file() {
        let (capture, take) = capture_with_take("permanent_own_history");
        take_meta::write(&take, &take_meta::SessionMeta::new("s", 120)).unwrap();
        add_user_file(take.parent().unwrap());
        delete_take_permanently(&take, &dirs(&capture)).unwrap();
        let left: Vec<_> = std::fs::read_dir(&take)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(left, vec![std::ffi::OsString::from(take_meta::TAKE_FILE)]);
    }

    /// The permanent delete runs the same check as the Recycle Bin one, and a
    /// refused folder is left exactly as it was.
    #[test]
    fn a_permanent_delete_refuses_what_the_check_refuses() {
        let (capture, take) = capture_with_take("permanent_refused");
        let block = take.parent().unwrap().to_path_buf();
        let session = block.parent().unwrap().to_path_buf();
        for folder in [capture.path().to_path_buf(), session, block.clone()] {
            let err = delete_take_permanently(&folder, &dirs(&capture)).unwrap_err();
            assert!(
                err.contains("not deleted"),
                "{folder:?} was accepted: {err}"
            );
        }
        let elsewhere = Scratch::new("take_delete_permanent_elsewhere");
        assert!(
            delete_take_permanently(&take, &dirs(&elsewhere))
                .unwrap_err()
                .contains("isn't inside a Destinations folder")
        );
        assert!(delete_take_permanently(&take, &[]).is_err());
        let relative = PathBuf::from("session").join("block").join("take0000");
        assert!(
            delete_take_permanently(&relative, &dirs(&capture))
                .unwrap_err()
                .contains("isn't a full path")
        );
        assert!(
            delete_take_permanently(&take.join("sound.wav"), &dirs(&capture))
                .unwrap_err()
                .contains("isn't a folder")
        );
        let inner = take.join("take0001");
        std::fs::create_dir_all(inner.join("all")).unwrap();
        std::fs::write(inner.join("sound.wav"), b"w").unwrap();
        std::fs::write(inner.join("all").join("00000.bmp"), b"b").unwrap();
        assert!(
            delete_take_permanently(&take, &dirs(&capture))
                .unwrap_err()
                .contains("holds other takes")
        );
        assert!(
            take.join("all").join("00000.bmp").is_file(),
            "nothing removed"
        );
        assert!(take.join("sound.wav").is_file(), "nothing removed");
    }

    #[test]
    fn a_permanent_delete_refuses_a_folder_with_no_streams() {
        let (capture, take) = capture_with_take("permanent_no_streams");
        std::fs::remove_dir_all(take.join("all")).unwrap();
        let err = delete_take_permanently(&take, &dirs(&capture)).unwrap_err();
        assert!(err.contains("isn't a take folder"), "{err}");
        assert!(take.join("sound.wav").is_file(), "nothing removed");
    }

    #[test]
    fn relative_missing_and_file_paths_are_refused() {
        let (capture, take) = capture_with_take("bad_paths");
        let relative = PathBuf::from("session").join("block").join("take0000");
        assert!(
            check_take_folder(&relative, &dirs(&capture))
                .unwrap_err()
                .contains("isn't a full path")
        );
        assert!(
            check_take_folder(&take.join("missing"), &dirs(&capture))
                .unwrap_err()
                .contains("can't be read")
        );
        assert!(
            check_take_folder(&take.join("sound.wav"), &dirs(&capture))
                .unwrap_err()
                .contains("isn't a folder")
        );
    }
}
