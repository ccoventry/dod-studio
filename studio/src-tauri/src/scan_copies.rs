//! Which files of a scan are identical copies (#21): of a demo already in the
//! queue, or of another file in the same scan. Told by the demo's key (size
//! and first 64 KB) and how it ends: a copy damaged after its start has the
//! key and another end, and is a demo of its own (#1972), as is a whole demo
//! beside a copy of it that was cut off at its full size (#2059). So are two
//! copies that both end in zeros but stopped at different points (`DemoEnd`):
//! each is scanned, so the fuller one's highlights are never left out. Two that
//! agree in both are read whole, as a failing USB stick damages a copy in its
//! middle (#1584), unless one is only in the cloud, or can't be read: then
//! their starts and ends decide.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use native::moved_demos::KnownDemo;
use native::utils::demo_hasher::DemoEnd;
use native::whole_files::{Held, WholeFiles};
use serde::{Deserialize, Serialize};

use crate::scan_known::QueuedDemo;

/// The demo a scanned file is an identical copy of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyOf {
    pub same_as: String,
    /// `same_as` is a queued demo, its file unchanged; otherwise it's the file
    /// this scan reads, a new one or a queued demo's.
    pub queued: bool,
}

/// A scan's files as they are keyed, and which of the new ones, none at a
/// queued demo's path, are copies.
///
/// Reads the last 64 KB, or more of one that ends in zeros, of only the files
/// whose key is a queued demo's or another file's, and all of those that end
/// alike too, as each is added, so the scan's progress and Cancel cover those
/// reads too (#1992). Two reads come after them, in `into_copies`: a queued
/// demo's own file, where the end an older project saved can't say
/// (`own_file_ends_as`), and the directory of a file whose queued demo was cut
/// off (`KnownDemo::ends_as`).
pub struct ScannedFiles<'k, 'w, 'c> {
    /// The queue's demos by key.
    queued: HashMap<&'k str, Vec<&'k QueuedDemo>>,
    /// Queued demos that nothing is a copy of here, by key: the page decides
    /// that, and hears of the files that only look like one.
    left_to_page: HashMap<&'k str, Vec<&'k QueuedDemo>>,
    /// The paths of those whose own file this scan reads again: a file with
    /// the key such a row still has is no copy of what it is about to be.
    read_again: HashSet<&'k str>,
    files: Vec<ScannedFile>,
    /// The place in `files` of the first with each key.
    first: HashMap<String, usize>,
    whole: &'w mut WholeFiles<'c>,
}

/// What came of a scan's files.
#[derive(Debug, Default)]
pub struct Copies {
    /// The copies among the new files, by path.
    pub of: HashMap<PathBuf, CopyOf>,
    /// The new files that are none, with the demos they only look like.
    pub differing: Vec<DifferingDemos>,
}

/// A scanned file and a queued demo, or another file of the scan, that have
/// one key and end and hold different demos, as a copy damaged in its middle
/// and the whole one do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DifferingDemos {
    pub path: String,
    pub other: String,
    /// What each file holds (`WholeFiles::full_hash`), for their rows to keep:
    /// a project opened later asks again whether one stands in for the other.
    pub path_holds: String,
    pub other_holds: String,
}

/// Whose file a scanned one is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FileOf {
    /// A queued demo's, unchanged.
    Row,
    /// A queued demo's, to be read again.
    RowReadAgain,
    /// No queued demo's.
    New,
}

struct ScannedFile {
    path: PathBuf,
    key: String,
    of: FileOf,
    /// Whether a queued demo or another file has its key: only then is it
    /// compared, by its end.
    has_twin: bool,
    end: Option<DemoEnd>,
}

impl ScannedFile {
    fn compare(&mut self) {
        if !self.has_twin {
            self.has_twin = true;
            self.end = DemoEnd::of(&self.path);
        }
    }
}

impl<'k, 'w, 'c> ScannedFiles<'k, 'w, 'c> {
    /// No files yet, to be added beside the queue's demos, each with whether
    /// it is left to the page.
    pub fn beside(
        rows: impl Iterator<Item = (&'k QueuedDemo, bool)>,
        whole: &'w mut WholeFiles<'c>,
    ) -> Self {
        let mut queued: HashMap<&str, Vec<&QueuedDemo>> = HashMap::new();
        let mut left_to_page = queued.clone();
        for (row, is_left) in rows.filter(|(row, _)| !row.demo.file_key.is_empty()) {
            let rows = if is_left {
                &mut left_to_page
            } else {
                &mut queued
            };
            rows.entry(&row.demo.file_key).or_default().push(row);
        }
        Self {
            queued,
            left_to_page,
            read_again: HashSet::new(),
            files: Vec::new(),
            first: HashMap::new(),
            whole,
        }
    }

    /// Adds the new file at `path`, whose key's text is `key`.
    pub fn add_new(&mut self, path: &Path, key: &str) {
        self.add(path, key, FileOf::New);
    }

    /// Adds the queued demo `row`'s own file, at `path`: `unchanged`, or to be
    /// read again. New files can be copies of it as it is now, also where the
    /// row's key is of the demo in the other protocol (#1553).
    pub fn add_row(&mut self, row: &'k KnownDemo, path: &Path, key: &str, unchanged: bool) {
        if unchanged {
            self.add(path, key, FileOf::Row);
        } else {
            self.read_again.insert(&row.path);
            self.add(path, key, FileOf::RowReadAgain);
        }
    }

    fn add(&mut self, path: &Path, key: &str, of: FileOf) {
        let mut file = ScannedFile {
            path: path.to_path_buf(),
            key: key.to_owned(),
            of,
            has_twin: false,
            end: None,
        };
        let at = self.files.len();
        let first = *self.first.entry(file.key.clone()).or_insert(at);
        if first < at {
            self.files[first].compare();
        }
        let is_queued = self.queued.contains_key(key) || self.left_to_page.contains_key(key);
        if first < at || of == FileOf::New && is_queued {
            file.compare();
        }
        self.files.push(file);
        // Read now, so that into_copies has nothing left to wait for.
        self.differing_from(at);
    }

    /// The queued demos and the files added so far that have the key and end
    /// of the one at `at` and hold something else, when it or the other is
    /// new: a queued demo is never a copy of another. A queued demo's file can
    /// start in another way than its key says, converted since (#1553): that
    /// one still goes by its key, so a damaged copy of what it was converted
    /// from passes for a copy.
    fn differing_from(&mut self, at: usize) -> Vec<PathBuf> {
        let file = &self.files[at];
        if !file.has_twin {
            return Vec::new();
        }
        let is_new = file.of == FileOf::New;
        let ends_alike = |end: Option<&str>| match (end, &file.end) {
            (Some(theirs), Some(own)) => own.is(theirs),
            _ => true,
        };
        let rows = [&self.queued, &self.left_to_page]
            .into_iter()
            .filter_map(|rows| rows.get(file.key.as_str()))
            .flatten()
            .filter(|row| is_new && ends_alike(row.demo.file_tail.as_deref()))
            .map(|row| PathBuf::from(&row.demo.path));
        let files = self
            .files
            .iter()
            .enumerate()
            .filter(|(i, other)| *i != at && other.key == file.key)
            .filter(|(_, other)| is_new || other.of == FileOf::New)
            .filter(|(_, other)| ends_alike(other.end.as_ref().map(DemoEnd::text)))
            .map(|(_, other)| other.path.clone());
        // A queued demo whose own file is in the scan is among both.
        let others: BTreeSet<PathBuf> = rows.chain(files).collect();
        let own = file.path.clone();
        others
            .into_iter()
            .filter(|other| self.whole.compare(&own, other) == Some(Held::OtherAfter))
            .collect()
    }

    /// The copies among the new files. Of several files that are one demo, a
    /// queued demo's is no copy, nor is the new one with the shortest name
    /// when none is: the scan keeps it ("match.dem" over "match - Copy.dem"
    /// and "match (2).dem"), whatever order they came in. One whose end can't
    /// be read is no copy, so its scan says what is wrong with it. A queued
    /// demo with no saved end goes by its key, or, when it was cut off before
    /// its end, by whether the file is too (#2059).
    pub fn into_copies(mut self) -> Copies {
        let mut copies = Copies::default();
        let mut same: HashMap<(String, String), Vec<(ScannedFile, Vec<PathBuf>)>> = HashMap::new();
        let differing: Vec<Vec<PathBuf>> = (0..self.files.len())
            .map(|at| self.differing_from(at))
            .collect();
        let with_twins = self.files.into_iter().zip(differing);
        for (file, differing) in with_twins.filter(|(file, _)| file.has_twin) {
            let twins: Vec<&QueuedDemo> = match (file.of, self.queued.get(file.key.as_str())) {
                (FileOf::New, Some(rows)) => rows
                    .iter()
                    .filter(|row| !self.read_again.contains(row.demo.path.as_str()))
                    .filter(|row| {
                        !differing
                            .iter()
                            .any(|other| other == Path::new(&row.demo.path))
                    })
                    .copied()
                    .collect(),
                _ => Vec::new(),
            };
            if let Some(twin) = queued_twin(&twins, &file) {
                let same_as = twin.path.clone();
                copies.of.insert(
                    file.path,
                    CopyOf {
                        same_as,
                        queued: true,
                    },
                );
            } else if let Some(end) = &file.end {
                same.entry((file.key.clone(), end.text().to_owned()))
                    .or_default()
                    .push((file, differing));
            } else {
                copies.keep(&file, differing, self.whole);
            }
        }
        for mut files in same.into_values() {
            files.sort_by_key(|(file, _)| (file.of == FileOf::New, name_rank(&file.path)));
            // The files kept so far: none is a copy of another.
            let mut kept: Vec<(PathBuf, FileOf)> = Vec::new();
            for (file, differing) in files {
                let original = kept
                    .iter()
                    .find(|(path, _)| file.of == FileOf::New && !differing.contains(path));
                if let Some((original, of)) = original {
                    copies.of.insert(
                        file.path,
                        CopyOf {
                            same_as: original.to_string_lossy().into_owned(),
                            queued: *of == FileOf::Row,
                        },
                    );
                } else {
                    kept.push((file.path.clone(), file.of));
                    copies.keep(&file, differing, self.whole);
                }
            }
        }
        copies
    }
}

impl Copies {
    fn keep(&mut self, file: &ScannedFile, differing: Vec<PathBuf>, whole: &mut WholeFiles<'_>) {
        if file.of != FileOf::New {
            return;
        }
        for other in differing {
            // Both were compared a moment ago.
            if let (Some(path_holds), Some(other_holds)) =
                (whole.full_hash(&file.path), whole.full_hash(&other))
            {
                self.differing.push(DifferingDemos {
                    path: file.path.to_string_lossy().into_owned(),
                    other: other.to_string_lossy().into_owned(),
                    path_holds,
                    other_holds,
                });
            }
        }
    }
}

/// The one of `twins`, queued demos with `file`'s key, that ends as it does;
/// else one with no saved end that may, a whole one before one that was cut
/// off. An older project's end that is only zeros says nothing of where they
/// begin, and a fuller file would be skipped for it: there the queued demo's
/// own file is asked.
fn queued_twin<'k>(twins: &[&'k QueuedDemo], file: &ScannedFile) -> Option<&'k KnownDemo> {
    let end = file.end.as_ref();
    let no_end = |cut_off| {
        twins
            .iter()
            .find(move |row| row.demo.file_tail.is_none() && row.demo.cut_off == cut_off)
    };
    twins
        .iter()
        .find(|row| {
            row.demo
                .file_tail
                .as_deref()
                .is_some_and(|tail| end.is_some_and(|end| end.is_surely(tail)))
        })
        .or_else(|| {
            twins
                .iter()
                .find(|row| end.is_some_and(|end| row.own_file_ends_as(end)))
        })
        .or_else(|| no_end(false))
        .or_else(|| no_end(true).filter(|row| row.demo.ends_as(&file.path) == Some(true)))
        .map(|row| &row.demo)
}

/// Orders the names of identical files, the one to keep first.
fn name_rank(path: &Path) -> (usize, String) {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    (name.chars().count(), name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan_known::modified_unix_secs;
    use crate::test_support::Scratch;
    use native::utils::demo_hasher::{demo_key_text, fnv1a_hash};

    fn whole() -> Vec<u8> {
        (0..100_000).map(|i| (i * 7 % 251) as u8).collect()
    }

    /// [`whole`] with its last byte wrong.
    fn damaged() -> Vec<u8> {
        let mut bytes = whole();
        bytes[99_999] ^= 1;
        bytes
    }

    /// The first `from` bytes of a demo, and zeros up to its full size, more
    /// of them than an end covers when `from` is 230,000 or less.
    fn stopped_at(from: usize) -> Vec<u8> {
        let mut bytes: Vec<u8> = (0..from).map(|i| (i * 7 % 251 + 1) as u8).collect();
        bytes.resize(300_000, 0);
        bytes
    }

    fn file(dir: &Scratch, name: &str, bytes: &[u8]) -> (PathBuf, String) {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        let key = demo_key_text(&path).unwrap();
        (path, key)
    }

    fn queued(path: &Path) -> KnownDemo {
        KnownDemo {
            cut_off: false,
            path: path.to_string_lossy().into_owned(),
            file_key: demo_key_text(path).unwrap(),
            file_tail: DemoEnd::of(path).map(|end| end.text().to_owned()),
        }
    }

    /// [`whole`] with a byte in its middle wrong: its key and end stay.
    fn damaged_inside() -> Vec<u8> {
        let mut bytes = long();
        bytes[100_000] ^= 1;
        bytes
    }

    fn long() -> Vec<u8> {
        whole().repeat(3)
    }

    fn copies_of(known: &[KnownDemo], files: &[(PathBuf, String)]) -> Vec<(String, String, bool)> {
        copies_beside(known, files, &[]).0
    }

    /// The copies, and the pairs that only look like it; `cloud` are the
    /// names of the files only in the cloud.
    fn copies_beside(
        known: &[KnownDemo],
        files: &[(PathBuf, String)],
        cloud: &[&str],
    ) -> (Vec<(String, String, bool)>, Vec<(String, String)>) {
        let in_cloud = |path: &Path| cloud.iter().any(|name| path.ends_with(name));
        let memory = files[0].0.with_file_name("audit_keys.json");
        let mut whole = WholeFiles::with_cloud(memory, &|| false, Box::new(in_cloud));
        // Each row's file as its scan saw it.
        let known: Vec<QueuedDemo> = known
            .iter()
            .map(|demo| QueuedDemo {
                demo: demo.clone(),
                modified_unix_secs: modified_unix_secs(Path::new(&demo.path)),
                outdated: false,
            })
            .collect();
        let mut new = ScannedFiles::beside(known.iter().map(|k| (k, false)), &mut whole);
        for (path, key) in files {
            new.add_new(path, key);
        }
        let name = |path: &Path| path.file_name().unwrap().to_string_lossy().into_owned();
        let copies = new.into_copies();
        let mut found: Vec<_> = copies
            .of
            .into_iter()
            .map(|(path, of)| (name(&path), name(Path::new(&of.same_as)), of.queued))
            .collect();
        found.sort();
        let mut differing: Vec<_> = copies
            .differing
            .iter()
            .map(|d| (name(Path::new(&d.path)), name(Path::new(&d.other))))
            .collect();
        differing.sort();
        (found, differing)
    }

    #[test]
    fn a_damaged_copy_of_a_queued_demo_is_not_an_identical_copy() {
        let dir = Scratch::new("copies_queued");
        let (original, _) = file(&dir, "a.dem", &whole());
        let files = [
            file(&dir, "good.dem", &whole()),
            file(&dir, "bad.dem", &damaged()),
        ];
        let demo = queued(&original);
        assert_eq!(
            copies_of(std::slice::from_ref(&demo), &files),
            [("good.dem".into(), "a.dem".into(), true)]
        );
        // From a project saved before ends were: by its file, and by its key
        // alone once that is gone.
        let older = KnownDemo {
            file_tail: None,
            ..demo
        };
        let found = copies_of(std::slice::from_ref(&older), &files);
        assert_eq!(found, [("good.dem".into(), "a.dem".into(), true)]);
        std::fs::remove_file(&original).unwrap();
        assert_eq!(copies_of(&[older], &files).len(), 2);
    }

    #[test]
    fn a_copy_damaged_in_its_middle_is_told_by_reading_both_whole() {
        let dir = Scratch::new("copies_middle");
        let files = [
            file(&dir, "bad.dem", &damaged_inside()),
            file(&dir, "bad too.dem", &damaged_inside()),
            file(&dir, "good.dem", &long()),
        ];
        // All new: the shortest name of each of the two demos stays.
        assert_eq!(
            copies_beside(&[], &files, &[]),
            (
                vec![("bad too.dem".into(), "bad.dem".into(), false)],
                vec![
                    ("bad.dem".into(), "good.dem".into()),
                    ("good.dem".into(), "bad too.dem".into()),
                    ("good.dem".into(), "bad.dem".into()),
                ]
            )
        );
        // Beside the whole one or the damaged one in the queue.
        let (original, _) = file(&dir, "a.dem", &long());
        assert_eq!(
            copies_of(&[queued(&original)], &files),
            [
                ("bad too.dem".into(), "bad.dem".into(), false),
                ("good.dem".into(), "a.dem".into(), true)
            ]
        );
        let both = [queued(&original), queued(&files[0].0)];
        assert_eq!(
            copies_of(&both, &files[1..]),
            [
                ("bad too.dem".into(), "bad.dem".into(), true),
                ("good.dem".into(), "a.dem".into(), true)
            ]
        );
    }

    #[test]
    fn a_queued_demo_converted_since_still_goes_by_its_key() {
        let dir = Scratch::new("copies_converted");
        let (original, _) = file(&dir, "a.dem", &long());
        let row = queued(&original);
        let mut converted = long();
        converted[8] ^= 1;
        std::fs::write(&original, converted).unwrap();
        let before = [file(&dir, "before.dem", &long())];
        assert_eq!(
            copies_beside(&[row], &before, &[]),
            (vec![("before.dem".into(), "a.dem".into(), true)], vec![])
        );
    }

    #[test]
    fn a_demo_only_in_the_cloud_is_told_by_its_start_and_end() {
        let dir = Scratch::new("copies_cloud");
        let files = [file(&dir, "bad.dem", &damaged_inside())];
        let (original, _) = file(&dir, "a.dem", &long());
        let row = [queued(&original)];
        for cloud in ["bad.dem", "a.dem"] {
            assert_eq!(
                copies_beside(&row, &files, &[cloud]),
                (vec![("bad.dem".into(), "a.dem".into(), true)], vec![])
            );
        }
    }

    #[test]
    fn copies_within_a_scan_are_grouped_by_their_end() {
        let dir = Scratch::new("copies_scan");
        let files = [
            file(&dir, "match - Copy.dem", &whole()),
            file(&dir, "match.dem", &whole()),
            // The shortest name, but not the others' demo.
            file(&dir, "m.dem", &damaged()),
        ];
        assert_eq!(
            copies_of(&[], &files),
            [("match - Copy.dem".into(), "match.dem".into(), false)]
        );
    }

    #[test]
    fn copies_that_stopped_at_different_points_are_each_kept() {
        let dir = Scratch::new("copies_zeros");
        let shorter = file(&dir, "a.dem", &stopped_at(100_000));
        let fuller = file(&dir, "fuller.dem", &stopped_at(200_000));
        let same = file(&dir, "same.dem", &stopped_at(100_000));
        let files = [shorter.clone(), fuller.clone(), same.clone()];
        assert_eq!(
            copies_of(&[], &files),
            [("same.dem".into(), "a.dem".into(), false)]
        );
        let demo = queued(&shorter.0);
        assert_eq!(
            copies_of(std::slice::from_ref(&demo), &[fuller, same]),
            [("same.dem".into(), "a.dem".into(), true)]
        );
        // From a project that saved one end for every file ending in zeros:
        // by the queued demo's own file.
        let older = KnownDemo {
            file_tail: Some(format!("{:016x}", fnv1a_hash(&[0; 65_536]))),
            ..demo
        };
        let files = [
            file(&dir, "fuller.dem", &stopped_at(200_000)),
            file(&dir, "same.dem", &stopped_at(100_000)),
        ];
        assert_eq!(
            copies_of(std::slice::from_ref(&older), &files),
            [("same.dem".into(), "a.dem".into(), true)]
        );
        // With that one gone, nothing says that it was the same.
        std::fs::remove_file(&older.path).unwrap();
        assert!(copies_of(&[older], &files[1..]).is_empty());
    }
}
