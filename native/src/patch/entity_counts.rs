//! Each demo's entity count (the most entities any one of its snapshots
//! holds), kept once it is known, so no demo is read twice to learn whether
//! the engine can play it (#1962, `trimmed_copies`).
//!
//! **Only a count made by reading the whole of this exact file is kept.** A
//! wrong count under the limit closes the game, so the demo's identity
//! ([`FileId`]) is taken before the read and must be the same after it, with
//! nobody writing the file (`settled_demo`), and neither a damaged demo's count (of the part before the damage, #811) nor a
//! count of 0 (a file whose end isn't written yet has no frames) is one. Two
//! readers keep a count: the trim (`trimmed_copies`) and an analysis that
//! parses the demo (`run_analyzer_cached`). An analyzer cache entry is not a
//! source: its stamp is the path, the size and the modified time in whole
//! seconds, taken after the parse.
//!
//! Each count has a file of its own, outside the analyzer cache, so a schema
//! bump doesn't lose it: `%LOCALAPPDATA%\dod-studio\entity_counts\
//! v<COUNT_VERSION>\<size>-<header hash>-<modified>.txt`, holding
//! `<count> entities`.
//!
//! - **The name is the demo's identity:** its size-and-header key and its
//!   modified time, not its path. A demo moved or renamed keeps its count,
//!   and one replaced under the same name has none. The modified time is
//!   there because a download that set its size first and filled in later
//!   has the same key before and after. Any time will do, one before 1970
//!   too; a drive that gives every file the same one leaves the size and the
//!   header to tell files apart.
//! - **One file per demo,** written in [`PARTIAL_DIR`] and renamed into
//!   place: two Studios write without a lock, and a damaged file costs one
//!   demo another count. Nothing here fails its caller.
//! - **Never pruned:** a file is about 15 bytes, beside the ~240 KB an
//!   analyzer cache entry takes for the same demo.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::patch::settled_demo::check_settled;

/// Under `%LOCALAPPDATA%\dod-studio`.
const COUNTS_DIR: &str = "entity_counts";
/// Bumped if what is counted changes, so older counts are made again.
const COUNT_VERSION: u32 = 1;
/// Ends every count's file, so one cut short (`30` of `300`) doesn't read as
/// a smaller count.
const COUNT_SUFFIX: &str = " entities\n";
/// Beside the counts: the files being written. A folder of their own, so
/// looking for left ones doesn't list every count.
const PARTIAL_DIR: &str = "partial";
/// A partial file this old was left by a Studio that closed while writing it.
const LEFT_PARTIAL_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// Which file a count is for: changes when the demo's contents do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileId(String);

impl FileId {
    /// `demo`'s identity as it is now, from its first 64 KB; `None` when it
    /// can't be read.
    pub fn of(demo: &Path) -> Option<Self> {
        let modified_ns = since_1970_ns(std::fs::metadata(demo).ok()?.modified().ok()?);
        let key = crate::utils::demo_hasher::demo_key_text(demo)?;
        Some(Self(format!("{key}-{modified_ns}")))
    }
}

/// `at` in nanoseconds since 1970, negative before it: some archive tools
/// leave a file dated 1601.
pub(super) fn since_1970_ns(at: SystemTime) -> i128 {
    match at.duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_nanos() as i128,
        Err(before) => -(before.duration().as_nanos() as i128),
    }
}

/// The counts kept.
#[derive(Debug, Clone)]
pub struct EntityCounts {
    dir: PathBuf,
}

impl EntityCounts {
    /// Studio's own; in a build that redirects the analyzer cache
    /// (`analyzer_cache_root`), a temp folder in their place, so `cargo test`
    /// never adds a scratch demo's count to the developer's own (#2030).
    pub fn studio() -> Self {
        if crate::redirects_by_build() {
            return Self::at(&std::env::temp_dir().join("dod_studio_test_entity_counts"));
        }
        Self::at(&crate::shared::paths::get_local_appdata_dir().join(COUNTS_DIR))
    }

    /// Counts kept under `root`.
    pub fn at(root: &Path) -> Self {
        Self {
            dir: root.join(format!("v{COUNT_VERSION}")),
        }
    }

    /// The count kept for the file `id` names; `None` when there is none, or
    /// its file is damaged.
    pub fn find(&self, id: &FileId) -> Option<u32> {
        let text = std::fs::read_to_string(self.file(id)).ok()?;
        let count = text.strip_suffix(COUNT_SUFFIX)?.parse().ok()?;
        (count != 0).then_some(count)
    }

    /// Keeps `count`, made by reading all of `demo`, which was `id` before
    /// the read. Not kept when the file has changed since (the count may be
    /// of neither) or is still being written, nor when it is 0. Best-effort: a
    /// count not kept is made again.
    pub fn keep(&self, demo: &Path, id: Option<&FileId>, count: u32) {
        if let Some(id) = id
            && count != 0
            && check_settled(demo, id).is_ok()
            && self.find(id) != Some(count)
        {
            let _ = self.write(id, count);
        }
    }

    /// [`keep`](Self::keep) for an analysis just made from all of `demo`; a
    /// damaged demo's covers only the part before the damage, so it has none.
    pub fn keep_analysed(&self, demo: &Path, id: Option<&FileId>, info: &analysis::DemoInfo) {
        if let (None, Some(count)) = (&info.damage, info.peak_packet_entities) {
            self.keep(demo, id, count);
        }
    }

    /// The file `id`'s count is kept in, whether or not there is one.
    pub fn file(&self, id: &FileId) -> PathBuf {
        self.dir.join(format!("{}.txt", id.0))
    }

    /// Writes `id`'s file in [`PARTIAL_DIR`] and renames it into place, so no
    /// reader meets half of it. Clears what a closed Studio left there.
    fn write(&self, id: &FileId, count: u32) -> std::io::Result<()> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let partials = self.dir.join(PARTIAL_DIR);
        std::fs::create_dir_all(&partials)?;
        remove_left_partials(&partials);
        let partial = partials.join(format!(
            "{}.{}-{}.part",
            id.0,
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let written = std::fs::write(&partial, format!("{count}{COUNT_SUFFIX}"))
            .and_then(|()| std::fs::rename(&partial, self.file(id)));
        if written.is_err() {
            let _ = std::fs::remove_file(&partial);
        }
        written
    }
}

/// Removes the files in `partials` older than [`LEFT_PARTIAL_AGE`]; a newer
/// one may be another Studio's, being written now.
fn remove_left_partials(partials: &Path) {
    let Ok(files) = std::fs::read_dir(partials) else {
        return;
    };
    for file in files.flatten() {
        let age = file.metadata().and_then(|m| m.modified()).ok();
        let age = age.and_then(|at| at.elapsed().ok());
        if age.is_some_and(|age| age >= LEFT_PARTIAL_AGE) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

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
        let counts = EntityCounts::at(&dir.join("counts"));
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

        fn find(&self) -> Option<u32> {
            self.counts.find(&FileId::of(&self.demo)?)
        }

        /// Every file under the counts' folder, the partial ones too.
        fn files(&self) -> Vec<PathBuf> {
            [self.counts.dir.clone(), self.counts.dir.join(PARTIAL_DIR)]
                .iter()
                .filter_map(|dir| std::fs::read_dir(dir).ok())
                .flat_map(|files| files.flatten().map(|f| f.path()))
                .filter(|path| path.is_file())
                .collect()
        }
    }

    #[test]
    fn a_count_kept_is_found_again_and_leaves_no_partial_file() {
        let s = setup("found");
        assert_eq!(s.find(), None);
        s.keep(300);
        assert_eq!(s.find(), Some(300));
        s.keep(301);
        assert_eq!(s.find(), Some(301));
        assert_eq!(s.files(), [s.file()]);
    }

    #[test]
    fn a_demo_moved_and_renamed_keeps_its_count() {
        let s = setup("moved");
        s.keep(300);
        let moved = s.dir.join("b.dem");
        std::fs::rename(&s.demo, &moved).unwrap();
        assert_eq!(s.counts.find(&FileId::of(&moved).unwrap()), Some(300));
    }

    #[test]
    fn another_demo_under_the_same_name_has_no_count() {
        let s = setup("replaced");
        s.keep(54);
        std::fs::write(&s.demo, b"HLDEMO\0\0 a longer demo").unwrap();
        assert_eq!(s.find(), None);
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
        assert_eq!(s.find(), None);
    }

    #[test]
    fn a_demo_that_changed_while_it_was_counted_is_not_kept() {
        let s = setup("changed_meanwhile");
        let before = FileId::of(&s.demo);
        std::fs::write(&s.demo, b"HLDEMO\0\0 a longer demo").unwrap();
        s.counts.keep(&s.demo, before.as_ref(), 54);
        assert!(s.files().is_empty(), "under neither file's name");
    }

    /// Its writer may have paused with the file looking whole.
    #[cfg(windows)]
    #[test]
    fn a_demo_still_open_for_writing_is_not_kept() {
        let s = setup("open_for_writing");
        let writer = std::fs::File::options().append(true).open(&s.demo).unwrap();
        s.keep(54);
        assert!(s.files().is_empty());
        drop(writer);
        s.keep(54);
        assert_eq!(s.find(), Some(54));
    }

    #[test]
    fn a_demo_dated_before_1970_keeps_its_count() {
        let s = setup("before_1970");
        let dated = |before_1970: Duration| {
            let file = std::fs::File::options().write(true).open(&s.demo).unwrap();
            file.set_modified(UNIX_EPOCH - before_1970).unwrap();
        };
        dated(Duration::from_secs(2 * 365 * 24 * 60 * 60));
        s.keep(54);
        assert_eq!(s.find(), Some(54));
        dated(Duration::from_secs(60 * 60));
        assert_eq!(s.find(), None, "another time, another file");
        dated(Duration::ZERO);
        s.keep(55);
        assert_eq!(s.find(), Some(55), "1970 itself");
    }

    /// A file whose end isn't written yet has no frames, so it counts as 0.
    #[test]
    fn a_count_of_zero_is_never_kept_or_believed() {
        let s = setup("zero");
        s.keep(0);
        assert!(s.files().is_empty());
        s.keep(54);
        std::fs::write(s.file(), format!("0{COUNT_SUFFIX}")).unwrap();
        assert_eq!(s.find(), None);
    }

    #[test]
    fn a_part_file_left_by_a_closed_studio_is_removed() {
        let s = setup("left_partial");
        s.keep(54);
        let partials = s.counts.dir.join(PARTIAL_DIR);
        let (left, in_use) = (partials.join("a.1-0.part"), partials.join("b.2-0.part"));
        std::fs::write(&left, b"5").unwrap();
        std::fs::write(&in_use, b"5").unwrap();
        let file = std::fs::File::options().write(true).open(&left).unwrap();
        file.set_modified(SystemTime::now() - LEFT_PARTIAL_AGE)
            .unwrap();
        drop(file);
        s.keep(55);
        assert!(!left.exists());
        assert!(in_use.exists(), "another Studio may be writing it");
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
            assert_eq!(s.find(), None, "{damaged:?}");
        }
        s.keep(300);
        assert_eq!(s.find(), Some(300));
    }

    #[test]
    fn a_folder_that_cannot_be_made_only_loses_the_count() {
        let s = setup("no_folder");
        std::fs::write(s.dir.join("counts"), b"a file in the folder's place").unwrap();
        s.keep(300);
        assert_eq!(s.find(), None);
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
                        if let Some(read) = s.counts.find(&id) {
                            assert!((1000..=1001).contains(&read), "{read}");
                        }
                    }
                });
            }
        });
        assert!(s.find().is_some());
    }
}
