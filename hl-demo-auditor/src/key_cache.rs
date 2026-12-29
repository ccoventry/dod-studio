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
    /// `full` of an earlier read, when a later one found other contents under
    /// the same size and time, or `full` is no proof any more: a drive that
    /// fails does that, and it says which of two files changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<u64>,
    /// It is a demo that a compare with its backup found damaged
    /// ([`KeyCache::demo_went_bad`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub went_bad: bool,
}

impl KeyEntry {
    /// The whole-file hash it had before it changed, if it did.
    pub fn held_before(&self) -> Option<u64> {
        self.was.or(self.full)
    }

    /// Without what a read of all of it found, but for what that was.
    fn without_contents(&self) -> Self {
        Self {
            tail: None,
            full: None,
            full_at: None,
            was: self.held_before(),
            ..self.clone()
        }
    }

    fn holds_for(&self, stamp: Stamp) -> bool {
        stamp.modified_ns != 0 && self.size == stamp.size && self.modified_ns == stamp.modified_ns
    }

    /// Adds what `old` knows of the same unchanged file and this one doesn't.
    fn learn_from(&mut self, old: &Self) {
        let is_same_file = old.size == self.size
            && old.modified_ns == self.modified_ns
            && old.volume == self.volume;
        if !is_same_file {
            return;
        }
        self.copy_of = self.copy_of.take().or_else(|| old.copy_of.clone());
        // Also one that found it bad. A time to come is a clock's that was ahead.
        let is_later = old.full_at > self.full_at && old.full_at <= seconds_now();
        if self.full.is_some() && is_later {
            let copy_of = self.copy_of.take();
            *self = Self {
                copy_of,
                ..old.clone()
            };
            return;
        }
        self.was = self.was.or(old.was).filter(|&was| self.full != Some(was));
        self.went_bad |= self.full.is_none() && old.went_bad;
        // A file that starts or ends as it didn't isn't what was read.
        let differs =
            |own: Option<u64>, old: Option<u64>| own.zip(old).is_some_and(|(a, b)| a != b);
        if self.head != old.head || differs(self.tail, old.tail) {
            return;
        }
        self.tail = self.tail.or(old.tail);
        if self.full.is_none() {
            (self.full, self.full_at) = (old.full, old.full_at);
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
    taken_in: u64,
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
                (Some(Change::Set(entry)), Change::Set(old)) => entry.learn_from(&old),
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
    /// What the file has of [`Self::mark_taken_in`], and what the next save is
    /// to write.
    saved_taken_in: u64,
    taken_in: Option<u64>,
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
    /// that can't be taken away then need not be taken in again.
    pub fn mark_taken_in(&mut self, id: u64) {
        self.taken_in = Some(id);
    }

    /// Whether the last [`Self::mark_taken_in`] saved in the file it was read
    /// from is of `id`. Saves that mark nothing leave that.
    pub fn has_taken_in(&self, id: u64) -> bool {
        self.saved_taken_in == id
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
        let old = self.sure_entry(path, stamp);
        self.set(
            text(path),
            KeyEntry {
                size: stamp.size,
                modified_ns: stamp.modified_ns,
                head,
                tail: None,
                full: None,
                full_at: None,
                volume: self.volumes.of(path),
                copy_of: None,
                was: old.as_ref().and_then(KeyEntry::held_before),
                went_bad: old.is_some_and(|e| e.went_bad),
            },
        );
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
    /// `path` is its canonical form, as the key pass names files. Nothing of a
    /// demo that went bad and still is: that waits for [`Self::remember_compared`],
    /// since its good backup can be put over it with the same size and time.
    pub fn remember_contents(&mut self, path: &Path, stamp: Stamp, hashes: ContentHashes) {
        let old = self.sure_entry(path, stamp);
        if old.is_some_and(|e| e.went_bad && e.was != Some(hashes.full)) {
            return;
        }
        self.remember_compared(path, stamp, hashes);
    }

    /// [`Self::remember_contents`] of a file read to compare it with its backup,
    /// or as one.
    pub fn remember_compared(&mut self, path: &Path, stamp: Stamp, hashes: ContentHashes) {
        // Read again, it is still the file Studio made.
        let copy_of = self.sure_entry(path, stamp).and_then(|e| e.copy_of);
        self.remember_all(path, stamp, hashes, copy_of);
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
        self.remember_all(path, stamp, hashes, copy_of);
    }

    fn remember_all(
        &mut self,
        path: &Path,
        stamp: Stamp,
        hashes: ContentHashes,
        copy_of: Option<PathBuf>,
    ) {
        if is_unnameable(path, stamp) || stamp.size != hashes.size {
            return;
        }
        let was = self
            .sure_entry(path, stamp)
            .and_then(|e| e.held_before())
            .filter(|&was| was != hashes.full);
        self.set(
            text(path),
            KeyEntry {
                size: stamp.size,
                modified_ns: stamp.modified_ns,
                head: hashes.head,
                tail: Some(hashes.tail),
                full: Some(hashes.full),
                full_at: seconds_now(),
                volume: self.volumes.of(path),
                copy_of,
                was,
                went_bad: false,
            },
        );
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

    /// The demo at `path` was found damaged, and a backup of it good. Its
    /// contents are forgotten, since one repaired from that backup has the same
    /// size and time; until all of it is read again it counts as bad.
    pub fn demo_went_bad(&mut self, path: &Path) {
        self.forget_contents(path);
        let key = text(path);
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.went_bad = true;
            let change = Change::Replaced(entry.clone());
            self.changes.entries.insert(key, change);
        }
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
    /// what is remembered of a whole file: a drive that lists half its files
    /// must not cost a backup its only proof. Zips are dropped only when the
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
            .filter(|(_, e)| e.full.is_none() || e.volume.is_none())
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
        let taken_in = self.taken_in.unwrap_or(saved.taken_in);
        let json = serde_json::to_vec(&CacheFile {
            version: VERSION,
            entries,
            archives,
            archive_names: ARCHIVE_NAMES,
            taken_in,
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
        self.changes = Changes::default();
        Ok(self.set_aside.take())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAMP: Stamp = Stamp {
        size: 10,
        modified_ns: 1_000,
    };

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("auditor_cache_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_entry_holds_only_for_the_same_size_and_modified_time() {
        let mut cache = KeyCache::default();
        let a = Path::new("a.dem");
        cache.put(a, STAMP, 7);
        assert_eq!(cache.entry(a, STAMP).map(|e| e.head), Some(7));
        let resized = Stamp { size: 11, ..STAMP };
        let touched = Stamp {
            modified_ns: 2_000,
            ..STAMP
        };
        assert_eq!(cache.entry(a, resized), None);
        assert_eq!(cache.entry(a, touched), None);
        assert_eq!(cache.entry(Path::new("b.dem"), STAMP), None);
        // A file the system gives no modified time is never remembered.
        cache.put(
            Path::new("c.dem"),
            Stamp {
                size: 1,
                modified_ns: 0,
            },
            1,
        );
        assert_eq!(
            cache.entry(
                Path::new("c.dem"),
                Stamp {
                    size: 1,
                    modified_ns: 0
                }
            ),
            None
        );
    }

    #[test]
    fn a_new_key_drops_the_old_stamps_hashes() {
        let mut cache = KeyCache::default();
        let a = Path::new("a.dem");
        let hashes = ContentHashes {
            size: 10,
            head: 1,
            tail: 2,
            full: 3,
        };
        cache.remember_contents(a, STAMP, hashes);
        assert_eq!(cache.entry(a, STAMP).and_then(|e| e.full), Some(3));
        let touched = Stamp {
            modified_ns: 2_000,
            ..STAMP
        };
        cache.put(a, touched, 9);
        let entry = cache.entry(a, touched).unwrap();
        assert_eq!((entry.head, entry.tail, entry.full), (9, None, None));
        // A tail for a stamp that no longer holds is not kept.
        cache.set_tail(a, STAMP, 5);
        assert_eq!(cache.entry(a, touched).unwrap().tail, None);
        cache.set_tail(a, touched, 5);
        assert_eq!(cache.entry(a, touched).unwrap().tail, Some(5));
    }

    #[test]
    fn it_survives_a_save_and_load_and_a_bad_file_starts_empty() {
        let dir = scratch("roundtrip");
        let file = dir.join("audit_keys.json");
        let mut cache = KeyCache::default();
        cache.put(Path::new(r"C:\demos\a.dem"), STAMP, 7);
        assert!(cache.has_changes());
        cache.save(&file).unwrap();
        assert!(!cache.has_changes());
        let loaded = KeyCache::load(&file);
        assert_eq!(
            loaded
                .entry(Path::new(r"C:\demos\a.dem"), STAMP)
                .map(|e| e.head),
            Some(7)
        );
        std::fs::write(&file, b"{not json").unwrap();
        assert!(KeyCache::load(&file).entries.is_empty());
        std::fs::write(&file, br#"{"version":999,"entries":{}}"#).unwrap();
        assert!(KeyCache::load(&file).entries.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_keeps_what_another_run_saved_meanwhile() {
        let dir = scratch("merge");
        let file = dir.join("audit_keys.json");
        let (a, b) = (Path::new("a.dem"), Path::new("b.dem"));
        // A scan loads the cache, then a delete remembers a's full hash.
        let mut scan = KeyCache::load(&file);
        let mut delete = KeyCache::load(&file);
        let hashes = ContentHashes {
            size: 10,
            head: 7,
            tail: 2,
            full: 3,
        };
        delete.remember_contents(a, STAMP, hashes);
        delete.save(&file).unwrap();
        // The scan saves its own key for a, without the full hash, and b.
        scan.put(a, STAMP, 7);
        scan.put(b, STAMP, 8);
        scan.save(&file).unwrap();
        let both = KeyCache::load(&file);
        assert_eq!(both.entry(a, STAMP).and_then(|e| e.full), Some(3));
        assert_eq!(both.entry(b, STAMP).map(|e| e.head), Some(8));
        // A forgotten file goes from the file too.
        let mut later = KeyCache::load(&file);
        later.forget(b);
        later.save(&file).unwrap();
        assert_eq!(KeyCache::load(&file).entry(b, STAMP), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn zip_listing() -> Vec<ZipDemoEntry> {
        vec![ZipDemoEntry {
            name: "a.dem".into(),
            size: 10,
            crc32: 5,
            no_crc: false,
            hashes: None,
            error: None,
        }]
    }

    #[test]
    fn a_zips_listing_and_hashes_hold_for_its_stamp_and_survive_a_save() {
        let dir = scratch("zips");
        let file = dir.join("audit_keys.json");
        let zip = Path::new(r"C:\demos\pack.zip");
        let hashes = ContentHashes {
            size: 10,
            head: 1,
            tail: 0,
            full: 3,
        };
        let mut cache = KeyCache::default();
        cache.put_archive(zip, STAMP, Ok(zip_listing()));
        cache.set_archive_hashes(zip, STAMP, "a.dem", Ok(hashes));
        let touched = Stamp {
            modified_ns: 2_000,
            ..STAMP
        };
        assert!(cache.archive(zip, touched).is_none());
        // A scan that loaded before this save lists the zip again without
        // the hashes: the save keeps them.
        let mut other = KeyCache::load(&file);
        cache.save(&file).unwrap();
        other.put_archive(zip, STAMP, Ok(zip_listing()));
        other.save(&file).unwrap();
        let loaded = KeyCache::load(&file);
        let entry = loaded.archive(zip, STAMP).unwrap();
        assert_eq!(entry.demos[0].hashes, Some(hashes));
        // A zip that can't be read is remembered with why.
        let mut bad = KeyCache::default();
        bad.put_archive(zip, STAMP, Err("not a zip".into()));
        assert_eq!(
            bad.archive(zip, STAMP).unwrap().error.as_deref(),
            Some("not a zip")
        );
        // An older file, without zips, still loads.
        std::fs::write(&file, br#"{"version":1,"entries":{}}"#).unwrap();
        assert!(KeyCache::load(&file).archives.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_listings_saved_with_zip_4s_names_are_listed_again_but_demo_keys_stay() {
        let dir = scratch("zip_names");
        let file = dir.join("audit_keys.json");
        let zip = Path::new(r"C:\demos\pack.zip");
        let demo = Path::new(r"C:\demos\a.dem");
        let mut cache = KeyCache::default();
        cache.put(demo, STAMP, 7);
        cache.put_archive(zip, STAMP, Ok(zip_listing()));
        cache.save(&file).unwrap();
        assert!(KeyCache::load(&file).archive(zip, STAMP).is_some());
        // The same file as a zip 4 build wrote it: no `archive_names`.
        let mut json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        json.as_object_mut().unwrap().remove("archive_names");
        std::fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
        let loaded = KeyCache::load(&file);
        assert!(loaded.archive(zip, STAMP).is_none());
        assert_eq!(loaded.entry(demo, STAMP).map(|e| e.head), Some(7));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn entries_under_a_walked_root_that_the_walk_missed_are_dropped() {
        let dir = std::fs::canonicalize(scratch("prune")).unwrap();
        let (here, gone) = (dir.join("here.dem"), dir.join("gone.dem"));
        let elsewhere = PathBuf::from(r"Z:\elsewhere\x.dem");
        let mut cache = KeyCache::default();
        for p in [&here, &gone, &elsewhere] {
            cache.put(p, STAMP, 1);
        }
        let gone_zip = dir.join("gone.zip");
        cache.put_archive(&gone_zip, STAMP, Ok(zip_listing()));
        cache.mark_seen(&here);
        // A walk that didn't list zips keeps them.
        cache.prune_unseen_under(std::slice::from_ref(&dir), &[], false);
        assert!(cache.archive(&gone_zip, STAMP).is_some());
        assert!(cache.entry(&gone, STAMP).is_none());
        cache.prune_unseen_under(std::slice::from_ref(&dir), &[], true);
        assert!(cache.archive(&gone_zip, STAMP).is_none());
        assert!(cache.entry(&here, STAMP).is_some());
        assert!(cache.entry(&gone, STAMP).is_none());
        assert!(cache.entry(&elsewhere, STAMP).is_some(), "not walked");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A drive that is there and lists nothing yet: Google Drive starting.
    #[test]
    fn nothing_under_a_folder_that_listed_no_file_is_dropped() {
        let dir = std::fs::canonicalize(scratch("prune_empty")).unwrap();
        let (full, empty) = (dir.join("full"), dir.join("empty"));
        for folder in [&full, &empty] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let (here, gone) = (full.join("here.dem"), full.join("gone.dem"));
        let not_listed = empty.join("a.dem");
        let mut cache = KeyCache::default();
        for p in [&here, &gone, &not_listed] {
            cache.put(p, STAMP, 1);
        }
        cache.mark_seen(&here);
        cache.prune_unseen_under(&[full, empty], &[], false);
        assert!(cache.entry(&gone, STAMP).is_none());
        assert!(cache.entry(&not_listed, STAMP).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cut_off_file_is_set_aside_not_overwritten() {
        let dir = scratch("cut_off");
        let file = dir.join("audit_keys.json");
        let mut cache = KeyCache::default();
        cache.put(Path::new("a.dem"), STAMP, 7);
        cache.save(&file).unwrap();
        let whole = std::fs::read(&file).unwrap();
        let cut_off = &whole[..whole.len() / 2];
        std::fs::write(&file, cut_off).unwrap();
        assert!(KeyCache::read(&file).is_err());
        let mut later = KeyCache::load(&file);
        later.put(Path::new("b.dem"), STAMP, 8);
        let set_aside = later.save(&file).unwrap();
        assert_eq!(set_aside, Some(dir.join(BROKEN_NAME)));
        assert_eq!(std::fs::read(dir.join(BROKEN_NAME)).unwrap(), cut_off);
        assert!(KeyCache::read(&file).is_ok(), "the new one is whole");
        assert!(
            KeyCache::load(&file)
                .entry(Path::new("b.dem"), STAMP)
                .is_some()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_may_still_be_there_is_not_dropped() {
        let dir = std::fs::canonicalize(scratch("prune_kept")).unwrap();
        let hashes = ContentHashes {
            size: 10,
            head: 1,
            tail: 2,
            full: 3,
        };
        let closed = dir.join("closed");
        std::fs::create_dir_all(&closed).unwrap();
        let (here, in_closed) = (dir.join("here.dem"), closed.join("a.dem"));
        let (whole, ends) = (dir.join("whole.dem"), dir.join("ends.dem"));
        let mut cache = KeyCache::default().by_drive(|_| Some(7));
        cache.remember_contents(&whole, STAMP, hashes);
        for p in [&here, &in_closed, &ends] {
            cache.put(p, STAMP, 1);
        }
        cache.mark_seen(&here);
        cache.prune_unseen_under(std::slice::from_ref(&dir), &[closed], false);
        let is_kept = [&here, &in_closed, &whole, &ends].map(|p| cache.entry(p, STAMP).is_some());
        assert_eq!(is_kept, [true, true, true, false]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_another_drive_at_the_same_letter_held_is_not_this_ones() {
        let dir = scratch("two_sticks");
        let file = dir.join("audit_keys.json");
        let demo = Path::new(r"E:\demos\a.dem");
        let hashes = ContentHashes {
            size: 10,
            head: 1,
            tail: 2,
            full: 3,
        };
        // A Studio before #1331 names no drive.
        let mut older = KeyCache::load(&file);
        older.remember_contents(demo, STAMP, hashes);
        older.save(&file).unwrap();
        let mut one = KeyCache::load(&file).by_drive(|_| Some(1));
        assert!(one.entry(demo, STAMP).is_some());
        assert_eq!(one.sure_entry(demo, STAMP), None);
        // Read again, it is this drive's, without what nobody read of it.
        one.put(demo, STAMP, 9);
        one.save(&file).unwrap();
        let one = KeyCache::load(&file).by_drive(|_| Some(1));
        let entry = one.sure_entry(demo, STAMP).unwrap();
        assert_eq!((entry.head, entry.tail, entry.full), (9, None, None));
        let other = KeyCache::load(&file).by_drive(|_| Some(2));
        assert_eq!(other.entry(demo, STAMP), None);
        // The drive says nothing now, as a server can.
        let silent = KeyCache::load(&file).by_drive(|_| None);
        assert_eq!(silent.entry(demo, STAMP), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A virus scan or a sync program can hold it for a moment.
    #[test]
    fn a_file_that_can_not_be_read_now_is_left_as_it_is() {
        let dir = scratch("unreadable");
        // A folder in its place can't be read on any system.
        let file = dir.join("audit_keys.json");
        std::fs::create_dir_all(&file).unwrap();
        let mut cache = KeyCache::load(&file);
        cache.put(Path::new("a.dem"), STAMP, 7);
        assert!(cache.save(&file).is_err());
        assert!(cache.has_changes(), "for a later save");
        assert!(file.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Windows allows such a name too; only here can the test write one.
    #[cfg(unix)]
    #[test]
    fn two_names_that_are_no_text_are_not_one() {
        use std::os::unix::ffi::OsStrExt;
        let named = |bytes: &'static [u8]| Path::new(std::ffi::OsStr::from_bytes(bytes));
        let mut cache = KeyCache::default();
        cache.put(named(b"a\xff.dem"), STAMP, 7);
        assert_eq!(cache.entry(named(b"a\xfe.dem"), STAMP), None);
    }

    const WHOLE: ContentHashes = ContentHashes {
        size: 10,
        head: 1,
        tail: 2,
        full: 3,
    };

    #[test]
    fn what_a_failed_write_did_not_save_is_saved_by_the_next() {
        let dir = scratch("failed_write");
        let file = dir.join("audit_keys.json");
        // A folder where the new file is written: the write fails.
        let in_the_way = dir.join("audit_keys.json.tmp");
        std::fs::create_dir_all(&in_the_way).unwrap();
        let demo = Path::new("a.dem");
        let mut cache = KeyCache::load(&file);
        cache.remember_contents(demo, STAMP, WHOLE);
        assert!(cache.save(&file).is_err());
        std::fs::remove_dir(&in_the_way).unwrap();
        cache.save(&file).unwrap();
        let saved = KeyCache::load(&file).entry(demo, STAMP);
        assert_eq!(saved.and_then(|e| e.full), Some(3));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Another program can have the file open when the new one takes its place.
    #[test]
    fn what_a_failed_rename_did_not_save_is_saved_by_the_next() {
        let dir = scratch("failed_rename");
        let file = dir.join("audit_keys.json");
        std::fs::write(&file, b"{\"version\":1,").unwrap();
        let demo = Path::new("a.dem");
        let mut cache = KeyCache::load(&file);
        cache.remember_contents(demo, STAMP, WHOLE);
        // The damaged one is set aside, and the new one can't take its place.
        let refused = |from: &Path, to: &Path| match to == file {
            true => Err(io::ErrorKind::PermissionDenied.into()),
            false => std::fs::rename(from, to),
        };
        assert!(cache.save_by(&file, refused).is_err());
        assert!(cache.has_changes());
        // Told by the save that works, once.
        let aside = dir.join(BROKEN_NAME);
        assert_eq!(cache.save(&file).unwrap(), Some(aside));
        let saved = KeyCache::load(&file).entry(demo, STAMP);
        assert_eq!(saved.and_then(|e| e.full), Some(3));
        cache.put(Path::new("b.dem"), STAMP, 1);
        assert_eq!(cache.save(&file).unwrap(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_file_stays_until_a_new_one_is_written() {
        let dir = scratch("broken_stays");
        let file = dir.join("audit_keys.json");
        std::fs::write(&file, b"{\"version\":1,").unwrap();
        std::fs::create_dir_all(dir.join("audit_keys.json.tmp")).unwrap();
        let mut cache = KeyCache::load(&file);
        cache.put(Path::new("a.dem"), STAMP, 1);
        assert!(cache.save(&file).is_err());
        assert!(file.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Windows allows such a folder name too; only here can the test write one.
    #[cfg(unix)]
    #[test]
    fn a_demo_whose_path_is_no_text_costs_no_save() {
        use std::os::unix::ffi::OsStrExt;
        let dir = scratch("copy_of_no_text");
        let file = dir.join("audit_keys.json");
        let (copy, demo) = (
            Path::new("copy.dem"),
            std::ffi::OsStr::from_bytes(b"d\xff/a.dem"),
        );
        let mut cache = KeyCache::load(&file);
        cache.remember_copy_of(copy, STAMP, WHOLE, Path::new(demo));
        cache.save(&file).unwrap();
        let entry = KeyCache::load(&file).entry(copy, STAMP).unwrap();
        assert_eq!((entry.full, entry.copy_of), (Some(3), None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// It may be of another stick that was at this letter.
    #[test]
    fn a_proof_without_its_drive_is_not_taken_over() {
        let dir = scratch("proof_no_drive");
        let file = dir.join("audit_keys.json");
        let (copy, demo) = (Path::new("copy.dem"), Path::new("a.dem"));
        let mut before = KeyCache::load(&file);
        before.remember_copy_of(copy, STAMP, WHOLE, demo);
        before.save(&file).unwrap();
        let mut now = KeyCache::load(&file).by_drive(|_| Some(1));
        now.remember_contents(copy, STAMP, WHOLE);
        assert_eq!(now.entry(copy, STAMP).unwrap().copy_of, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Duplicates looks while Back Up runs.
    #[test]
    fn a_prune_does_not_drop_what_was_read_whole_meanwhile() {
        let dir = std::fs::canonicalize(scratch("prune_newer")).unwrap();
        let file = dir.join("audit_keys.json");
        let (here, copy) = (dir.join("here.dem"), dir.join("copy.dem"));
        let mut before = KeyCache::load(&file);
        before.put(&copy, STAMP, 1);
        before.save(&file).unwrap();
        let mut scan = KeyCache::load(&file);
        let mut backup = KeyCache::load(&file);
        backup.remember_contents(&copy, STAMP, WHOLE);
        backup.save(&file).unwrap();
        scan.mark_seen(&here);
        scan.prune_unseen_under(std::slice::from_ref(&dir), &[], false);
        scan.save(&file).unwrap();
        let saved = KeyCache::load(&file).entry(&copy, STAMP);
        assert_eq!(saved.and_then(|e| e.full), Some(3));
        // One that nobody read since goes.
        let mut scan = KeyCache::load(&file);
        let gone = dir.join("gone.dem");
        scan.put(&gone, STAMP, 1);
        scan.save(&file).unwrap();
        scan.mark_seen(&here);
        scan.prune_unseen_under(std::slice::from_ref(&dir), &[], false);
        scan.save(&file).unwrap();
        assert_eq!(KeyCache::load(&file).entry(&gone, STAMP), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_keeps_when_and_from_what_a_whole_file_was_remembered() {
        let dir = scratch("merge_whole");
        let file = dir.join("audit_keys.json");
        let (copy, demo) = (Path::new("copy.dem"), Path::new("a.dem"));
        let mut scan = KeyCache::load(&file);
        let mut backup = KeyCache::load(&file);
        backup.remember_copy_of(copy, STAMP, WHOLE, demo);
        backup.save(&file).unwrap();
        scan.put(copy, STAMP, 1);
        scan.save(&file).unwrap();
        let mut both = KeyCache::load(&file);
        let entry = both.entry(copy, STAMP).unwrap();
        assert!(entry.full_at.is_some());
        assert_eq!(entry.copy_of.as_deref(), Some(demo));
        // Compared again, it is still that copy; changed, it may be anything.
        both.remember_contents(copy, STAMP, WHOLE);
        assert_eq!(both.entry(copy, STAMP).unwrap().copy_of, entry.copy_of);
        let touched = Stamp {
            modified_ns: 2_000,
            ..STAMP
        };
        both.remember_contents(copy, touched, WHOLE);
        assert_eq!(both.entry(copy, touched).unwrap().copy_of, None);
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// The changes of a job that learned `hashes` of `path` and couldn't save.
    fn unsaved_read(path: &Path) -> Changes {
        let mut job = KeyCache::default();
        job.remember_contents(path, STAMP, WHOLE);
        job.unsaved()
    }

    #[test]
    fn a_delete_stays_a_delete_after_a_save_that_failed() {
        let demo = Path::new("a.dem");
        // Deleted by a job that knew of the read, and by one that didn't.
        let mut knew = KeyCache::default();
        knew.take_in(unsaved_read(demo));
        knew.forget(demo);
        let mut did_not = KeyCache::default();
        did_not.forget(demo);
        for (i, mut job) in [knew, did_not].into_iter().enumerate() {
            let file = scratch(&format!("deleted_{i}")).join("audit_keys.json");
            job.take_in(unsaved_read(demo));
            job.save(&file).unwrap();
            assert_eq!(KeyCache::load(&file).entry(demo, STAMP), None);
        }
    }

    /// The next save must not learn it back from the file on the disk, also not
    /// when a scan has the file again first, or after a save that failed.
    #[test]
    fn what_was_forgotten_is_not_learned_back() {
        let demo = Path::new("a.dem");
        let forget: [fn(&mut KeyCache, &Path); 2] = [KeyCache::forget, KeyCache::forget_contents];
        for (i, forget) in forget.into_iter().enumerate() {
            let saved = |name: &str| {
                let file = scratch(&format!("{name}_{i}")).join("audit_keys.json");
                let mut job = KeyCache::default();
                job.remember_copy_of(demo, STAMP, WHOLE, Path::new("of.dem"));
                job.save(&file).unwrap();
                (KeyCache::load(&file), file)
            };
            let check = |mut job: KeyCache, file: &Path| {
                job.put(demo, STAMP, 1);
                job.set_tail(demo, STAMP, 2);
                job.save(file).unwrap();
                let entry = KeyCache::load(file).entry(demo, STAMP).unwrap();
                assert_eq!(
                    (entry.tail, entry.full, entry.full_at),
                    (Some(2), None, None)
                );
            };
            let (mut same_job, file) = saved("same_job");
            forget(&mut same_job, demo);
            check(same_job, &file);

            let (mut failed, file) = saved("next_job");
            forget(&mut failed, demo);
            let mut next = KeyCache::load(&file);
            next.take_in(failed.unsaved());
            assert_eq!(next.entry(demo, STAMP).and_then(|e| e.full), None);
            check(next, &file);

            // The next job had begun before the save failed.
            let (mut next, file) = saved("overlapping");
            next.put(demo, STAMP, 1);
            next.take_in(failed.unsaved());
            check(next, &file);
        }
    }

    /// The next job's walk missed the file.
    #[test]
    fn a_prune_leaves_nothing_of_what_was_forgotten() {
        let dir = scratch("forgotten_pruned");
        let file = dir.join("audit_keys.json");
        let demos = ["a.dem", "b.dem"].map(|name| {
            std::fs::write(dir.join(name), b"x").unwrap();
            std::fs::canonicalize(dir.join(name)).unwrap()
        });
        let mut job = KeyCache::default();
        job.remember_contents(&demos[0], STAMP, WHOLE);
        job.save(&file).unwrap();
        job.forget_contents(&demos[0]);
        job.mark_seen(&demos[1]);
        job.prune_unseen_under(std::slice::from_ref(&dir), &[], false);
        job.save(&file).unwrap();
        assert_eq!(KeyCache::load(&file).entry(&demos[0], STAMP), None);
    }

    #[test]
    fn a_key_put_after_an_older_one_that_replaced_learns_from_that_one_only() {
        let demo = Path::new("a.dem");
        let file = scratch("replaced_older").join("audit_keys.json");
        let mut saved = KeyCache::default();
        saved.remember_contents(demo, STAMP, WHOLE);
        saved.save(&file).unwrap();
        let mut older = KeyCache::load(&file);
        older.forget(demo);
        older.put(demo, STAMP, 1);
        older.set_tail(demo, STAMP, 7);
        let mut job = KeyCache::default();
        job.put(demo, STAMP, 1);
        job.take_in(older.unsaved());
        job.save(&file).unwrap();
        let entry = KeyCache::load(&file).entry(demo, STAMP).unwrap();
        assert_eq!((entry.tail, entry.full), (Some(7), None));
    }

    #[test]
    fn a_copy_whose_contents_are_forgotten_is_still_the_one_studio_made() {
        let copy = Path::new("a.dem");
        let mut job = KeyCache::default();
        job.remember_copy_of(copy, STAMP, WHOLE, Path::new("of.dem"));
        job.forget_contents(copy);
        let entry = job.entry(copy, STAMP).unwrap();
        assert_eq!(
            (entry.head, entry.tail, entry.full),
            (WHOLE.head, None, None)
        );
        assert_eq!(entry.copy_of, Some(PathBuf::from("of.dem")));
        // Read again, it is remembered again.
        job.remember_contents(copy, STAMP, WHOLE);
        assert_eq!(job.entry(copy, STAMP).unwrap().full, Some(WHOLE.full));
    }

    /// A scan that began before a compare found the demo bad, and saves after it.
    #[test]
    fn a_demo_that_went_bad_stays_so_after_an_older_job_saves() {
        let demo = Path::new("a.dem");
        let file = scratch("bad_older").join("audit_keys.json");
        let mut saved = KeyCache::default();
        saved.remember_contents(demo, STAMP, WHOLE);
        saved.save(&file).unwrap();
        let mut scan = KeyCache::load(&file);
        scan.put(demo, STAMP, 1);
        scan.set_tail(demo, STAMP, 2);
        // Another scan read all of it while it still was good.
        let read = |full_at| {
            let mut changes = unsaved_read(demo);
            let Some(Change::Set(entry)) = changes.entries.get_mut(&text(demo)) else {
                panic!("it was read");
            };
            entry.full_at = full_at;
            let mut job = KeyCache::default();
            job.take_in(changes);
            job
        };
        let mut compare = KeyCache::load(&file);
        compare.demo_went_bad(demo);
        compare.save(&file).unwrap();
        for mut job in [scan, read(Some(1_000))] {
            job.save(&file).unwrap();
            let entry = KeyCache::load(&file).entry(demo, STAMP).unwrap();
            assert_eq!(
                (entry.full, entry.was, entry.went_bad),
                (None, Some(3), true)
            );
        }
        // One read after it, found good, is good.
        read(seconds_now().map(|now| now + 1)).save(&file).unwrap();
        let entry = KeyCache::load(&file).entry(demo, STAMP).unwrap();
        assert_eq!(
            (entry.full, entry.was, entry.went_bad),
            (Some(3), None, false)
        );
        // That time is one to come, so it holds nothing up.
        let mut other = KeyCache::default();
        other.remember_contents(demo, STAMP, ContentHashes { full: 4, ..WHOLE });
        other.save(&file).unwrap();
        let entry = KeyCache::load(&file).entry(demo, STAMP).unwrap();
        assert_eq!(entry.full, Some(4));
    }

    #[test]
    fn a_file_read_again_says_what_it_was_until_it_is_that_again() {
        let file = Path::new("a.dem");
        let mut job = KeyCache::default();
        let mut read = |full| {
            job.remember_contents(file, STAMP, ContentHashes { full, ..WHOLE });
            job.entry(file, STAMP).unwrap().was
        };
        assert_eq!(
            [read(3), read(4), read(5), read(3), read(3)],
            [None, Some(3), Some(3), None, None]
        );
        // Another file under its name says nothing of it.
        let other = Stamp {
            modified_ns: 2_000,
            ..STAMP
        };
        job.forget_contents(file);
        job.remember_contents(file, other, WHOLE);
        assert_eq!(job.entry(file, other).unwrap().was, None);
    }

    #[test]
    fn a_prune_does_not_drop_what_could_not_be_saved_meanwhile() {
        let demo = Path::new("a.dem");
        let pruned = |entry: KeyEntry| {
            let mut job = KeyCache::default();
            let change = Change::Pruned(entry);
            job.changes.entries.insert(text(demo), change);
            job.take_in(unsaved_read(demo));
            job.entry(demo, STAMP).and_then(|e| e.full)
        };
        let mut only_head = KeyCache::default();
        only_head.put(demo, STAMP, 1);
        assert_eq!(pruned(only_head.entry(demo, STAMP).unwrap()), Some(3));
        let mut whole = KeyCache::default();
        whole.take_in(unsaved_read(demo));
        assert_eq!(pruned(whole.entry(demo, STAMP).unwrap()), None);
    }

    #[test]
    fn what_a_job_read_itself_is_newer_than_what_it_takes_in() {
        let demo = Path::new("a.dem");
        let mut job = KeyCache::default();
        let changed = Stamp {
            modified_ns: 2_000,
            ..STAMP
        };
        job.put(demo, changed, 5);
        job.take_in(unsaved_read(demo));
        assert_eq!(job.entry(demo, changed).map(|e| e.head), Some(5));
    }

    #[test]
    fn a_zip_read_in_full_is_known_after_a_save_that_failed() {
        let zip = Path::new("a.zip");
        let demo = |hashes| ZipDemoEntry {
            name: "a.dem".into(),
            size: 10,
            crc32: 0,
            no_crc: false,
            hashes,
            error: None,
        };
        let listed = |hashes| {
            let mut job = KeyCache::default();
            job.put_archive(zip, STAMP, Ok(vec![demo(hashes)]));
            job
        };
        let hashes = |job: &KeyCache| job.archive(zip, STAMP).unwrap().demos[0].hashes;
        let unsaved = listed(Some(WHOLE)).unsaved();
        for mut job in [KeyCache::default(), listed(None)] {
            job.take_in(unsaved.clone());
            assert_eq!(hashes(&job), Some(WHOLE));
        }
    }
}
