//! Reading all of a demo or of its copy, to compare the two (#1331): stopped by
//! a cancel at the next chunk, and refused when the file changes meanwhile.

use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use hl_demo_auditor::{
    ContentHasher, ContentHashes, KeyCache, Stamp, canonical_unopened, stamp_unopened,
};

use crate::messages::demo_backup as messages;
use crate::shared::drive_read::{AlignedBuffer, DriveFile};
use crate::shared::partial_copy::CHUNK_BYTES;
use crate::sys::file_in_use::is_in_use;

/// Why a file couldn't be read whole.
#[derive(Debug)]
pub(super) enum ReadError {
    Cancelled,
    /// Another program has it open to write: a demo being recorded.
    InUse(PathBuf),
    Failed {
        path: PathBuf,
        source: io::Error,
    },
    /// It was written to meanwhile.
    Changed(PathBuf),
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            // Told by a report's `cancelled`, never shown.
            Self::Cancelled => "cancelled".to_string(),
            Self::InUse(path) => messages::being_written(path.display()),
            Self::Failed { path, source } => messages::could_not_read(path.display(), source),
            Self::Changed(path) => messages::changed_meanwhile(path.display()),
        };
        f.write_str(&text)
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Failed { source, .. } => Some(source),
            _ => None,
        }
    }
}

pub(super) fn read_error(path: &Path) -> impl Fn(io::Error) -> ReadError {
    let path = path.to_path_buf();
    move |source| ReadError::Failed {
        path: path.clone(),
        source,
    }
}

pub(super) fn check_cancel(cancel: &AtomicBool) -> Result<(), ReadError> {
    match cancel.load(Ordering::Relaxed) {
        true => Err(ReadError::Cancelled),
        false => Ok(()),
    }
}

/// What a read of all of a file found, and the file's stamp from before it.
#[derive(Clone, Copy, Debug)]
pub(super) struct ReadWhole {
    pub(super) stamp: Stamp,
    pub(super) hashes: ContentHashes,
    /// It was read just now, and only from what Windows held of it: its drive
    /// takes no other read.
    pub(super) from_memory: bool,
}

impl ReadWhole {
    /// Reads `path` whole. `on_bytes` is told how much was read, after each
    /// chunk.
    pub(super) fn of(
        path: &Path,
        cancel: &AtomicBool,
        on_bytes: &mut dyn FnMut(u64),
    ) -> Result<Self, ReadError> {
        let file = open_unwritten(path)?;
        let size = file.metadata().map_err(read_error(path))?.len();
        Self::of_open(file, size, path, cancel, on_bytes)
    }

    /// [`Self::of`] from the drive itself where that allows it: Windows can
    /// still hold what an earlier job wrote there.
    pub(super) fn from_drive(
        path: &Path,
        cancel: &AtomicBool,
        on_bytes: &mut dyn FnMut(u64),
    ) -> Result<Self, ReadError> {
        // Keeps writers out while the other handle reads.
        let _unwritten = open_unwritten(path)?;
        let file = DriveFile::open(path, CHUNK_BYTES).map_err(read_error(path))?;
        let size = file.len().map_err(read_error(path))?;
        let from_memory = !file.is_past_memory();
        let read = Self::of_open(file, size, path, cancel, on_bytes)?;
        Ok(Self {
            from_memory,
            ..read
        })
    }

    fn of_open(
        file: impl Read,
        size: u64,
        path: &Path,
        cancel: &AtomicBool,
        on_bytes: &mut dyn FnMut(u64),
    ) -> Result<Self, ReadError> {
        let changed = || ReadError::Changed(path.to_path_buf());
        let stamp = stamp_unopened(path).ok_or_else(changed)?;
        let hashes = hash_file(file, size, path, cancel, on_bytes);
        let now = stamp_unopened(path);
        match hashes {
            Ok(hashes) if now == Some(stamp) => Ok(Self {
                stamp,
                hashes,
                from_memory: false,
            }),
            Ok(_) => Err(changed()),
            // One that got shorter fails too. A drive that is gone tells no
            // stamp, and stays a failed read.
            Err(ReadError::Failed { .. }) if now.is_some_and(|now| now != stamp) => Err(changed()),
            Err(ReadError::Failed { source, .. }) if is_in_use(&source) => {
                Err(ReadError::InUse(path.to_path_buf()))
            }
            Err(e) => Err(e),
        }
    }

    /// What an earlier read of all of `path` left in `cache`, if the file is as
    /// it was then.
    pub(super) fn remembered(path: &Path, cache: &KeyCache) -> Option<Self> {
        let stamp = stamp_unopened(path)?;
        let entry = cache.sure_entry(&canonical_unopened(path), stamp)?;
        let hashes = ContentHashes {
            size: entry.size,
            head: entry.head,
            tail: entry.tail?,
            full: entry.full?,
        };
        Some(Self {
            stamp,
            hashes,
            from_memory: false,
        })
    }

    /// Keeps it in `cache` for the next scan, under the name the scan looks
    /// `path` up by.
    pub(super) fn remember(self, path: &Path, cache: &mut KeyCache) {
        cache.remember_contents(&canonical_unopened(path), self.stamp, self.hashes);
    }
}

/// The hashes of `file`, open at `path` and `size` bytes long, all of it read.
pub(super) fn hash_file(
    mut file: impl Read,
    size: u64,
    path: &Path,
    cancel: &AtomicBool,
    on_bytes: &mut dyn FnMut(u64),
) -> Result<ContentHashes, ReadError> {
    let mut hasher = ContentHasher::new(size);
    // A read from the drive takes no other buffer (`DriveFile`).
    let mut chunk = AlignedBuffer::new(CHUNK_BYTES);
    let mut read_bytes = 0;
    loop {
        check_cancel(cancel)?;
        let n = file.read(chunk.as_mut()).map_err(read_error(path))?;
        if n == 0 {
            break;
        }
        hasher.update(chunk.filled(n));
        read_bytes += n as u64;
        on_bytes(read_bytes);
    }
    hasher.finish().map_err(read_error(path))
}

/// Opens a demo to read while nobody writes to it: one the game still records
/// has a size and a date that can stand still for as long as a copy takes, and
/// half a demo would be backed up as the whole one. Only Windows can refuse a
/// writer; it also keeps one out until the file is closed.
pub(super) fn open_unwritten(path: &Path) -> Result<File, ReadError> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        const FILE_SHARE_DELETE: u32 = 4;
        options.share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE);
    }
    options.open(path).map_err(|e| {
        if is_in_use(&e) {
            ReadError::InUse(path.to_path_buf())
        } else {
            read_error(path)(e)
        }
    })
}
