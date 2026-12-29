//! Whether two demos of one size, start and end are the same all through. The
//! file key and `DemoEnd` see nothing between a file's first and last 64 KB,
//! so a copy damaged there, as a failing USB stick leaves one, passes for the
//! whole demo (#1584). Only reading all of both tells.
//!
//! What was read is remembered with the Demo Auditor's (`audit_keys.json`), so
//! each file is read once, whichever of the two asks first, until it changes:
//! gets another size or modified time, so not when only its bytes do.
//!
//! A file whose data is only in the cloud is never read for this: that would
//! download it, and on Google Drive's streaming drive all of it.

use std::collections::HashMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hl_demo_auditor::{ContentHashes, KeyCache, Stamp, stamp};

use crate::log_markdown;
use crate::messages::whole_files as messages;
use crate::sys::cloud_file::CloudCheck;
use crate::sys::file_presence::FilePresence;

/// Where the Demo Auditor remembers files, in the app data folder.
pub fn memory_file() -> PathBuf {
    crate::shared::paths::get_appdata_dir().join("audit_keys.json")
}

/// How what two files hold compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// Every byte.
    Same,
    /// The same size and start, and something else after it.
    OtherAfter,
    /// Another size or start already. One recording's files in the game's two
    /// protocols do that too (#1553).
    OtherStart,
}

/// What the comparisons read, for the activity log.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reads {
    pub files: usize,
    pub bytes: u64,
    pub time: Duration,
}

/// Compares files by all they hold, reading each once.
pub struct WholeFiles<'a> {
    file: PathBuf,
    /// Loaded with the first file asked about.
    cache: Option<KeyCache>,
    is_online_only: Box<dyn FnMut(&Path) -> bool + 'a>,
    is_cancelled: &'a dyn Fn() -> bool,
    /// Told of each file before it is read, which can take seconds.
    on_read: Box<dyn FnMut(&Path) + 'a>,
    presence: FilePresence,
    /// The files read here and what came of it: one that failed isn't tried
    /// again, nor another read to compare with it.
    read_here: HashMap<PathBuf, (Stamp, Option<ContentHashes>)>,
    reads: Reads,
}

impl<'a> WholeFiles<'a> {
    /// `file` is the Demo Auditor's memory, `audit_keys.json`. A read under
    /// way stops when `is_cancelled` says so, and tells nothing.
    pub fn new(file: PathBuf, is_cancelled: &'a dyn Fn() -> bool) -> Self {
        let mut cloud = CloudCheck::new();
        Self::with_cloud(
            file,
            is_cancelled,
            Box::new(move |path| cloud.is_online_only(path)),
        )
    }

    /// [`Self::new`], asking `is_online_only` which files not to read.
    pub fn with_cloud(
        file: PathBuf,
        is_cancelled: &'a dyn Fn() -> bool,
        is_online_only: Box<dyn FnMut(&Path) -> bool + 'a>,
    ) -> Self {
        Self {
            file,
            cache: None,
            is_online_only,
            is_cancelled,
            on_read: Box::new(|_| {}),
            presence: FilePresence::new(),
            read_here: HashMap::new(),
            reads: Reads::default(),
        }
    }

    /// Tells `on_read` of each file before it is read.
    pub fn telling(self, on_read: Box<dyn FnMut(&Path) + 'a>) -> Self {
        Self { on_read, ..self }
    }

    /// How what `a` and `b` hold compares, read where that isn't known yet.
    /// `None` when it can't be told: one is gone, can't be read, or is only in
    /// the cloud.
    pub fn compare(&mut self, a: &Path, b: &Path) -> Option<Held> {
        // Neither is read for the other's sake alone.
        if !self.can_be_told(a) || !self.can_be_told(b) {
            return None;
        }
        Some(held(self.hashes_of(a)?, self.hashes_of(b)?))
    }

    /// [`Self::compare`] by what is remembered, reading neither.
    pub fn compare_remembered(&mut self, a: &Path, b: &Path) -> Option<Held> {
        Some(held(self.remembered(a)?, self.remembered(b)?))
    }

    /// What the file at `path` holds, as text to keep with its demo, once it was compared.
    pub fn full_hash(&mut self, path: &Path) -> Option<String> {
        self.remembered(path)
            .map(|hashes| format!("{:016x}", hashes.full))
    }

    fn can_be_told(&mut self, path: &Path) -> bool {
        let Some((name, stamp)) = self.now(path) else {
            return false;
        };
        if let Some((then, hashes)) = self.read_here.get(&name)
            && *then == stamp
        {
            return hashes.is_some();
        }
        self.remembered(path).is_some() || !(self.is_online_only)(path)
    }

    /// The file at `path` under its one name, as it is now; `None` when it, or
    /// its drive, isn't there.
    fn now(&mut self, path: &Path) -> Option<(PathBuf, Stamp)> {
        if !self.presence.drive_answers(path) {
            return None;
        }
        let path = std::fs::canonicalize(path).ok()?;
        let stamp = stamp(&path)?;
        Some((path, stamp))
    }

    fn remembered(&mut self, path: &Path) -> Option<ContentHashes> {
        let (path, stamp) = self.now(path)?;
        if let Some((then, hashes)) = self.read_here.get(&path)
            && *then == stamp
        {
            return *hashes;
        }
        let entry = self.cache().entry(&path, stamp)?;
        Some(ContentHashes {
            size: entry.size,
            head: entry.head,
            tail: entry.tail?,
            full: entry.full?,
        })
    }

    fn hashes_of(&mut self, path: &Path) -> Option<ContentHashes> {
        if let Some(known) = self.remembered(path) {
            return Some(known);
        }
        let (path, before) = self.now(path)?;
        (self.on_read)(&path);
        // Written meanwhile: what was read is neither file.
        let hashes = self
            .read(&path, before)
            .ok()
            .filter(|_| stamp(&path) == Some(before));
        if let Some(hashes) = hashes {
            self.cache().remember_contents(&path, before, hashes);
        }
        self.read_here.insert(path, (before, hashes));
        hashes
    }

    fn read(&mut self, path: &Path, stamp: Stamp) -> io::Result<ContentHashes> {
        let started = Instant::now();
        let mut file = Stoppable {
            file: std::fs::File::open(path)?,
            is_cancelled: self.is_cancelled,
            read: 0,
        };
        let hashes = hl_demo_auditor::archive::hashes_from_reader(&mut file, stamp.size);
        self.reads.files += 1;
        self.reads.bytes += file.read;
        self.reads.time += started.elapsed();
        hashes
    }

    fn cache(&mut self) -> &mut KeyCache {
        self.cache.get_or_insert_with(|| KeyCache::load(&self.file))
    }

    /// Saves what was read, and logs and returns how much that was. A memory that can't
    /// be saved costs the next comparison the same reads, no more.
    pub fn finish(mut self) -> Reads {
        if let Some(cache) = &mut self.cache
            && let Err(e) = cache.save(&self.file)
        {
            log_markdown(&messages::not_saved(self.file.display(), e));
        }
        if self.reads.files > 0 {
            log_markdown(&messages::read_whole(&self.reads));
        }
        self.reads
    }
}

fn held(a: ContentHashes, b: ContentHashes) -> Held {
    if a.size != b.size || a.head != b.head {
        Held::OtherStart
    } else if a.full != b.full {
        Held::OtherAfter
    } else {
        Held::Same
    }
}

/// A file whose read a cancel ends.
struct Stoppable<'a> {
    file: std::fs::File,
    is_cancelled: &'a dyn Fn() -> bool,
    read: u64,
}

impl Read for Stoppable<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if (self.is_cancelled)() {
            return Err(io::Error::other(messages::CANCELLED));
        }
        let read = self.file.read(into)?;
        self.read += read as u64;
        Ok(read)
    }
}

#[cfg(test)]
#[path = "whole_files_tests.rs"]
mod tests;
