//! The demos Studio has opened, remembered between sessions (#1584): which
//! recording each file holds and what its scan said of it, so that a damaged,
//! repaired or shorter copy can be told of a better one that isn't in the
//! project.
//!
//! Only what Studio opens anyway gets in: a scan writes the demos it read, and
//! a demo opened on the Demos page is written with what its row says. Find by
//! Player's cache (`player_search.json`) is read beside it, so one search over
//! the demo folders makes their demos known too. Nothing looks for demos in the
//! background.
//!
//! Two files are copies of one recording when their recording keys agree
//! (`player_search::recording`): a trim, a cut, a repair and a copy damaged
//! after its start all keep the key. A copy damaged or cut at its start doesn't,
//! and isn't found here.
//!
//! Kept by path, not by the demo key that Find by Player's rosters go by: a copy
//! damaged in its middle has the size and start, and so the key, of the whole
//! one. An entry holds while its file's size and modified time are the ones it
//! was written with. Before anything is said of a file it is looked at again
//! ([`other_copies`]): one that is gone or changed is forgotten, and one on a
//! drive that isn't there is told apart from both.
//!
//! Studio keeps it in `known_demos.json` in the app data folder. It is only a
//! memory: a missing, unreadable or other version's file starts it empty.

use crate::player_search::recording::{self, RecordingStart, ServerStart};
use crate::player_search::roster::Roster;
use crate::player_search::roster_cache::{RecordingFile, RosterCache};
use crate::sys::cloud_file::CloudCheck;
use crate::sys::file_presence::FilePresence;
use crate::sys::junction::plain_canonical;
use hl_demo_auditor::{Stamp, comparable_path};
use lock_recover::lock_or_recover;
use std::collections::{HashMap, HashSet};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Bumped when what an entry holds changes its meaning: an older file is dropped.
/// Version 1's entries lack [`Known::began`].
const VERSION: u32 = 2;

/// One reader or writer of the file at a time: a scan's end and a demo opened
/// meanwhile would each write back what they read.
static STORE: Mutex<()> = Mutex::new(());

/// The memory's file in the app data folder.
pub fn store_file() -> PathBuf {
    crate::shared::paths::get_appdata_dir().join("known_demos.json")
}

/// What a scan said of a demo, as far as choosing between copies asks.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScannedAs {
    /// Its playback in seconds; `None` when the scan gave no length.
    pub length_secs: Option<f32>,
    /// The map of every signon it read, in order.
    pub maps: Vec<String>,
    /// It stops reading partway or was cut off before its end.
    pub damaged: bool,
    /// No playback frame carries a view (#920).
    pub no_camera_data: bool,
    /// A connection stall stops it outside Studio (#2297).
    pub stalls: bool,
    /// An HLTV demo; a POV demo otherwise.
    pub is_hltv: bool,
}

/// Where and with whom a recording began, for telling the other demos of its match
/// (`match_demos`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Began {
    /// Its first map.
    pub(crate) map: String,
    pub(crate) server: ServerStart,
}

/// One remembered file.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Known {
    /// The path as it was given, for showing.
    pub(crate) path: String,
    size: u64,
    modified_ns: u64,
    /// Its recording key; `None` for a demo whose start has none.
    pub(crate) recording: Option<String>,
    /// `None` when its start names no server.
    pub(crate) began: Option<Began>,
    /// `None` for one that was opened, but not by this version's scan.
    pub(crate) scan: Option<ScannedAs>,
    /// The files as large as it that it was compared with, by [`comparable_path`].
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    compared: HashMap<String, Compared>,
}

/// Whether a demo and another file of its size hold the same bytes.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Compared {
    /// The other file's modified time then.
    modified_ns: u64,
    is_same: bool,
}

impl Known {
    pub(crate) fn stamp(&self) -> Stamp {
        Stamp {
            size: self.size,
            modified_ns: self.modified_ns,
        }
    }

    fn has(&self, stamp: Stamp) -> bool {
        self.stamp() == stamp
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct OnDisk {
    version: u32,
    /// By [`comparable_path`].
    files: HashMap<String, Known>,
}

/// The memory, read from its file; [`KnownDemos::save`] writes it back.
#[derive(Default)]
pub struct KnownDemos {
    disk: OnDisk,
    changed: bool,
}

/// A demo Studio just read, for [`remember`].
#[derive(Clone, Debug)]
pub struct Opened {
    path: PathBuf,
    stamp: Stamp,
    recorded: Recorded,
    scan: Option<ScannedAs>,
}

/// What a demo's start says: which recording it is, and where that began.
#[derive(Clone, Debug, Default)]
pub(crate) struct Recorded {
    pub(crate) recording: Option<String>,
    pub(crate) began: Option<Began>,
}

impl Recorded {
    /// The demo at `path`'s; `None` when it couldn't be read.
    pub(crate) fn read(path: &Path) -> Option<Self> {
        let mut file = std::fs::File::open(path).ok()?;
        let start = recording::read_start(&mut file).ok()?;
        Some(
            start.map_or_else(Self::default, |RecordingStart { key, server, map }| Self {
                recording: Some(key),
                began: server.map(|server| Began { map, server }),
            }),
        )
    }

    fn known(entry: &Known) -> Self {
        Self {
            recording: entry.recording.clone(),
            began: entry.began.clone(),
        }
    }

    fn in_roster(roster: &Roster) -> Self {
        Self {
            recording: roster.recording.clone(),
            began: roster.server.clone().map(|server| Began {
                map: roster.map.clone(),
                server,
            }),
        }
    }
}

impl KnownDemos {
    /// The memory in `file`; empty when it is missing, unreadable or another version's.
    pub fn load(file: &Path) -> Self {
        Self::load_to_change(file).unwrap_or_default()
    }

    /// [`KnownDemos::load`] for writing it back: a file that is there but can't be read
    /// just now is an error, not an empty memory to write over it.
    fn load_to_change(file: &Path) -> std::io::Result<Self> {
        let bytes = match std::fs::read(file) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let disk = serde_json::from_slice::<OnDisk>(&bytes)
            .ok()
            .filter(|d| d.version == VERSION)
            .unwrap_or_default();
        Ok(Self {
            disk,
            changed: false,
        })
    }

    /// The entry of the file at `path`, while the file is as it was.
    pub(crate) fn at(&self, path: &Path, stamp: Stamp) -> Option<&Known> {
        self.disk
            .files
            .get(&comparable_path(path))
            .filter(|k| k.has(stamp))
    }

    /// Every entry, with its file's [`comparable_path`].
    pub(crate) fn files(&self) -> impl Iterator<Item = (&String, &Known)> {
        self.disk.files.iter()
    }

    /// The demo at `path` as a scan just read it. Its start is read for the
    /// recording key unless it is known from before. `None` when the file is
    /// gone or its start can't be read: it isn't remembered.
    pub fn opened(&self, path: &Path, scan: ScannedAs) -> Option<Opened> {
        let stamp = hl_demo_auditor::stamp(path)?;
        let recorded = match self.at(path, stamp) {
            Some(known) => Recorded::known(known),
            None => Recorded::read(path)?,
        };
        Some(Opened {
            path: path.to_path_buf(),
            stamp,
            recorded,
            scan: Some(scan),
        })
    }

    fn put(&mut self, demo: Opened) {
        let key = comparable_path(&demo.path);
        let before = self.at(&demo.path, demo.stamp).cloned();
        let known = Known {
            path: demo.path.display().to_string(),
            size: demo.stamp.size,
            modified_ns: demo.stamp.modified_ns,
            recording: demo.recorded.recording,
            began: demo.recorded.began,
            // A file as it was keeps what an earlier scan said of it.
            scan: demo
                .scan
                .or_else(|| before.as_ref().and_then(|k| k.scan.clone())),
            compared: before.map_or_else(HashMap::new, |k| k.compared),
        };
        let previous = self.disk.files.insert(key, known.clone());
        self.changed |= previous != Some(known);
    }

    /// Notes how the demo at `path` compared with the file `other`.
    fn note_compared(&mut self, path: &Path, stamp: Stamp, other: String, compared: Compared) {
        let entry = self.disk.files.get_mut(&comparable_path(path));
        if let Some(entry) = entry.filter(|k| k.has(stamp)) {
            entry.compared.insert(other, compared);
            self.changed = true;
        }
    }

    /// Forgets the file `key`, unless it was written again since it was `seen`.
    fn forget(&mut self, key: &str, seen: &Known) {
        if self.disk.files.get(key) == Some(seen) {
            self.disk.files.remove(key);
            self.changed = true;
        }
    }

    /// Writes the memory to `file` when it changed, through a temporary file.
    fn save(&mut self, file: &Path) -> std::io::Result<()> {
        if !self.changed {
            return Ok(());
        }
        self.disk.version = VERSION;
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_vec(&self.disk).map_err(std::io::Error::other)?;
        let tmp = file.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, file)?;
        self.changed = false;
        Ok(())
    }
}

/// Changes the memory in `file` as `change` says, one change at a time.
fn change(file: &Path, change: impl FnOnce(&mut KnownDemos)) -> std::io::Result<()> {
    let _one_at_a_time = lock_or_recover(&STORE);
    let mut known = KnownDemos::load_to_change(file)?;
    change(&mut known);
    known.save(file)
}

/// Writes the demos a scan read to the memory in `file`.
pub fn remember(file: &Path, demos: Vec<Opened>) -> std::io::Result<()> {
    change(file, |known| demos.into_iter().for_each(|d| known.put(d)))
}

/// A demo of the project, as its row has it.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDemo {
    pub path: String,
    /// Its demo key's text (`<size>-<hash>`).
    #[serde(default)]
    pub file_key: Option<String>,
    /// The file's modified time when it was scanned.
    #[serde(default)]
    pub modified_unix_secs: Option<u64>,
    /// What its scan said, when this version scanned it.
    #[serde(default)]
    pub scan: Option<ScannedAs>,
}

impl ProjectDemo {
    /// What its scan said, while the file is still the one the row was scanned from.
    fn scan_of(&self, stamp: Stamp) -> Option<&ScannedAs> {
        const NS_PER_SEC: u64 = 1_000_000_000;
        let (size, _) = self.file_key.as_deref()?.split_once('-')?;
        let is_same = size.parse() == Ok(stamp.size)
            && self.modified_unix_secs == Some(stamp.modified_ns / NS_PER_SEC);
        self.scan.as_ref().filter(|_| is_same)
    }
}

/// Another file of a demo's recording.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherCopy {
    pub path: String,
    pub size: u64,
    /// What a scan said of it; `None` for one that only Find by Player read.
    pub scan: Option<ScannedAs>,
    /// Its playback in seconds, from its scan or its directory.
    pub length_secs: Option<f32>,
    /// Every map it signs on to, in order.
    pub maps: Vec<String>,
    /// The drive or network share it is on isn't there now: whether the file
    /// still is can't be told.
    pub drive_gone: bool,
}

/// What [`other_copies`] found.
#[derive(Debug, Default)]
pub struct Lookup {
    /// For each demo asked about, in order, the other files of its recording.
    pub copies: Vec<Vec<OtherCopy>>,
    /// Remembered files that were gone or changed, and are forgotten.
    pub forgotten: usize,
    /// The memory couldn't be written.
    pub not_saved: Option<std::io::Error>,
}

/// Where [`other_copies`] reads and writes.
pub struct Stores {
    /// The memory's file.
    pub known: PathBuf,
    /// Find by Player's cache.
    pub rosters: PathBuf,
    /// Studio's own folders: the working copies in them (a trimmed or converted
    /// demo) are cleaned up by Studio and are nobody's better copy.
    pub own_folders: Vec<PathBuf>,
}

impl Stores {
    pub fn of_studio() -> Self {
        Self {
            known: store_file(),
            rosters: crate::player_search::roster_cache::cache_file(),
            own_folders: vec![
                crate::shared::paths::get_appdata_dir(),
                crate::shared::paths::get_local_appdata_dir(),
            ],
        }
    }

    pub(crate) fn is_own(&self, key: &str) -> bool {
        self.own_folders
            .iter()
            .any(|f| key.starts_with(&format!("{}\\", comparable_path(f))))
    }
}

/// The other files of each of `demos`' recordings that Studio knows of, from the
/// memory and Find by Player's cache. `opened`: the demos were opened, not just
/// listed. One whose recording isn't known then has its start read and is
/// remembered with what its row says, and one that is damaged is compared with each
/// file of its size that no scan read ([`Lookup`]'s copies leave out one that is the
/// same, or that wasn't compared yet).
pub fn other_copies(stores: &Stores, demos: &[ProjectDemo], opened: bool) -> Lookup {
    let online_only = |path: &Path| CloudCheck::new().is_online_only(path);
    look(stores, demos, opened, &online_only)
}

/// [`other_copies`] with the "is this file only in the cloud" check given. The
/// memory is read, then the disk looked at, then what that found is written: a drive
/// that takes long to answer holds nobody else up.
fn look(
    stores: &Stores,
    demos: &[ProjectDemo],
    opened: bool,
    online_only: &dyn Fn(&Path) -> bool,
) -> Lookup {
    let known = {
        let _one_at_a_time = lock_or_recover(&STORE);
        KnownDemos::load(&stores.known)
    };
    let mut finder = Finder {
        rosters: &RosterCache::load(&stores.rosters),
        known: &known,
        stores,
        opened,
        online_only,
        presence: FilePresence::new(),
        by_recording: HashMap::new(),
        learned: Vec::new(),
        compared: Vec::new(),
        gone: Vec::new(),
    };
    let recordings: Vec<Option<String>> = demos.iter().map(|d| finder.recording_of(d)).collect();
    finder.look_at(&recordings.iter().flatten().map(String::as_str).collect());
    let copies = demos
        .iter()
        .zip(&recordings)
        .map(|(demo, recording)| finder.beside(demo, recording.as_deref()))
        .collect();
    let (learned, compared, gone) = (finder.learned, finder.compared, finder.gone);
    let forgotten = gone.len();
    let not_saved = if learned.is_empty() && compared.is_empty() && gone.is_empty() {
        None
    } else {
        change(&stores.known, |now| {
            gone.iter().for_each(|(key, seen)| now.forget(key, seen));
            learned.into_iter().for_each(|demo| now.put(demo));
            for (path, stamp, other, outcome) in compared {
                now.note_compared(&path, stamp, other, outcome);
            }
        })
        .err()
    };
    Lookup {
        copies,
        forgotten,
        not_saved,
    }
}

/// One lookup: what it reads, and what it found.
struct Finder<'a> {
    known: &'a KnownDemos,
    rosters: &'a RosterCache,
    stores: &'a Stores,
    opened: bool,
    online_only: &'a dyn Fn(&Path) -> bool,
    presence: FilePresence,
    /// The files by recording key, each with its [`comparable_path`].
    by_recording: HashMap<String, Vec<(String, OtherCopy)>>,
    /// Files to remember, with what was learned of them.
    learned: Vec<Opened>,
    /// Demos that were compared: each one's path and stamp, the other file and how it was.
    compared: Vec<(PathBuf, Stamp, String, Compared)>,
    /// The remembered files that are gone or changed, as they were seen.
    gone: Vec<(String, Known)>,
}

impl Finder<'_> {
    /// Which recording `demo` is, if its file is there and that is known or, for an
    /// opened one, can be read.
    fn recording_of(&mut self, demo: &ProjectDemo) -> Option<String> {
        let path = Path::new(&demo.path);
        if !self.presence.drive_answers(path) {
            return None;
        }
        let stamp = hl_demo_auditor::stamp(path)?;
        let entry = self.known.at(path, stamp);
        let remembered = entry.map(Recorded::known).or_else(|| {
            let roster = self.rosters.roster_at(path, stamp);
            roster.map(Recorded::in_roster)
        });
        let recorded = match remembered {
            Some(recorded) => recorded,
            // Reading one that is only in the cloud would download it.
            None if self.opened && !(self.online_only)(path) => Recorded::read(path)?,
            _ => return None,
        };
        let recording = recorded.recording.clone();
        let scan = demo.scan_of(stamp);
        if entry.is_none_or(|k| scan.is_some() && k.scan.as_ref() != scan) {
            self.learned.push(Opened {
                path: path.to_path_buf(),
                stamp,
                recorded,
                scan: scan.cloned(),
            });
        }
        recording
    }

    /// Gathers the files of the `wanted` recordings, each looked at on disk.
    fn look_at(&mut self, wanted: &HashSet<&str>) {
        for (key, entry) in &self.known.disk.files {
            let Some(recording) = entry.recording.as_deref().filter(|r| wanted.contains(r)) else {
                continue;
            };
            let on_drive = on_disk(Path::new(&entry.path), entry.stamp(), &mut self.presence);
            if matches!(on_drive, OnDrive::Gone) {
                self.gone.push((key.clone(), entry.clone()));
            }
            let scan = entry.scan.clone();
            self.add(
                recording,
                key,
                on_drive,
                OtherCopy {
                    path: entry.path.clone(),
                    size: entry.size,
                    length_secs: scan.as_ref().and_then(|s| s.length_secs),
                    maps: scan.as_ref().map_or_else(Vec::new, |s| s.maps.clone()),
                    scan,
                    drive_gone: false,
                },
            );
        }
        for file in self.rosters.recording_files() {
            // What a scan said is worth more than the roster's quick read.
            if !wanted.contains(file.recording) || self.has_scanned(file.recording, file.key) {
                continue;
            }
            let (path, on_drive) = searched_on_disk(&file, &mut self.presence);
            self.add(
                file.recording,
                file.key,
                on_drive,
                OtherCopy {
                    path,
                    size: file.stamp.size,
                    scan: None,
                    length_secs: file.roster.length_secs,
                    maps: file.roster.maps.clone(),
                    drive_gone: false,
                },
            );
        }
    }

    fn has_scanned(&self, recording: &str, key: &str) -> bool {
        self.by_recording
            .get(recording)
            .into_iter()
            .flatten()
            .any(|(other, copy)| other == key && copy.scan.is_some())
    }

    /// Adds a file that is there, or whose drive isn't. One file once: a later look at
    /// it, with more to say, replaces the first.
    fn add(&mut self, recording: &str, key: &str, on_drive: OnDrive, copy: OtherCopy) {
        let drive_gone = match on_drive {
            OnDrive::There => false,
            OnDrive::DriveGone => true,
            OnDrive::Gone | OnDrive::Unknown => return,
        };
        if self.stores.is_own(key) {
            return;
        }
        let files = self.by_recording.entry(recording.to_string()).or_default();
        files.retain(|(other, _)| other != key);
        files.push((key.to_string(), OtherCopy { drive_gone, ..copy }));
    }

    /// The files of `recording` other than `demo`'s own, by path.
    fn beside(&mut self, demo: &ProjectDemo, recording: Option<&str>) -> Vec<OtherCopy> {
        let own = comparable_path(Path::new(&demo.path));
        let files = recording.and_then(|r| self.by_recording.get(r));
        let mut copies: Vec<OtherCopy> = files
            .into_iter()
            .flatten()
            .filter(|(key, _)| *key != own)
            .map(|(_, copy)| copy.clone())
            .collect();
        copies.retain(|copy| !self.may_be_same_file(demo, copy));
        copies.sort_by(|a, b| a.path.cmp(&b.path));
        copies
    }

    /// Whether `copy`, a file no scan read, is or may be a byte for byte copy of the
    /// damaged `demo`, or `demo` itself by another path: as damaged as it is, and no
    /// better. Told by their contents, as a copy damaged in its middle has the size, start
    /// and end of the whole demo; the memory keeps the answer.
    fn may_be_same_file(&mut self, demo: &ProjectDemo, copy: &OtherCopy) -> bool {
        let (own, other) = (Path::new(&demo.path), Path::new(&copy.path));
        if copy.scan.is_some() || copy.drive_gone {
            return false;
        }
        let Some(stamp) = hl_demo_auditor::stamp(own).filter(|s| s.size == copy.size) else {
            return false;
        };
        // One of an undamaged demo's size isn't longer than it, whatever it holds;
        // outside_copy.js decides on the rest.
        if demo.scan_of(stamp).is_some_and(|scan| !scan.damaged) {
            return false;
        }
        // Before the read: a file written meanwhile isn't the one compared.
        let Some(other_stamp) = hl_demo_auditor::stamp(other) else {
            return true;
        };
        let other_key = comparable_path(other);
        let before = self
            .known
            .at(own, stamp)
            .and_then(|k| k.compared.get(&other_key))
            .filter(|c| c.modified_ns == other_stamp.modified_ns);
        if let Some(compared) = before {
            return compared.is_same;
        }
        if !self.opened || (self.online_only)(own) || (self.online_only)(other) {
            return true;
        }
        let Ok(is_same) = same_contents(own, other) else {
            return true;
        };
        let outcome = Compared {
            modified_ns: other_stamp.modified_ns,
            is_same,
        };
        self.compared
            .push((own.to_path_buf(), stamp, other_key, outcome));
        is_same
    }
}

/// Whether two files hold the same bytes, read side by side up to the first difference.
fn same_contents(a: &Path, b: &Path) -> std::io::Result<bool> {
    const CHUNK: usize = 1024 * 1024;
    let (mut a, mut b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    let (mut from_a, mut from_b) = (vec![0; CHUNK], vec![0; CHUNK]);
    loop {
        let read = read_full(&mut a, &mut from_a)?;
        if read != read_full(&mut b, &mut from_b)? || from_a[..read] != from_b[..read] {
            return Ok(false);
        }
        if read < CHUNK {
            return Ok(true);
        }
    }
}

/// Fills `into` as far as the file goes; how many bytes that was.
fn read_full(file: &mut std::fs::File, into: &mut [u8]) -> std::io::Result<usize> {
    let mut read = 0;
    while read < into.len() {
        match file.read(&mut into[read..])? {
            0 => break,
            n => read += n,
        }
    }
    Ok(read)
}

/// Where a remembered file is now.
pub(crate) enum OnDrive {
    /// There, and as it was.
    There,
    /// Its drive isn't.
    DriveGone,
    /// Deleted from its folder, or changed.
    Gone,
    /// It couldn't be asked about, or its whole folder isn't there: another stick can
    /// have its drive letter. Not said, and not forgotten.
    Unknown,
}

pub(crate) fn on_disk(path: &Path, was: Stamp, presence: &mut FilePresence) -> OnDrive {
    if !presence.drive_answers(path) {
        return OnDrive::DriveGone;
    }
    match std::fs::metadata(path) {
        Ok(_) if hl_demo_auditor::stamp(path) == Some(was) => OnDrive::There,
        Ok(_) => OnDrive::Gone,
        Err(e) if e.kind() == ErrorKind::NotFound && path.parent().is_some_and(Path::is_dir) => {
            OnDrive::Gone
        }
        Err(_) => OnDrive::Unknown,
    }
}

/// The path of a file that Find by Player read, for showing, and where it is now.
pub(crate) fn searched_on_disk(
    file: &RecordingFile,
    presence: &mut FilePresence,
) -> (String, OnDrive) {
    let written = file.path.unwrap_or(file.key);
    let on_drive = on_disk(Path::new(written), file.stamp, presence);
    // An older entry's spelling is asked of the disk, so only once that answers.
    let path = match (file.path, &on_drive) {
        (None, OnDrive::There) => shown(Path::new(file.key)),
        _ => written.to_string(),
    };
    (path, on_drive)
}

/// `path`, which an older Find by Player kept only in lower case, as the disk writes
/// it. One reached through a link stays as it is.
fn shown(path: &Path) -> String {
    plain_canonical(path)
        .ok()
        .filter(|full| comparable_path(full) == comparable_path(path))
        .unwrap_or_else(|| path.to_path_buf())
        .display()
        .to_string()
}

#[cfg(test)]
#[path = "known_demos_tests.rs"]
mod tests;
