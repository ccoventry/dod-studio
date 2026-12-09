//! Each demo's entity count (the most entities any one of its snapshots
//! holds), kept once it is known, so no demo is read twice to learn whether
//! the engine can play it (#1962, `trimmed_copies`).
//!
//! The analyzer cache holds the count too, but a schema bump with no upgrade
//! step leaves every entry behind, and a demo counted without being analysed
//! has none. So a count has a file of its own, outside the cache's schemas:
//! `%LOCALAPPDATA%\dod-studio\entity_counts\v<COUNT_VERSION>\<size>-<header
//! hash>-<modified>.txt`, holding `<count> entities`.
//!
//! - **The name is the demo's identity** ([`FileId`]): its size-and-header
//!   key and its modified time, not its path. A demo moved or renamed keeps
//!   its count, and one replaced under the same name has none. The modified
//!   time is there because a wrong count under the limit closes the game: a
//!   download that set its size first and filled in later has the same key
//!   before and after.
//! - **One file per demo,** written beside its name and renamed over: two
//!   Studios write without a lock, and a damaged file costs one demo another
//!   count. Nothing here fails its caller.
//! - **Never pruned:** a file is about 15 bytes, beside the ~240 KB an
//!   analyzer cache entry takes for the same demo.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Under `%LOCALAPPDATA%\dod-studio`.
const COUNTS_DIR: &str = "entity_counts";
/// Bumped if what is counted changes, so older counts are made again.
const COUNT_VERSION: u32 = 1;
/// Ends every count's file, so one cut short (`30` of `300`) doesn't read as
/// a smaller count.
const COUNT_SUFFIX: &str = " entities\n";

/// Which file a count is for: changes when the demo's contents do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileId(String);

impl FileId {
    /// `demo`'s identity as it is now, from its first 64 KB; `None` when it
    /// can't be read or its drive gives no modified time.
    pub fn of(demo: &Path) -> Option<Self> {
        let modified_ns = hl_demo_auditor::stamp(demo)?.modified_ns;
        let key = crate::utils::demo_hasher::demo_key_text(demo)?;
        (modified_ns != 0).then(|| Self(format!("{key}-{modified_ns}")))
    }
}

/// The counts kept, and the analyzer cache they can also come from.
#[derive(Debug, Clone)]
pub struct EntityCounts {
    dir: PathBuf,
    analyzer_root: PathBuf,
}

impl EntityCounts {
    /// Studio's own counts and analyzer cache.
    pub fn studio() -> Self {
        Self::at(
            &crate::shared::paths::get_local_appdata_dir().join(COUNTS_DIR),
            &crate::analyzer_cache_root(),
        )
    }

    /// Counts kept under `root`, beside the analyzer cache at `analyzer_root`.
    pub fn at(root: &Path, analyzer_root: &Path) -> Self {
        Self {
            dir: root.join(format!("v{COUNT_VERSION}")),
            analyzer_root: analyzer_root.to_path_buf(),
        }
    }

    /// `demo`'s count without reading the demo through: the one kept, else
    /// its analyzer cache entry's, whichever schema wrote it. `None` when
    /// neither has one for the file as it is now.
    pub fn find(&self, demo: &Path) -> Option<u32> {
        FileId::of(demo)
            .and_then(|id| self.kept(&id))
            .or_else(|| analysis::cache::peak_packet_entities(&self.analyzer_root, demo))
    }

    /// Keeps `count` for `demo`, which was `id` before it was counted. Not
    /// kept when the file has changed since: the count may be of neither.
    /// Best-effort: a count not kept is made again.
    pub fn keep(&self, demo: &Path, id: Option<&FileId>, count: u32) {
        if let Some(id) = id
            && FileId::of(demo).as_ref() == Some(id)
            && self.kept(id) != Some(count)
        {
            let _ = self.write(id, count);
        }
    }

    /// Keeps the count of every demo the analyzer cache's schema `version`
    /// has one for, before that schema's folder is deleted.
    pub fn keep_from_schema(&self, version: u32) {
        analysis::cache::each_peak_in_schema(&self.analyzer_root, version, |demo, count| {
            let id = FileId::of(demo);
            // One already kept was made from the file itself.
            if id.as_ref().is_some_and(|id| self.kept(id).is_none()) {
                self.keep(demo, id.as_ref(), count);
            }
        });
    }

    fn file(&self, id: &FileId) -> PathBuf {
        self.dir.join(format!("{}.txt", id.0))
    }

    /// The count kept for `id`; `None` when there is none, or its file is
    /// damaged.
    fn kept(&self, id: &FileId) -> Option<u32> {
        let text = std::fs::read_to_string(self.file(id)).ok()?;
        text.strip_suffix(COUNT_SUFFIX)?.parse().ok()
    }

    /// Writes `id`'s file beside its name and renames it over, so no reader
    /// meets half of it.
    fn write(&self, id: &FileId, count: u32) -> std::io::Result<()> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        std::fs::create_dir_all(&self.dir)?;
        let path = self.file(id);
        let partial = path.with_extension(format!(
            "{}-{}.part",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let written = std::fs::write(&partial, format!("{count}{COUNT_SUFFIX}"))
            .and_then(|()| std::fs::rename(&partial, &path));
        if written.is_err() {
            let _ = std::fs::remove_file(&partial);
        }
        written
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use std::time::{Duration, SystemTime};

    /// A demo and its counts, in a folder of the test's own.
    struct Setup {
        dir: Scratch,
        demo: PathBuf,
        counts: EntityCounts,
    }

    fn setup(name: &str) -> Setup {
        let dir = Scratch::new(format_args!("entity_counts_{name}"));
        let demo = dir.join("a.dem");
        std::fs::write(&demo, b"HLDEMO\0\0 some bytes").unwrap();
        let counts = EntityCounts::at(&dir.join("counts"), &dir.join("cache"));
        Setup { dir, demo, counts }
    }

    impl Setup {
        fn keep(&self, count: u32) {
            self.counts
                .keep(&self.demo, FileId::of(&self.demo).as_ref(), count);
        }

        fn file(&self) -> PathBuf {
            self.counts.file(&FileId::of(&self.demo).unwrap())
        }

        /// Writes the demo's analyzer cache entry as schema `version` would.
        fn analysed(&self, version: u32, count: u32) {
            let mut analysis = analysis::Analysis::default();
            analysis.demo_info.peak_packet_entities = Some(count);
            let root = self.dir.join("cache");
            let info = analysis::cache::FileInfo::of(&self.demo).unwrap();
            let entry = analysis::cache::store(&root, &self.demo, &info, &analysis).unwrap();
            let folder = root.join(format!("v{version}"));
            if entry.parent() != Some(&folder) {
                std::fs::create_dir_all(&folder).unwrap();
                std::fs::rename(&entry, folder.join(entry.file_name().unwrap())).unwrap();
            }
        }
    }

    #[test]
    fn a_count_kept_is_found_again_and_leaves_no_partial_file() {
        let s = setup("found");
        assert_eq!(s.counts.find(&s.demo), None);
        s.keep(300);
        assert_eq!(s.counts.find(&s.demo), Some(300));
        s.keep(301);
        assert_eq!(s.counts.find(&s.demo), Some(301));
        let files = std::fs::read_dir(s.file().parent().unwrap()).unwrap();
        assert_eq!(files.count(), 1);
    }

    #[test]
    fn a_demo_moved_and_renamed_keeps_its_count() {
        let s = setup("moved");
        s.keep(300);
        let moved = s.dir.join("b.dem");
        std::fs::rename(&s.demo, &moved).unwrap();
        assert_eq!(s.counts.find(&moved), Some(300));
    }

    #[test]
    fn another_demo_under_the_same_name_has_no_count() {
        let s = setup("replaced");
        s.keep(54);
        std::fs::write(&s.demo, b"HLDEMO\0\0 a longer demo").unwrap();
        assert_eq!(s.counts.find(&s.demo), None);
    }

    /// A download that set the file's size first: the same size and start,
    /// the rest filled in later.
    #[test]
    fn a_file_filled_in_after_its_count_is_counted_again() {
        let s = setup("filled_in");
        let mut bytes = vec![0u8; hl_demo_auditor::KEY_BYTES as usize + 100];
        std::fs::write(&s.demo, &bytes).unwrap();
        s.keep(54);
        let key = crate::utils::demo_hasher::demo_key_text(&s.demo);
        *bytes.last_mut().unwrap() = 1;
        std::fs::write(&s.demo, &bytes).unwrap();
        let file = std::fs::File::options().write(true).open(&s.demo).unwrap();
        file.set_modified(SystemTime::now() + Duration::from_secs(5))
            .unwrap();
        assert_eq!(crate::utils::demo_hasher::demo_key_text(&s.demo), key);
        assert_eq!(s.counts.find(&s.demo), None);
    }

    #[test]
    fn a_demo_that_changed_while_it_was_counted_is_not_kept() {
        let s = setup("changed_meanwhile");
        let before = FileId::of(&s.demo);
        std::fs::write(&s.demo, b"HLDEMO\0\0 a longer demo").unwrap();
        s.counts.keep(&s.demo, before.as_ref(), 54);
        assert_eq!(s.counts.find(&s.demo), None);
    }

    /// A file cut short must not read as a smaller count: `30` of `300` would
    /// send a demo the engine can't play.
    #[test]
    fn a_damaged_count_is_no_count_and_is_replaced_by_the_next() {
        let s = setup("damaged");
        s.keep(300);
        for damaged in [
            &b""[..],
            b"30",
            b"300 entit",
            b"\0\0\0\0",
            b"\xff\xfe",
            b"-1 entities\n",
        ] {
            std::fs::write(s.file(), damaged).unwrap();
            assert_eq!(s.counts.find(&s.demo), None, "{damaged:?}");
        }
        s.keep(300);
        assert_eq!(s.counts.find(&s.demo), Some(300));
    }

    #[test]
    fn a_folder_that_cannot_be_made_only_loses_the_count() {
        let s = setup("no_folder");
        std::fs::write(s.dir.join("counts"), b"a file in the folder's place").unwrap();
        s.keep(300);
        assert_eq!(s.counts.find(&s.demo), None);
    }

    #[test]
    fn an_analysis_any_schema_wrote_gives_the_count() {
        let s = setup("analysed");
        s.analysed(3, 200);
        assert_eq!(s.counts.find(&s.demo), Some(200));
        s.analysed(analysis::cache::SCHEMA_VERSION, 210);
        assert_eq!(s.counts.find(&s.demo), Some(210));
        // The one kept is for this exact file, and found without the entry.
        s.keep(220);
        assert_eq!(s.counts.find(&s.demo), Some(220));
    }

    #[test]
    fn a_schemas_counts_outlive_its_folder() {
        let s = setup("schema_deleted");
        s.analysed(3, 200);
        s.counts.keep_from_schema(3);
        std::fs::remove_dir_all(s.dir.join("cache")).unwrap();
        assert_eq!(s.counts.find(&s.demo), Some(200));
    }

    /// Two Studios keeping the same demo's count at once: each reads a whole
    /// count throughout.
    #[test]
    fn writers_at_once_never_leave_half_a_count() {
        let s = setup("at_once");
        s.keep(1000);
        std::thread::scope(|scope| {
            for count in [1000, 1001] {
                let s = &s;
                scope.spawn(move || {
                    for _ in 0..50 {
                        let id = FileId::of(&s.demo).unwrap();
                        // A rename can be refused while the other reads.
                        let _ = s.counts.write(&id, count);
                        if let Some(read) = s.counts.kept(&id) {
                            assert!((1000..=1001).contains(&read), "{read}");
                        }
                    }
                });
            }
        });
        assert!(s.counts.find(&s.demo).is_some());
    }
}
