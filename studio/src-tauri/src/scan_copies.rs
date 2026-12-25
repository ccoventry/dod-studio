//! Which files of a scan are identical copies (#21): of a demo already in the
//! queue, or of another file in the same scan. Told by the demo's key (size
//! and first 64 KB) and how it ends: a copy damaged after its start has the
//! key and another end, and is a demo of its own (#1972).

use std::collections::HashMap;
use std::path::Path;

use native::moved_demos::KnownDemo;
use native::utils::demo_hasher::DemoEnd;

/// The demo a scanned file is an identical copy of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyOf {
    pub same_as: String,
    /// `same_as` is in the queue; otherwise it's the copy this scan keeps.
    pub queued: bool,
}

/// The copies among `new_files` (each with its key's text, none at a queued
/// demo's path), by path. Of several new files that are one demo, the one with
/// the shortest name is no copy: the scan keeps it ("match.dem" over "match -
/// Copy.dem" and "match (2).dem"), whatever order they come in.
///
/// Reads the last 64 KB of only the files whose key is a queued demo's or
/// another file's. One whose end can't be read is no copy, so its scan says
/// what is wrong with it. A queued demo with no saved end goes by its key.
pub fn find_copies<'f>(
    known: &[KnownDemo],
    new_files: &[(&'f Path, &'f str)],
) -> HashMap<&'f Path, CopyOf> {
    let mut queued: HashMap<&str, Vec<&KnownDemo>> = HashMap::new();
    for demo in known.iter().filter(|k| !k.file_key.is_empty()) {
        queued.entry(&demo.file_key).or_default().push(demo);
    }
    let mut files_with: HashMap<&str, usize> = HashMap::new();
    for &(_, key) in new_files {
        *files_with.entry(key).or_default() += 1;
    }

    let mut copies = HashMap::new();
    let mut same: HashMap<(&str, String), Vec<&'f Path>> = HashMap::new();
    for &(path, key) in new_files {
        let twins = queued.get(key).map_or(&[][..], Vec::as_slice);
        if twins.is_empty() && files_with[key] == 1 {
            continue;
        }
        let end = DemoEnd::of(path);
        if let Some(twin) = queued_twin(twins, end.as_ref()) {
            let same_as = twin.path.clone();
            copies.insert(
                path,
                CopyOf {
                    same_as,
                    queued: true,
                },
            );
        } else if let Some(end) = end {
            same.entry((key, end.text().to_owned()))
                .or_default()
                .push(path);
        }
    }
    for files in same.into_values() {
        let Some(&keeper) = files.iter().min_by_key(|path| name_rank(path)) else {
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

/// The queue's demos in `unchanged` that have no saved end, each with it now,
/// for their rows (#1972). Only one whose file is the one its analyzer cache
/// entry under `cache_root` was made from (size and modified time): any other
/// may have been damaged since it was scanned, and that end would be saved as
/// the right one. Reads the last 64 KB of those.
pub fn ends_to_save(cache_root: &Path, unchanged: &[KnownDemo]) -> Vec<KnownDemo> {
    use analysis::cache::{has_older_entry, is_fresh};
    unchanged
        .iter()
        .filter(|demo| demo.file_tail.is_none())
        .filter(|demo| {
            let path = Path::new(&demo.path);
            is_fresh(cache_root, path) || has_older_entry(cache_root, path)
        })
        .filter_map(|demo| {
            let end = DemoEnd::of(Path::new(&demo.path))?;
            Some(KnownDemo {
                file_tail: Some(end.text().to_owned()),
                ..demo.clone()
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use native::utils::demo_hasher::demo_key_text;
    use std::path::PathBuf;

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
        let new: Vec<(&Path, &str)> = files
            .iter()
            .map(|(path, key)| (path.as_path(), key.as_str()))
            .collect();
        let name = |path: &Path| path.file_name().unwrap().to_string_lossy().into_owned();
        let mut found: Vec<_> = find_copies(known, &new)
            .into_iter()
            .map(|(path, of)| (name(path), name(Path::new(&of.same_as)), of.queued))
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
    fn an_end_is_saved_only_for_a_file_the_cache_vouches_for() {
        use analysis::cache::{DemoRead, FileInfo, store};
        let dir = Scratch::new("ends_to_save");
        let root = dir.path().join("cache");
        let (cached, _) = file(&dir, "cached.dem", &whole());
        let (unread, _) = file(&dir, "unread.dem", &whole());
        let info = FileInfo::of(&cached).unwrap();
        store(
            &root,
            &cached,
            &DemoRead::now(&cached, &info).unwrap(),
            &analysis::Analysis::default(),
        )
        .unwrap();
        let no_end = |path: &Path| KnownDemo {
            file_tail: None,
            ..queued(path)
        };
        let saved = ends_to_save(&root, &[no_end(&cached), no_end(&unread), queued(&cached)]);
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].path, cached.to_string_lossy());
        assert_eq!(saved[0].file_tail, queued(&cached).file_tail);
    }
}
