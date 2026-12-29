//! The checksums of each demo Studio analyses, worked out from the bytes the
//! analysis has in memory anyway (#1331), so that comparing the demo with its
//! backups in full needn't read it again. No demo is read for them: one that the
//! analyzer cache answers for gets none.
//!
//! They go into the Demo Auditor's memory of files (`audit_keys.json`,
//! `KeyCache::remember_analysed`), where they hold while the demo's path, size
//! and date are the same. That file is written whole each time, so the demos of
//! a scan are gathered and saved together every [`GATHER`]. A Studio that closes
//! in between costs those demos one read later.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use hl_demo_auditor::{
    ContentHasher, ContentHashes, Md5, Md5Reader, Stamp, canonical_unopened, stamp_unopened,
};

use crate::messages::analysed_checksums as messages;
use crate::patch::entity_counts::FileId;
use crate::patch::settled_demo::check_settled;
use crate::shared::audit_keys;
use crate::sys::volume::serial_of;
use crate::{lock_or_recover, log_markdown, whole_files};

/// How long the first demo waits for others to be saved with.
const GATHER: Duration = Duration::from_secs(15);
/// Small enough that each piece is still in the processor's cache for the second
/// checksum.
const PIECE_BYTES: usize = 64 * 1024;

/// A demo as it was before it was read.
pub struct BeforeRead {
    pub id: Option<FileId>,
    stamp: Option<Stamp>,
    /// The serial number of its drive.
    volume: Option<u32>,
}

impl BeforeRead {
    pub fn of(demo: &Path) -> Self {
        // The identity first: a file that still has it after the read had this
        // stamp all along.
        let id = FileId::of(demo);
        Self {
            id,
            stamp: stamp_unopened(demo),
            volume: serial_of(&folder_of(&canonical_unopened(demo))),
        }
    }
}

/// The checksums of one demo that was read whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnalysedDemo {
    path: PathBuf,
    stamp: Stamp,
    volume: Option<u32>,
    hashes: ContentHashes,
    md5: Md5,
    /// How long working them out took.
    took: Duration,
}

impl AnalysedDemo {
    /// Those of `demo`, whose `bytes` were read after `before` was taken. `None`
    /// when it changed since or is still being written: the bytes may be of
    /// neither file.
    pub fn of(demo: &Path, before: &BeforeRead, bytes: &[u8]) -> Option<Self> {
        let (stamp, id) = (before.stamp?, before.id.as_ref()?);
        let started = Instant::now();
        let (hashes, md5) = checksums_of(bytes)?;
        let took = started.elapsed();
        check_settled(demo, id).is_ok().then(|| Self {
            path: canonical_unopened(demo),
            stamp,
            volume: before.volume,
            hashes,
            md5,
            took,
        })
    }
}

fn checksums_of(bytes: &[u8]) -> Option<(ContentHashes, Md5)> {
    let mut hasher = ContentHasher::new(bytes.len() as u64);
    let mut reader = Md5Reader::new(bytes);
    let mut piece = vec![0; PIECE_BYTES];
    loop {
        let read = reader.read(&mut piece).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&piece[..read]);
    }
    Some((hasher.finish().ok()?, reader.finish()))
}

/// The folder `path` is in, as the memory of files asks for its drive.
fn folder_of(path: &Path) -> PathBuf {
    path.parent().unwrap_or(path).to_path_buf()
}

/// Saves `demos` to the memory of files at `cache_file`, but for those that
/// changed or went away since they were read: what is remembered of their paths
/// by now is newer. How many it kept, `None` when they couldn't be written
/// anywhere: they go with the next save of any job then ([`audit_keys::save`]).
fn save(demos: &[AnalysedDemo], cache_file: &Path) -> Option<usize> {
    let started = Instant::now();
    let mut cache = audit_keys::load(cache_file);
    let kept: Vec<_> = demos
        .iter()
        .filter(|demo| {
            let seen = (demo.stamp, demo.volume);
            stamp_unopened(&demo.path) == Some(demo.stamp)
                && cache.remember_analysed(&demo.path, seen, demo.hashes, demo.md5)
        })
        .collect();
    let is_saved = audit_keys::save(&mut cache, cache_file);
    if is_saved && !kept.is_empty() {
        let took = kept.iter().map(|demo| demo.took).sum();
        log_markdown(&messages::saved(kept.len(), took, started.elapsed()));
    }
    is_saved.then_some(kept.len())
}

/// The demos to save, and whether a thread is about to.
struct Waiting {
    demos: Vec<AnalysedDemo>,
    is_saved_soon: bool,
}

impl Waiting {
    const NONE: Self = Self {
        demos: Vec::new(),
        is_saved_soon: false,
    };

    /// Whether `demo` needs a thread to save it: the first one's saves the rest
    /// too.
    fn add(&mut self, demo: AnalysedDemo) -> bool {
        self.demos.push(demo);
        !std::mem::replace(&mut self.is_saved_soon, true)
    }

    /// The demos for the thread that saves them. The next one added needs
    /// another.
    fn take(&mut self) -> Vec<AnalysedDemo> {
        self.is_saved_soon = false;
        std::mem::take(&mut self.demos)
    }
}

/// Keeps `demo`'s checksums in Studio's own memory, with those of the other
/// demos analysed in the next moments.
pub fn keep(demo: AnalysedDemo) {
    static WAITING: Mutex<Waiting> = Mutex::new(Waiting::NONE);
    // So that no test adds a demo of its own to the developer's memory (#2030).
    if crate::redirects_by_build() {
        return;
    }
    if lock_or_recover(&WAITING).add(demo) {
        std::thread::spawn(|| {
            std::thread::sleep(GATHER);
            let demos = lock_or_recover(&WAITING).take();
            save(&demos, &whole_files::memory_file());
        });
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use hl_demo_auditor::{KeyCache, content_hashes};

    use super::*;
    use crate::test_support::{Scratch, ci_fixture};

    fn analysed(demo: &Path, meanwhile: impl Fn()) -> Option<AnalysedDemo> {
        let before = BeforeRead::of(demo);
        let bytes = fs::read(demo).unwrap();
        meanwhile();
        AnalysedDemo::of(demo, &before, &bytes)
    }

    #[test]
    fn a_demos_checksums_are_those_of_reading_it() {
        let dir = Scratch::new("analysed_checksums");
        let demo = dir.join("a.dem");
        fs::write(&demo, ci_fixture()).unwrap();
        let found = analysed(&demo, || ()).unwrap();
        assert_eq!(found.hashes, content_hashes(&demo).unwrap());
        let mut reader = Md5Reader::new(fs::File::open(&demo).unwrap());
        std::io::copy(&mut reader, &mut std::io::sink()).unwrap();
        assert_eq!(found.md5, reader.finish());

        let file = dir.join("audit_keys.json");
        assert_eq!(save(std::slice::from_ref(&found), &file), Some(1));
        let entry = audit_keys::load(&file).sure_entry(&canonical_unopened(&demo), found.stamp);
        let entry = entry.unwrap();
        assert_eq!(entry.md5_of_demo(), Some(found.md5));
        assert_eq!(entry.full, None, "it proves no backup");
    }

    #[test]
    fn a_demo_that_changed_meanwhile_has_none() {
        let dir = Scratch::new("analysed_checksums_changed");
        let demo = dir.join("a.dem");
        let whole = ci_fixture();
        // Still being copied: read as a half, and whole by now.
        fs::write(&demo, &whole[..whole.len() / 2]).unwrap();
        let grow = || fs::write(&demo, &whole).unwrap();
        assert_eq!(analysed(&demo, grow), None);
        // Other contents of the same size.
        let mut other = whole.to_vec();
        other[0] ^= 1;
        assert_eq!(analysed(&demo, || fs::write(&demo, &other).unwrap()), None);
        assert_eq!(analysed(&demo, || fs::remove_file(&demo).unwrap()), None);
    }

    /// What is saved is up to [`GATHER`] old: the demo can be another file by
    /// then, that a compare has read whole.
    #[test]
    fn a_demo_that_changed_before_the_save_keeps_what_is_newer() {
        let dir = Scratch::new("analysed_checksums_late");
        let (demo, file) = (dir.join("a.dem"), dir.join("audit_keys.json"));
        fs::write(&demo, ci_fixture()).unwrap();
        let old = analysed(&demo, || ()).unwrap();
        fs::write(&demo, &ci_fixture()[1..]).unwrap();
        let new = analysed(&demo, || ()).unwrap();
        let known = || {
            let cache = audit_keys::load(&file);
            let entry = cache.sure_entry(&canonical_unopened(&demo), new.stamp);
            entry.and_then(|e| e.md5_of_demo())
        };
        assert_eq!(save(std::slice::from_ref(&new), &file), Some(1));
        assert_eq!(save(&[old], &file), Some(0));
        assert_eq!(known(), Some(new.md5));
    }

    /// The analyzer cache answers for them from then on, so nothing works their
    /// checksums out again.
    #[test]
    fn demos_that_could_not_be_saved_go_with_the_next() {
        let dir = Scratch::new("analysed_checksums_failed");
        let (demo, file) = (dir.join("a.dem"), dir.join("audit_keys.json"));
        fs::write(&demo, ci_fixture()).unwrap();
        let found = analysed(&demo, || ()).unwrap();
        let (stamp, md5) = (found.stamp, found.md5);
        // Nothing can take a folder's place.
        fs::create_dir_all(file.join("in it")).unwrap();
        assert_eq!(save(&[found], &file), Some(1), "in the file beside it");
        fs::remove_dir_all(&file).unwrap();
        assert_eq!(save(&[], &file), Some(0));
        let entry = KeyCache::load(&file).entry(&canonical_unopened(&demo), stamp);
        assert_eq!(entry.and_then(|e| e.md5_of_demo()), Some(md5));
    }

    /// Another stick at the letter by the time of the save.
    #[test]
    fn a_demo_of_another_drive_is_not_kept() {
        let dir = Scratch::new("analysed_checksums_drive");
        let (demo, file) = (dir.join("a.dem"), dir.join("audit_keys.json"));
        fs::write(&demo, ci_fixture()).unwrap();
        let mut found = analysed(&demo, || ()).unwrap();
        found.volume = Some(found.volume.unwrap_or(0) + 1);
        let stamp = found.stamp;
        assert_eq!(save(&[found], &file), Some(0));
        let cache = audit_keys::load(&file);
        assert!(cache.entry(&canonical_unopened(&demo), stamp).is_none());
    }

    #[test]
    fn each_batch_gets_one_thread() {
        let dir = Scratch::new("analysed_checksums_waiting");
        let demo = dir.join("a.dem");
        fs::write(&demo, ci_fixture()).unwrap();
        let found = analysed(&demo, || ()).unwrap();
        let mut waiting = Waiting::NONE;
        assert!(waiting.add(found.clone()));
        assert!(!waiting.add(found.clone()));
        assert_eq!(waiting.take().len(), 2);
        assert!(waiting.add(found));
        assert_eq!(waiting.take().len(), 1);
        assert_eq!(waiting.take(), []);
    }
}
