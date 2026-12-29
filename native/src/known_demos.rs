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

use crate::player_search::recording;
use crate::player_search::roster_cache::RosterCache;
use crate::sys::cloud_file::CloudCheck;
use crate::sys::file_presence::FilePresence;
use crate::sys::junction::plain_canonical;
use hl_demo_auditor::{Stamp, comparable_path};
use lock_recover::lock_or_recover;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Bumped when what an entry holds changes its meaning: an older file is dropped.
const VERSION: u32 = 1;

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
}

/// One remembered file.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Known {
    /// The path as it was given, for showing.
    path: String,
    size: u64,
    modified_ns: u64,
    /// Its recording key; `None` for a demo whose start has none.
    recording: Option<String>,
    /// `None` for one that was opened, but not by this version's scan.
    scan: Option<ScannedAs>,
}

impl Known {
    fn has(&self, stamp: Stamp) -> bool {
        self.size == stamp.size && self.modified_ns == stamp.modified_ns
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
    recording: Option<String>,
    scan: Option<ScannedAs>,
}

/// Which recording the demo at `path` is; the outer `None` when it couldn't be read.
fn read_recording(path: &Path) -> Option<Option<String>> {
    let mut file = std::fs::File::open(path).ok()?;
    recording::recording_key(&mut file).ok()
}

impl KnownDemos {
    pub fn load(file: &Path) -> Self {
        let disk = std::fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<OnDisk>(&bytes).ok())
            .filter(|d| d.version == VERSION)
            .unwrap_or_default();
        Self {
            disk,
            changed: false,
        }
    }

    /// The entry of the file at `path`, while the file is as it was.
    fn at(&self, path: &Path, stamp: Stamp) -> Option<&Known> {
        self.disk
            .files
            .get(&comparable_path(path))
            .filter(|k| k.has(stamp))
    }

    /// The demo at `path` as a scan just read it. Its start is read for the
    /// recording key unless it is known from before. `None` when the file is
    /// gone or its start can't be read: it isn't remembered.
    pub fn opened(&self, path: &Path, scan: ScannedAs) -> Option<Opened> {
        let stamp = hl_demo_auditor::stamp(path)?;
        let recording = match self.at(path, stamp) {
            Some(known) => known.recording.clone(),
            None => read_recording(path)?,
        };
        Some(Opened {
            path: path.to_path_buf(),
            stamp,
            recording,
            scan: Some(scan),
        })
    }

    fn put(&mut self, demo: Opened) {
        let key = comparable_path(&demo.path);
        let known = Known {
            path: demo.path.display().to_string(),
            size: demo.stamp.size,
            modified_ns: demo.stamp.modified_ns,
            recording: demo.recording,
            // A file as it was keeps what an earlier scan said of it.
            scan: demo
                .scan
                .or_else(|| self.at(&demo.path, demo.stamp).and_then(|k| k.scan.clone())),
        };
        let previous = self.disk.files.insert(key, known.clone());
        self.changed |= previous != Some(known);
    }

    fn forget(&mut self, key: &str) {
        self.changed |= self.disk.files.remove(key).is_some();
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

/// Writes the demos a scan read to the memory in `file`.
pub fn remember(file: &Path, demos: Vec<Opened>) -> std::io::Result<()> {
    if demos.is_empty() {
        return Ok(());
    }
    let _one_at_a_time = lock_or_recover(&STORE);
    let mut known = KnownDemos::load(file);
    demos.into_iter().for_each(|demo| known.put(demo));
    known.save(file)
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
    /// Whether the file is still the one the row was scanned from.
    fn is_of(&self, stamp: Stamp) -> bool {
        const NS_PER_SEC: u64 = 1_000_000_000;
        let size = self.file_key.as_deref().and_then(|k| k.split_once('-'));
        size.is_some_and(|(size, _)| size.parse() == Ok(stamp.size))
            && self.modified_unix_secs == Some(stamp.modified_ns / NS_PER_SEC)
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

/// The other files of each of `demos`' recordings that Studio knows of, from the
/// memory in `file` and Find by Player's cache in `rosters`. `read_starts`: a
/// demo whose recording isn't known has its start read, and is remembered with
/// what its row says.
pub fn other_copies(
    file: &Path,
    rosters: &Path,
    demos: &[ProjectDemo],
    read_starts: bool,
) -> Lookup {
    let _one_at_a_time = lock_or_recover(&STORE);
    let mut known = KnownDemos::load(file);
    let rosters = RosterCache::load(rosters);
    let mut presence = FilePresence::new();
    let recordings: Vec<Option<String>> = demos
        .iter()
        .map(|demo| recording_of(demo, &mut known, &rosters, &mut presence, read_starts))
        .collect();

    let wanted: HashSet<&str> = recordings.iter().flatten().map(String::as_str).collect();
    let mut found = Found::default();
    found.look_at(&known, &rosters, &wanted, &mut presence);
    let forgotten = found.gone.len();
    found.gone.iter().for_each(|key| known.forget(key));
    let copies = demos
        .iter()
        .zip(&recordings)
        .map(|(demo, recording)| found.beside(demo, recording.as_deref()))
        .collect();
    Lookup {
        copies,
        forgotten,
        not_saved: known.save(file).err(),
    }
}

/// Which recording `demo` is, if its file is there and that is known or, with
/// `read_start`, can be read.
fn recording_of(
    demo: &ProjectDemo,
    known: &mut KnownDemos,
    rosters: &RosterCache,
    presence: &mut FilePresence,
    read_start: bool,
) -> Option<String> {
    let path = Path::new(&demo.path);
    if !presence.drive_answers(path) {
        return None;
    }
    let stamp = hl_demo_auditor::stamp(path)?;
    let remembered = known
        .at(path, stamp)
        .map(|k| k.recording.clone())
        .or_else(|| rosters.recording_of(path, stamp));
    let recording = match remembered {
        Some(recording) => recording,
        // Reading one that is only in the cloud would download it.
        None if read_start && !CloudCheck::new().is_online_only(path) => read_recording(path)?,
        _ => return None,
    };
    known.put(Opened {
        path: path.to_path_buf(),
        stamp,
        recording: recording.clone(),
        scan: demo.scan.clone().filter(|_| demo.is_of(stamp)),
    });
    recording
}

/// The files of the recordings asked about.
#[derive(Default)]
struct Found {
    /// By recording key; each file with its [`comparable_path`].
    by_recording: HashMap<String, Vec<(String, OtherCopy)>>,
    /// The remembered files that are gone or changed.
    gone: Vec<String>,
}

impl Found {
    /// Gathers the files of the `wanted` recordings, each looked at on disk.
    fn look_at(
        &mut self,
        known: &KnownDemos,
        rosters: &RosterCache,
        wanted: &HashSet<&str>,
        presence: &mut FilePresence,
    ) {
        for (key, entry) in &known.disk.files {
            let Some(recording) = entry.recording.as_deref().filter(|r| wanted.contains(r)) else {
                continue;
            };
            let copy = OtherCopy {
                path: entry.path.clone(),
                size: entry.size,
                length_secs: entry.scan.as_ref().and_then(|s| s.length_secs),
                maps: entry
                    .scan
                    .as_ref()
                    .map_or_else(Vec::new, |s| s.maps.clone()),
                scan: entry.scan.clone(),
                drive_gone: false,
            };
            let path = Path::new(&entry.path);
            match on_disk(path, |stamp| entry.has(stamp), presence) {
                OnDrive::There => self.add(recording, key, copy),
                OnDrive::DriveGone => self.add(
                    recording,
                    key,
                    OtherCopy {
                        drive_gone: true,
                        ..copy
                    },
                ),
                OnDrive::Gone => self.gone.push(key.clone()),
            }
        }
        for file in rosters.files_of(wanted) {
            // What a scan said is worth more than the roster's quick read.
            if self.has_scanned(file.recording, file.path) {
                continue;
            }
            let path = PathBuf::from(file.path);
            let drive_gone = match on_disk(&path, |stamp| stamp == file.stamp, presence) {
                OnDrive::There => false,
                OnDrive::DriveGone => true,
                OnDrive::Gone => continue,
            };
            self.add(
                file.recording,
                file.path,
                OtherCopy {
                    path: if drive_gone {
                        file.path.to_string()
                    } else {
                        shown(&path)
                    },
                    size: file.stamp.size,
                    scan: None,
                    length_secs: file.length_secs,
                    maps: file.maps.to_vec(),
                    drive_gone,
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

    /// One file once: a later look at it, with more to say, replaces the first.
    fn add(&mut self, recording: &str, key: &str, copy: OtherCopy) {
        let files = self.by_recording.entry(recording.to_string()).or_default();
        files.retain(|(other, _)| other != key);
        files.push((key.to_string(), copy));
    }

    /// The files of `recording` other than `demo`'s own, by path.
    fn beside(&self, demo: &ProjectDemo, recording: Option<&str>) -> Vec<OtherCopy> {
        let own = comparable_path(Path::new(&demo.path));
        let mut copies: Vec<OtherCopy> = recording
            .and_then(|r| self.by_recording.get(r))
            .into_iter()
            .flatten()
            .filter(|(key, _)| *key != own)
            .map(|(_, copy)| copy.clone())
            .collect();
        copies.sort_by(|a, b| a.path.cmp(&b.path));
        copies
    }
}

/// Where a remembered file is now.
enum OnDrive {
    /// There, and as it was.
    There,
    /// Its drive isn't.
    DriveGone,
    /// Deleted, moved or changed.
    Gone,
}

fn on_disk(path: &Path, is_same: impl Fn(Stamp) -> bool, presence: &mut FilePresence) -> OnDrive {
    if !presence.drive_answers(path) {
        return OnDrive::DriveGone;
    }
    match hl_demo_auditor::stamp(path) {
        Some(stamp) if is_same(stamp) => OnDrive::There,
        _ => OnDrive::Gone,
    }
}

/// `path`, which Find by Player keeps in lower case, as the disk writes it. One
/// reached through a link keeps the path it was found at.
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
