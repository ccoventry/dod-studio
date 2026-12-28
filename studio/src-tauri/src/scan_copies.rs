//! Which files of a scan are identical copies (#21): of a demo already in the
//! queue, or of another file in the same scan. Told by the demo's key (size
//! and first 64 KB) and how it ends: a copy damaged after its start has the
//! key and another end, and is a demo of its own (#1972), as is a whole demo
//! beside a copy of it that was cut off at its full size (#2059). So are two
//! copies that both end in zeros but stopped at different points (`DemoEnd`):
//! each is scanned, so the fuller one's highlights are never left out.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use native::moved_demos::KnownDemo;
use native::utils::demo_hasher::DemoEnd;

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
/// whose key is a queued demo's or another file's, as each is added, so the
/// scan's progress and Cancel cover those reads too (#1992). Two reads come
/// after them, in `into_copies`: a queued demo's own file, where the end an
/// older project saved can't say (`own_file_ends_as`), and the directory of a
/// file whose queued demo was cut off (`KnownDemo::ends_as`).
pub struct ScannedFiles<'k> {
    /// The queue's demos by key.
    queued: HashMap<&'k str, Vec<&'k QueuedDemo>>,
    /// The paths of those whose own file this scan reads again: a file with
    /// the key such a row still has is no copy of what it is about to be.
    read_again: HashSet<&'k str>,
    files: Vec<ScannedFile>,
    /// The place in `files` of the first with each key.
    first: HashMap<String, usize>,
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

impl<'k> ScannedFiles<'k> {
    /// No files yet, to be added beside the queue's demos.
    pub fn beside(rows: impl Iterator<Item = &'k QueuedDemo>) -> Self {
        let mut queued: HashMap<&str, Vec<&QueuedDemo>> = HashMap::new();
        for row in rows.filter(|row| !row.demo.file_key.is_empty()) {
            queued.entry(&row.demo.file_key).or_default().push(row);
        }
        Self {
            queued,
            read_again: HashSet::new(),
            files: Vec::new(),
            first: HashMap::new(),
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
        if first < at || of == FileOf::New && self.queued.contains_key(key) {
            file.compare();
        }
        self.files.push(file);
    }

    /// The copies among the new files, by path. Of several files that are one
    /// demo, a queued demo's is no copy, nor is the new one with the shortest
    /// name when none is: the scan keeps it ("match.dem" over "match -
    /// Copy.dem" and "match (2).dem"), whatever order they came in. One whose
    /// end can't be read is no copy, so its scan says what is wrong with it. A
    /// queued demo with no saved end goes by its key, or, when it was cut off
    /// before its end, by whether the file is too (#2059).
    pub fn into_copies(self) -> HashMap<PathBuf, CopyOf> {
        let mut copies = HashMap::new();
        let mut same: HashMap<(String, String), Vec<(PathBuf, FileOf)>> = HashMap::new();
        for file in self.files.into_iter().filter(|file| file.has_twin) {
            let twins: Vec<&QueuedDemo> = match (file.of, self.queued.get(file.key.as_str())) {
                (FileOf::New, Some(rows)) => rows
                    .iter()
                    .filter(|row| !self.read_again.contains(row.demo.path.as_str()))
                    .copied()
                    .collect(),
                _ => Vec::new(),
            };
            if let Some(twin) = queued_twin(&twins, &file) {
                let same_as = twin.path.clone();
                copies.insert(
                    file.path,
                    CopyOf {
                        same_as,
                        queued: true,
                    },
                );
            } else if let Some(end) = file.end {
                same.entry((file.key, end.text().to_owned()))
                    .or_default()
                    .push((file.path, file.of));
            }
        }
        for files in same.into_values() {
            let keeper = files
                .iter()
                .min_by_key(|(path, of)| (*of == FileOf::New, name_rank(path)))
                .cloned();
            let Some((keeper, keeper_of)) = keeper else {
                continue;
            };
            for (path, of) in files {
                if of == FileOf::New && path != keeper {
                    copies.insert(
                        path,
                        CopyOf {
                            same_as: keeper.to_string_lossy().into_owned(),
                            queued: keeper_of == FileOf::Row,
                        },
                    );
                }
            }
        }
        copies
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

    fn copies_of(known: &[KnownDemo], files: &[(PathBuf, String)]) -> Vec<(String, String, bool)> {
        // Each row's file as its scan saw it.
        let known: Vec<QueuedDemo> = known
            .iter()
            .map(|demo| QueuedDemo {
                demo: demo.clone(),
                modified_unix_secs: modified_unix_secs(Path::new(&demo.path)),
                outdated: false,
            })
            .collect();
        let mut new = ScannedFiles::beside(known.iter());
        for (path, key) in files {
            new.add_new(path, key);
        }
        let name = |path: &Path| path.file_name().unwrap().to_string_lossy().into_owned();
        let mut found: Vec<_> = new
            .into_copies()
            .into_iter()
            .map(|(path, of)| (name(&path), name(Path::new(&of.same_as)), of.queued))
            .collect();
        found.sort();
        found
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
        // From a project saved before ends were: by its key alone.
        let older = KnownDemo {
            file_tail: None,
            ..demo
        };
        assert_eq!(copies_of(&[older], &files).len(), 2);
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
