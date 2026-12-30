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

use crate::save_lock;
use crate::volumes::Volumes;
use crate::{ContentHashes, Md5, Stamp, ZipDemoEntry, canonical_unopened};
use lock_recover::lock_or_recover;
use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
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
    /// [`crate::FileKey::header_hash`]; 0 where nothing was read of it
    /// ([`KeyCache::head`]).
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
    /// The MD5 of what `full` is of, once it was compared with the checksum a
    /// cloud drive keeps of its copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub md5: Option<Md5>,
    /// The serial number of the drive it was on ([`KeyCache::by_drive`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<u32>,
    /// The path of the demo that Studio made this new file from, so it was
    /// another file then ([`KeyCache::remember_copy_of`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_of: Option<PathBuf>,
    /// It was the same as its backup, or as the demo it is one of, when all of
    /// both was last read: `full` is what a later read has to find.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    is_good: bool,
    /// `full` from when it `is_good`, once this file holds something else under
    /// the same size and time, as on a failing drive, or that was forgotten.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<u64>,
    /// A read of all of it found something else than `was`, and nothing since
    /// found it good again ([`KeyCache::found_good`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub went_bad: bool,
    /// Names what was found of its contents last ([`new_id`]); 0 where nothing
    /// was, or by a version that gave no names.
    #[serde(default, skip_serializing_if = "is_zero")]
    finding: u64,
    /// The last [`KNEW_KEPT`] findings that the job which made this entry knew
    /// of, or [`KNEW_ALL`]: this one is newer. Not kept in the file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    knew: Vec<u64>,
    /// What an analysis found that had all of the demo in memory anyway. Never of
    /// other contents than `full`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysed: Option<Analysed>,
}

/// The whole-file hashes of a demo from the bytes it was analysed from. Kept
/// apart from [`KeyEntry::full`], which proves a backup: Windows may have had
/// those bytes in memory still, from writing the file, so they say what the demo
/// holds, but not that a backup can be read from its drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Analysed {
    /// As [`KeyEntry::full`].
    pub full: u64,
    pub md5: Md5,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// [`KeyEntry::knew`] of a new file at a name whose old one is gone.
const KNEW_ALL: u64 = u64::MAX;
const KNEW_KEPT: usize = 8;

/// A number that no other call answers, nor one of a Studio before this one.
pub fn new_id() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |now| u64::try_from(now.as_nanos()).unwrap_or(0));
    let last = LAST.fetch_max(now, Ordering::Relaxed);
    if now > last {
        return now;
    }
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

impl KeyEntry {
    /// The whole-file hash it had when it last was good.
    pub fn held_before(&self) -> Option<u64> {
        self.was.or(self.full.filter(|_| self.is_good))
    }

    /// The hash of all of a demo that backups are looked for. Never for the
    /// backup itself ([`Analysed`]).
    pub fn full_of_demo(&self) -> Option<u64> {
        self.full.or(self.analysed.map(|a| a.full))
    }

    /// The MD5 of such a demo.
    pub fn md5_of_demo(&self) -> Option<Md5> {
        self.md5.or(self.analysed.map(|a| a.md5))
    }

    /// The MD5 of [`Self::held_before`], as far as is known.
    pub fn md5_held_before(&self) -> Option<Md5> {
        let held = self.held_before()?;
        let is_of = |full: Option<u64>| full == Some(held);
        let analysed = self.analysed.filter(|a| is_of(Some(a.full)));
        self.md5
            .filter(|_| is_of(self.full))
            .or(analysed.map(|a| a.md5))
    }

    /// Whether an analysis is all that found something of its contents.
    fn is_only_analysed(&self) -> bool {
        self.analysed.is_some() && self.full.is_none() && !self.went_bad
    }

    /// Whether anything was found of its contents.
    fn has_finding(&self) -> bool {
        self.finding != 0 || self.full.is_some()
    }

    /// [`Self::knew`] of what is found of this file next.
    fn known_by_next(&self) -> Vec<u64> {
        let mut knew = self.knew.clone();
        knew.push(self.finding);
        knew.drain(..knew.len().saturating_sub(KNEW_KEPT));
        knew
    }

    /// Without what a read of all of it found, but for what that was.
    fn without_contents(&self) -> Self {
        Self {
            tail: None,
            full: None,
            md5: None,
            analysed: None,
            // One with no name is told from what is found later by its time.
            full_at: self.full_at.filter(|_| self.finding == 0),
            was: self.held_before(),
            is_good: false,
            finding: new_id(),
            knew: self.known_by_next(),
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
        let own_head = self.known_head();
        let heads = own_head.zip(old.known_head());
        let has_other_ends = heads.is_some_and(|(a, b)| a != b) || differs;
        let copy_of = self.copy_of.take().or_else(|| old.copy_of.clone());
        let analysed = [self.analysed, old.analysed];
        let is_good_by = |a: &Self, read: &Self| a.is_analysis_of(read) && a.was == read.full;
        let is_good = is_good_by(self, old) || is_good_by(old, self);
        let tail = self.tail.or(old.tail).filter(|_| !has_other_ends);
        if !self.has_finding() && has_other_ends {
            if old.has_finding() {
                self.replace_contents_of(old);
            }
        } else if !self.has_finding() || self.is_older_than(old) || self.is_analysis_of(old) {
            *self = Self {
                tail: tail.or(old.tail),
                ..old.clone()
            };
        } else {
            if !self.knew_of(old) && !old.is_analysis_of(self) {
                self.settle_with(old);
            }
            // The end goes with the contents, also when they were forgotten.
            if self.full.is_some() {
                self.tail = self.tail.or(tail);
                self.md5 = self.md5.or(old.md5.filter(|_| old.full == self.full));
            }
        }
        // Of a file that was read, what any analysis found of the same contents.
        let is_of_full = |a: &Analysed| self.full == Some(a.full);
        self.analysed = self
            .analysed
            .or(analysed.into_iter().flatten().find(is_of_full));
        if is_good {
            (self.is_good, self.was, self.went_bad) = (true, None, false);
        }
        self.copy_of = copy_of;
        self.head = self.known_head().or(own_head).unwrap_or(old.head);
    }

    /// Whether all it says is what `other`, by a read, says too.
    fn is_analysis_of(&self, other: &Self) -> bool {
        self.is_only_analysed() && other.full.is_some() && self.full_of_demo() == other.full
    }

    fn known_head(&self) -> Option<u64> {
        Some(self.head).filter(|&head| head != 0)
    }

    fn knew_of(&self, old: &Self) -> bool {
        let is_same = self.finding == old.finding;
        let has = |id| self.knew.contains(&id);
        old.finding != 0 && (is_same || has(old.finding) || has(KNEW_ALL))
    }

    /// Whether what `old` says replaces this. An analysis replaces no read that
    /// says the same, nor one that found the file bad.
    fn is_older_than(&self, old: &Self) -> bool {
        let is_weaker = old.is_only_analysed() && (self.went_bad || old.is_analysis_of(self));
        self.is_older_finding(old) && !is_weaker
    }

    /// Whether `old`, by a job that this one's didn't know of, was found later.
    fn is_older_finding(&self, old: &Self) -> bool {
        let times = self.found_at().zip(old.found_at());
        !self.knew_of(old) && times.is_some_and(|(own, old)| own < old)
    }

    /// When its contents were read or forgotten. `None` for a time to come: the
    /// clock was ahead, or is behind.
    fn found_at(&self) -> Option<u64> {
        let at = self.full_at.unwrap_or(0);
        (Some(at) <= seconds_now()).then_some(at)
    }

    /// Its start or end isn't what it was when all of it was read, so its
    /// contents aren't either.
    fn replace_contents_of(&mut self, old: &Self) {
        let was = old.held_before();
        let is_news = was.is_some() || old.full.is_some();
        *self = Self {
            was,
            went_bad: was.is_some(),
            full_at: if is_news { seconds_now() } else { old.full_at },
            finding: if is_news { new_id() } else { old.finding },
            md5: None,
            analysed: None,
            ..self.clone()
        };
    }

    /// Takes the place of `old`, which another job found that this one's didn't
    /// know of, and not later.
    fn settle_with(&mut self, old: &Self) {
        let times = self.found_at().zip(old.found_at());
        // Windows can have had the good contents in memory still.
        let is_weaker = self.is_only_analysed() && old.went_bad;
        let is_later = !is_weaker && times.is_some_and(|(own, old)| own > old);
        self.finding = new_id();
        let holds = self.full_of_demo();
        if self.full == old.full && holds == old.full_of_demo() && self.went_bad == old.went_bad {
            self.is_good |= old.is_good;
            self.was = self.was.or(old.was).filter(|_| !self.is_good);
            return;
        }
        let was = self.held_before().or(old.held_before());
        if !is_later {
            (self.tail, self.full, self.full_at) = (None, None, seconds_now());
            (self.md5, self.analysed) = (None, None);
            self.went_bad |= old.went_bad;
        } else if holds.is_some() {
            self.went_bad = was.is_some_and(|was| holds != Some(was));
        }
        self.is_good = self.full.is_some() && self.full == was;
        self.was = was.filter(|_| !self.is_good);
    }
}

/// The time now, in seconds since 1970.
fn seconds_now() -> Option<u64> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    Some(now.as_secs())
}

/// The hashes of a file as `stamp` says that nothing was read of. A scan reads
/// its start and end anew where it has no `tail`.
fn nothing_of(stamp: Stamp) -> ContentHashes {
    ContentHashes {
        size: stamp.size,
        head: 0,
        tail: 0,
        full: 0,
    }
}

/// The checksum a cloud drive told of a file, and what the file was like then.
/// The drive goes on telling the old one after a change, until it has worked out
/// the new one ([`KeyCache::is_told_of_it_now`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct ToldEntry {
    size: u64,
    modified_ns: u64,
    md5: Md5,
    /// The file changed since, and the drive still tells the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    changed: Option<ChangedSince>,
}

/// A changed file as it was first seen, in seconds since 1970.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct ChangedSince {
    size: u64,
    modified_ns: u64,
    seen_at: u64,
}

/// How long a file of the same size but another date has to stay as it is, with
/// the checksum of before, until only its date counts as changed: far longer than
/// an upload that is slow or waits for the network. A drive that is full, paused
/// or signed out for that long is taken for one that is done, since without an end
/// a program that touches the dates would cost all its files their checksum for
/// good.
const ONLY_THE_DATE_SECONDS: u64 = 7 * 24 * 60 * 60;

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
    /// As `archives`, no version of its own.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    told: HashMap<String, ToldEntry>,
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

/// What a run did to what a drive told, as [`Change`] says of an entry.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
enum ToldChange {
    Set(ToldEntry),
    Pruned(ToldEntry),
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
    #[serde(default)]
    told: HashMap<String, ToldChange>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.archives.is_empty() && self.told.is_empty()
    }

    /// Writes the changes over `entries`, `archives` and what drives `told`. A
    /// hash that is there for the same unchanged file stays when the change
    /// doesn't have it.
    fn put_in(
        self,
        entries: &mut HashMap<String, KeyEntry>,
        archives: &mut HashMap<String, ArchiveEntry>,
        told: &mut HashMap<String, ToldEntry>,
    ) {
        for (key, change) in self.told {
            match change {
                ToldChange::Set(entry) => {
                    told.insert(key, entry);
                }
                ToldChange::Pruned(entry) if told.get(&key) == Some(&entry) => {
                    told.remove(&key);
                }
                ToldChange::Pruned(_) => {}
            }
        }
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
                Change::Replaced(mut entry) => {
                    let later = entries.get(&key).filter(|old| !entry.knew_of(old));
                    if let Some(old) = later.filter(|_| entry.has_finding()) {
                        entry.learn_from(old);
                    }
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
        for (key, old) in older.told {
            match (self.told.get(&key), old) {
                (None, _) => {
                    self.told.insert(key, old);
                }
                // As for an entry above.
                (Some(ToldChange::Pruned(entry)), ToldChange::Set(old)) if *entry != old => {
                    self.told.insert(key, ToldChange::Set(old));
                }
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
    told: HashMap<String, ToldEntry>,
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
            told: saved.told,
            saved_taken_in: saved.taken_in,
            ..Self::default()
        })
    }

    /// Has the next save write that what `id` names is in the file: something
    /// that can't be taken away then need not be taken in again. The file keeps
    /// the last [`TAKEN_IN_KEPT`].
    pub fn mark_taken_in(&mut self, id: u64) {
        if id != 0 && !self.taken_in.contains(&id) {
            self.taken_in.push(id);
        }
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

    /// The hash of the start of `path`, if that was read and still holds for
    /// `stamp`.
    pub fn head(&self, path: &Path, stamp: Stamp) -> Option<u64> {
        self.entry(path, stamp)?.known_head()
    }

    /// [`Self::entry`] when it was surely remembered on the drive that is there
    /// now, where that can be told.
    pub fn sure_entry(&self, path: &Path, stamp: Stamp) -> Option<KeyEntry> {
        self.entry(path, stamp)
            .filter(|e| e.volume.is_some() || self.volumes.of(path).is_none())
    }

    fn set(&mut self, key: String, mut entry: KeyEntry) {
        let known = self.entries.get(&key);
        entry.knew = known.map(|known| known.knew.clone()).unwrap_or_default();
        if known == Some(&entry) {
            return;
        }
        entry.knew = self.knew_before(&key);
        self.entries.insert(key.clone(), entry.clone());
        let change = match self.changes.entries.get(&key) {
            Some(Change::Forgot | Change::Replaced(_)) => Change::Replaced(entry),
            _ => Change::Set(entry),
        };
        self.changes.entries.insert(key, change);
    }

    /// [`KeyEntry::knew`] of what this job finds of the demo at `key` next.
    fn knew_before(&self, key: &str) -> Vec<u64> {
        if let Some(Change::Forgot) = self.changes.entries.get(key) {
            return vec![KNEW_ALL];
        }
        let known = self.entries.get(key);
        known.map(KeyEntry::known_by_next).unwrap_or_default()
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
            md5: None,
            volume: self.volumes.of(path),
            copy_of: None,
            was: None,
            went_bad: false,
            is_good: false,
            finding: 0,
            knew: Vec::new(),
            analysed: None,
        };
        if let Some(old) = self.sure_entry(path, stamp) {
            entry.learn_from(&old);
        }
        self.set(text(path), entry);
    }

    /// `path`'s tail hash, beside a key that still holds. Where it isn't what it
    /// was, what was read of the rest is no proof any more.
    pub fn set_tail(&mut self, path: &Path, stamp: Stamp, tail: u64) {
        let Some(mut entry) = self.entry(path, stamp) else {
            return;
        };
        let was = entry.tail.replace(tail);
        if was.is_some_and(|was| was != tail) {
            let old = entry.clone();
            (entry.full, entry.is_good) = (None, false);
            entry.replace_contents_of(&old);
        }
        self.set(text(path), entry);
    }

    /// `path`'s MD5, beside a whole-file hash that still holds.
    pub fn set_md5(&mut self, path: &Path, stamp: Stamp, md5: Md5) {
        let entry = self.sure_entry(path, stamp);
        if let Some(entry) = entry.filter(|e| e.full.is_some()) {
            let md5 = Some(md5);
            self.set(text(path), KeyEntry { md5, ..entry });
        }
    }

    /// Whether `md5`, which its cloud drive tells of `path`, is of the file as it
    /// is now, as far as that shows; remembered for the next time. It isn't for a
    /// file that changed since the drive told the same, unless that is long ago.
    pub fn is_told_of_it_now(&mut self, path: &Path, stamp: Stamp, md5: Md5) -> bool {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        self.is_told_at(path, stamp, md5, now.map_or(0, |now| now.as_secs()))
    }

    fn is_told_at(&mut self, path: &Path, stamp: Stamp, md5: Md5, now: u64) -> bool {
        // Nothing would show that such a file changed.
        if is_unnameable(path, stamp) {
            return false;
        }
        let Stamp { size, modified_ns } = stamp;
        let is_as_now = |then: (u64, u64)| then == (size, modified_ns);
        let key = text(path);
        let told = ToldEntry {
            size,
            modified_ns,
            md5,
            changed: None,
        };
        let entry = match self.told.get(&key) {
            Some(old) if old.md5 == md5 && !is_as_now((old.size, old.modified_ns)) => {
                let changed = old
                    .changed
                    // A clock that was ahead would make it last.
                    .filter(|c| is_as_now((c.size, c.modified_ns)) && c.seen_at <= now)
                    .unwrap_or(ChangedSince {
                        size,
                        modified_ns,
                        seen_at: now,
                    });
                let is_long_ago = now - changed.seen_at >= ONLY_THE_DATE_SECONDS;
                match is_long_ago && size == old.size {
                    true => told,
                    false => ToldEntry {
                        changed: Some(changed),
                        ..*old
                    },
                }
            }
            _ => told,
        };
        if self.told.insert(key.clone(), entry) != Some(entry) {
            self.changes.told.insert(key, ToldChange::Set(entry));
        }
        entry.changed.is_none()
    }

    /// Everything a read of all of `path` found, stamped as it was read.
    /// `path` is its canonical form, as the key pass names files. Where it isn't
    /// what it was when it was good, the file went bad.
    pub fn remember_contents(&mut self, path: &Path, stamp: Stamp, hashes: ContentHashes) {
        let old = self.sure_entry(path, stamp);
        // Read again, it is still the file Studio made.
        let copy_of = old.as_ref().and_then(|e| e.copy_of.clone());
        let held = old.as_ref().and_then(KeyEntry::held_before);
        let is_good = held == Some(hashes.full);
        let was = held.filter(|_| !is_good);
        let went_bad = was.is_some();
        // Read again with the same contents, it still has the same MD5.
        let is_same = |e: &&KeyEntry| e.full == Some(hashes.full);
        let md5 = old.as_ref().filter(is_same).and_then(|e| e.md5);
        let analysed = old.as_ref().and_then(|e| e.analysed);
        let read = KeyEntry {
            md5,
            analysed: analysed.filter(|a| a.full == hashes.full),
            is_good,
            was,
            went_bad,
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
        let made = KeyEntry {
            is_good: true,
            copy_of,
            ..self.just_read(path, stamp, hashes)
        };
        self.keep_read(path, stamp, made);
    }

    /// What an analysis of `path` found, stamped as before its read, when it was
    /// on the drive `volume`. With another one there by now, or none that can be
    /// told, what is remembered stays as it is. Where an earlier read of all of
    /// the file found other contents, the file changed without its date, and what
    /// that one proved is dropped. Whether it is remembered now.
    pub fn remember_analysed(
        &mut self,
        path: &Path,
        (stamp, volume): (Stamp, Option<u32>),
        hashes: ContentHashes,
        md5: Md5,
    ) -> bool {
        let is_of_known_drive = |e: &KeyEntry| e.volume.is_some();
        if is_unnameable(path, stamp)
            || stamp.size != hashes.size
            || self.volumes.of(path) != volume
            || (volume.is_none() && self.entries.get(&text(path)).is_some_and(is_of_known_drive))
        {
            return false;
        }
        let full = hashes.full;
        let analysed = Some(Analysed { full, md5 });
        let known = self.sure_entry(path, stamp);
        let is_as_read = |e: &KeyEntry| {
            let is_same = |known: Option<u64>, now: u64| known.is_none_or(|known| known == now);
            e.full_of_demo() == Some(full)
                && is_same(e.known_head(), hashes.head)
                && is_same(e.tail, hashes.tail)
        };
        let held = known.as_ref().and_then(KeyEntry::held_before);
        // Its good contents can be in Windows' memory still, from before a read
        // of the drive found it bad: only another read says that it is repaired.
        if held == Some(full) && known.as_ref().is_some_and(|e| e.went_bad) {
            return false;
        }
        let copy_of = known.as_ref().and_then(|e| e.copy_of.clone());
        let entry = match known.filter(is_as_read) {
            Some(known) => KeyEntry {
                head: hashes.head,
                tail: Some(hashes.tail),
                analysed,
                ..known
            },
            None => KeyEntry {
                full: None,
                was: held,
                went_bad: held.is_some_and(|held| held != full),
                copy_of,
                analysed,
                ..self.just_read(path, stamp, hashes)
            },
        };
        self.set(text(path), entry);
        true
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
            md5: None,
            volume: self.volumes.of(path),
            copy_of: None,
            was: None,
            went_bad: false,
            is_good: false,
            finding: new_id(),
            knew: Vec::new(),
            analysed: None,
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
        let known = self.sure_entry(path, stamp);
        let Some(known) = known.filter(|e| e.full_of_demo().is_some()) else {
            return;
        };
        if known.full.is_none() {
            // By its analysis it is no proof, but what a read has to find.
            let was = known.full_of_demo();
            if known.was != was || known.went_bad {
                let good = KeyEntry {
                    was,
                    went_bad: false,
                    finding: new_id(),
                    ..known
                };
                self.set(text(path), good);
            }
        } else if !known.is_good {
            let good = KeyEntry {
                is_good: true,
                was: None,
                went_bad: false,
                finding: new_id(),
                ..known
            };
            self.set(text(path), good);
        }
    }

    /// [`Self::found_good`] of a file of which only its cloud drive told, by its
    /// checksum, that it is the same as one that holds `full`. Anything else that
    /// was read of it isn't what it holds.
    pub fn told_good(&mut self, path: &Path, stamp: Stamp, full: Option<u64>) {
        let Some(known) = self.sure_entry(path, stamp) else {
            return;
        };
        if known.full.is_some() && known.full == full {
            self.found_good(path, stamp);
        } else if known.full_of_demo().is_some() || known.was.is_some() {
            self.forget_and_mark(path, stamp, |entry| {
                (entry.was, entry.went_bad) = (None, false);
            });
        }
    }

    /// The file at `path` isn't what is remembered of it: its cloud drive tells
    /// the checksum of something else.
    pub fn found_another(&mut self, path: &Path, stamp: Stamp) {
        self.forget_and_mark(path, stamp, |entry| entry.went_bad = entry.was.is_some());
    }

    fn forget_and_mark(&mut self, path: &Path, stamp: Stamp, mark: impl FnOnce(&mut KeyEntry)) {
        self.forget_contents(path, Some(stamp));
        let key = text(path);
        if let Some(entry) = self.entries.get_mut(&key) {
            mark(entry);
            let change = Change::Replaced(entry.clone());
            self.changes.entries.insert(key, change);
        }
    }

    /// Drops `path`, e.g. once it has been deleted. Not what a cloud drive told of
    /// it: the drive can tell that of the next file of this name too.
    pub fn forget(&mut self, path: &Path) {
        let key = text(path);
        self.entries.remove(&key);
        self.changes.entries.insert(key, Change::Forgot);
    }

    /// Drops what an earlier read of all of `path` found, also as proof of the
    /// next save, and keeps what tells which file it is. Of one it knows nothing
    /// of it keeps, with its `stamp`, that no earlier read is a proof.
    pub fn forget_contents(&mut self, path: &Path, stamp: Option<Stamp>) {
        let key = text(path);
        let forgotten = match (self.entries.get(&key), stamp) {
            (Some(entry), _) => entry.without_contents(),
            (None, Some(stamp)) if !is_unnameable(path, stamp) => KeyEntry {
                tail: None,
                full: None,
                ..self.just_read(path, stamp, nothing_of(stamp))
            },
            (None, _) => return self.forget(path),
        };
        let forgotten = KeyEntry {
            full_at: seconds_now(),
            knew: self.knew_before(&key),
            ..forgotten
        };
        self.entries.insert(key.clone(), forgotten.clone());
        let change = Change::Replaced(forgotten);
        self.changes.entries.insert(key, change);
    }

    /// The changes that are [`Self::forget_contents`] of every demo it knows.
    pub fn all_contents_forgotten(&self) -> Changes {
        let entries = self.entries.iter();
        Changes {
            entries: entries
                .map(|(key, entry)| (key.clone(), Change::Replaced(entry.without_contents())))
                .collect(),
            ..Changes::default()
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
            .filter(|(_, e)| !e.has_finding() || e.is_only_analysed() || e.volume.is_none())
            .map(|(key, _)| key);
        let gone_demos = gone(&mut only_ends);
        let gone_zips = if listed_zips {
            gone(&mut self.archives.keys())
        } else {
            Vec::new()
        };
        for key in gone(&mut self.told.keys()) {
            if let Some(entry) = self.told.remove(&key) {
                self.changes.told.insert(key, ToldChange::Pruned(entry));
            }
        }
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
            .put_in(&mut self.entries, &mut self.archives, &mut self.told);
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
            .put_in(&mut self.entries, &mut self.archives, &mut self.told);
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
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let _one_studio_at_a_time = save_lock::hold(file)?;
        let (saved, is_broken) = read_to_replace(file)?;
        let mut entries = saved.entries;
        let mut archives = saved.archives;
        let mut told = saved.told;
        let changes = self.changes.clone();
        changes.put_in(&mut entries, &mut archives, &mut told);
        entries.values_mut().for_each(|entry| entry.knew.clear());
        let mut taken_in = saved.taken_in;
        taken_in.retain(|id| !self.taken_in.contains(id));
        taken_in.extend(&self.taken_in);
        taken_in.drain(..taken_in.len().saturating_sub(TAKEN_IN_KEPT));
        let json = serde_json::to_vec(&CacheFile {
            version: VERSION,
            entries,
            archives,
            told,
            archive_names: ARCHIVE_NAMES,
            taken_in: taken_in.clone(),
        })
        .map_err(io::Error::other)?;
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
#[path = "key_cache_tests.rs"]
mod tests;
