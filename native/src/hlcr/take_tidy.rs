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
//! file is read-only or can't be read is left alone and listed, so the user
//! sees why. Never a Destinations folder, never the picked folder itself.
//!
//! Two steps, so the confirm can show what will happen first:
//! `find_json_only_folders` only reads; `tidy_folders` checks each folder
//! again right before it acts, since the disk may have changed since.

use std::path::{Path, PathBuf};

use super::take_delete::{
    Tidied, is_a_capture_dir, is_link, remove_emptied_folder, strictly_inside,
};
use super::take_meta::{self, SessionMeta, TAKE_FILE};
use super::take_record;
use crate::messages::take_tidy as msg;

/// Why a folder was left alone, or why tidying it failed.
#[derive(Debug)]
pub enum TidyError {
    /// The picked folder isn't a full path.
    NotAFullPath(PathBuf),
    /// The picked folder isn't a real folder that can be listed.
    NotAFolder(PathBuf),
    /// A folder to tidy isn't strictly inside the picked folder, is a link,
    /// or is a Destinations folder.
    OutsideRoot { folder: PathBuf, root: PathBuf },
    /// The folder holds something besides its `dodstudio_take.json` now.
    NoLongerJsonOnly(PathBuf),
    /// Its `dodstudio_take.json` is read-only: someone marked it so, and
    /// Studio never flips that.
    ReadOnly(PathBuf),
    /// Its `dodstudio_take.json` isn't one this build can read, so no record
    /// could hold what it says.
    Unreadable(PathBuf),
    /// The folder can't be listed.
    CantBeListed(PathBuf),
    /// The record couldn't be written to app data; nothing was removed.
    KeepRecord {
        folder: PathBuf,
        source: std::io::Error,
    },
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
}

impl std::fmt::Display for TidyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::NotAFullPath(folder) => msg::not_a_full_path(folder.display()),
            Self::NotAFolder(folder) => msg::not_a_folder(folder.display()),
            Self::OutsideRoot { folder, root } => {
                msg::outside_the_picked_folder(folder.display(), root.display())
            }
            Self::NoLongerJsonOnly(folder) => msg::no_longer_json_only(folder.display()),
            Self::ReadOnly(folder) => msg::read_only(folder.display()),
            Self::Unreadable(folder) => msg::unreadable(folder.display()),
            Self::CantBeListed(folder) => msg::cant_be_listed(folder.display()),
            Self::KeepRecord { folder, source } => {
                msg::could_not_keep_record(folder.display(), source)
            }
            Self::RemoveFile { folder, source } => {
                msg::could_not_remove_file(folder.display(), source)
            }
            Self::RemoveFolder { folder, source } => {
                msg::could_not_remove_folder(folder.display(), source)
            }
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

/// Walks `root` (links and junctions are never followed) and lists every
/// folder strictly inside it that holds only `dodstudio_take.json`. Reads
/// only. `protected` (the Destinations folders) are never listed to go.
/// `on_checked` is called with the running count of folders looked in.
///
/// Fails only when `root` itself isn't a full path to a folder that can be
/// listed; a folder below it that can't be listed goes in `left_alone`.
pub fn find_json_only_folders(
    root: &Path,
    protected: &[PathBuf],
    mut on_checked: impl FnMut(usize),
) -> Result<TidyPlan, TidyError> {
    if !root.is_absolute() {
        return Err(TidyError::NotAFullPath(root.to_path_buf()));
    }
    if is_link(root) || !root.is_dir() {
        return Err(TidyError::NotAFolder(root.to_path_buf()));
    }
    let mut plan = TidyPlan::default();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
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
        let may_go = dir != root && !is_protected(&dir, protected);
        if let (true, Some(file)) = (may_go, &listing.only_take_file) {
            match read_take_file(&dir, file) {
                Ok(_) => plan.folders.push(dir.clone()),
                Err(why) => plan.left_alone.push(why),
            }
        }
        stack.extend(listing.subfolders);
    }
    plan.folders.sort();
    Ok(plan)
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
                // The record is written before the file goes, so a folder
                // whose file or folder couldn't be removed still kept one.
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

/// Keeps the record of one folder holding only `dodstudio_take.json`, then
/// deletes the file and the folder. Checked again here, under the history
/// lock so no render history write slips in between the read and the delete.
pub fn tidy_folder(folder: &Path, root: &Path, protected: &[PathBuf]) -> Result<(), TidyError> {
    if is_link(folder)
        || !strictly_inside(folder, &[root.to_path_buf()])
        || is_protected(folder, protected)
    {
        return Err(TidyError::OutsideRoot {
            folder: folder.to_path_buf(),
            root: root.to_path_buf(),
        });
    }
    take_meta::with_history_lock(|| {
        let listing = list(folder).map_err(|_| TidyError::CantBeListed(folder.to_path_buf()))?;
        let Some(file) = listing.only_take_file else {
            return Err(TidyError::NoLongerJsonOnly(folder.to_path_buf()));
        };
        let meta = read_take_file(folder, &file)?;
        // Keyed as every reader asks: a `take0000`'s record is its block's.
        let block = take_record::block_folder_of(folder).unwrap_or(folder);
        take_record::keep(block, &meta).map_err(|source| TidyError::KeepRecord {
            folder: folder.to_path_buf(),
            source,
        })?;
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
        .take_while(|parent| {
            !is_link(parent)
                && strictly_inside(parent, &[root.to_path_buf()])
                && !is_a_capture_dir(parent, protected)
        })
        .map(Path::to_path_buf)
        .collect()
}

fn is_protected(folder: &Path, protected: &[PathBuf]) -> bool {
    protected
        .iter()
        .any(|p| take_record::same_folder(p, folder))
}

/// One folder's entries, as far as tidying cares.
struct Listing {
    /// Real subfolders, links and junctions left out.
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
        if file_type.is_dir() && !file_type.is_symlink() {
            subfolders.push(entry.path());
        } else if file_type.is_file() && entry.file_name().eq_ignore_ascii_case(TAKE_FILE) {
            take_file = Some(entry.path());
        }
    }
    Ok(Listing {
        subfolders,
        only_take_file: take_file.filter(|_| entries == 1),
    })
}

/// What `folder`'s `dodstudio_take.json` (at `file`) says, when it can be
/// kept as a record and then deleted: not read-only, and readable by this
/// build.
fn read_take_file(folder: &Path, file: &Path) -> Result<SessionMeta, TidyError> {
    let read_only = std::fs::metadata(file)
        .map(|m| m.permissions().readonly())
        .map_err(|_| TidyError::Unreadable(folder.to_path_buf()))?;
    if read_only {
        return Err(TidyError::ReadOnly(folder.to_path_buf()));
    }
    match take_meta::read_exact(&[folder]) {
        Ok(Some(meta)) => Ok(meta),
        _ => Err(TidyError::Unreadable(folder.to_path_buf())),
    }
}

#[cfg(test)]
#[path = "take_tidy_tests.rs"]
mod tests;
