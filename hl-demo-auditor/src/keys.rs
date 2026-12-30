//! Reading a demo's key and its content hashes: the first 64 KB, the last
//! 64 KB, and the whole file, with the file's stamp that says when a
//! remembered hash is stale.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::{FileKey, KEY_BYTES, archive, fnv1a_hash};

/// Generates a `FileKey` for a file based on its size and an FNV-1a hash of its first 64KB.
pub fn get_file_key(path: &Path) -> Result<FileKey, std::io::Error> {
    let size = fs::metadata(path)?.len();
    Ok(FileKey {
        size,
        header_hash: head_hash(path, size)?,
    })
}

/// An FNV-1a hash of a file's first [`KEY_BYTES`] (all of it when shorter).
pub(crate) fn head_hash(path: &Path, size: u64) -> Result<u64, std::io::Error> {
    let mut file = fs::File::open(path)?;
    let mut buffer = vec![0; std::cmp::min(size, KEY_BYTES) as usize];
    file.read_exact(&mut buffer)?;
    Ok(fnv1a_hash(&buffer))
}

/// An FNV-1a hash of a file's last [`KEY_BYTES`], or 0 when the file is no
/// longer than that (its key already covers all of it).
pub fn tail_hash(path: &Path, size: u64) -> Result<u64, std::io::Error> {
    use std::io::{Seek, SeekFrom};
    if size <= KEY_BYTES {
        return Ok(0);
    }
    let mut file = fs::File::open(path)?;
    file.seek(SeekFrom::Start(size - KEY_BYTES))?;
    let mut buffer = vec![0; KEY_BYTES as usize];
    file.read_exact(&mut buffer)?;
    Ok(fnv1a_hash(&buffer))
}

/// A file's size and modified time, which say whether a remembered key
/// still holds. `modified_ns` is 0 when the system can't say, and such a
/// file is never remembered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub size: u64,
    pub modified_ns: u64,
}

/// `path`'s [`Stamp`], or `None` when it can't be read.
pub fn stamp(path: &Path) -> Option<Stamp> {
    Some(stamp_of(&fs::metadata(path).ok()?))
}

/// [`stamp`] for a file whose data may be in the cloud: asks about the file
/// itself, never following it, so a placeholder that downloads when it is
/// opened stays where it is (#1331). A symbolic link is followed, since the
/// link itself has no size.
pub fn stamp_unopened(path: &Path) -> Option<Stamp> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.is_symlink() {
        return stamp(path);
    }
    Some(stamp_of(&meta))
}

/// `path`'s canonical form, the one [`crate::KeyCache`] names files by, from
/// its folder's: the file itself is not opened (see [`stamp_unopened`]). A
/// symbolic link is named by where it leads. A folder that can't be resolved
/// leaves the path as it is.
pub fn canonical_unopened(path: &Path) -> PathBuf {
    let is_link = fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink());
    if is_link && let Ok(target) = fs::canonicalize(path) {
        return target;
    }
    match (path.parent().map(fs::canonicalize), path.file_name()) {
        (Some(Ok(folder)), Some(name)) => folder.join(name),
        _ => path.to_path_buf(),
    }
}

fn stamp_of(meta: &fs::Metadata) -> Stamp {
    let modified_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos().min(u64::MAX as u128) as u64)
        .unwrap_or(0);
    Stamp {
        size: meta.len(),
        modified_ns,
    }
}

/// Everything the audit hashes in a file, from one read of all of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ContentHashes {
    pub size: u64,
    /// [`FileKey::header_hash`].
    pub head: u64,
    /// [`tail_hash`].
    pub tail: u64,
    /// FNV-1a over every byte.
    pub full: u64,
}

/// [`ContentHashes`] for `path`, read in 1 MiB pieces. An error when the
/// file changes size while it is read.
pub fn content_hashes(path: &Path) -> Result<ContentHashes, std::io::Error> {
    let mut file = fs::File::open(path)?;
    let size = file.metadata()?.len();
    archive::hashes_from_reader(&mut file, size)
}
