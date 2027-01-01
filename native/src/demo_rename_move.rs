//! The move of one file in a rename (`demo_rename.rs`): it takes the analyzer
//! cache entry along and never replaces another file.

use std::path::Path;

use super::{NotDone, Retry, retry_of};

/// Renames `from` to `to`, moving its analyzer cache entry with it. Never
/// replaces a file: one that took the name since [`refusal`] looked is found
/// by the move itself.
pub(super) fn move_with_cache(from: &Path, to: &Path) -> std::io::Result<()> {
    let old_cache = crate::analyzer_cache_path(from);
    if only_case_differs(from, to) {
        std::fs::rename(from, to)?;
    } else {
        crate::sys::file_move::move_no_replace(from, to)?;
    }
    if let Some(old_cache) = old_cache {
        crate::move_analyzer_cache_entry(&old_cache, to);
    }
    Ok(())
}

/// Why the demo itself didn't move: a file has the name since [`refusal`]
/// looked, or the drive's own reason.
pub(super) fn not_moved(e: &std::io::Error) -> NotDone {
    if e.kind() == std::io::ErrorKind::AlreadyExists {
        return NotDone {
            why: crate::messages::RENAME_TARGET_EXISTS.to_string(),
            retry: Retry::Never,
        };
    }
    NotDone {
        why: e.to_string(),
        retry: retry_of(e),
    }
}

/// Whether renaming `a` to `b` only changes the name's case: the same file
/// under both spellings. Not a link and the demo it points at, which are one
/// file too: the rename would replace the demo by the link.
pub(super) fn only_case_differs(a: &Path, b: &Path) -> bool {
    crate::patch::protocol47_files::record::same_path(a, b) && same_file(a, b)
}

pub(super) fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}
