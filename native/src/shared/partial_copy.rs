//! A file written beside its final name and moved there once it is whole, so a
//! cancel, a full drive or a crash never leaves half a demo under a demo's
//! name. Shared by the copies of Google Drive demos (`local_copies.rs`, #1993)
//! and the Demo Auditor's backups (`demo_backup`, #1331).

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Bytes read and written at a time; the cancel flag is checked between them.
pub(crate) const CHUNK_BYTES: usize = 1024 * 1024;

/// How a copy being written ends its name, after the demo's own name and the
/// id of the process writing it.
pub(crate) const PARTIAL_SUFFIX: &str = ".dodstudio-part";

/// A partial copy untouched for this long is nobody's any more: Studio ended
/// while it was writing it.
const PARTIAL_LEFT_BEHIND: Duration = Duration::from_secs(60 * 60);

/// Removes partial copies a Studio that ended mid-copy left in `folder`.
pub(crate) fn remove_left_behind(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        // The name first: the folder can hold thousands of demos, and the
        // name costs no read of the disk.
        if !entry
            .file_name()
            .to_string_lossy()
            .ends_with(PARTIAL_SUFFIX)
        {
            continue;
        }
        let untouched = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| SystemTime::now().duration_since(at).ok());
        if untouched.is_some_and(|age| age > PARTIAL_LEFT_BEHIND) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// A path as Windows compares it: either slash, any case.
pub(crate) fn path_key(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

pub(crate) fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The names a demo's copy can have, in order: its own, then `name (2).dem`,
/// `name (3).dem` and so on.
pub(crate) fn names_for(demo: &Path) -> impl Iterator<Item = String> {
    let own = file_name_of(demo);
    let stem = demo
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ending = own[stem.len()..].to_string();
    std::iter::once(own).chain((2..).map(move |n: u32| format!("{stem} ({n}){ending}")))
}

/// A demo's size and modified time: the same before and after a copy when
/// nobody wrote to it meanwhile.
pub(crate) fn stamp_of(path: &Path) -> io::Result<(u64, Option<SystemTime>)> {
    let meta = fs::metadata(path)?;
    Ok((meta.len(), meta.modified().ok()))
}

/// A copy not yet under its own name. Removed when dropped; once moved to its
/// name there is nothing left to remove.
pub(crate) struct PartialCopy {
    /// Open until the copy has its name and its date.
    pub(crate) file: File,
    pub(crate) path: PathBuf,
    /// The original's date.
    pub(crate) modified: Option<SystemTime>,
}

impl PartialCopy {
    /// Gives the copy its original's date, which Studio shows as the demo's.
    /// Once it has its own name: a partial copy with an old date looks left
    /// behind to another Studio ([`remove_left_behind`]).
    pub(crate) fn keep_date(&self) {
        if let Some(modified) = self.modified {
            // A copy with today's date plays all the same.
            let _ = self.file.set_modified(modified);
        }
    }
}

impl Drop for PartialCopy {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
