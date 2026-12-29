//! What the Duplicates audit remembers about each demo between scans (#888):
//! its key and tail hash, and its whole-file hash once the delete's
//! byte-for-byte check has read it. Keyed by the demo's canonical path and
//! valid while its size and modified time are unchanged, the way the
//! analyzer cache is, so a second scan opens only new or changed demos.
//!
//! With "Show demos backed up in archives" (#929) it also remembers each archive's
//! (`.zip`, `.7z`, `.rar`) demo entries and their hashes, under the
//! archive's path, size and modified time, so an unchanged one is not
//! opened again.
//!
//! Studio keeps it in `audit_keys.json` in the app data folder. A file that is
//! missing or from another version starts it empty, and that costs the next
//! scan time. For a backup that is only in the cloud by now it is the only
//! proof there is (#1331), so what is remembered of a whole file stays until
//! that file is known to be gone, to have changed or to be unreadable, and a
//! file of this cache that can't be read is never written over.

use crate::volumes::Volumes;
use crate::{ContentHashes, Stamp, ZipDemoEntry, canonical_unopened};
use lock_recover::lock_or_recover;
use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Where a file that can't be made out is kept, beside the new one.
const BROKEN_NAME: &str = "audit_keys.broken.json";

/// How many of [`KeyCache::mark_taken_in`] a file keeps: what one names is there
/// to be taken in again only for as long as it can't be taken away.
const TAKEN_IN_KEPT: usize = 8;

/// Bumped when [`KeyEntry`] changes meaning; an older file is dropped.
const VERSION: u32 = 1;

/// One demo as the audit last saw it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KeyEntry {
    pub size: u64,
    pub modified_ns: u64,
    /// [`crate::FileKey::header_hash`].
    pub head: u64,
    /// [`crate::tail_hash`], once a group needed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail: Option<u64>,
    /// FNV-1a over the whole file, once something read all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full: Option<u64>,
    /// When all of it was read, in seconds since 1970; without `full`, when
    /// that was forgotten.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_at: Option<u64>,
    /// The serial number of the drive it was on ([`KeyCache::by_drive`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<u32>,
    /// The path of the demo that Studio made this new file from, so it was
    /// another file then ([`KeyCache::remember_copy_of`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_of: Option<PathBuf>,
    /// What `full` was before this file's contents changed under the same size
    /// and time, as a failing drive does, or before they were forgotten.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<u64>,
    /// A read of all of it found something else than `was`, and nothing since
    /// found it good again ([`KeyCache::found_good`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub went_bad: bool,
    /// How often what is known of all of it changed: of two jobs, the one that
    /// knew what the other found has the higher number.
    #[serde(default, skip_serializing_if = "is_zero")]
    findings: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl KeyEntry {
    /// The whole-file hash it had when it last was as it should be.
    pub fn held_before(&self) -> Option<u64> {
        self.was.or(self.full)
    }

    /// An entry from before [`Self::findings`] was kept can have been read too.
    fn findings(&self) -> u32 {
        self.findings.max(u32::from(self.full.is_some()))
    }

    /// Without what a read of all of it found, but for what that was.
    fn without_contents(&self) -> Self {
        Self {
            tail: None,
            full: None,
            full_at: None,
            was: self.held_before(),
            findings: self.findings() + 1,
            ..self.clone()
        }
    }

    fn holds_for(&self, stamp: Stamp) -> bool {
        stamp.modified_ns != 0 && self.size == stamp.size && self.modified_ns == stamp.modified_ns
    }

    /// Adds what `old` knows of the same unchanged file. What was found last of
    /// its contents counts; where that can't be told, nothing is a proof.
    fn learn_from(&mut self, old: &Self) {
        let is_same_file = old.size == self.size
            && old.modified_ns == self.modified_ns
            && old.volume == self.volume;
        if !is_same_file {
            return;
        }
        // A file that starts or ends as it didn't isn't what was read.
        let differs = self.tail.zip(old.tail).is_some_and(|(a, b)| a != b);
        let has_other_ends = self.head != old.head || differs;
        let copy_of = self.copy_of.take().or_else(|| old.copy_of.clone());
        let tail = self.tail.or(old.tail).filter(|_| !has_other_ends);
        if self.findings() == 0 && has_other_ends {
            if old.findings() > 0 {
                self.replace_contents_of(old);
            }
        } else if self.findings() == 0 || self.is_older_finding(old) {
            *self = Self {
                tail: tail.or(old.tail),
                ..old.clone()
            };
        } else {
            if self.findings() <= old.findings() {
                self.settle_with(old);
            }
            self.tail = self.tail.or(tail);
        }
        self.copy_of = copy_of;
    }

    /// Whether `old`, by a job that didn't know of this one, was found later.
    fn is_older_finding(&self, old: &Self) -> bool {
        let times = self.found_at().zip(old.found_at());
        self.findings() <= old.findings() && times.is_some_and(|(own, old)| own < old)
    }

    /// When its contents were read or forgotten. `None` for a time to come: the
    /// clock was ahead, or is behind.
    fn found_at(&self) -> Option<u64> {
        let at = self.full_at.unwrap_or(0);
        (Some(at) <= seconds_now()).then_some(at)
    }

    /// Its start or end isn't what it was when all of it was read.
    fn replace_contents_of(&mut self, old: &Self) {
        *self = Self {
            was: old.held_before(),
            went_bad: old.went_bad,
            full_at: seconds_now(),
            findings: old.findings() + 1,
            ..self.clone()
        };
    }

    /// Takes the place of `old`, which another job found and this one's didn't
    /// know of, and not later.
    fn settle_with(&mut self, old: &Self) {
        self.findings = old.findings() + 1;
        if self.full == old.full && self.went_bad == old.went_bad {
            return;
        }
        if self
            .found_at()
            .zip(old.found_at())
            .is_none_or(|(a, b)| a == b)
        {
            (self.full, self.full_at) = (None, seconds_now());
            self.was = old.was.or(self.was).or(old.full);
            self.went_bad |= old.went_bad;
        } else if self.full.is_some() && self.full != old.full {
            self.was = self
                .was
                .or(old.held_before())
                .filter(|&was| self.full != Some(was));
            self.went_bad = self.was.is_some();
        }
    }
}

/// The time now, in seconds since 1970.
fn seconds_now() -> Option<u64> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    Some(now.as_secs())
}

/// One zip as the audit last saw it: its `.dem` entries, or why it could
/// not be read.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ArchiveEntry {
    pub size: u64,
    pub modified_ns: u64,
    #[serde(default)]
    pub demos: Vec<ZipDemoEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl ArchiveEntry {
    fn holds_for(&self, stamp: Stamp) -> bool {
        stamp.modified_ns != 0 && self.size == stamp.size && self.modified_ns == stamp.modified_ns
    }

    /// Adds what `old` read in full of the same unchanged zip and this one
    /// didn't.
    fn learn_from(&mut self, old: &Self) {
        if old.size != self.size || old.modified_ns != self.modified_ns {
            return;
        }
        for demo in &mut self.demos {
            if demo.hashes.is_some() || demo.error.is_some() {
                continue;
            }
            if let Some(was) = old.demos.iter().find(|d| d.name == demo.name) {
                demo.hashes = was.hashes;
                demo.error = was.error.clone();
            }
        }
    }
}

/// How the remembered zip entry names were decoded. 1: zip 9's (UTF-8 first,
/// then CP437, whatever the entry's UTF-8 flag says). zip 4 (no field, 0)
/// went by the flag, so a UTF-8 name without it was stored as CP437 text,
/// which zip 9 no longer finds by name; such a listing is read again
/// rather than every demo key re-hashed (#1503).
const ARCHIVE_NAMES: u32 = 1;

/// `archives` sits beside `entries` without a version bump: an older Studio
/// ignores it, and a file without it reads as no zips remembered.
#[derive(serde::Serialize, serde::Deserialize, Default)]
struct CacheFile {
    version: u32,
    entries: HashMap<String, KeyEntry>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    archives: HashMap<String, ArchiveEntry>,
    /// [`ARCHIVE_NAMES`] when `archives` was written.
    #[serde(default)]
    archive_names: u32,
    /// [`KeyCache::has_taken_in`].
    #[serde(default)]
    taken_in: Vec<u64>,
}

/// What a run did to an entry.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
enum Change {
    Set(KeyEntry),
    /// [`Self::Set`] once what was known before is no proof any more: nothing of
    /// that is added.
    Replaced(KeyEntry),
    /// The file was deleted, or is no longer what was remembered of it.
    Forgot,
    /// The walk didn't find it. What another run learned of it since is newer
    /// than this entry, and stays.
    Pruned(KeyEntry),
}

impl Change {
    /// Makes this [`Change::Set`] one that also replaces what a run before
    /// `old`, a [`Change::Replaced`] or [`Change::Forgot`], had saved.
    fn replace_what_was(&mut self, old: Self) {
        let Self::Set(entry) = self else { return };
        if let Self::Replaced(old) = old {
            entry.learn_from(&old);
        }
        *self = Self::Replaced(entry.clone());
    }
}

/// What a run changed and hasn't saved.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Changes {
    entries: HashMap<String, Change>,
    /// `None` for a zip that is gone.
    archives: HashMap<String, Option<ArchiveEntry>>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.archives.is_empty()
    }

    /// Writes the changes over `entries` and `archives`. A hash that is there
    /// for the same unchanged file stays when the change doesn't have it.
    fn put_in(
        self,
        entries: &mut HashMap<String, KeyEntry>,
        archives: &mut HashMap<String, ArchiveEntry>,
    ) {
        for (key, change) in self.archives {
            match change {
                Some(mut entry) => {
                    if let Some(old) = archives.get(&key) {
                        entry.learn_from(old);
                    }
                    archives.insert(key, entry);
                }
                None => {
                    archives.remove(&key);
                }
            }
        }
        for (key, change) in self.entries {
            match change {
                Change::Set(mut entry) => {
                    if let Some(old) = entries.get(&key) {
                        entry.learn_from(old);
                    }
                    entries.insert(key, entry);
                }
                Change::Replaced(entry) => {
                    entries.insert(key, entry);
                }
                Change::Pruned(entry) if entries.get(&key) != Some(&entry) => {}
                Change::Pruned(_) | Change::Forgot => {
                    entries.remove(&key);
                }
            }
        }
    }

    /// The demos they are of.
    pub fn paths(&self) -> impl Iterator<Item = PathBuf> {
        self.entries.keys().map(PathBuf::from)
    }

    /// Adds the changes that a run before this one couldn't save. Where both
    /// have something of a file, this one's is the newer.
    pub fn add_older(&mut self, older: Self) {
        for (key, old) in older.entries {
            match (self.entries.get_mut(&key), old) {
                (None, old) => {
                    self.entries.insert(key, old);
                }
                (Some(Change::Set(entry) | Change::Replaced(entry)), Change::Set(old)) => {
                    entry.learn_from(&old)
                }
                (Some(Change::Replaced(entry)), Change::Replaced(old)) => entry.learn_from(&old),
                (Some(new @ Change::Set(_)), old @ (Change::Replaced(_) | Change::Forgot)) => {
                    new.replace_what_was(old);
                }
                // A walk that didn't find a file drops only what it knew of it.
                (Some(Change::Pruned(entry)), Change::Set(old)) if *entry == old => {}
                // The file on the disk still has what was forgotten.
                (Some(new @ Change::Pruned(_)), Change::Forgot) => *new = Change::Forgot,
                (Some(Change::Pruned(entry)), Change::Replaced(old)) if *entry == old => {
                    self.entries.insert(key, Change::Forgot);
                }
                (Some(new @ Change::Pruned(_)), old @ (Change::Set(_) | Change::Replaced(_))) => {
                    *new = old;
                }
                _ => {}
            }
        }
        for (key, old) in older.archives {
            match (self.archives.get_mut(&key), old) {
                (None, old) => {
                    self.archives.insert(key, old);
                }
                (Some(Some(entry)), Some(old)) => entry.learn_from(&old),
                _ => {}
            }
        }
    }
}

/// The remembered entries, plus what this run changed: [`KeyCache::save`]
/// writes only those changes over the file as it is then, so a delete that
/// saved while a scan ran keeps what it remembered.
#[derive(Debug, Default)]
pub struct KeyCache {
    entries: HashMap<String, KeyEntry>,
    archives: HashMap<String, ArchiveEntry>,
    changes: Changes,
    seen: HashSet<String>,
    volumes: Volumes,
    /// Where a file that couldn't be made out went, until a save has said so.
    set_aside: Option<PathBuf>,
    /// What the file has of [`Self::mark_taken_in`], and what the next save adds.
    saved_taken_in: Vec<u64>,
    taken_in: Vec<u64>,
}

/// One save at a time in this process; the file is replaced whole.
static SAVE_LOCK: Mutex<()> = Mutex::new(());

/// Whether nothing can be remembered of `path`: the system gives it no
/// modified time, or its name is no text, and would be kept under the name
/// another such file gets.
fn is_unnameable(path: &Path, stamp: Stamp) -> bool {
    stamp.modified_ns == 0 || path.to_str().is_none()
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// What `file` holds. Empty when it isn't there or is another version's; an
/// error of the kind `InvalidData` when it can't be made out.
fn read_file(file: &Path) -> io::Result<CacheFile> {
    let bytes = match std::fs::read(file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(CacheFile::default()),
        read => read?,
    };
    let mut cache: CacheFile = serde_json::from_slice(&bytes)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if cache.version != VERSION {
        return Ok(CacheFile::default());
    }
    if cache.archive_names != ARCHIVE_NAMES {
        cache.archives.clear();
    }
    Ok(cache)
}

/// [`read_file`] before `file` is written again, and whether it is one that
/// can't be made out. One that can't be read just now is an error, since it may
/// be fine a moment later.
fn read_to_replace(file: &Path) -> io::Result<(CacheFile, bool)> {
    match read_file(file) {
        Err(e) if e.kind() == io::ErrorKind::InvalidData => Ok((CacheFile::default(), true)),
        read => Ok((read?, false)),
    }
}

impl KeyCache {
    /// The cache saved at `file`, or an empty one.
    pub fn load(file: &Path) -> Self {
        Self::read(file).unwrap_or_default()
    }

    /// [`Self::load`] with why a file that is there couldn't be used.
    pub fn read(file: &Path) -> io::Result<Self> {
        let saved = read_file(file)?;
        Ok(Self {
            entries: saved.entries,
            archives: saved.archives,
            saved_taken_in: saved.taken_in,
            ..Self::default()
        })
    }

    /// Has the next save write that what `id` names is in the file: something
    /// that can't be taken away then need not be taken in again. The file keeps
    /// the last [`TAKEN_IN_KEPT`].
    pub fn mark_taken_in(&mut self, id: u64) {
        self.taken_in.push(id);
    }

    /// Whether a [`Self::mark_taken_in`] of `id`, which is never 0, is in the
    /// file it was read from.
    pub fn has_taken_in(&self, id: u64) -> bool {
        id != 0 && self.saved_taken_in.contains(&id)
    }

    /// Ties each demo to the drive it is on, by the serial number `serial_of`
    /// gives for a folder: what is remembered of the stick that was at `E:`
    /// says nothing of the one there now.
    pub fn by_drive(self, serial_of: fn(&Path) -> Option<u32>) -> Self {
        Self {
            volumes: Volumes::asked_by(serial_of),
            ..self
        }
    }

    /// What is remembered about the zip at `path`, if it still holds for
    /// `stamp`.
    pub fn archive(&self, path: &Path, stamp: Stamp) -> Option<&ArchiveEntry> {
        self.archives
            .get(&text(path))
            .filter(|e| e.holds_for(stamp))
    }

    /// A fresh listing of the zip at `path`: its demos, or why it can't be
    /// read. Nothing is remembered for a zip with no modified time.
    pub fn put_archive(
        &mut self,
        path: &Path,
        stamp: Stamp,
        listing: Result<Vec<ZipDemoEntry>, String>,
    ) {
        if stamp.modified_ns == 0 {
            return;
        }
        let (demos, error) = match listing {
            Ok(demos) => (demos, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        self.set_archive(
            text(path),
            ArchiveEntry {
                size: stamp.size,
                modified_ns: stamp.modified_ns,
                demos,
                error,
            },
        );
    }

    /// What reading demo `name` of the zip at `path` in full found, beside a
    /// listing that still holds.
    pub fn set_archive_hashes(
        &mut self,
        path: &Path,
        stamp: Stamp,
        name: &str,
        read: Result<ContentHashes, String>,
    ) {
        let Some(mut entry) = self.archive(path, stamp).cloned() else {
            return;
        };
        let Some(demo) = entry.demos.iter_mut().find(|d| d.name == name) else {
            return;
        };
        match read {
            Ok(hashes) => demo.hashes = Some(hashes),
            Err(e) => demo.error = Some(e),
        }
        self.set_archive(text(path), entry);
    }

    fn set_archive(&mut self, key: String, entry: ArchiveEntry) {
        if self.archives.get(&key) != Some(&entry) {
            self.archives.insert(key.clone(), entry.clone());
            self.changes.archives.insert(key, Some(entry));
        }
    }

    /// The demos remembered with key `(size, head)`, by their canonical
    /// paths: where to look for a demo by its contents (the protocol-47
    /// convert's twin search, #1553). An entry may be stale, so a caller
    /// confirms each one by reading it.
    pub fn demos_with_key(&self, size: u64, head: u64) -> Vec<PathBuf> {
        self.entries
            .iter()
            .filter(|(_, e)| e.size == size && e.head == head)
            .map(|(path, _)| PathBuf::from(path))
            .collect()
    }

    /// What is remembered about `path`, if it still holds for `stamp`.
    pub fn entry(&self, path: &Path, stamp: Stamp) -> Option<KeyEntry> {
        self.entries
            .get(&text(path))
            .filter(|e| e.holds_for(stamp) && self.volumes.may_be_on(path, e.volume))
            .cloned()
    }

    /// [`Self::entry`] when it was surely remembered on the drive that is there
    /// now, where that can be told.
    pub fn sure_entry(&self, path: &Path, stamp: Stamp) -> Option<KeyEntry> {
        self.entry(path, stamp)
            .filter(|e| e.volume.is_some() || self.volumes.of(path).is_none())
    }

    fn set(&mut self, key: String, entry: KeyEntry) {
        if self.entries.get(&key) != Some(&entry) {
            self.entries.insert(key.clone(), entry.clone());
            let change = match self.changes.entries.get(&key) {
                Some(Change::Forgot | Change::Replaced(_)) => Change::Replaced(entry),
                _ => Change::Set(entry),
            };
            self.changes.entries.insert(key, change);
        }
    }

    /// A fresh key for `path`: what was remembered under an older stamp goes.
    pub fn put(&mut self, path: &Path, stamp: Stamp, head: u64) {
        if is_unnameable(path, stamp) {
            return;
        }
        let mut entry = KeyEntry {
            size: stamp.size,
            modified_ns: stamp.modified_ns,
            head,
            tail: None,
            full: None,
            full_at: None,
            volume: self.volumes.of(path),
            copy_of: None,
            was: None,
            went_bad: false,
            findings: 0,
        };
        if let Some(old) = self.sure_entry(path, stamp) {
            entry.learn_from(&old);
        }
        self.set(text(path), entry);
    }

    /// `path`'s tail hash, beside a key that still holds.
    pub fn set_tail(&mut self, path: &Path, stamp: Stamp, tail: u64) {
        if let Some(entry) = self.entry(path, stamp) {
            self.set(
                text(path),
                KeyEntry {
                    tail: Some(tail),
                    ..entry
                },
            );
        }
    }

    /// Everything a read of all of `path` found, stamped as it was read.
    /// `path` is its canonical form, as the key pass names files. Where it isn't
    /// what an earlier read found, the file went bad.
    pub fn remember_contents(&mut self, path: &Path, stamp: Stamp, hashes: ContentHashes) {
        let old = self.sure_entry(path, stamp);
        let findings = old.as_ref().map_or(0, KeyEntry::findings);
        // Read again, it is still the file Studio made.
        let copy_of = old.as_ref().and_then(|e| e.copy_of.clone());
        let was = old.as_ref().and_then(KeyEntry::held_before);
        let was = was.filter(|&was| was != hashes.full);
        let went_bad = was.is_some();
        let is_known = old.is_some_and(|e| e.full == Some(hashes.full) && e.went_bad == went_bad);
        let read = KeyEntry {
            was,
            went_bad,
            findings: findings + u32::from(!is_known),
            copy_of,
            ..self.just_read(path, stamp, hashes)
        };
        self.keep_read(path, stamp, read);
    }

    /// [`Self::remember_contents`] of a file Studio just made at `path` as a
    /// copy of `demo`: a new file, so it was not the one at `demo` then, also
    /// where their drives can't tell. Drives that say it is that file by now
    /// are right: either path can lead elsewhere since.
    pub fn remember_copy_of(
        &mut self,
        path: &Path,
        stamp: Stamp,
        hashes: ContentHashes,
        demo: &Path,
    ) {
        // A path that is no text can't be saved, and would fail the whole save.
        let copy_of = demo.to_str().map(PathBuf::from);
        // Not for what it holds: that is of a file that had its name.
        let old = self.sure_entry(path, stamp);
        let made = KeyEntry {
            findings: old.map_or(0, |e| e.findings()) + 1,
            copy_of,
            ..self.just_read(path, stamp, hashes)
        };
        self.keep_read(path, stamp, made);
    }

    /// What is known of `path` where nothing was before this read.
    fn just_read(&self, path: &Path, stamp: Stamp, hashes: ContentHashes) -> KeyEntry {
        KeyEntry {
            size: hashes.size,
            modified_ns: stamp.modified_ns,
            head: hashes.head,
            tail: Some(hashes.tail),
            full: Some(hashes.full),
            full_at: seconds_now(),
            volume: self.volumes.of(path),
            copy_of: None,
            was: None,
            went_bad: false,
            findings: 1,
        }
    }

    fn keep_read(&mut self, path: &Path, stamp: Stamp, read: KeyEntry) {
        if !is_unnameable(path, stamp) && stamp.size == read.size {
            self.set(text(path), read);
        }
    }

    /// The file at `path`, read whole, is the same as the one it is a copy of, or
    /// that is a copy of it: what it was before is of no matter any more.
    pub fn found_good(&mut self, path: &Path, stamp: Stamp) {
        let entry = self.sure_entry(path, stamp);
        if let Some(entry) = entry.filter(|e| e.full.is_some() && e.was.is_some()) {
            let good = KeyEntry {
                was: None,
                went_bad: false,
                findings: entry.findings() + 1,
                ..entry
            };
            self.set(text(path), good);
        }
    }

    /// Drops `path`, e.g. once it has been deleted.
    pub fn forget(&mut self, path: &Path) {
        let key = text(path);
        self.entries.remove(&key);
        self.changes.entries.insert(key, Change::Forgot);
    }

    /// Drops what an earlier read of all of `path` found, also as proof of the
    /// next save, and keeps what tells which file it is. One it knows nothing of
    /// is forgotten there.
    pub fn forget_contents(&mut self, path: &Path) {
        let key = text(path);
        let Some(entry) = self.entries.get_mut(&key) else {
            return self.forget(path);
        };
        *entry = KeyEntry {
            full_at: seconds_now(),
            ..entry.without_contents()
        };
        let change = Change::Replaced(entry.clone());
        self.changes.entries.insert(key, change);
    }

    /// The changes that are [`Self::forget_contents`] of every demo it knows.
    pub fn all_contents_forgotten(&self) -> Changes {
        let entries = self.entries.iter();
        Changes {
            entries: entries
                .map(|(key, entry)| (key.clone(), Change::Replaced(entry.without_contents())))
                .collect(),
            archives: HashMap::new(),
        }
    }

    /// Notes that this run's walk found `path`.
    pub fn mark_seen(&mut self, path: &Path) {
        self.seen.insert(text(path));
    }

    /// Drops the entries under `roots` that this run's walk did not find: they
    /// were deleted, moved or renamed. Call only after a walk that finished.
    /// Kept all the same are those under a folder the walk `left_out`, or under
    /// a root where it found nothing at all (a cloud drive still starting), and
    /// what a read of a whole file found: a drive that lists half its files must
    /// not cost a backup its only proof, nor a damaged demo its mark. Zips are dropped only when the
    /// walk `listed_zips` (#929): a scan without "Show demos backed up in
    /// archives" keeps what the last one with it learned.
    pub fn prune_unseen_under(
        &mut self,
        roots: &[PathBuf],
        left_out: &[PathBuf],
        listed_zips: bool,
    ) {
        let seen_in = |root: &PathBuf| self.seen.iter().any(|k| Path::new(k).starts_with(root));
        let roots: Vec<PathBuf> = roots
            .iter()
            .filter_map(|r| std::fs::canonicalize(r).ok())
            .filter(seen_in)
            .collect();
        let left_out: Vec<PathBuf> = left_out.iter().map(|f| canonical_unopened(f)).collect();
        let gone = |keys: &mut dyn Iterator<Item = &String>| -> Vec<String> {
            let is_in = |folders: &[PathBuf], key: &str| {
                folders.iter().any(|f| Path::new(key).starts_with(f))
            };
            keys.filter(|k| !self.seen.contains(*k))
                .filter(|k| is_in(&roots, k) && !is_in(&left_out, k))
                .cloned()
                .collect()
        };
        let mut only_ends = self
            .entries
            .iter()
            .filter(|(_, e)| e.findings() == 0 || e.volume.is_none())
            .map(|(key, _)| key);
        let gone_demos = gone(&mut only_ends);
        let gone_zips = if listed_zips {
            gone(&mut self.archives.keys())
        } else {
            Vec::new()
        };
        for key in gone_demos {
            if let Some(entry) = self.entries.remove(&key) {
                let change = match self.changes.entries.get(&key) {
                    Some(Change::Replaced(_)) => Change::Forgot,
                    _ => Change::Pruned(entry),
                };
                self.changes.entries.insert(key, change);
            }
        }
        for key in gone_zips {
            self.archives.remove(&key);
            self.changes.archives.insert(key, None);
        }
    }

    /// What a save that failed left, for the runs after this one.
    pub fn unsaved(&self) -> Changes {
        self.changes.clone()
    }

    /// Goes by `unsaved` too, which another run is to save.
    pub fn go_by(&mut self, unsaved: &Changes) {
        unsaved
            .clone()
            .put_in(&mut self.entries, &mut self.archives);
    }

    /// Takes in `newer`, by a run after this one, over this one's changes.
    pub fn put_over(&mut self, mut newer: Changes) {
        newer.add_older(std::mem::take(&mut self.changes));
        self.go_by(&newer);
        self.changes = newer;
    }

    /// Takes in what a run before this one couldn't save, to know it and to
    /// save it.
    pub fn take_in(&mut self, unsaved: Changes) {
        self.changes.add_older(unsaved);
        self.changes
            .clone()
            .put_in(&mut self.entries, &mut self.archives);
    }

    pub fn has_changes(&self) -> bool {
        !self.changes.is_empty()
    }

    /// Writes this run's changes over `file` as it is now. A hash someone
    /// else saved for the same unchanged file is kept when this run did not
    /// learn it. After an error the changes are kept for another try. The first
    /// save that works answers where a file that couldn't be made out went.
    pub fn save(&mut self, file: &Path) -> io::Result<Option<PathBuf>> {
        self.save_by(file, |from, to| std::fs::rename(from, to))
    }

    /// [`Self::save`], giving files their names with `rename`.
    fn save_by(
        &mut self,
        file: &Path,
        rename: impl Fn(&Path, &Path) -> io::Result<()>,
    ) -> io::Result<Option<PathBuf>> {
        if !self.has_changes() {
            return Ok(None);
        }
        let _one_at_a_time = lock_or_recover(&SAVE_LOCK);
        let (saved, is_broken) = read_to_replace(file)?;
        let mut entries = saved.entries;
        let mut archives = saved.archives;
        self.changes.clone().put_in(&mut entries, &mut archives);
        let mut taken_in = saved.taken_in;
        taken_in.extend(&self.taken_in);
        taken_in.drain(..taken_in.len().saturating_sub(TAKEN_IN_KEPT));
        let json = serde_json::to_vec(&CacheFile {
            version: VERSION,
            entries,
            archives,
            archive_names: ARCHIVE_NAMES,
            taken_in: taken_in.clone(),
        })
        .map_err(io::Error::other)?;
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = file.with_extension("json.tmp");
        // On the disk before it takes the old one's place: a PC that lost power
        // in between would be left with a cut-off file.
        let mut written = std::fs::File::create(&tmp)?;
        written.write_all(&json)?;
        written.sync_all()?;
        drop(written);
        if is_broken {
            let aside = file.with_file_name(BROKEN_NAME);
            rename(file, &aside)?;
            self.set_aside = Some(aside);
        }
        rename(&tmp, file)?;
        self.saved_taken_in = taken_in;
        self.taken_in.clear();
        self.changes = Changes::default();
        Ok(self.set_aside.take())
    }
}

#[cfg(test)]
#[path = "key_cache_tests.rs"]
mod tests;
