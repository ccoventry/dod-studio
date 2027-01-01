//! The review library (#848): every highlight's Review mark, note and Kill
//! Range, kept in the app data folder (`review_library.json`) whether or not
//! a project is open, so a review with no project isn't lost and a project
//! that adds the demo later can bring the marks in.
//!
//! Keyed on the demo's contents (`source_key`, `demo_hasher::key_text`: its
//! size and head hash), not its path, so a moved, renamed or copied demo
//! still matches. Each highlight entry is the frontend's (`review_library.js`):
//! this module stores it as it comes and never reads inside it.

use lock_recover::lock_or_recover;
use std::collections::BTreeMap;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

const FILE: &str = "review_library.json";
const VERSION: u32 = 1;

/// One writer at a time: each update reads, changes and rewrites the file.
static LOCK: Mutex<()> = Mutex::new(());

/// How long an update waits for another Studio's, each a read and a write of
/// one small file: one that stopped in the middle of its own must not hold
/// these marks, or a close that waits for them.
const WAIT_FOR_OTHERS: Duration = Duration::from_secs(2);
const LOCK_GAP: Duration = Duration::from_millis(20);

/// [`LOCK`] for another Studio's updates: the lock file beside the library at
/// `path`, held until dropped, or the later of two would write over a mark the
/// other just made. `None` when it can't be had in `wait`: this update goes on,
/// as the marks matter more than a second window.
fn hold_from_other_studios(path: &Path, wait: Duration) -> Option<File> {
    std::fs::create_dir_all(path.parent()?).ok()?;
    let give_up = Instant::now() + wait;
    let opened = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"));
    let locked = opened.and_then(|file| {
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(TryLockError::WouldBlock) if Instant::now() < give_up => {
                    std::thread::sleep(LOCK_GAP);
                }
                Err(e) => return Err(e.into()),
            }
        }
    });
    locked
        .inspect_err(|e| {
            native::log_markdown(&crate::messages::review_library_not_locked(path, e));
        })
        .ok()
}

/// Reads the library at `path`, lets `change` change it and, when that answers
/// true, writes it. `wait` is how long another Studio's update may hold it up.
fn update(
    path: &Path,
    wait: Duration,
    change: impl FnOnce(&mut Library) -> bool,
) -> Result<(), String> {
    let _guard = lock_or_recover(&LOCK);
    let _others = hold_from_other_studios(path, wait);
    let mut library = read(path)?;
    if change(&mut library) {
        write(path, &library)?;
    }
    Ok(())
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Library {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub demos: BTreeMap<String, LibraryDemo>,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryDemo {
    /// The demo's file name when last marked, for the person reading the file.
    #[serde(default)]
    pub name: String,
    /// Highlight id (player slot and first/last kill tick) -> its entry.
    #[serde(default)]
    pub highlights: BTreeMap<String, Value>,
}

fn library_path() -> PathBuf {
    native::shared::paths::get_appdata_dir().join(FILE)
}

/// Reads the library; a missing file is an empty one. An unreadable one is
/// an error, never treated as empty, so the next write can't wipe it.
fn read(path: &Path) -> Result<Library, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| crate::messages::review_library_unreadable(path, e)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Library::default()),
        Err(e) => Err(crate::messages::review_library_unreadable(path, e)),
    }
}

/// Writes the file whole, through a temp file of this save's own: a name two
/// Studios shared let their saves mix, and a damaged library takes every mark
/// with it and is never written again ([`read`]).
fn write(path: &Path, library: &Library) -> Result<(), String> {
    let text = serde_json::to_string_pretty(library)
        .map_err(|e| crate::messages::review_library_unwritable(path, e))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| crate::messages::review_library_unwritable(path, e))?;
    }
    crate::file_replace::replace(path, &text)
        .map_err(|e| crate::messages::review_library_unwritable(path, e))
}

/// The entries of the demos in `keys` that have any.
fn entries_for(library: &Library, keys: &[String]) -> BTreeMap<String, LibraryDemo> {
    keys.iter()
        .filter_map(|k| library.demos.get(k).map(|d| (k.clone(), d.clone())))
        .collect()
}

/// Puts each changed highlight in the demo's entry (`None` removes it, a
/// highlight whose work was cleared), and drops a demo left with none.
fn apply_update(
    library: &mut Library,
    key: &str,
    name: &str,
    changes: BTreeMap<String, Option<Value>>,
) {
    library.version = VERSION;
    let demo = library.demos.entry(key.to_string()).or_default();
    if !name.is_empty() {
        demo.name = name.to_string();
    }
    for (id, entry) in changes {
        match entry {
            Some(entry) => {
                demo.highlights.insert(id, entry);
            }
            None => {
                demo.highlights.remove(&id);
            }
        }
    }
    if demo.highlights.is_empty() {
        library.demos.remove(key);
    }
}

/// The saved marks of the demos whose `source_key` is in `keys`.
#[tauri::command]
pub async fn review_library_get(
    keys: Vec<String>,
) -> Result<BTreeMap<String, LibraryDemo>, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let _guard = lock_or_recover(&LOCK);
        Ok(entries_for(&read(&library_path())?, &keys))
    }))
    .await
}

/// Every saved mark, for the Likely Keeps ticks, which count how often each kind
/// was kept (`studio/src/likely_keeps_learning.js`).
#[tauri::command]
pub async fn review_library_all() -> Result<BTreeMap<String, LibraryDemo>, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(|| {
        let _guard = lock_or_recover(&LOCK);
        Ok(read(&library_path())?.demos)
    }))
    .await
}

/// Saves one demo's changed highlights (see [`apply_update`]).
#[tauri::command]
pub async fn review_library_update(
    key: String,
    name: String,
    changes: BTreeMap<String, Option<Value>>,
) -> Result<(), String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        update(&library_path(), WAIT_FOR_OTHERS, |library| {
            apply_update(library, &key, &name, changes);
            true
        })
    }))
    .await
}

/// Copies each highlight saved under `from` that `to` lacks: a demo
/// converted in place from protocol 47, or put back by Undo (#1553), is the
/// same recording under a new file key, and its marks follow it. The old
/// key keeps its own, for a copy still under it. True when anything changed.
fn carry_marks_in(library: &mut Library, from: &str, to: &str) -> bool {
    let Some(source) = library.demos.get(from).cloned() else {
        return false;
    };
    let target = library.demos.entry(to.to_string()).or_default();
    if target.name.is_empty() {
        target.name = source.name;
    }
    let mut changed = false;
    for (id, entry) in source.highlights {
        if let std::collections::btree_map::Entry::Vacant(slot) = target.highlights.entry(id) {
            slot.insert(entry);
            changed = true;
        }
    }
    if changed {
        library.version = VERSION;
    }
    changed
}

/// [`carry_marks_in`] on Studio's library, for each `(from, to)` key pair.
///
/// # Errors
/// The library can't be read or written.
pub fn carry_marks(pairs: &[(String, String)]) -> Result<(), String> {
    if pairs.is_empty() {
        return Ok(());
    }
    update(&library_path(), WAIT_FOR_OTHERS, |library| {
        pairs.iter().fold(false, |changed, (from, to)| {
            carry_marks_in(library, from, to) || changed
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use serde_json::json;

    #[test]
    fn marks_follow_a_demo_to_its_new_key_without_overwriting_any() {
        let mut lib = Library::default();
        apply_update(
            &mut lib,
            "old",
            "a.dem",
            changes(&[
                ("0#1#2", Some(json!({"curation": "Keep"}))),
                ("0#5#9", Some(json!({"curation": "Skip"}))),
            ]),
        );
        apply_update(
            &mut lib,
            "new",
            "",
            changes(&[("0#5#9", Some(json!({"curation": "Keep"})))]),
        );
        assert!(carry_marks_in(&mut lib, "old", "new"));
        let new = &lib.demos["new"];
        assert_eq!(new.name, "a.dem");
        assert_eq!(new.highlights["0#1#2"], json!({"curation": "Keep"}));
        assert_eq!(new.highlights["0#5#9"], json!({"curation": "Keep"}));
        assert_eq!(lib.demos["old"].highlights.len(), 2);
        assert!(!carry_marks_in(&mut lib, "old", "new"));
        assert!(!carry_marks_in(&mut lib, "missing", "new"));
    }

    fn changes(list: &[(&str, Option<Value>)]) -> BTreeMap<String, Option<Value>> {
        list.iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn an_update_adds_replaces_and_removes_highlights() {
        let mut lib = Library::default();
        apply_update(
            &mut lib,
            "k1",
            "a.dem",
            changes(&[
                ("0#1#2", Some(json!({"curation": "Keep"}))),
                ("0#5#9", Some(json!({"curation": "Skip"}))),
            ]),
        );
        apply_update(
            &mut lib,
            "k1",
            "",
            changes(&[
                ("0#1#2", Some(json!({"curation": "Maybe"}))),
                ("0#5#9", None),
            ]),
        );
        let demo = &lib.demos["k1"];
        assert_eq!(demo.name, "a.dem", "an empty name keeps the old one");
        assert_eq!(demo.highlights.len(), 1);
        assert_eq!(demo.highlights["0#1#2"], json!({"curation": "Maybe"}));
        assert_eq!(lib.version, VERSION);
    }

    #[test]
    fn a_demo_left_with_no_highlights_is_dropped() {
        let mut lib = Library::default();
        apply_update(&mut lib, "k1", "a.dem", changes(&[("h", Some(json!({})))]));
        apply_update(&mut lib, "k1", "a.dem", changes(&[("h", None)]));
        assert!(lib.demos.is_empty());
    }

    #[test]
    fn get_returns_only_the_asked_demos_that_have_marks() {
        let mut lib = Library::default();
        apply_update(&mut lib, "k1", "a.dem", changes(&[("h", Some(json!(1)))]));
        apply_update(&mut lib, "k2", "b.dem", changes(&[("h", Some(json!(2)))]));
        let got = entries_for(&lib, &["k2".to_string(), "missing".to_string()]);
        assert_eq!(got.keys().collect::<Vec<_>>(), ["k2"]);
    }

    #[test]
    fn an_update_waits_for_another_studios() {
        let dir = Scratch::new("review_library_other_studio");
        let path = dir.path().join(FILE);
        let mark = |library: &mut Library, demo: &str| {
            apply_update(
                library,
                demo,
                "a.dem",
                changes(&[("0#1#2", Some(json!({"curation": "Keep"})))]),
            );
            true
        };
        // The other Studio has read the library and not written it yet.
        let theirs = hold_from_other_studios(&path, Duration::ZERO).unwrap();
        let mut their_library = read(&path).unwrap();
        std::thread::scope(|s| {
            let ours = s.spawn(|| update(&path, WAIT_FOR_OTHERS, |library| mark(library, "ours")));
            std::thread::sleep(Duration::from_millis(100));
            mark(&mut their_library, "theirs");
            write(&path, &their_library).unwrap();
            drop(theirs);
            ours.join().unwrap().unwrap();
        });
        let keys: Vec<String> = read(&path).unwrap().demos.into_keys().collect();
        assert_eq!(keys, ["ours", "theirs"]);
    }

    #[test]
    fn an_update_goes_on_when_another_studio_never_lets_go() {
        let dir = Scratch::new("review_library_stuck_studio");
        let path = dir.path().join(FILE);
        let _stuck = hold_from_other_studios(&path, Duration::ZERO).unwrap();
        update(&path, LOCK_GAP * 2, |library| {
            apply_update(library, "ours", "a.dem", changes(&[("h", Some(json!(1)))]));
            true
        })
        .unwrap();
        assert!(read(&path).unwrap().demos.contains_key("ours"));
    }

    /// Two saves at once, where the lock couldn't be had: this one's must not
    /// write into the other's, or whichever ends first puts half of each in place.
    #[test]
    fn a_save_leaves_another_studios_half_written_one_alone() {
        let dir = Scratch::new("review_library_two_studios");
        let path = dir.path().join(FILE);
        let theirs = path.with_extension("json.tmp");
        std::fs::write(&theirs, b"{\"version\": 1, \"dem").unwrap();
        write(&path, &Library::default()).unwrap();
        assert_eq!(std::fs::read(&theirs).unwrap(), b"{\"version\": 1, \"dem");
        assert!(read(&path).unwrap().demos.is_empty());
    }

    #[test]
    fn the_file_round_trips_and_a_missing_one_is_empty() {
        let dir = Scratch::new("review_library_round_trip");
        let path = dir.path().join(FILE);
        assert!(read(&path).unwrap().demos.is_empty());
        let mut lib = Library::default();
        apply_update(
            &mut lib,
            "k1",
            "a.dem",
            changes(&[("h", Some(json!({"notes": "x"})))]),
        );
        write(&path, &lib).unwrap();
        let back = read(&path).unwrap();
        assert_eq!(back.demos["k1"], lib.demos["k1"]);
        let files = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(files, 1, "no temp file stays");

        // Every save after the first renames over a file that exists.
        apply_update(
            &mut lib,
            "k1",
            "",
            changes(&[("h", Some(json!({"notes": "y"})))]),
        );
        write(&path, &lib).unwrap();
        assert_eq!(
            read(&path).unwrap().demos["k1"].highlights["h"],
            json!({"notes": "y"})
        );
    }

    /// A damaged file is reported, not read as empty: the next save would
    /// otherwise replace every mark in it with one.
    #[test]
    fn a_damaged_file_is_an_error() {
        let dir = Scratch::new("review_library_damaged");
        let path = dir.path().join(FILE);
        std::fs::write(&path, b"{ not json").unwrap();
        let err = read(&path).unwrap_err();
        assert!(err.contains(FILE), "{err}");
    }
}
