//! Tidy Take Folders (#1527): a one-off clean-up of the take folders older
//! Studio versions left holding nothing but `dodstudio_take.json`.
//!
//! Before #1615, deleting a take's frames left its block folder behind with
//! only that file in it (273 of 276 take folders on one capture drive). Delete
//! Take now removes the whole folder and keeps the record in app data
//! (`take_record`); this does the same for the folders already left: each
//! one's record is kept in app data, its file deleted, the folder removed, and
//! a session folder that leaves empty goes too.
//!
//! What may go is narrow on purpose: a real folder strictly inside the folder
//! the user picked, holding exactly one entry, a `dodstudio_take.json` this
//! build can read. A folder holding anything else is never touched; one whose
//! file or folder is read-only, whose file can't be read, or whose record
//! would replace another take's is left alone and listed, so the user sees
//! why. Never a Destinations folder (under any spelling), never the picked
//! folder itself, never the Recycle Bin or System Volume Information.
//!
//! Two steps, so the confirm can show what will happen first:
//! `find_json_only_folders` only reads; `tidy_folders` checks each folder
//! again right before it acts, since the disk may have changed since.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::take_delete::{Tidied, is_link, remove_emptied_folder, strictly_inside};
use super::take_meta::{self, SessionMeta, TAKE_FILE};
use super::take_record;
use crate::messages::take_tidy as msg;

/// Folders a pick of a drive root must never walk into: what the user sent
/// to the Recycle Bin, and Windows' own (unlistable) restore-point folder.
const SYSTEM_FOLDERS: [&str; 2] = ["$RECYCLE.BIN", "System Volume Information"];

/// Why a folder was left alone, or why tidying it failed.
#[derive(Debug)]
pub enum TidyError {
    /// The picked folder isn't a full path.
    NotAFullPath(PathBuf),
    /// The picked folder isn't a real folder that can be listed.
    NotAFolder(PathBuf),
    /// The picked folder is a link or junction: the user picks the folder it
    /// points to instead.
    IsALink(PathBuf),
    /// A folder to tidy isn't strictly inside the picked folder, is a link,
    /// or is a Destinations folder.
    OutsideRoot { folder: PathBuf, root: PathBuf },
    /// The folder holds something besides its `dodstudio_take.json` now.
    NoLongerJsonOnly(PathBuf),
    /// Its `dodstudio_take.json`, or the folder, is read-only: someone marked
    /// it so, and Studio never flips that.
    ReadOnly(PathBuf),
    /// Its `dodstudio_take.json` isn't one this build can read, so no record
    /// could hold what it says.
    Unreadable(PathBuf),
    /// The folder can't be listed.
    CantBeListed(PathBuf),
    /// Its record would replace a different one kept for the same block (two
    /// `take*` folders in one block, or a block's own file after its
    /// `take0000`'s): one history would be deleted with no copy kept.
    RecordConflict(PathBuf),
    /// The record couldn't be written to app data; nothing was removed.
    KeepRecord {
        folder: PathBuf,
        source: std::io::Error,
    },
    /// The record was written but didn't read back the same; nothing was
    /// removed.
    RecordNotReadBack(PathBuf),
    /// The record is kept but the file couldn't be deleted (open in another
    /// program, say); the folder stays as it was.
    RemoveFile {
        folder: PathBuf,
        source: std::io::Error,
    },
    /// The file went but the folder couldn't (something appeared in it). The
    /// kept record answers for it (`take_record::read_for_take`).
    RemoveFolder {
        folder: PathBuf,
        source: std::io::Error,
    },
    /// The look was cancelled.
    Cancelled,
}

impl std::fmt::Display for TidyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::NotAFullPath(folder) => msg::not_a_full_path(folder.display()),
            Self::NotAFolder(folder) => msg::not_a_folder(folder.display()),
            Self::IsALink(folder) => msg::is_a_link(folder.display()),
            Self::OutsideRoot { folder, root } => {
                msg::outside_the_picked_folder(folder.display(), root.display())
            }
            Self::NoLongerJsonOnly(folder) => msg::no_longer_json_only(folder.display()),
            Self::ReadOnly(folder) => msg::read_only(folder.display()),
            Self::Unreadable(folder) => msg::unreadable(folder.display()),
            Self::CantBeListed(folder) => msg::cant_be_listed(folder.display()),
            Self::RecordConflict(folder) => msg::record_conflict(folder.display()),
            Self::KeepRecord { folder, source } => {
                msg::could_not_keep_record(folder.display(), source)
            }
            Self::RecordNotReadBack(folder) => msg::record_not_read_back(folder.display()),
            Self::RemoveFile { folder, source } => {
                msg::could_not_remove_file(folder.display(), source)
            }
            Self::RemoveFolder { folder, source } => {
                msg::could_not_remove_folder(folder.display(), source)
            }
            Self::Cancelled => msg::CANCELLED.to_string(),
        };
        f.write_str(&text)
    }
}

impl std::error::Error for TidyError {}

/// What `find_json_only_folders` found under the picked folder.
#[derive(Debug, Default)]
pub struct TidyPlan {
    /// Folders holding only a readable `dodstudio_take.json`: these would go.
    pub folders: Vec<PathBuf>,
    /// Folders that hold only the file but are left alone, and folders that
    /// couldn't be looked in, each with why.
    pub left_alone: Vec<TidyError>,
    /// How many folders were looked in, the picked one included.
    pub folders_checked: usize,
}

/// What `tidy_folders` did.
#[derive(Debug, Default)]
pub struct TidyRun {
    /// Folders removed, records kept, and emptied session folders (and a
    /// `take0000`'s emptied block folder) removed.
    pub tidied: Tidied,
    /// Each folder that wasn't tidied, with why.
    pub failed: Vec<TidyError>,
}

/// Walks `root` (links and junctions are never followed, the Recycle Bin and
/// System Volume Information never entered) and lists every folder strictly
/// inside it that holds only `dodstudio_take.json` and may go. Reads only.
/// `protected` (the Destinations folders) are never listed to go.
/// `on_checked` is called with the running count of folders looked in;
/// `cancel` is checked before each folder.
///
/// Fails when `root` isn't a full path to a real folder that can be listed,
/// or with `Cancelled`; a folder below it that can't be listed goes in
/// `left_alone`.
pub fn find_json_only_folders(
    root: &Path,
    protected: &[PathBuf],
    cancel: &AtomicBool,
    mut on_checked: impl FnMut(usize),
) -> Result<TidyPlan, TidyError> {
    check_root(root)?;
    let mut plan = TidyPlan::default();
    let mut found: Vec<(PathBuf, SessionMeta)> = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            return Err(TidyError::Cancelled);
        }
        plan.folders_checked += 1;
        on_checked(plan.folders_checked);
        let listing = match list(&dir) {
            Ok(listing) => listing,
            Err(_) if dir == root => return Err(TidyError::NotAFolder(dir)),
            Err(_) => {
                plan.left_alone.push(TidyError::CantBeListed(dir));
                continue;
            }
        };
        if let Some(file) = &listing.only_take_file
            && dir != root
            && !is_protected(&dir, protected)
        {
            match check_may_go(&dir, root).and_then(|()| read_take_file(&dir, file)) {
                Ok((meta, _)) => found.push((dir.clone(), meta)),
                Err(why) => plan.left_alone.push(why),
            }
        }
        stack.extend(listing.subfolders);
    }
    let (folders, conflicts) = split_off_record_conflicts(found);
    plan.folders = folders;
    plan.left_alone.extend(conflicts);
    plan.folders.sort();
    Ok(plan)
}

/// The picked folder must be a full path to a real folder.
fn check_root(root: &Path) -> Result<(), TidyError> {
    if !root.is_absolute() {
        return Err(TidyError::NotAFullPath(root.to_path_buf()));
    }
    if std::fs::symlink_metadata(root).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(TidyError::IsALink(root.to_path_buf()));
    }
    if !root.is_dir() {
        return Err(TidyError::NotAFolder(root.to_path_buf()));
    }
    Ok(())
}

/// The found folders whose record can be kept, and a `RecordConflict` for
/// each one whose record would share a block with another found folder, or
/// replace a different record already kept for its block.
fn split_off_record_conflicts(
    found: Vec<(PathBuf, SessionMeta)>,
) -> (Vec<PathBuf>, Vec<TidyError>) {
    let mut per_block: HashMap<String, usize> = HashMap::new();
    for (folder, _) in &found {
        *per_block.entry(block_key(folder)).or_default() += 1;
    }
    let mut folders = Vec::new();
    let mut conflicts = Vec::new();
    for (folder, meta) in found {
        let shared = per_block.get(&block_key(&folder)).is_some_and(|&n| n > 1);
        if shared || replaces_another_record(&folder, &meta) {
            conflicts.push(TidyError::RecordConflict(folder));
        } else {
            folders.push(folder);
        }
    }
    (folders, conflicts)
}

/// The block a folder's record is kept under, spelled as records key it.
fn block_key(folder: &Path) -> String {
    let block = take_record::block_folder_of(folder).unwrap_or(folder);
    block.to_string_lossy().replace('\\', "/").to_lowercase()
}

/// Whether a record already kept for `folder`'s block says something other
/// than `meta`. A rerun after a delete that failed keeps the same record, so
/// it never conflicts with itself.
fn replaces_another_record(folder: &Path, meta: &SessionMeta) -> bool {
    let block = take_record::block_folder_of(folder).unwrap_or(folder);
    take_record::read(block).is_some_and(|kept| kept != *meta)
}

/// Tidies each of `folders` (from `find_json_only_folders` over the same
/// `root`), checking each again first, then removes each session folder that
/// leaves empty. `in_use` is asked about an emptied session folder before it
/// goes: a capture batch may still write into it. `on_done` is called with
/// how many folders are done. One folder failing doesn't stop the others.
pub fn tidy_folders(
    folders: &[PathBuf],
    root: &Path,
    protected: &[PathBuf],
    mut in_use: impl FnMut(&Path) -> bool,
    mut on_done: impl FnMut(usize),
) -> TidyRun {
    let mut run = TidyRun::default();
    let mut emptied: Vec<PathBuf> = Vec::new();
    for (i, folder) in folders.iter().enumerate() {
        match tidy_folder(folder, root, protected) {
            Ok(()) => {
                run.tidied.folders_removed += 1;
                run.tidied.records_kept += 1;
                for parent in parents_to_remove(folder, root, protected) {
                    if !emptied.iter().any(|p| take_record::same_folder(p, &parent)) {
                        emptied.push(parent);
                    }
                }
            }
            Err(why) => {
                // The record is written and read back before the file goes,
                // so a folder whose file or folder couldn't be removed still
                // kept one.
                if matches!(
                    why,
                    TidyError::RemoveFile { .. } | TidyError::RemoveFolder { .. }
                ) {
                    run.tidied.records_kept += 1;
                }
                run.failed.push(why);
            }
        }
        on_done(i + 1);
    }
    // Deepest first, so a block emptied by its `take0000` going is gone
    // before its session folder is looked at.
    emptied.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for parent in emptied {
        if remove_emptied_folder(&parent, &mut in_use) {
            run.tidied.sessions_removed += 1;
        }
    }
    run
}

/// Keeps the record of one folder holding only `dodstudio_take.json`, reads
/// it back, then deletes the file and the folder. Checked again here, under
/// the history lock so no render history write slips in between the read and
/// the delete.
fn tidy_folder(folder: &Path, root: &Path, protected: &[PathBuf]) -> Result<(), TidyError> {
    if is_protected(folder, protected) {
        return Err(TidyError::OutsideRoot {
            folder: folder.to_path_buf(),
            root: root.to_path_buf(),
        });
    }
    check_may_go(folder, root)?;
    take_meta::with_history_lock(|| {
        let listing = list(folder).map_err(|_| TidyError::CantBeListed(folder.to_path_buf()))?;
        let Some(file) = listing.only_take_file else {
            return Err(TidyError::NoLongerJsonOnly(folder.to_path_buf()));
        };
        let (meta, original) = read_take_file(folder, &file)?;
        if replaces_another_record(folder, &meta) {
            return Err(TidyError::RecordConflict(folder.to_path_buf()));
        }
        // Keyed as every reader asks: a `take0000`'s record is its block's.
        let block = take_record::block_folder_of(folder).unwrap_or(folder);
        take_record::keep_file(block, &meta, original).map_err(|source| TidyError::KeepRecord {
            folder: folder.to_path_buf(),
            source,
        })?;
        if take_record::read(block).as_ref() != Some(&meta) {
            return Err(TidyError::RecordNotReadBack(folder.to_path_buf()));
        }
        std::fs::remove_file(&file).map_err(|source| TidyError::RemoveFile {
            folder: folder.to_path_buf(),
            source,
        })
    })?;
    std::fs::remove_dir(folder).map_err(|source| TidyError::RemoveFolder {
        folder: folder.to_path_buf(),
        source,
    })
}

/// The one rule the look and the tidy share for where a folder may go from:
/// a real folder strictly inside the picked folder.
fn check_may_go(folder: &Path, root: &Path) -> Result<(), TidyError> {
    if is_link(folder) || !strictly_inside(folder, &[root.to_path_buf()]) {
        return Err(TidyError::OutsideRoot {
            folder: folder.to_path_buf(),
            root: root.to_path_buf(),
        });
    }
    Ok(())
}

/// The folders above a tidied one that may go once empty: its session
/// folder, and for a `take0000` its block folder first. Each only while
/// strictly inside the picked folder, a real folder, and not a Destinations
/// folder; the first that isn't stops the climb.
fn parents_to_remove(folder: &Path, root: &Path, protected: &[PathBuf]) -> Vec<PathBuf> {
    let block = take_record::block_folder_of(folder).unwrap_or(folder);
    let mut climb: Vec<&Path> = Vec::new();
    if block != folder {
        climb.push(block);
    }
    climb.extend(block.parent());
    climb
        .into_iter()
        .take_while(|parent| check_may_go(parent, root).is_ok() && !is_protected(parent, protected))
        .map(Path::to_path_buf)
        .collect()
}

/// Whether `folder` is one of the Destinations folders, by its spelling or
/// by where it resolves (a junction, a mapped letter, an 8.3 name).
fn is_protected(folder: &Path, protected: &[PathBuf]) -> bool {
    if protected
        .iter()
        .any(|p| take_record::same_folder(p, folder))
    {
        return true;
    }
    let Ok(canonical) = folder.canonicalize() else {
        return false;
    };
    protected
        .iter()
        .filter_map(|p| p.canonicalize().ok())
        .any(|p| p == canonical)
}

/// One folder's entries, as far as tidying cares.
struct Listing {
    /// Real subfolders, links, junctions and the system folders left out.
    subfolders: Vec<PathBuf>,
    /// The folder's `dodstudio_take.json`, when that regular file is the
    /// only entry in it.
    only_take_file: Option<PathBuf>,
}

fn list(dir: &Path) -> std::io::Result<Listing> {
    let mut subfolders = Vec::new();
    let mut entries = 0usize;
    let mut take_file = None;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        entries += 1;
        let file_type = entry.file_type()?;
        let name = entry.file_name();
        if file_type.is_dir() && !file_type.is_symlink() {
            let is_system = SYSTEM_FOLDERS.iter().any(|s| name.eq_ignore_ascii_case(s));
            if !is_system {
                subfolders.push(entry.path());
            }
        } else if file_type.is_file() && name.eq_ignore_ascii_case(TAKE_FILE) {
            take_file = Some(entry.path());
        }
    }
    Ok(Listing {
        subfolders,
        only_take_file: take_file.filter(|_| entries == 1),
    })
}

/// What `folder`'s `dodstudio_take.json` (at `file`) says, parsed and as its
/// own JSON, when it can be kept as a record and then deleted: neither the
/// file nor the folder read-only, and readable by this build.
fn read_take_file(
    folder: &Path,
    file: &Path,
) -> Result<(SessionMeta, serde_json::Value), TidyError> {
    let unreadable = || TidyError::Unreadable(folder.to_path_buf());
    let read_only = |path: &Path| std::fs::metadata(path).map(|m| m.permissions().readonly());
    if read_only(file).map_err(|_| unreadable())? || read_only(folder).unwrap_or(true) {
        return Err(TidyError::ReadOnly(folder.to_path_buf()));
    }
    let meta = match take_meta::read_exact(&[folder]) {
        Ok(Some(meta)) => meta,
        _ => return Err(unreadable()),
    };
    let original = std::fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or_else(unreadable)?;
    Ok((meta, original))
}

#[cfg(test)]
#[path = "take_tidy_tests.rs"]
mod tests;
