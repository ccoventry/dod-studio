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

use hl_demo_auditor::{Changes, KeyCache, canonical_unopened, new_id};
use lock_recover::lock_or_recover;
use serde::{Deserialize, Serialize};

use crate::log_markdown;
use crate::messages::audit_keys as messages;
use crate::sys::file_in_use::{rename_over, retry_replace_in_use, retry_while_in_use};

const UNSAVED_NAME: &str = "audit_keys.unsaved.json";

/// What the memory file doesn't have yet.
#[derive(Default, Serialize, Deserialize)]
struct Unsaved {
    #[serde(flatten)]
    own: Findings,
    /// What earlier Studios left, the oldest first. Until the memory file could
    /// be read with it, nothing remembered is a proof.
    left: Vec<Findings>,
    /// The second file can't be read just now, and has to stay.
    #[serde(skip)]
    is_unread: bool,
    /// What this Studio saved, for when the memory file can't be read any more.
    #[serde(skip)]
    saved: Changes,
    /// The [`Findings::id`]s of what earlier Studios left and is in `own` now.
    #[serde(skip)]
    settled: Vec<u64>,
}

/// What one Studio found and couldn't save.
#[derive(Default, Serialize, Deserialize)]
struct Findings {
    changes: Changes,
    /// Names `changes`: a memory file that has taken them in says the same
    /// ([`KeyCache::has_taken_in`]). 0 while there are none.
    id: u64,
    /// The files that are being read again: nothing remembered of them counts,
    /// should this Studio end before they are.
    reading: Vec<PathBuf>,
    /// Nothing found before counts: this one's file was damaged.
    #[serde(default)]
    all_in_doubt: bool,
}

/// [`Unsaved`] of each memory file, for the jobs of this Studio.
static UNSAVED: LazyLock<Mutex<HashMap<PathBuf, Unsaved>>> = LazyLock::new(Mutex::default);

/// Runs `with` on what isn't saved of `file`, with what an earlier Studio left.
fn with_unsaved<T>(file: &Path, with: impl FnOnce(&mut Unsaved) -> T) -> T {
    let mut all = lock_or_recover(&UNSAVED);
    let unsaved = all.entry(file.to_path_buf()).or_insert_with(|| Unsaved {
        is_unread: true,
        ..Unsaved::default()
    });
    if unsaved.is_unread {
        unsaved.read_what_was_left(file);
    }
    if !unsaved.is_unread && !unsaved.left.is_empty() {
        unsaved.settle(file);
    }
    with(unsaved)
}

/// The file beside `file` with what couldn't be saved there.
pub fn unsaved_file(file: &Path) -> PathBuf {
    file.with_file_name(UNSAVED_NAME)
}

impl Findings {
    fn is_empty(&self) -> bool {
        self.changes.is_empty() && self.reading.is_empty() && !self.all_in_doubt
    }

    fn set(&mut self, changes: Changes) {
        self.id = match changes.is_empty() {
            true => 0,
            false => new_id(),
        };
        self.changes = changes;
    }
}

impl Unsaved {
    fn is_settled(&self) -> bool {
        !self.is_unread && self.left.is_empty()
    }

    fn read_what_was_left(&mut self, file: &Path) {
        let beside = unsaved_file(file);
        let bytes = match retry_while_in_use(|| std::fs::read(&beside)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.is_unread = false;
                return;
            }
            Err(e) => return log_markdown(&messages::unsaved_held(beside.display(), e)),
            Ok(bytes) => bytes,
        };
        let there: Self = serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            log_markdown(&messages::unsaved_damaged(beside.display(), e));
            let own = Findings {
                all_in_doubt: true,
                ..Findings::default()
            };
            Self {
                own,
                ..Self::default()
            }
        });
        self.left = there.left;
        self.left.push(there.own);
        self.is_unread = false;
    }

    /// Turns what earlier Studios left into changes for the next save, older
    /// than this one's own.
    fn settle(&mut self, file: &Path) {
        let mut cache = match retry_while_in_use(|| KeyCache::read(file)) {
            Ok(cache) => cache,
            // The next save starts a new one.
            Err(e) if e.kind() == io::ErrorKind::InvalidData => KeyCache::default(),
            Err(_) => return,
        };
        for left in std::mem::take(&mut self.left) {
            self.settled.push(left.id);
            if left.all_in_doubt {
                cache.put_over(cache.all_contents_forgotten());
            }
            if !cache.has_taken_in(left.id) {
                cache.put_over(left.changes);
            }
            for path in left.reading {
                cache.forget_contents(&path, None);
            }
        }
        let mut changes = std::mem::take(&mut self.own.changes);
        changes.add_older(cache.unsaved());
        self.own.set(changes);
    }

    /// Writes it beside `file`, or takes the one there away when nothing is
    /// left.
    fn write_beside(&self, file: &Path) -> io::Result<()> {
        let beside = unsaved_file(file);
        if self.is_unread {
            return Err(io::Error::other(messages::UNSAVED_STILL_UNREAD));
        }
        if self.own.is_empty() && self.left.is_empty() {
            return match retry_while_in_use(|| std::fs::remove_file(&beside)) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                removed => removed,
            };
        }
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let new = beside.with_extension("json.tmp");
        let json = serde_json::to_vec(self)?;
        let put_in_place = || {
            let mut written = std::fs::File::create(&new)?;
            written.write_all(&json)?;
            written.sync_all()?;
            drop(written);
            rename_over(&new, &beside)
        };
        put_in_place().inspect_err(|_| {
            let _ = std::fs::remove_file(&new);
        })
    }
}

/// The cache saved at `file`, which knows another stick at the same letter from
/// the one it read; empty when there is none, or none that can be read. It goes
/// by what an earlier job, of this Studio or the last one, couldn't save there.
pub fn load(file: &Path) -> KeyCache {
    let read = retry_while_in_use(|| KeyCache::read(file));
    let is_read = read.is_ok();
    let mut cache = read
        .unwrap_or_else(|e| {
            log_markdown(&messages::not_read(file.display(), e));
            KeyCache::default()
        })
        .by_drive(crate::sys::volume::serial_of);
    with_unsaved(file, |unsaved| {
        if !unsaved.is_settled() {
            cache.go_by(&cache.all_contents_forgotten());
        }
        if !is_read {
            // Also to save it again, where what is there can't be made out.
            cache.take_in(unsaved.saved.clone());
        }
        cache.go_by(&unsaved.own.changes);
    });
    cache
}

/// Saves what `cache` learned to `file`. What a failed save leaves out is kept
/// beside it, and saved by the next one, whichever job's that is. Whether a
/// Studio that starts again will know it.
pub fn save(cache: &mut KeyCache, file: &Path) -> bool {
    with_unsaved(file, |unsaved| {
        cache.take_in(std::mem::take(&mut unsaved.own.changes));
        let ids = unsaved.settled.iter().chain([&unsaved.own.id]);
        ids.for_each(|&id| cache.mark_taken_in(id));
        let mut changes = cache.unsaved();
        let error = match retry_replace_in_use(|| cache.save(file)) {
            Ok(aside) => {
                changes.add_older(std::mem::take(&mut unsaved.saved));
                unsaved.saved = changes;
                if let Some(aside) = aside {
                    log_markdown(&messages::set_aside(file.display(), aside.display()));
                }
                // One that stays has nothing that `file` hasn't.
                let _ = unsaved.write_beside(file);
                return true;
            }
            Err(e) => e,
        };
        unsaved.own.set(cache.unsaved());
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
        unsaved.own.reading = files.iter().map(|f| canonical_unopened(f)).collect();
        unsaved.write_beside(file)
    })
}

/// The files that [`note_reading`] told of are read, and what was found is
/// saved, or nothing was.
pub fn end_reading(file: &Path) {
    with_unsaved(file, |unsaved| {
        unsaved.own.reading.clear();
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
        job.forget_contents(&demo, None);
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
        job.forget_contents(demo, None);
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
        job.forget_contents(&demo, None);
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

    /// Has a job find `demo` good while `file` can't be written, and leaves
    /// `file` so. What it was is answered.
    fn read_good_while_held(file: &Path, demo: &Path) -> Vec<u8> {
        let was = std::fs::read(file).unwrap();
        std::fs::remove_file(file).unwrap();
        block(file);
        let mut job = load(file);
        job.remember_contents(demo, STAMP, WHOLE);
        assert!(save(&mut job, file));
        was
    }

    /// The memory file is held from before one Studio ends until after the next
    /// one started: what the first one left says good, and may be out of date.
    #[test]
    fn what_an_earlier_studio_found_good_waits_for_the_memory_file() {
        for is_out_of_date in [true, false] {
            let name = format!("audit_keys_good_waits_{is_out_of_date}");
            let (dir, file, [demo, other]) = remembered(&name);
            let mut memory = read_good_while_held(&file, &demo);
            let left = std::fs::read(dir.join(UNSAVED_NAME)).unwrap();
            if is_out_of_date {
                std::fs::remove_dir_all(&file).unwrap();
                std::fs::write(&file, &memory).unwrap();
                let mut job = load(&file);
                job.forget_contents(&demo, None);
                assert!(save(&mut job, &file));
                std::fs::write(dir.join(UNSAVED_NAME), left).unwrap();
                memory = std::fs::read(&file).unwrap();
                std::fs::remove_file(&file).unwrap();
                block(&file);
            } else {
                // Studio is ended while it reads that one again.
                note_reading(&file, std::slice::from_ref(&demo)).unwrap();
            }
            start_anew(&file);
            assert!(!is_known_whole(&file, &demo));
            // What this Studio finds itself counts, and a save that fails too.
            let mut job = load(&file);
            job.remember_contents(&other, STAMP, WHOLE);
            assert!(save(&mut job, &file));
            assert!(is_known_whole(&file, &other));
            assert!(!is_known_whole(&file, &demo));
            for closed in [true, false] {
                if closed {
                    start_anew(&file);
                    assert!(!is_known_whole(&file, &demo));
                    assert!(!is_known_whole(&file, &other));
                    std::fs::remove_dir_all(&file).unwrap();
                    std::fs::write(&file, &memory).unwrap();
                }
                assert!(!is_known_whole(&file, &demo));
                assert!(is_known_whole(&file, &other));
            }
        }
    }

    /// Studio ends before anything is saved after a start that learned not to
    /// trust a file, while it notes or reads another one.
    #[test]
    fn what_a_start_learned_outlives_the_next_end() {
        for is_damaged in [false, true] {
            let name = format!("audit_keys_next_end_{is_damaged}");
            let (dir, file, [demo, other]) = remembered(&name);
            note_reading(&file, std::slice::from_ref(&demo)).unwrap();
            if is_damaged {
                std::fs::write(dir.join(UNSAVED_NAME), b"{").unwrap();
            }
            for _ in 0..2 {
                start_anew(&file);
                note_reading(&file, &[dir.join("c.dem")]).unwrap();
            }
            start_anew(&file);
            assert!(!is_known_whole(&file, &demo));
            assert_eq!(is_known_whole(&file, &other), !is_damaged);
        }
    }

    /// The same where the second file was held until after a save.
    #[test]
    fn what_came_too_late_outlives_the_next_end() {
        let (dir, file, [demo, other]) = remembered("audit_keys_late_end");
        forget_unsaved(&file, &demo);
        let beside = dir.join(UNSAVED_NAME);
        let left = std::fs::read(&beside).unwrap();
        std::fs::remove_file(&beside).unwrap();
        block(&beside);
        start_anew(&file);
        let mut job = load(&file);
        job.put(&dir.join("c.dem"), STAMP, 1);
        assert!(save(&mut job, &file));
        std::fs::remove_dir_all(&beside).unwrap();
        std::fs::write(&beside, left).unwrap();
        note_reading(&file, &[dir.join("d.dem")]).unwrap();
        start_anew(&file);
        assert!(!is_known_whole(&file, &demo));
        assert!(is_known_whole(&file, &other));
    }

    /// A job that read a file while it was good fails to save after another one
    /// found it bad and saved that.
    #[test]
    fn what_was_saved_counts_while_the_memory_file_is_held() {
        let (dir, file, [demo, other]) = remembered("audit_keys_saved_held");
        let mut older = load(&file);
        let mut job = load(&file);
        job.forget_contents(&demo, None);
        assert!(save(&mut job, &file));
        let memory = std::fs::read(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        block(&file);
        older.put(&dir.join("c.dem"), STAMP, 1);
        assert!(save(&mut older, &file));
        assert!(!is_known_whole(&file, &demo));
        assert!(is_known_whole(&file, &other));
        std::fs::remove_dir_all(&file).unwrap();
        std::fs::write(&file, memory).unwrap();
        assert!(!is_known_whole(&file, &demo));
        assert!(is_known_whole(&file, &other));
    }

    /// The memory file is held at the start, and a job that found nothing ends.
    #[test]
    fn a_second_file_stays_until_the_memory_file_has_it() {
        let (dir, file, [demo, _]) = remembered("audit_keys_second_stays");
        forget_unsaved(&file, &demo);
        let memory = std::fs::read(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        block(&file);
        start_anew(&file);
        end_reading(&file);
        start_anew(&file);
        std::fs::remove_dir_all(&file).unwrap();
        std::fs::write(&file, memory).unwrap();
        assert!(!is_known_whole(&file, &demo));
        assert!(dir.join(UNSAVED_NAME).is_file());
    }

    /// One that can't be made out is written anew with what is still known.
    #[test]
    fn what_was_saved_is_saved_again_over_a_damaged_memory_file() {
        let (dir, file, demos) = remembered("audit_keys_saved_again");
        std::fs::write(&file, b"{").unwrap();
        let mut job = load(&file);
        job.put(&dir.join("c.dem"), STAMP, 1);
        assert!(save(&mut job, &file));
        start_anew(&file);
        assert!(demos.iter().all(|demo| is_known_whole(&file, demo)));
    }

    /// A second file that can't be taken away, and many saves after it.
    #[test]
    fn an_old_second_file_stays_known_after_many_saves() {
        let (dir, file, [demo, _]) = remembered("audit_keys_many_saves");
        let memory = read_good_while_held(&file, &demo);
        let left = std::fs::read(dir.join(UNSAVED_NAME)).unwrap();
        std::fs::remove_dir_all(&file).unwrap();
        std::fs::write(&file, memory).unwrap();
        for head in 1..20 {
            let mut job = load(&file);
            job.put(&dir.join("c.dem"), STAMP, head);
            assert!(save(&mut job, &file));
        }
        // The rarer way: what was found since has a time the clock is behind.
        let ids = std::fs::read_to_string(&file).unwrap();
        let id = serde_json::from_slice::<Unsaved>(&left).unwrap().own.id;
        assert!(id != 0 && ids.contains(&id.to_string()), "{ids}");
        assert!(!dir.join(UNSAVED_NAME).exists());
    }

    #[test]
    fn a_note_that_can_not_be_read_puts_all_in_doubt() {
        for is_older_version in [false, true] {
            let (dir, file, demos) = remembered("audit_keys_note_broken");
            if is_older_version {
                drop_findings(&file);
            }
            std::fs::write(dir.join(UNSAVED_NAME), b"{").unwrap();
            start_anew(&file);
            for demo in &demos {
                assert!(!is_known_whole(&file, demo));
            }
            assert!(save(&mut load(&file), &file));
            assert!(!dir.join(UNSAVED_NAME).exists());
        }
    }

    /// Makes `file` one by a Studio that gave what it found no names.
    fn drop_findings(file: &Path) {
        let mut all: serde_json::Value =
            serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        for entry in all["entries"].as_object_mut().unwrap().values_mut() {
            let finding = entry.as_object_mut().unwrap().remove("finding");
            assert!(finding.is_some());
        }
        std::fs::write(file, all.to_string()).unwrap();
    }

    #[test]
    fn a_note_that_is_held_puts_all_in_doubt_until_it_is_read() {
        for is_older_version in [false, true] {
            let (dir, file, demos) = remembered("audit_keys_note_held");
            if is_older_version {
                drop_findings(&file);
            }
            block(&dir.join(UNSAVED_NAME));
            start_anew(&file);
            assert!(demos.iter().all(|demo| !is_known_whole(&file, demo)));
        }
    }
}
