//! Which files of a scan are identical copies (#21): of a demo already in the
//! queue, or of another file in the same scan. Told by the demo's key (size
//! and first 64 KB) and how it ends: a copy damaged after its start has the
//! key and another end, and is a demo of its own (#1972).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use native::moved_demos::KnownDemo;
use native::utils::demo_hasher::DemoEnd;

/// The demo a scanned file is an identical copy of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyOf {
    pub same_as: String,
    /// `same_as` is in the queue; otherwise it's the copy this scan keeps.
    pub queued: bool,
}

/// A scan's new files, none at a queued demo's path, as they are keyed.
///
/// Reads the last 64 KB of only the files whose key is a queued demo's or
/// another file's, as each is added, so the scan's progress and Cancel cover
/// those reads too (#1992).
pub struct NewFiles<'k> {
    /// The queue's demos by key.
    queued: HashMap<&'k str, Vec<&'k KnownDemo>>,
    files: Vec<NewFile>,
    /// The place in `files` of the first with each key.
    first: HashMap<String, usize>,
}

struct NewFile {
    path: PathBuf,
    key: String,
    /// Whether a queued demo or another file has its key: only then is it
    /// compared, by its end.
    has_twin: bool,
    end: Option<DemoEnd>,
}

impl NewFile {
    fn compare(&mut self) {
        if !self.has_twin {
            self.has_twin = true;
            self.end = DemoEnd::of(&self.path);
        }
    }
}

impl<'k> NewFiles<'k> {
    /// No files yet, to be added beside the queue's demos.
    pub fn beside(demos: impl Iterator<Item = &'k KnownDemo>) -> Self {
        let mut queued: HashMap<&str, Vec<&KnownDemo>> = HashMap::new();
        for demo in demos.filter(|demo| !demo.file_key.is_empty()) {
            queued.entry(&demo.file_key).or_default().push(demo);
        }
        Self {
            queued,
            files: Vec::new(),
            first: HashMap::new(),
        }
    }

    /// Adds the file at `path`, whose key's text is `key`.
    pub fn add(&mut self, path: &Path, key: &str) {
        let mut file = NewFile {
            path: path.to_path_buf(),
            key: key.to_owned(),
            has_twin: false,
            end: None,
        };
        let at = self.files.len();
        let first = *self.first.entry(file.key.clone()).or_insert(at);
        if first < at {
            self.files[first].compare();
        }
        if first < at || self.queued.contains_key(key) {
            file.compare();
        }
        self.files.push(file);
    }

    /// The copies among the files, by path. Of several that are one demo, the
    /// one with the shortest name is no copy: the scan keeps it ("match.dem"
    /// over "match - Copy.dem" and "match (2).dem"), whatever order they came
    /// in. One whose end can't be read is no copy, so its scan says what is
    /// wrong with it. A queued demo with no saved end goes by its key.
    pub fn into_copies(self) -> HashMap<PathBuf, CopyOf> {
        let mut copies = HashMap::new();
        let mut same: HashMap<(String, String), Vec<PathBuf>> = HashMap::new();
        for file in self.files.into_iter().filter(|file| file.has_twin) {
            let twins = self.queued.get(file.key.as_str());
            let twins = twins.map_or(&[][..], Vec::as_slice);
            if let Some(twin) = queued_twin(twins, file.end.as_ref()) {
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
                    .push(file.path);
            }
        }
        for files in same.into_values() {
            let Some(keeper) = files.iter().min_by_key(|path| name_rank(path)).cloned() else {
                continue;
            };
            for path in files.into_iter().filter(|path| *path != keeper) {
                copies.insert(
                    path,
                    CopyOf {
                        same_as: keeper.to_string_lossy().into_owned(),
                        queued: false,
                    },
                );
            }
        }
        copies
    }
}

/// The one of `twins`, queued demos with a file's key, that ends as the file
/// does; else one with no saved end.
fn queued_twin<'k>(twins: &[&'k KnownDemo], end: Option<&DemoEnd>) -> Option<&'k KnownDemo> {
    twins
        .iter()
        .find(|demo| {
            demo.file_tail
                .as_deref()
                .is_some_and(|tail| end.is_some_and(|end| end.is(tail)))
        })
        .or_else(|| twins.iter().find(|demo| demo.file_tail.is_none()))
        .copied()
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
    use crate::test_support::Scratch;
    use native::utils::demo_hasher::demo_key_text;

    fn whole() -> Vec<u8> {
        (0..100_000).map(|i| (i * 7 % 251) as u8).collect()
    }

    /// [`whole`] with its last byte wrong.
    fn damaged() -> Vec<u8> {
        let mut bytes = whole();
        bytes[99_999] ^= 1;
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
            path: path.to_string_lossy().into_owned(),
            file_key: demo_key_text(path).unwrap(),
            file_tail: DemoEnd::of(path).map(|end| end.text().to_owned()),
        }
    }

    fn copies_of(known: &[KnownDemo], files: &[(PathBuf, String)]) -> Vec<(String, String, bool)> {
        let mut new = NewFiles::beside(known.iter());
        for (path, key) in files {
            new.add(path, key);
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
}
