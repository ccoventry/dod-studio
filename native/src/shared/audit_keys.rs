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
#[derive(Default, Serialize, Deserialize)]
struct Unsaved {
    /// What the saves that failed left, and what names that: a memory file that
    /// has taken it in ([`KeyCache::has_taken_in`]) says the same.
    changes: Changes,
    id: u64,
    /// The files that are being read again.
    reading: Vec<PathBuf>,
    /// Files that nothing remembered of counts: an earlier Studio ended while it
    /// read them again, or what it left of them came too late.
    #[serde(default)]
    doubted: Vec<PathBuf>,
    /// No proof from before `changes` counts: the second file was damaged.
    #[serde(default)]
    all_in_doubt: bool,
    /// How far this Studio is with what an earlier one left. Until all of it is
    /// known, nothing remembered is a proof.
    #[serde(skip)]
    left: Left,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Left {
    #[default]
    Known,
    /// The second file can't be read just now, and has to stay. `is_late` once
    /// the memory file was saved without it.
    Unread { is_late: bool },
    /// The memory file can't be read just now.
    Unsettled,
}

/// [`Unsaved`] of each memory file, for the jobs of this Studio.
static UNSAVED: LazyLock<Mutex<HashMap<PathBuf, Unsaved>>> = LazyLock::new(Mutex::default);

/// Runs `with` on what isn't saved of `file`, with what an earlier Studio left.
fn with_unsaved<T>(file: &Path, with: impl FnOnce(&mut Unsaved) -> T) -> T {
    let mut all = lock_or_recover(&UNSAVED);
    let unsaved = all.entry(file.to_path_buf()).or_insert_with(|| Unsaved {
        left: Left::Unread { is_late: false },
        ..Unsaved::default()
    });
    if let Left::Unread { is_late } = unsaved.left {
        unsaved.read_what_was_left(file, is_late);
    }
    if unsaved.left == Left::Unsettled {
        unsaved.settle(file);
    }
    with(unsaved)
}

/// The file beside `file` with what couldn't be saved there.
pub fn unsaved_file(file: &Path) -> PathBuf {
    file.with_file_name(UNSAVED_NAME)
}

impl Unsaved {
    fn read_what_was_left(&mut self, file: &Path, is_late: bool) {
        let beside = unsaved_file(file);
        let bytes = match retry_while_in_use(|| std::fs::read(&beside)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.left = Left::Known;
                return;
            }
            Err(e) => return log_markdown(&messages::unsaved_held(beside.display(), e)),
            Ok(bytes) => bytes,
        };
        let left: Self = serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            log_markdown(&messages::unsaved_damaged(beside.display(), e));
            Self {
                all_in_doubt: true,
                ..Self::default()
            }
        });
        self.all_in_doubt = left.all_in_doubt;
        self.doubted = [left.doubted, left.reading].concat();
        if is_late {
            self.doubted.extend(left.changes.paths());
        } else {
            (self.changes, self.id) = (left.changes, left.id);
        }
        self.left = Left::Unsettled;
    }

    /// Turns what an earlier Studio left into changes for the next save.
    fn settle(&mut self, file: &Path) {
        let mut cache = match KeyCache::read(file) {
            Ok(cache) => cache,
            // The next save starts a new one.
            Err(e) if e.kind() == io::ErrorKind::InvalidData => KeyCache::default(),
            Err(_) => return,
        };
        if cache.has_taken_in(self.id) {
            self.changes = Changes::default();
        }
        if std::mem::take(&mut self.all_in_doubt) {
            self.changes.add_older(cache.all_contents_forgotten());
        }
        if !self.doubted.is_empty() {
            cache.take_in(std::mem::take(&mut self.changes));
            for path in self.doubted.drain(..) {
                cache.forget_contents(&path);
            }
            self.changes = cache.unsaved();
        }
        self.left = Left::Known;
    }

    /// Before a save that knows nothing of what an earlier Studio left: which of
    /// the two is the newer can't be told any more.
    fn let_a_save_pass(&mut self) {
        match &mut self.left {
            Left::Known => {}
            Left::Unread { is_late } => *is_late = true,
            Left::Unsettled => {
                self.doubted.extend(self.changes.paths());
                self.changes = Changes::default();
            }
        }
    }

    /// Takes over what `cache` couldn't save.
    fn has(&mut self, cache: &KeyCache) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |now| u64::try_from(now.as_nanos()).unwrap_or(0));
        self.id = now.max(self.id + 1);
        self.changes = cache.unsaved();
    }

    /// Writes it beside `file`, or takes the one there away when nothing is
    /// left.
    fn write_beside(&self, file: &Path) -> io::Result<()> {
        let beside = unsaved_file(file);
        if matches!(self.left, Left::Unread { .. }) {
            return Err(io::Error::other(messages::UNSAVED_STILL_UNREAD));
        }
        let is_empty = self.changes.is_empty()
            && self.reading.is_empty()
            && self.doubted.is_empty()
            && !self.all_in_doubt;
        if is_empty {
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
/// the one it read; empty when there is none, or none that can be read. It goes
/// by what an earlier job, of this Studio or the last one, couldn't save there.
pub fn load(file: &Path) -> KeyCache {
    let mut cache = retry_while_in_use(|| KeyCache::read(file))
        .unwrap_or_else(|e| {
            log_markdown(&messages::not_read(file.display(), e));
            KeyCache::default()
        })
        .by_drive(crate::sys::volume::serial_of);
    with_unsaved(file, |unsaved| {
        if unsaved.left != Left::Known {
            cache.go_by(&cache.all_contents_forgotten());
        }
        cache.go_by(&unsaved.changes);
    });
    cache
}

/// Saves what `cache` learned to `file`. What a failed save leaves out is kept
/// beside it, and saved by the next one, whichever job's that is. Whether a
/// Studio that starts again will know it.
pub fn save(cache: &mut KeyCache, file: &Path) -> bool {
    with_unsaved(file, |unsaved| {
        unsaved.let_a_save_pass();
        cache.take_in(std::mem::take(&mut unsaved.changes));
        if unsaved.left == Left::Known && unsaved.id != 0 {
            cache.mark_taken_in(unsaved.id);
        }
        let error = match retry_replace_in_use(|| cache.save(file)) {
            Ok(aside) => {
                if let Some(aside) = aside {
                    log_markdown(&messages::set_aside(file.display(), aside.display()));
                }
                // One that stays has nothing that `file` hasn't.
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
        // Where the note stays, the next Studio trusts them less than it could.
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

    /// Has a job forget `demo` while `file` can't be written, as when a bad
    /// sector is found, and gives `file` back as it was.
    fn forget_unsaved(file: &Path, demo: &Path) {
        let good = std::fs::read(file).unwrap();
        let mut job = load(file);
        std::fs::remove_file(file).unwrap();
        block(file);
        job.forget_contents(demo);
        assert!(save(&mut job, file));
        std::fs::remove_dir_all(file).unwrap();
        std::fs::write(file, good).unwrap();
    }

    /// Another program of Studio's, or an older one.
    #[test]
    fn a_save_that_knows_nothing_of_the_second_file_does_not_put_it_out_of_date() {
        let (dir, file, [demo, _]) = remembered("audit_keys_other_save");
        forget_unsaved(&file, &demo);
        let mut other = KeyCache::load(&file);
        other.put(&dir.join("c.dem"), STAMP, 1);
        other.save(&file).unwrap();
        start_anew(&file);
        assert!(!is_known_whole(&file, &demo));
    }

    /// A second file that could not be taken away after a save, and a memory
    /// file that is held at the start.
    #[test]
    fn an_old_second_file_waits_for_the_memory_file() {
        let (dir, file, [demo, _]) = remembered("audit_keys_old_waits");
        forget_unsaved(&file, &demo);
        let old = std::fs::read(dir.join(UNSAVED_NAME)).unwrap();
        let mut job = load(&file);
        job.remember_contents(&demo, STAMP, WHOLE);
        assert!(save(&mut job, &file));
        std::fs::write(dir.join(UNSAVED_NAME), old).unwrap();
        start_anew(&file);
        let saved = std::fs::read(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        block(&file);
        assert!(!is_known_whole(&file, &demo));
        std::fs::remove_dir_all(&file).unwrap();
        std::fs::write(&file, saved).unwrap();
        assert!(is_known_whole(&file, &demo));
    }

    /// A long scan began before the other job found the file bad.
    #[test]
    fn a_job_that_ends_later_does_not_bring_back_what_it_began_with() {
        let (dir, file, [demo, _]) = remembered("audit_keys_two_jobs");
        // A good read that is not saved yet, which the scan begins with.
        let good = std::fs::read(&file).unwrap();
        let mut job = load(&file);
        std::fs::remove_file(&file).unwrap();
        block(&file);
        job.put(&dir.join("c.dem"), STAMP, 1);
        job.set_tail(&dir.join("c.dem"), STAMP, 2);
        job.forget(&demo);
        job.remember_contents(&demo, STAMP, WHOLE);
        assert!(save(&mut job, &file));
        let mut scan = load(&file);
        assert!(scan.entry(&demo, STAMP).unwrap().full.is_some());
        std::fs::remove_dir_all(&file).unwrap();
        std::fs::write(&file, good).unwrap();

        let mut job = load(&file);
        job.forget_contents(&demo);
        assert!(save(&mut job, &file));
        scan.put(&dir.join("d.dem"), STAMP, 1);
        assert!(save(&mut scan, &file));
        assert!(!is_known_whole(&file, &demo));
    }

    #[test]
    fn a_second_file_that_is_held_puts_all_in_doubt_until_it_is_free() {
        let (dir, file, [demo, other]) = remembered("audit_keys_second_held");
        forget_unsaved(&file, &demo);
        let beside = dir.join(UNSAVED_NAME);
        let left = std::fs::read(&beside).unwrap();
        for is_saved_meanwhile in [false, true] {
            std::fs::remove_file(&beside).unwrap();
            block(&beside);
            start_anew(&file);
            assert!(!is_known_whole(&file, &other));
            // Its name would go with a note written over it.
            assert!(note_reading(&file, std::slice::from_ref(&other)).is_err());
            if is_saved_meanwhile {
                let mut job = load(&file);
                job.put(&dir.join("c.dem"), STAMP, 1);
                assert!(save(&mut job, &file));
            }
            std::fs::remove_dir_all(&beside).unwrap();
            std::fs::write(&beside, &left).unwrap();
            assert!(!is_known_whole(&file, &demo));
            assert!(is_known_whole(&file, &other));
        }
    }

    /// What was found then is newer than the doubt.
    #[test]
    fn a_compare_made_while_all_is_in_doubt_counts() {
        for is_damaged in [false, true] {
            let name = format!("audit_keys_doubt_{is_damaged}");
            let (dir, file, [demo, other]) = remembered(&name);
            let good = std::fs::read(&file).unwrap();
            std::fs::write(dir.join(UNSAVED_NAME), b"{").unwrap();
            start_anew(&file);
            if is_damaged {
                std::fs::write(&file, b"{").unwrap();
            } else {
                std::fs::remove_file(&file).unwrap();
                block(&file);
            }
            let mut job = load(&file);
            job.remember_contents(&demo, STAMP, WHOLE);
            assert!(save(&mut job, &file));
            if !is_damaged {
                std::fs::remove_dir_all(&file).unwrap();
                std::fs::write(&file, good).unwrap();
            }
            assert!(is_known_whole(&file, &demo));
            assert!(!is_known_whole(&file, &other));
            start_anew(&file);
            assert!(is_known_whole(&file, &demo));
            assert!(!is_known_whole(&file, &other));
        }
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
