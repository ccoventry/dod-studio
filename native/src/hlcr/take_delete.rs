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

use crate::hlcr::take_meta::{self, SessionMeta};
use crate::hlcr::{scanner, take_record};
use crate::shared::paths::take_key;
use crate::sys::file_in_use::{IN_USE_PAUSE, IN_USE_TRIES, retry_while_in_use};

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
/// `take0000`, so a `take0000` also takes the block's copy.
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
        && let Some(state) = take_folder
            .parent()
            .map(|block| block.join(crate::obs::take_state::FILE))
            .filter(|state| state.is_file())
    {
        list.push(state);
    }
    Ok(list)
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
    keep_record(deletion)?;
    let mut pending = deletion.recycle.clone();
    let mut tries = 1;
    loop {
        let outcome = crate::sys::recycle_bin::recycle(pending.clone(), |_| {});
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
                errors.join("; "),
            ));
        }
        tries += 1;
        std::thread::sleep(IN_USE_PAUSE);
        pending = failed;
    }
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
    remove_leaving_a_take_if_stopped(&plan.recycle)
        .map_err(|(path, e)| crate::messages::take_delete::could_not_delete(path.display(), e))?;
    Ok(plan)
}

/// The first frame of a frame sequence: what makes a folder a stream to the
/// scanner, and so the folder above it a take.
const FIRST_FRAME: &str = "00000.bmp";

/// Removes everything in `paths` for good (`TakeDeletion::recycle`: a take's
/// block folder, its take folder, or that one's entries), so that a file
/// another program holds, which stops it partway, leaves a take: the scan
/// lists it, its history and rate still hold, and it can be deleted again.
/// The files go in `removal_turn`'s order, each folder from its last file
/// back, so the frames left are the clip's start with no gap and `all`
/// outlasts the HUD streams. A block's `dodstudio_take.json` goes last, so
/// a retry keeps a record of the real file, not a blank one. Links are
/// removed as links, never followed. Fails with the path that couldn't go.
fn remove_leaving_a_take_if_stopped(paths: &[PathBuf]) -> Result<(), (PathBuf, std::io::Error)> {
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
            } else if entry.file_type().is_symlink()
                || !entry.file_name().eq_ignore_ascii_case(take_meta::TAKE_FILE)
            {
                files.push(entry.into_path());
            }
        }
    }
    files.sort_by(|a, b| removal_turn(a).cmp(&removal_turn(b)).then(b.cmp(a)));
    for file in files {
        remove_path(&file).map_err(|e| (file, e))?;
    }
    for folder in folders {
        // One still holding a take file can't go yet: that goes last, below.
        let _ = std::fs::remove_dir(folder);
    }
    for path in paths {
        remove_path(path).map_err(|e| (path.clone(), e))?;
    }
    Ok(())
}

/// Which turn a take's file goes in: its pictures and all else first, then
/// the sound, while every stream still has the first frame it is known by,
/// then those frames, then Studio's own files. A video goes with the
/// pictures: it is the bulk of its take, and one that stays keeps its sound.
fn removal_turn(file: &Path) -> u8 {
    let name = file.file_name().unwrap_or_default();
    if take_meta::is_metadata(name) {
        3
    } else if name.eq_ignore_ascii_case(FIRST_FRAME) {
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
    if HELD.with(|held| held.borrow().as_deref() == Some(path)) {
        return Err(std::io::Error::other("held open for a test"));
    }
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
            error: None,
        };
        take_meta::write(
            &block,
            &take_meta::SessionMeta {
                renders: vec![attempt],
                ..take_meta::SessionMeta::new("s", 120)
            },
        )
        .unwrap();
        let plan = plan_take_deletion(&take, &dirs(&capture)).unwrap();
        take_meta::record_render_end(
            &take,
            7,
            "all",
            take_meta::RenderOutcome::Finished,
            "D:/out.mp4",
            None,
            None,
        )
        .unwrap();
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
        delete_take_permanently(&take, &dirs(&capture)).expect("what is left is still a take");
        assert!(!block.exists());
    }

    /// Runs a permanent delete that stops at `held`, checks it said so, and
    /// lets the file go again.
    fn delete_stopped_at(held: &Path, take: &Path, capture: &Scratch) {
        HELD.with(|h| *h.borrow_mut() = Some(held.to_path_buf()));
        let stopped = delete_take_permanently(take, &dirs(capture));
        HELD.with(|h| *h.borrow_mut() = None);
        assert!(stopped.is_err(), "{stopped:?}");
    }

    /// Adds HLAE's separate HUD streams, and frames to every stream.
    fn add_hud_and_frames(take: &Path) {
        for stream in ["all", "hudalpha", "hudcolor"] {
            std::fs::create_dir_all(take.join(stream)).unwrap();
            for frame in 0..20 {
                std::fs::write(take.join(stream).join(format!("{frame:05}.bmp")), b"b").unwrap();
            }
        }
    }

    fn frames_left(stream: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(stream)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// Whichever file stops it, what is left is a take with every stream it
    /// had, so its rows still match its history and it can be deleted again.
    #[test]
    fn a_delete_stopped_by_any_frame_leaves_a_take_that_can_be_deleted_again() {
        let _records = records("stopped");
        for held in [
            "all/00010.bmp",
            "all/00019.bmp",
            "hudalpha/00010.bmp",
            "hudcolor/00001.bmp",
            "sound.wav",
        ] {
            let (capture, take) = capture_with_take("stopped");
            add_hud_and_frames(&take);
            let block = take.parent().unwrap().to_path_buf();
            take_meta::write(&block, &take_meta::SessionMeta::new("s", 120)).unwrap();
            delete_stopped_at(&take.join(held), &take, &capture);
            let mut streams = crate::hlcr::take_cleanup::streams_on_disk(&take);
            streams.sort();
            assert_eq!(streams, ["all", "hud:hudcolor"], "stopped at {held}");
            let again = delete_take_permanently(&take, &dirs(&capture));
            assert!(again.is_ok(), "stopped at {held}: {again:?}");
            assert!(!block.exists(), "stopped at {held}");
        }
    }

    /// A stream's first frame goes with the last few files. Held, it leaves
    /// a take too, if not every stream of it.
    #[test]
    fn a_delete_stopped_by_a_first_frame_can_be_done_again() {
        let _records = records("stopped_first");
        for stream in ["all", "hudalpha", "hudcolor"] {
            let (capture, take) = capture_with_take("stopped_first");
            add_hud_and_frames(&take);
            let block = take.parent().unwrap().to_path_buf();
            delete_stopped_at(&take.join(stream).join("00000.bmp"), &take, &capture);
            assert_eq!(frames_left(&take.join(stream)), ["00000.bmp"]);
            delete_take_permanently(&take, &dirs(&capture)).expect("a take still");
            assert!(!block.exists());
        }
    }

    /// The same for a take whose block folder stays (a file of the user's is
    /// in it).
    #[test]
    fn a_stopped_delete_in_a_block_that_stays_leaves_a_take_too() {
        let (capture, take) = capture_with_take("stopped_stays");
        add_hud_and_frames(&take);
        let block = take.parent().unwrap().to_path_buf();
        add_user_file(&block);
        delete_stopped_at(&take.join("all").join("00010.bmp"), &take, &capture);
        delete_take_permanently(&take, &dirs(&capture)).expect("a take still");
        assert!(!take.exists());
        assert_eq!(frames_left(&block), ["notes.txt"]);
    }

    /// Frames go from the last one back, so the ones left are the clip's
    /// start with no gap: a render of them doesn't stop at a missing frame.
    #[test]
    fn the_frames_a_stopped_delete_leaves_have_no_gap() {
        let (capture, take) = capture_with_take("no_gap");
        add_hud_and_frames(&take);
        delete_stopped_at(&take.join("all").join("00002.bmp"), &take, &capture);
        assert_eq!(
            frames_left(&take.join("all")),
            ["00000.bmp", "00001.bmp", "00002.bmp"]
        );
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

    /// A direct-to-video take: a held picture leaves it with its sound.
    #[test]
    fn a_delete_stopped_by_the_video_keeps_the_sound() {
        let _records = records("stopped_video");
        let (capture, take) = capture_with_take("stopped_video");
        std::fs::remove_dir_all(take.join("all")).unwrap();
        for stream in ["all", "hudalpha", "hudcolor"] {
            std::fs::create_dir_all(take.join(stream)).unwrap();
            std::fs::write(take.join(stream).join("video.avi"), b"avi").unwrap();
        }
        delete_stopped_at(&take.join("all").join("video.avi"), &take, &capture);
        assert!(take.join("sound.wav").is_file());
        assert_eq!(crate::hlcr::take_cleanup::streams_on_disk(&take), ["all"]);
        delete_take_permanently(&take, &dirs(&capture)).expect("a take still");
        assert!(!take.exists());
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
