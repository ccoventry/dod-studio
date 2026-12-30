//! What the player search remembers between searches (#2061): each demo
//! file's key, and each key's roster.
//!
//! A file is found by its path and stays valid while its size and modified
//! time are unchanged, as the Duplicates audit's key cache does; its key is
//! the demo key every project saves (`<size>-<hash of the first 64 KB>`,
//! `hl_demo_auditor::FileKey`), and how it ends (`DemoEnd`), which tells a
//! copy damaged after its start from the demo. Rosters are kept by both
//! ([`roster_key`]), so copies of one demo share one, and a copy found later
//! under a new path costs two 64 KB reads, or more of a file that ends in
//! zeros. A second search over the same folders opens no demo.
//!
//! Studio keeps it in `player_search.json` in the app data folder. It is only
//! a cache: a missing, unreadable or older file starts it empty, and a failed
//! save loses nothing but time.

use super::recording::RecordingStart;
use super::roster::Roster;
use crate::utils::demo_hasher::DemoEnd;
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
/// both are read again from their start only, where they are carried
/// (`RosterCache::carry_rosters`). Either way the demos stored only in the
/// cloud stay listed as they were.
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
    /// How the file ends. `None` from an older cache, or when it couldn't be
    /// read.
    #[serde(default)]
    end: Option<FileEnd>,
    /// The path as it was found; missing in a file an older version saved.
    #[serde(default)]
    path: Option<String>,
}

impl FileEntry {
    /// What its demo's roster is kept under ([`roster_key`]).
    fn roster_key(&self) -> String {
        roster_key(&self.key, self.end.as_ref().map(|end| end.text.as_str()))
    }
}

/// What is remembered of how a file ends (`DemoEnd`).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileEnd {
    /// `DemoEnd::text`.
    pub text: String,
    /// `DemoEnd::zeros_from`.
    pub zeros_from: Option<u64>,
}

impl From<&DemoEnd> for FileEnd {
    fn from(end: &DemoEnd) -> Self {
        Self {
            text: end.text().to_owned(),
            zeros_from: end.zeros_from(),
        }
    }
}

/// What the roster of a demo with `key` that ends as `end` is kept under:
/// both as one text, or the key alone while the end isn't known.
pub fn roster_key(key: &str, end: Option<&str>) -> String {
    match end {
        Some(end) => format!("{key}-{end}"),
        None => key.to_owned(),
    }
}

/// The demo key and the end a [`roster_key`] is made of.
pub fn key_and_end(roster_key: &str) -> (&str, Option<&str>) {
    // A demo key is `<size>-<hash>`, so an end follows the second dash.
    match roster_key.match_indices('-').nth(1) {
        Some((at, _)) => (&roster_key[..at], Some(&roster_key[at + 1..])),
        None => (roster_key, None),
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct OnDisk {
    version: u32,
    /// By [`hl_demo_auditor::comparable_path`].
    files: HashMap<String, FileEntry>,
    /// By [`roster_key`].
    rosters: HashMap<String, Roster>,
}

/// A file of a recording, as a search found it ([`RosterCache::recording_files`]).
pub struct RecordingFile<'a> {
    /// Its [`hl_demo_auditor::comparable_path`].
    pub key: &'a str,
    /// Its path as it was found, unless an older version found it.
    pub path: Option<&'a str>,
    pub stamp: Stamp,
    pub recording: &'a str,
    pub roster: &'a Roster,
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

    /// The key `path` had when it last had `stamp`, and its end if known.
    pub fn key_of(&self, path: &Path, stamp: Stamp) -> Option<(&str, Option<&FileEnd>)> {
        self.entry_at(path, stamp)
            .map(|e| (e.key.as_str(), e.end.as_ref()))
    }

    /// What is remembered of `path`, when it still has `stamp`.
    fn entry_at(&self, path: &Path, stamp: Stamp) -> Option<&FileEntry> {
        self.disk
            .files
            .get(&hl_demo_auditor::comparable_path(path))
            .filter(|e| e.size == stamp.size && e.modified_ns == stamp.modified_ns)
    }

    /// Remembers `path`'s key and end at `stamp`. The roster kept under the
    /// key alone of another file that was there is doubted.
    pub fn put_key(&mut self, path: &Path, stamp: Stamp, key: &str, end: Option<FileEnd>) {
        let entry = FileEntry {
            size: stamp.size,
            modified_ns: stamp.modified_ns,
            key: key.to_string(),
            end,
            path: Some(path.display().to_string()),
        };
        let previous = self
            .disk
            .files
            .insert(hl_demo_auditor::comparable_path(path), entry.clone());
        self.changed |= previous.as_ref() != Some(&entry);
        if let Some(was) = previous
            && (was.size, was.modified_ns) != (entry.size, entry.modified_ns)
        {
            self.doubt_roster(&was.key);
        }
    }

    /// Has the roster an older cache kept under `key` alone read again whole:
    /// a file with the key is gone or another one now, and nothing says that
    /// the roster wasn't read from it. Until then it still lists a demo that
    /// is only in the cloud.
    fn doubt_roster(&mut self, key: &str) {
        if let Some(roster) = self.disk.rosters.get_mut(key)
            && roster.maps_read
        {
            roster.maps_read = false;
            self.changed = true;
        }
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

    /// The roster of the file at `path` by the key and end it had when it last had `stamp`, with
    /// its start read; `None` when no search has looked.
    pub fn roster_at(&self, path: &Path, stamp: Stamp) -> Option<&Roster> {
        self.entry_at(path, stamp)
            .and_then(|entry| self.roster_of(entry))
            .filter(|roster| roster.recording_read)
    }

    /// `entry`'s roster. One with no end (only in the cloud, say) may be a copy
    /// of any demo with its key: where the roster an older cache left under the
    /// key alone is missing or lacks what its start gives, the first with one
    /// that says which recording it is. A damaged copy's may not.
    fn roster_of(&self, entry: &FileEntry) -> Option<&Roster> {
        let own = self.roster(&entry.roster_key());
        if entry.end.is_some() || own.is_some_and(|roster| roster.recording_read) {
            return own;
        }
        let is_a_copys = |key: &str| {
            let end = key.strip_prefix(&entry.key);
            end.is_some_and(|end| end.starts_with('-'))
        };
        let rosters = self.disk.rosters.iter();
        rosters
            .filter(|(key, roster)| {
                roster.recording_read && roster.recording.is_some() && is_a_copys(key)
            })
            .min_by_key(|(key, _)| *key)
            .map(|(_, roster)| roster)
            .or(own)
    }

    /// Every remembered file whose recording is known, with its roster.
    pub fn recording_files(&self) -> impl Iterator<Item = RecordingFile<'_>> {
        self.disk.files.iter().filter_map(|(key, entry)| {
            let roster = self.roster_of(entry)?;
            Some(RecordingFile {
                key,
                path: entry.path.as_deref(),
                stamp: Stamp {
                    size: entry.size,
                    modified_ns: entry.modified_ns,
                },
                recording: roster.recording.as_deref()?,
                roster,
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

    /// Keeps the rosters an older cache has under a key alone under the key
    /// and the end as well, so their demos aren't read again for it. Only
    /// where all the remembered files with the key, searched now or not, have
    /// their ends known and the same: the roster was read from one of them,
    /// and nothing says which. One with no length isn't kept: it may be of a
    /// copy whose directory was in the zeros, made whole since.
    pub fn carry_rosters(&mut self) {
        let mut ends: HashMap<&str, Option<&str>> = HashMap::new();
        for file in self.disk.files.values() {
            let end = file.end.as_ref().map(|end| end.text.as_str());
            ends.entry(&file.key)
                .and_modify(|all| *all = all.filter(|known| end == Some(*known)))
                .or_insert(end);
        }
        let carried: Vec<(String, Roster)> = ends
            .into_iter()
            .filter_map(|(key, end)| {
                let to = roster_key(key, Some(end?));
                let roster = self
                    .roster(key)
                    .filter(|r| r.length_secs.is_some() && !self.needs_read(key))?;
                self.roster(&to).is_none().then(|| (to, roster.clone()))
            })
            .collect();
        for (key, roster) in carried {
            self.put_roster(&key, roster);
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
    /// The rosters kept under the forgotten ones' keys alone are doubted.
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
        let mut forgotten = Vec::new();
        self.disk.files.retain(|path, file| {
            let kept = seen.contains(path)
                || !roots.iter().any(|r| path.starts_with(r))
                || exists(Path::new(path));
            if !kept {
                forgotten.push(file.key.clone());
            }
            kept
        });
        self.changed |= !forgotten.is_empty();
        for key in forgotten {
            self.doubt_roster(&key);
        }
    }

    /// Writes the cache to `file` when it changed, through a temporary file,
    /// dropping the rosters no remembered file has any more.
    pub fn save(&mut self, file: &Path) -> std::io::Result<()> {
        if !self.changed {
            return Ok(());
        }
        let files = self.disk.files.values();
        let keys: HashSet<String> = files.map(FileEntry::roster_key).collect();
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

    /// The end of a file that stopped after 40 bytes, with this text.
    fn end(text: &str) -> Option<FileEnd> {
        Some(FileEnd {
            text: text.into(),
            zeros_from: Some(40),
        })
    }

    #[test]
    fn a_saved_key_and_roster_come_back_from_the_file() {
        let dir = Scratch::new("player_search_cache_roundtrip");
        let file = dir.path().join("player_search.json");
        let demo = Path::new(r"C:\demos\a.dem");
        let mut cache = RosterCache::load(&file);
        cache.put_key(demo, STAMP, "100-abc", end("e1"));
        cache.put_roster("100-abc-e1", roster("m00cat"));
        cache.save(&file).unwrap();

        let back = RosterCache::load(&file);

        assert_eq!(
            back.key_of(demo, STAMP),
            Some(("100-abc", end("e1").as_ref()))
        );
        assert_eq!(back.roster("100-abc-e1"), Some(&roster("m00cat")));
    }

    #[test]
    fn a_file_with_no_end_goes_by_the_roster_of_its_demo_read_since() {
        let mut cache = RosterCache::default();
        let (local, cloud) = (Path::new(r"C:\demos\a.dem"), Path::new(r"G:\demos\a.dem"));
        let older = Roster {
            recording_read: false,
            ..roster("older")
        };
        let recorded = Roster {
            recording: Some("r1".into()),
            ..roster("m00cat")
        };
        cache.put_key(cloud, STAMP, "100-abc", None);
        cache.put_roster("100-abc", older);
        assert_eq!(cache.roster_at(cloud, STAMP), None);
        cache.put_key(local, STAMP, "100-abc", end("e1"));
        cache.put_roster("100-abc-e1", recorded.clone());
        // A copy damaged near its start, which names no recording.
        cache.put_roster("100-abc-e0", roster("damaged"));
        assert_eq!(cache.roster_at(cloud, STAMP), Some(&recorded));
        assert_eq!(cache.recording_files().count(), 2);
        // Never another file's whose own end is known.
        cache.put_key(local, STAMP, "100-abc", end("e2"));
        assert_eq!(cache.roster_at(local, STAMP), None);
    }

    #[test]
    fn a_changed_file_has_no_key() {
        let mut cache = RosterCache::default();
        let demo = Path::new(r"C:\demos\a.dem");
        cache.put_key(demo, STAMP, "100-abc", end("e1"));
        let touched = Stamp {
            modified_ns: 8,
            ..STAMP
        };
        assert_eq!(cache.key_of(demo, touched), None);
        assert_eq!(
            cache.key_of(Path::new(r"c:/DEMOS/a.dem"), STAMP),
            Some(("100-abc", end("e1").as_ref()))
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
        cache.put_key(Path::new(r"C:\demos\gone.dem"), STAMP, "k1", None);
        cache.put_key(Path::new(r"C:\demos\kept.dem"), STAMP, "k2", None);
        cache.put_key(Path::new(r"C:\demos2\other.dem"), STAMP, "k3", None);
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
        cache.put_key(Path::new(r"C:\demos\locked\there.dem"), STAMP, "k1", None);
        cache.put_key(Path::new(r"C:\demos\gone.dem"), STAMP, "k2", None);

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
    fn a_roster_key_gives_back_the_key_and_the_end() {
        for end in [None, Some("0123456789abcdef")] {
            assert_eq!(key_and_end(&roster_key("123-00ff", end)), ("123-00ff", end));
        }
    }

    /// A cache as an older Studio left it: `files` with the key "1-aa", their
    /// ends not known, and the roster of one of them under the key alone.
    fn older_cache(files: &[&str]) -> RosterCache {
        let mut cache = RosterCache::default();
        for path in files {
            cache.put_key(Path::new(path), STAMP, "1-aa", None);
        }
        cache.put_roster("1-aa", roster("m00cat"));
        cache
    }

    #[test]
    fn an_older_roster_is_carried_only_when_every_file_with_its_key_ends_the_same() {
        let (a, b) = (r"C:\demo.dem", r"C:\b\demo.dem");
        let mut cache = older_cache(&[a, b]);
        cache.put_key(Path::new(a), STAMP, "1-aa", end("e1"));

        // The other one's end isn't known: not searched, in the cloud, or the
        // search was cancelled before it.
        cache.carry_rosters();
        assert!(cache.roster("1-aa-e1").is_none());

        cache.put_key(Path::new(b), STAMP, "1-aa", end("e1"));
        cache.carry_rosters();
        assert_eq!(cache.roster("1-aa-e1"), Some(&roster("m00cat")));

        let mut cache = older_cache(&[a, b]);
        cache.put_key(Path::new(a), STAMP, "1-aa", end("e1"));
        cache.put_key(Path::new(b), STAMP, "1-aa", end("e2"));
        cache.carry_rosters();
        assert!(cache.roster("1-aa-e1").is_none() && cache.roster("1-aa-e2").is_none());
    }

    /// A copy that stopped part way lost its directory, so its roster has no
    /// length: an older cache can still hold it under the whole demo's key.
    #[test]
    fn an_older_roster_with_no_length_is_not_carried() {
        let mut cache = older_cache(&[r"C:\demo.dem"]);
        let no_length = Roster {
            length_secs: None,
            ..roster("m00cat")
        };
        cache.put_roster("1-aa", no_length);
        cache.put_key(Path::new(r"C:\demo.dem"), STAMP, "1-aa", end("e1"));

        cache.carry_rosters();

        assert!(cache.roster("1-aa-e1").is_none());
    }

    /// The roster may have been read from the file that was replaced (an
    /// interrupted copy made again) or removed.
    #[test]
    fn an_older_roster_is_not_carried_once_a_file_with_its_key_changed_or_went() {
        let (a, b) = (r"C:\a\demo.dem", r"C:\b\demo.dem");
        let later = Stamp {
            modified_ns: 8,
            ..STAMP
        };
        let mut replaced = older_cache(&[a]);
        replaced.put_key(Path::new(a), later, "1-aa", end("e1"));
        let mut removed = older_cache(&[a, b]);
        removed.forget_unseen_under(&[PathBuf::from(r"C:\a")], &HashSet::new(), |_| false);
        removed.put_key(Path::new(b), STAMP, "1-aa", end("e1"));

        for mut cache in [replaced, removed] {
            cache.carry_rosters();
            assert!(cache.roster("1-aa-e1").is_none());
            // Kept for a demo that is only in the cloud, to be read again.
            assert!(cache.roster("1-aa").is_some() && cache.needs_read("1-aa"));
        }
    }

    #[test]
    fn a_save_drops_rosters_no_file_has() {
        let dir = Scratch::new("player_search_cache_prune");
        let file = dir.path().join("player_search.json");
        let mut cache = RosterCache::default();
        cache.put_key(Path::new(r"C:\demos\a.dem"), STAMP, "k1", None);
        cache.put_roster("k1", roster("a"));
        cache.put_roster("orphan", roster("b"));
        cache.save(&file).unwrap();

        let back = RosterCache::load(&file);

        assert!(back.roster("k1").is_some());
        assert!(back.roster("orphan").is_none());
    }
}
