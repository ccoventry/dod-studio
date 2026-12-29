//! What the player search remembers between searches (#2061): each demo
//! file's key, and each key's roster.
//!
//! A file is found by its path and stays valid while its size and modified
//! time are unchanged, as the Duplicates audit's key cache does; its key is
//! the demo key every project saves (`<size>-<hash of the first 64 KB>`,
//! `hl_demo_auditor::FileKey`). Rosters are kept by key, so copies of one
//! demo share one, and a copy found later under a new path costs one 64 KB
//! read. A second search over the same folders opens no demo.
//!
//! Studio keeps it in `player_search.json` in the app data folder. It is only
//! a cache: a missing, unreadable or older file starts it empty, and a failed
//! save loses nothing but time.

use super::recording::RecordingStart;
use super::roster::Roster;
use hl_demo_auditor::Stamp;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Bumped when what a roster holds, or how it is read, changes: an older
/// file is dropped and every demo read again, except as [`COMPATIBLE`] says.
const VERSION: u32 = 4;

/// Older files still read: their keys are as good as ever. Version 1's
/// rosters lack the map list (`Roster::maps_read` false) and are read again
/// whole; version 2's lack the recording key (`Roster::recording_read`
/// false, #2075) and version 3's the server (`Roster::server`, #2119), and
/// both are read again from their start only. Either way the demos stored
/// only in the cloud stay listed as they were.
const COMPATIBLE: [u32; 3] = [1, 2, 3];

/// The last version whose rosters lack the server: their start is read again.
const WITHOUT_SERVER: u32 = 3;

/// The cache's file in the app data folder.
pub fn cache_file() -> PathBuf {
    crate::shared::paths::get_appdata_dir().join("player_search.json")
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct FileEntry {
    size: u64,
    modified_ns: u64,
    /// The demo key's text.
    key: String,
    /// The path as it was found; missing in a file an older version saved.
    #[serde(default)]
    path: Option<String>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct OnDisk {
    version: u32,
    /// By [`hl_demo_auditor::comparable_path`].
    files: HashMap<String, FileEntry>,
    /// By key text.
    rosters: HashMap<String, Roster>,
}

/// A file of a recording, as a search found it ([`RosterCache::files_of`]).
pub struct RecordingFile<'a> {
    /// Its [`hl_demo_auditor::comparable_path`].
    pub key: &'a str,
    /// Its path as it was found, unless an older version found it.
    pub path: Option<&'a str>,
    pub stamp: Stamp,
    pub recording: &'a str,
    pub length_secs: Option<f32>,
    pub maps: &'a [String],
}

/// The cache in memory; [`RosterCache::save`] writes it back.
#[derive(Default)]
pub struct RosterCache {
    disk: OnDisk,
    changed: bool,
}

impl RosterCache {
    /// The cache in `file`, or an empty one when it is missing, unreadable or
    /// from another version.
    pub fn load(file: &Path) -> Self {
        let disk = std::fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<OnDisk>(&bytes).ok())
            .filter(|d| d.version == VERSION || COMPATIBLE.contains(&d.version))
            .map(|mut d| {
                if d.version <= WITHOUT_SERVER {
                    for roster in d.rosters.values_mut() {
                        roster.recording_read = false;
                    }
                }
                d
            })
            .unwrap_or_default();
        Self {
            disk,
            changed: false,
        }
    }

    /// The key `path` had when it last had `stamp`.
    pub fn key_of(&self, path: &Path, stamp: Stamp) -> Option<&str> {
        self.disk
            .files
            .get(&hl_demo_auditor::comparable_path(path))
            .filter(|e| e.size == stamp.size && e.modified_ns == stamp.modified_ns)
            .map(|e| e.key.as_str())
    }

    /// Remembers `path`'s key at `stamp`.
    pub fn put_key(&mut self, path: &Path, stamp: Stamp, key: &str) {
        let entry = FileEntry {
            size: stamp.size,
            modified_ns: stamp.modified_ns,
            key: key.to_string(),
            path: Some(path.display().to_string()),
        };
        let previous = self
            .disk
            .files
            .insert(hl_demo_auditor::comparable_path(path), entry.clone());
        self.changed |= previous != Some(entry);
    }

    /// Notes how `path`, whose key is known, is spelled, for an older entry.
    pub fn note_spelling(&mut self, path: &Path) {
        let key = hl_demo_auditor::comparable_path(path);
        if let Some(entry) = self.disk.files.get_mut(&key).filter(|e| e.path.is_none()) {
            entry.path = Some(path.display().to_string());
            self.changed = true;
        }
    }

    /// The roster read for the demo with `key`.
    pub fn roster(&self, key: &str) -> Option<&Roster> {
        self.disk.rosters.get(key)
    }

    /// Which recording the file at `path` is, by the roster of the key it had
    /// when it last had `stamp`: the outer `None` when no search has looked.
    pub fn recording_of(&self, path: &Path, stamp: Stamp) -> Option<Option<String>> {
        self.key_of(path, stamp)
            .and_then(|key| self.roster(key))
            .filter(|roster| roster.recording_read)
            .map(|roster| roster.recording.clone())
    }

    /// The remembered files whose recording is one of `recordings`.
    pub fn files_of<'a>(
        &'a self,
        recordings: &'a HashSet<&str>,
    ) -> impl Iterator<Item = RecordingFile<'a>> {
        self.disk.files.iter().filter_map(|(key, entry)| {
            let roster = self.roster(&entry.key)?;
            let recording = roster.recording.as_deref()?;
            recordings.contains(recording).then_some(RecordingFile {
                key,
                path: entry.path.as_deref(),
                stamp: Stamp {
                    size: entry.size,
                    modified_ns: entry.modified_ns,
                },
                recording,
                length_secs: roster.length_secs,
                maps: &roster.maps,
            })
        })
    }

    /// Whether the roster for `key` is missing or lacks the map list: the
    /// demo is read whole.
    pub fn needs_read(&self, key: &str) -> bool {
        self.roster(key).is_none_or(|r| !r.maps_read)
    }

    /// Whether the roster for `key` has all but what its start gives (the
    /// recording key and the server): the demo's start is read for them.
    pub fn needs_recording(&self, key: &str) -> bool {
        self.roster(key)
            .is_some_and(|r| r.maps_read && !r.recording_read)
    }

    /// Remembers what the start read for the demo with `key` gave (`None`:
    /// a start with no key), when its roster is cached.
    pub fn put_start(&mut self, key: &str, start: Option<RecordingStart>) {
        if let Some(roster) = self.disk.rosters.get_mut(key) {
            roster.server = start.as_ref().and_then(|s| s.server.clone());
            roster.recording = start.map(|s| s.key);
            roster.recording_read = true;
            self.changed = true;
        }
    }

    /// Remembers the roster of the demo with `key`.
    pub fn put_roster(&mut self, key: &str, roster: Roster) {
        self.disk.rosters.insert(key.to_string(), roster);
        self.changed = true;
    }

    /// Forgets the files under any of `roots` that this search did not find
    /// (`seen`, comparable paths): moved or deleted since. Files elsewhere
    /// are kept for the next search of their folders, and so is a file the
    /// walk missed that `exists` still finds (a subfolder it could not list).
    pub fn forget_unseen_under(
        &mut self,
        roots: &[PathBuf],
        seen: &HashSet<String>,
        exists: impl Fn(&Path) -> bool,
    ) {
        let roots: Vec<String> = roots
            .iter()
            .map(|r| format!("{}\\", hl_demo_auditor::comparable_path(r)))
            .collect();
        let before = self.disk.files.len();
        self.disk.files.retain(|path, _| {
            seen.contains(path)
                || !roots.iter().any(|r| path.starts_with(r))
                || exists(Path::new(path))
        });
        self.changed |= self.disk.files.len() != before;
    }

    /// Writes the cache to `file` when it changed, through a temporary file,
    /// dropping the rosters no remembered file has any more.
    pub fn save(&mut self, file: &Path) -> std::io::Result<()> {
        if !self.changed {
            return Ok(());
        }
        let keys: HashSet<&String> = self.disk.files.values().map(|e| &e.key).collect();
        let mut rosters = std::mem::take(&mut self.disk.rosters);
        rosters.retain(|key, _| keys.contains(key));
        self.disk.rosters = rosters;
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

#[cfg(test)]
mod tests {
    use super::super::roster::{DemoType, RosterPlayer};
    use super::*;
    use crate::test_support::Scratch;

    fn roster(name: &str) -> Roster {
        Roster {
            demo_type: DemoType::Pov,
            map: "dod_anzio".into(),
            maps: vec!["dod_anzio".into()],
            maps_read: true,
            recording: None,
            recording_read: true,
            server: None,
            length_secs: Some(12.5),
            hltv_name: None,
            players: vec![RosterPlayer {
                steam_id: None,
                names: vec![name.into()],
                recorder: true,
            }],
        }
    }

    const STAMP: Stamp = Stamp {
        size: 100,
        modified_ns: 7,
    };

    #[test]
    fn a_saved_key_and_roster_come_back_from_the_file() {
        let dir = Scratch::new("player_search_cache_roundtrip");
        let file = dir.path().join("player_search.json");
        let demo = Path::new(r"C:\demos\a.dem");
        let mut cache = RosterCache::load(&file);
        cache.put_key(demo, STAMP, "100-abc");
        cache.put_roster("100-abc", roster("m00cat"));
        cache.save(&file).unwrap();

        let back = RosterCache::load(&file);

        assert_eq!(back.key_of(demo, STAMP), Some("100-abc"));
        assert_eq!(back.roster("100-abc"), Some(&roster("m00cat")));
    }

    #[test]
    fn a_changed_file_has_no_key() {
        let mut cache = RosterCache::default();
        let demo = Path::new(r"C:\demos\a.dem");
        cache.put_key(demo, STAMP, "100-abc");
        let touched = Stamp {
            modified_ns: 8,
            ..STAMP
        };
        assert_eq!(cache.key_of(demo, touched), None);
        assert_eq!(
            cache.key_of(Path::new(r"c:/DEMOS/a.dem"), STAMP),
            Some("100-abc")
        );
    }

    #[test]
    fn a_file_of_another_version_or_unreadable_starts_empty() {
        let dir = Scratch::new("player_search_cache_version");
        let file = dir.path().join("player_search.json");
        std::fs::write(&file, br#"{"version":999,"files":{"c:\\a.dem":{"size":1,"modified_ns":1,"key":"k"}},"rosters":{}}"#).unwrap();
        assert_eq!(
            RosterCache::load(&file).key_of(
                Path::new(r"C:\a.dem"),
                Stamp {
                    size: 1,
                    modified_ns: 1
                }
            ),
            None
        );
        std::fs::write(&file, b"not json").unwrap();
        assert!(RosterCache::load(&file).disk.files.is_empty());
    }

    #[test]
    fn files_gone_from_a_searched_folder_are_forgotten_and_others_kept() {
        let mut cache = RosterCache::default();
        cache.put_key(Path::new(r"C:\demos\gone.dem"), STAMP, "k1");
        cache.put_key(Path::new(r"C:\demos\kept.dem"), STAMP, "k2");
        cache.put_key(Path::new(r"C:\demos2\other.dem"), STAMP, "k3");
        let seen: HashSet<String> = [hl_demo_auditor::comparable_path(Path::new(
            r"C:\demos\kept.dem",
        ))]
        .into();

        cache.forget_unseen_under(&[PathBuf::from(r"C:\demos")], &seen, |_| false);

        assert_eq!(cache.key_of(Path::new(r"C:\demos\gone.dem"), STAMP), None);
        assert!(
            cache
                .key_of(Path::new(r"C:\demos\kept.dem"), STAMP)
                .is_some()
        );
        assert!(
            cache
                .key_of(Path::new(r"C:\demos2\other.dem"), STAMP)
                .is_some(),
            "demos2 is not under demos"
        );
    }

    #[test]
    fn a_file_the_walk_missed_but_still_there_is_kept() {
        let mut cache = RosterCache::default();
        cache.put_key(Path::new(r"C:\demos\locked\there.dem"), STAMP, "k1");
        cache.put_key(Path::new(r"C:\demos\gone.dem"), STAMP, "k2");

        cache.forget_unseen_under(&[PathBuf::from(r"C:\demos")], &HashSet::new(), |p| {
            p.ends_with("there.dem")
        });

        assert!(
            cache
                .key_of(Path::new(r"C:\demos\locked\there.dem"), STAMP)
                .is_some(),
            "a subfolder the walk could not list loses nothing"
        );
        assert_eq!(cache.key_of(Path::new(r"C:\demos\gone.dem"), STAMP), None);
    }

    #[test]
    fn a_save_drops_rosters_no_file_has() {
        let dir = Scratch::new("player_search_cache_prune");
        let file = dir.path().join("player_search.json");
        let mut cache = RosterCache::default();
        cache.put_key(Path::new(r"C:\demos\a.dem"), STAMP, "k1");
        cache.put_roster("k1", roster("a"));
        cache.put_roster("orphan", roster("b"));
        cache.save(&file).unwrap();

        let back = RosterCache::load(&file);

        assert!(back.roster("k1").is_some());
        assert!(back.roster("orphan").is_none());
    }
}
