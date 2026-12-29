//! What Studio already read from a demo, carried across an in-place
//! conversion and its Undo (#1553), so nothing is read again for it.
//!
//! The analyzer cache is keyed by a demo's path and holds while its size and
//! modified time match, so a conversion would leave the original's entry
//! under a name that now holds another file (a miss: a parse of a second or
//! more) and the kept original under a name with no entry. So the original's
//! entry, read before the files move, is stored again for its `_p47` name,
//! and the converted demo gets a copy of it saying protocol 48, the only
//! thing the conversion changes that the analysis reads
//! (`copy_cache::seed_entry`, as the protocol-48 copies seed theirs). Undo
//! stores the kept original's entry back under the demo's name.
//!
//! The Duplicates audit's key cache (`audit_keys.json`) learns both files'
//! hashes the same way, so its next scan reads neither.
//!
//! Best-effort throughout: an entry not carried only costs a read.

use analysis::Analysis;
use analysis::cache::FileInfo;
use hl_demo_auditor::{ContentHashes, stamp};
use std::path::{Path, PathBuf};

use crate::patch::copy_cache::seed_entry;

/// A demo's analyzer cache entry, read while it still holds.
pub struct Entry {
    file_info: FileInfo,
    analysis: Analysis,
}

/// The entry of the demo at `demo`, when it has one that holds.
pub fn read_entry(root: &Path, demo: &Path) -> Option<Entry> {
    analysis::cache::load(root, demo).map(|(file_info, analysis)| Entry {
        file_info,
        analysis,
    })
}

/// After [`super::swap::convert_and_swap`]: `entry` (the original's, read
/// before) for the kept original at `kept`, and a protocol-48 copy of it for
/// the converted demo at `path`.
pub fn carry_after_convert(root: &Path, entry: Option<Entry>, path: &Path, kept: &Path) {
    let Some(Entry {
        file_info,
        mut analysis,
    }) = entry
    else {
        return;
    };
    seed_entry(root, kept, &named_for(&file_info, kept), &analysis);
    analysis.demo_info.network_protocol = dem::protocol::NETWORK_PROTOCOL_48;
    seed_entry(root, path, &named_for(&file_info, path), &analysis);
}

/// After [`super::swap::undo_swap`]: `entry` (the kept original's, read
/// before) for the original, back at `path`.
pub fn carry_after_undo(root: &Path, entry: Option<Entry>, path: &Path) {
    if let Some(Entry {
        file_info,
        analysis,
    }) = entry
    {
        seed_entry(root, path, &named_for(&file_info, path), &analysis);
    }
}

/// `file_info` for the file now at `demo`: its name, path and modified time.
fn named_for(file_info: &FileInfo, demo: &Path) -> FileInfo {
    let mut info = file_info.clone();
    info.name = demo
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    info.path = demo.to_string_lossy().to_string();
    if let Ok(modified) = std::fs::metadata(demo).and_then(|m| m.modified()) {
        info.created_at = modified;
    }
    info
}

/// Saves each file's hashes in `files`, worked out from the bytes the
/// conversion or Undo already read, into the Duplicates audit's key cache at
/// `audit_keys`, by its canonical path as the audit names files. Reads no
/// file: only its size and modified time, and a file whose size is not the
/// hashed one is left out.
pub fn remember_audit_keys(audit_keys: &Path, files: &[(PathBuf, ContentHashes)]) {
    if files.is_empty() {
        return;
    }
    let mut cache = crate::shared::audit_keys::load(audit_keys);
    for (path, hashes) in files {
        let Ok(canonical) = std::fs::canonicalize(path) else {
            continue;
        };
        if let Some(stamp) = stamp(&canonical) {
            cache.remember_contents(&canonical, stamp, *hashes);
        }
    }
    if let Err(e) = cache.save(audit_keys) {
        crate::log_markdown(&crate::messages::protocol47::audit_keys_not_saved(
            audit_keys.display(),
            e,
        ));
    }
}
