//! The Demo Auditor's memory of the demos it read (`hl_demo_auditor::KeyCache`,
//! `audit_keys.json`), opened so that it tells drives apart. Losing it costs a
//! scan time, but for a backup that is only in the cloud by now also the proof
//! that it is one (#1331), so what goes wrong with the file is in the activity
//! log.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use hl_demo_auditor::{Changes, KeyCache};
use lock_recover::lock_or_recover;

use crate::log_markdown;
use crate::messages::audit_keys as messages;
use crate::sys::file_in_use::{retry_replace_in_use, retry_while_in_use};

/// What the saves to each file that failed left, for the jobs after them.
static UNSAVED: LazyLock<Mutex<HashMap<PathBuf, Changes>>> = LazyLock::new(Mutex::default);

/// The cache saved at `file`, which knows another stick at the same letter from
/// the one it read; empty when there is none, or none that can be read. With
/// what an earlier job of this Studio couldn't save there.
pub fn load(file: &Path) -> KeyCache {
    let mut cache = retry_while_in_use(|| KeyCache::read(file))
        .unwrap_or_else(|e| {
            log_markdown(&messages::not_read(file.display(), e));
            KeyCache::default()
        })
        .by_drive(crate::sys::volume::serial_of);
    if let Some(unsaved) = lock_or_recover(&UNSAVED).get(file) {
        cache.take_in(unsaved.clone());
    }
    cache
}

/// Saves what `cache` learned to `file`. What a failed save leaves out is saved
/// by the next one, whichever job's that is. Whether it was saved.
pub fn save(cache: &mut KeyCache, file: &Path) -> bool {
    let mut unsaved = lock_or_recover(&UNSAVED);
    if let Some(older) = unsaved.remove(file) {
        cache.take_in(older);
    }
    let saved = retry_replace_in_use(|| cache.save(file));
    let is_saved = saved.is_ok();
    match saved {
        Ok(None) => {}
        Ok(Some(aside)) => log_markdown(&messages::set_aside(file.display(), aside.display())),
        Err(e) => {
            unsaved.insert(file.to_path_buf(), cache.unsaved());
            log_markdown(&messages::not_saved(file.display(), e));
        }
    }
    is_saved
}

#[cfg(test)]
mod tests {
    use hl_demo_auditor::{ContentHashes, Stamp};

    use super::*;

    #[test]
    fn what_is_saved_names_its_drive() {
        let dir = crate::test_support::Scratch::new("audit_keys");
        let (file, demo) = (dir.join("audit_keys.json"), dir.join("a.dem"));
        let stamp = Stamp {
            size: 10,
            modified_ns: 1_000,
        };
        let mut cache = load(&file);
        cache.put(&demo, stamp, 7);
        save(&mut cache, &file);
        let volume = load(&file).entry(&demo, stamp).map(|e| e.volume);
        assert_eq!(volume, Some(crate::sys::volume::serial_of(dir.path())));
        // A cut-off one costs no error, and is kept.
        std::fs::write(&file, b"{\"version\":1,").unwrap();
        let mut cache = load(&file);
        cache.put(&demo, stamp, 7);
        save(&mut cache, &file);
        let kept: Vec<PathBuf> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.to_string_lossy().contains("broken"))
            .collect();
        assert_eq!(kept.len(), 1);
    }

    /// Another program held the file for as long as the first job took.
    #[test]
    fn what_one_job_could_not_save_the_next_one_knows_and_saves() {
        let dir = crate::test_support::Scratch::new("audit_keys_held");
        let (file, demo) = (dir.join("audit_keys.json"), dir.join("a.dem"));
        let stamp = Stamp {
            size: 10,
            modified_ns: 1_000,
        };
        let whole = ContentHashes {
            size: 10,
            head: 7,
            tail: 8,
            full: 9,
        };
        // A folder with something in it can't be replaced by a file.
        std::fs::create_dir_all(file.join("held")).unwrap();
        let mut first = load(&file);
        first.remember_contents(&demo, stamp, whole);
        assert!(!save(&mut first, &file));
        drop(first);
        std::fs::remove_dir_all(&file).unwrap();

        // A job that learns less of the same file, and one that is dropped.
        drop(load(&file));
        let mut second = load(&file);
        assert_eq!(second.entry(&demo, stamp).and_then(|e| e.full), Some(9));
        second.put(&demo, stamp, 7);
        assert!(save(&mut second, &file));
        let saved = KeyCache::load(&file).entry(&demo, stamp);
        assert_eq!(saved.and_then(|e| e.full), Some(9));
        assert!(!lock_or_recover(&UNSAVED).contains_key(&file));
    }
}
