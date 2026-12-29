//! The Demo Auditor's memory of the demos it read (`hl_demo_auditor::KeyCache`,
//! `audit_keys.json`), opened so that it tells drives apart. Losing it costs a
//! scan time, but for a backup that is only in the cloud by now also the proof
//! that it is one (#1331), so what goes wrong with the file is in the activity
//! log.
//!
//! What a job found must not be lost with a save that fails either: a backup
//! found bad would count as good again once Studio was closed. So what couldn't
//! be saved is kept in a second file beside it ([`UNSAVED_NAME`]) until a save
//! works. That one also names the files a job is reading again
//! ([`note_reading`]) before it does, so where nothing can be written any more,
//! or Studio ends in the middle, the next Studio knows not to trust what is
//! remembered of them.

use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use hl_demo_auditor::{Changes, KeyCache, canonical_unopened};
use lock_recover::lock_or_recover;
use serde::{Deserialize, Serialize};

use crate::log_markdown;
use crate::messages::audit_keys as messages;
use crate::sys::file_in_use::{rename_over, retry_replace_in_use, retry_while_in_use};

const UNSAVED_NAME: &str = "audit_keys.unsaved.json";

/// What the memory file doesn't have yet.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Unsaved {
    /// What the saves that failed left, as of `at`. A file saved later
    /// ([`KeyCache::saved_at`]) has it.
    changes: Changes,
    at: u64,
    /// The files that are being read again.
    reading: Vec<PathBuf>,
    /// What an earlier Studio left here couldn't be read, so no proof counts.
    #[serde(default)]
    all_in_doubt: bool,
}

/// [`Unsaved`] of each memory file, for the jobs of this Studio.
static UNSAVED: LazyLock<Mutex<HashMap<PathBuf, Unsaved>>> = LazyLock::new(Mutex::default);

/// Runs `with` on what isn't saved of `file`. The first time that is what an
/// earlier Studio left.
fn with_unsaved<T>(file: &Path, with: impl FnOnce(&mut Unsaved) -> T) -> T {
    let mut all = lock_or_recover(&UNSAVED);
    let unsaved = all
        .entry(file.to_path_buf())
        .or_insert_with(|| Unsaved::left_beside(file));
    if unsaved.all_in_doubt {
        unsaved.settle(file);
    }
    with(unsaved)
}

impl Unsaved {
    fn left_beside(file: &Path) -> Self {
        let beside = file.with_file_name(UNSAVED_NAME);
        let read = retry_while_in_use(|| match std::fs::read(&beside) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            read => read.map(Some),
        });
        let left = read.and_then(|bytes| match bytes {
            Some(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(Into::into),
            None => Ok(None),
        });
        let mut left: Self = match left {
            Ok(None) => return Self::default(),
            Ok(Some(left)) => left,
            Err(e) => {
                log_markdown(&messages::unsaved_not_read(beside.display(), e));
                Self {
                    all_in_doubt: true,
                    ..Self::default()
                }
            }
        };
        left.settle(file);
        left
    }

    /// Turns what an earlier Studio left into changes for the next save. Where
    /// `file` can't be read now and all is in doubt, a later call does.
    fn settle(&mut self, file: &Path) {
        let mut cache = match KeyCache::read(file) {
            Ok(cache) => cache,
            Err(_) if self.all_in_doubt => return,
            Err(_) => KeyCache::default(),
        };
        if self.at > cache.saved_at() {
            cache.take_in(std::mem::take(&mut self.changes));
        }
        if self.all_in_doubt {
            cache.forget_all_contents();
        }
        for path in self.reading.drain(..) {
            cache.forget_contents(&path);
        }
        self.all_in_doubt = false;
        self.has(&cache);
    }

    /// Takes over what `cache` couldn't save.
    fn has(&mut self, cache: &KeyCache) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |now| u64::try_from(now.as_nanos()).unwrap_or(0));
        self.at = now.max(cache.saved_at() + 1);
        self.changes = cache.unsaved();
    }

    /// Writes it beside `file`, or takes the one there away when nothing is
    /// left.
    fn write_beside(&self, file: &Path) -> io::Result<()> {
        let beside = file.with_file_name(UNSAVED_NAME);
        if self.changes.is_empty() && self.reading.is_empty() && !self.all_in_doubt {
            return match retry_while_in_use(|| std::fs::remove_file(&beside)) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                removed => removed,
            };
        }
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let new = beside.with_extension("json.tmp");
        let mut written = std::fs::File::create(&new)?;
        written.write_all(&serde_json::to_vec(self)?)?;
        written.sync_all()?;
        drop(written);
        rename_over(&new, &beside)
    }
}

/// The cache saved at `file`, which knows another stick at the same letter from
/// the one it read; empty when there is none, or none that can be read. With
/// what an earlier job, of this Studio or the last one, couldn't save there.
pub fn load(file: &Path) -> KeyCache {
    let mut cache = retry_while_in_use(|| KeyCache::read(file))
        .unwrap_or_else(|e| {
            log_markdown(&messages::not_read(file.display(), e));
            KeyCache::default()
        })
        .by_drive(crate::sys::volume::serial_of);
    with_unsaved(file, |unsaved| cache.take_in(unsaved.changes.clone()));
    cache
}

/// Saves what `cache` learned to `file`. What a failed save leaves out is kept
/// beside it, and saved by the next one, whichever job's that is. Whether a
/// Studio that starts again will know it.
pub fn save(cache: &mut KeyCache, file: &Path) -> bool {
    with_unsaved(file, |unsaved| {
        cache.take_in(std::mem::take(&mut unsaved.changes));
        let error = match retry_replace_in_use(|| cache.save(file)) {
            Ok(aside) => {
                if let Some(aside) = aside {
                    log_markdown(&messages::set_aside(file.display(), aside.display()));
                }
                // One that stays is older than the save, and says nothing then.
                let _ = unsaved.write_beside(file);
                return true;
            }
            Err(e) => e,
        };
        unsaved.has(cache);
        let kept = unsaved.write_beside(file);
        log_markdown(&match &kept {
            Ok(()) => messages::kept_beside(file.display(), UNSAVED_NAME, error),
            Err(_) => messages::not_saved(file.display(), error),
        });
        kept.is_ok()
    })
}

/// Notes on the disk that `files` are being read again, before that: until
/// [`end_reading`], a Studio that starts again goes by nothing it remembers of
/// them. Where that can't be noted, a bad one found could be lost.
pub fn note_reading(file: &Path, files: &[PathBuf]) -> io::Result<()> {
    with_unsaved(file, |unsaved| {
        unsaved.reading = files.iter().map(|f| canonical_unopened(f)).collect();
        unsaved.write_beside(file)
    })
}

/// The files that [`note_reading`] told of are read, and what was found is
/// saved, or nothing was.
pub fn end_reading(file: &Path) {
    with_unsaved(file, |unsaved| {
        unsaved.reading.clear();
        // Then they are read anew by the next Studio.
        let _ = unsaved.write_beside(file);
    });
}

/// Closes Studio and starts it again, for what a test does with `file`.
#[cfg(test)]
pub(crate) fn start_anew(file: &Path) {
    lock_or_recover(&UNSAVED).remove(file);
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

    const STAMP: Stamp = Stamp {
        size: 10,
        modified_ns: 1_000,
    };
    const WHOLE: ContentHashes = ContentHashes {
        size: 10,
        head: 7,
        tail: 8,
        full: 9,
    };

    /// A folder with something in it can't be replaced by a file.
    fn block(file: &Path) {
        std::fs::create_dir_all(file.join("held")).unwrap();
    }

    /// The memory file where a job remembered all of `demos`, and the demos.
    fn remembered(name: &str) -> (crate::test_support::Scratch, PathBuf, [PathBuf; 2]) {
        let dir = crate::test_support::Scratch::new(name);
        let file = dir.join("audit_keys.json");
        let demos = ["a.dem", "b.dem"].map(|n| canonical_unopened(&dir.join(n)));
        let mut job = load(&file);
        for demo in &demos {
            job.remember_contents(demo, STAMP, WHOLE);
        }
        assert!(save(&mut job, &file));
        (dir, file, demos)
    }

    fn is_known_whole(file: &Path, demo: &Path) -> bool {
        let entry = load(file).entry(demo, STAMP);
        entry.is_some_and(|e| e.full.is_some())
    }

    /// Another program held the file for as long as the first job took.
    #[test]
    fn what_one_job_could_not_save_the_next_one_knows_and_saves() {
        for closed in [false, true] {
            let dir = crate::test_support::Scratch::new(format_args!("audit_keys_held_{closed}"));
            let (file, demo) = (dir.join("audit_keys.json"), dir.join("a.dem"));
            block(&file);
            let mut first = load(&file);
            first.remember_contents(&demo, STAMP, WHOLE);
            assert!(save(&mut first, &file));
            drop(first);
            std::fs::remove_dir_all(&file).unwrap();
            assert!(dir.join(UNSAVED_NAME).is_file());
            if closed {
                start_anew(&file);
            }

            // A job that learns less of the same file, and one that is dropped.
            drop(load(&file));
            let mut second = load(&file);
            assert_eq!(second.entry(&demo, STAMP).and_then(|e| e.full), Some(9));
            second.put(&demo, STAMP, 7);
            assert!(save(&mut second, &file));
            let saved = KeyCache::load(&file).entry(&demo, STAMP);
            assert_eq!(saved.and_then(|e| e.full), Some(9));
            assert!(!dir.join(UNSAVED_NAME).exists());
        }
    }

    #[test]
    fn a_save_that_works_nowhere_says_so_and_is_known_to_this_studio() {
        let dir = crate::test_support::Scratch::new("audit_keys_nowhere");
        let (file, demo) = (dir.join("audit_keys.json"), dir.join("a.dem"));
        load(&file);
        block(&file);
        block(&dir.join(UNSAVED_NAME));
        let mut job = load(&file);
        job.remember_contents(&demo, STAMP, WHOLE);
        assert!(!save(&mut job, &file));
        assert!(is_known_whole(&file, &demo));
        assert!(note_reading(&file, &[demo]).is_err());
    }

    /// A backup found bad, and Studio closed while the file was still held.
    #[test]
    fn what_was_forgotten_stays_so_in_a_studio_that_starts_again() {
        let (dir, file, [demo, other]) = remembered("audit_keys_forgotten");
        let good = std::fs::read(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        block(&file);
        let mut job = load(&file);
        job.forget_contents(&demo);
        assert!(save(&mut job, &file));
        std::fs::remove_dir_all(&file).unwrap();
        std::fs::write(&file, &good).unwrap();
        start_anew(&file);
        assert!(!is_known_whole(&file, &demo));
        assert!(is_known_whole(&file, &other));
        // One that is still there after a save is older than that.
        let left = std::fs::read(dir.join(UNSAVED_NAME)).unwrap();
        let mut job = load(&file);
        job.remember_contents(&demo, STAMP, WHOLE);
        assert!(save(&mut job, &file));
        std::fs::write(dir.join(UNSAVED_NAME), left).unwrap();
        start_anew(&file);
        assert!(is_known_whole(&file, &demo));
    }

    #[test]
    fn a_studio_that_ended_while_it_read_a_file_again_trusts_the_others_only() {
        let (dir, file, [demo, other]) = remembered("audit_keys_reading");
        note_reading(&file, std::slice::from_ref(&demo)).unwrap();
        // This Studio still knows, and another job's save leaves the note.
        assert!(is_known_whole(&file, &demo));
        let mut job = load(&file);
        job.put(&dir.join("c.dem"), STAMP, 1);
        assert!(save(&mut job, &file));
        start_anew(&file);
        assert!(!is_known_whole(&file, &demo));
        assert!(is_known_whole(&file, &other));

        end_reading(&file);
        assert!(save(&mut load(&file), &file));
        assert!(!dir.join(UNSAVED_NAME).exists());
        start_anew(&file);
        assert!(!is_known_whole(&file, &demo));
    }

    #[test]
    fn a_note_that_can_not_be_read_puts_all_in_doubt() {
        let (dir, file, demos) = remembered("audit_keys_note_broken");
        std::fs::write(dir.join(UNSAVED_NAME), b"{").unwrap();
        start_anew(&file);
        for demo in &demos {
            assert!(!is_known_whole(&file, demo));
        }
        assert!(save(&mut load(&file), &file));
        assert!(!dir.join(UNSAVED_NAME).exists());
    }
}
