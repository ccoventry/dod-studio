//! Finding the protocol-47 demos in a folder for the Demo Auditor's Repair
//! tab (#1553), and the ones Studio converted there that Undo can put back.
//!
//! A demo is protocol 47 by its header, never by its name. Left out:
//! - a kept original: a `<stem>_p47.dem` (or `_p47-2` and on) whose partner
//!   `<stem>.dem` beside it is protocol 48, or one a conversion record lists;
//!   a protocol-47 file that only happens to have such a name is listed;
//! - every protocol-48 demo, the converted ones included.
//!
//! A demo already converted somewhere is found by its contents, never by its
//! name: converting keeps the size and is deterministic, so the file key
//! (size and first 64 KB, `hl_demo_auditor::FileKey`) the conversion would
//! have is worked out from the demo's first bytes and looked up among the
//! folder's protocol-48 demos, then among every demo the Duplicates audit has
//! keyed (`audit_keys.json`). A hit is read whole and compared byte for byte
//! before it counts. One beside the demo is adopted by the conversion
//! (`swap`); one in another folder is only shown, and the demo can still be
//! converted. No other drive is searched.

use hl_demo_auditor::{KEY_BYTES, KeyCache, fnv1a_hash};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::record::{self, ConvertEntry, path_key};
use super::swap::partner_of_kept;
use crate::patch::protocol47::{
    convert_in_place, converted_path, is_protocol_47, with_protocol_swapped,
};

/// A protocol-47 demo the tab lists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OldDemo {
    pub path: PathBuf,
    pub size_bytes: u64,
    /// A demo holding exactly what converting this one gives, if one was found.
    pub twin: Option<Twin>,
    /// A `<stem>_p48.dem` beside it that is not this demo converted: left
    /// alone, and said so.
    pub unrelated_p48: Option<PathBuf>,
}

/// A demo already converted, and whether it sits beside the original (the
/// conversion adopts it) or in another folder (only shown).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Twin {
    pub path: PathBuf,
    pub beside: bool,
}

/// A demo Studio converted in the folder, which Undo can put back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConvertedDemo {
    pub path: PathBuf,
    pub kept: PathBuf,
    pub twin: Option<PathBuf>,
    /// The record it is in.
    pub record: PathBuf,
}

/// What [`find_old_demos`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Listing {
    pub old: Vec<OldDemo>,
    pub converted: Vec<ConvertedDemo>,
}

/// Where [`find_old_demos`] looks.
#[derive(Debug, Clone, Copy)]
pub struct Search<'a> {
    pub folder: &'a Path,
    /// Its subfolders too.
    pub recursive: bool,
    /// The conversion records (`record::RECORD_FOLDER`).
    pub record_dir: &'a Path,
    /// The Duplicates audit's key cache file, searched for converted twins.
    pub audit_keys: &'a Path,
}

/// A file key: size and the FNV-1a of the first [`KEY_BYTES`].
type Key = (u64, u64);

/// The protocol-47 demos in the search's folder, sorted by path, each with
/// its converted twin when one is found, and the demos converted there that
/// the records can still undo. `progress(done, total, demo)` is called
/// before each demo is read; `cancel` stops the search, keeping what it found.
pub fn find_old_demos(
    search: Search<'_>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, usize, &Path),
) -> Listing {
    let mut demos = demos_in(search.folder, search.recursive, cancel);
    demos.sort();
    let converted = converted_in(
        search.folder,
        search.recursive,
        &record::converted_entries(search.record_dir),
    );
    let kept: HashSet<String> = converted.iter().map(|c| path_key(&c.kept)).collect();
    let total = demos.len();
    let mut old: Vec<(PathBuf, u64, Vec<u8>)> = Vec::new();
    let mut folder_keys: HashMap<Key, Vec<PathBuf>> = HashMap::new();
    for (done, path) in demos.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        progress(done, total, path);
        let Some((size, head)) = read_head(path) else {
            continue;
        };
        if !is_protocol_47(&head) {
            folder_keys
                .entry((size, fnv1a_hash(&head)))
                .or_default()
                .push(path.clone());
        } else if !kept.contains(&path_key(path)) && !is_kept_original(path) {
            old.push((path.clone(), size, head));
        }
    }
    progress(total, total, search.folder);
    let audit = (!old.is_empty()).then(|| KeyCache::load(search.audit_keys));
    let old = old
        .into_iter()
        .map(|(path, size, head)| {
            let twin = converted_head_key(&head, size)
                .and_then(|key| find_twin(&path, key, &folder_keys, audit.as_ref()));
            let p48 = converted_path(&path);
            let unrelated_p48 = (p48.is_file()
                && twin
                    .as_ref()
                    .is_none_or(|t| !record::same_path(&t.path, &p48)))
            .then_some(p48);
            OldDemo {
                path,
                size_bytes: size,
                twin,
                unrelated_p48,
            }
        })
        .collect();
    Listing { old, converted }
}

/// Every `.dem` in `folder`, or under it when `recursive`.
fn demos_in(folder: &Path, recursive: bool, cancel: &AtomicBool) -> Vec<PathBuf> {
    let mut demos = Vec::new();
    if recursive {
        hl_demo_auditor::scan_dir(folder, &mut demos, cancel, &None);
    } else if let Ok(entries) = std::fs::read_dir(folder) {
        demos.extend(
            entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dem"))
                }),
        );
    }
    demos
}

/// The records' converted demos that lie in `folder` (under it when
/// `recursive`) and are still there.
fn converted_in(
    folder: &Path,
    recursive: bool,
    entries: &[(PathBuf, ConvertEntry)],
) -> Vec<ConvertedDemo> {
    let root = path_key(folder);
    let root = root.trim_end_matches(std::path::MAIN_SEPARATOR);
    let sub = format!("{root}{}", std::path::MAIN_SEPARATOR);
    entries
        .iter()
        .filter(|(_, e)| {
            let dir = e.path.parent().map(path_key).unwrap_or_default();
            let inside = dir == root || (recursive && dir.starts_with(&sub));
            inside && e.path.is_file()
        })
        .map(|(record, e)| ConvertedDemo {
            path: e.path.clone(),
            kept: e.kept.clone(),
            twin: e.twin.clone(),
            record: record.clone(),
        })
        .collect()
}

/// `path`'s size and first [`KEY_BYTES`] (all of it when shorter), or
/// `None` when it can't be read.
fn read_head(path: &Path) -> Option<(u64, Vec<u8>)> {
    let size = std::fs::metadata(path).ok()?.len();
    let mut head = vec![0; size.min(KEY_BYTES) as usize];
    std::fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
    Some((size, head))
}

/// The key a demo with this `head` and `size` has once converted: the
/// conversion keeps the size and changes only protocol bytes.
fn converted_head_key(head: &[u8], size: u64) -> Option<Key> {
    with_protocol_swapped(head).map(|converted| (size, fnv1a_hash(&converted)))
}

/// The first demo with `key` that holds exactly `path` converted: the
/// folder's own demos first, those beside `path` before the rest, then the
/// ones the Duplicates audit keyed.
fn find_twin(
    path: &Path,
    key: Key,
    folder_keys: &HashMap<Key, Vec<PathBuf>>,
    audit: Option<&KeyCache>,
) -> Option<Twin> {
    let mut candidates: Vec<PathBuf> = folder_keys.get(&key).cloned().unwrap_or_default();
    candidates.sort_by_key(|c| !is_beside(c, path));
    if let Some(audit) = audit {
        candidates.extend(audit.demos_with_key(key.0, key.1));
    }
    let mut seen = HashSet::new();
    let mut converted: Option<Vec<u8>> = None;
    for candidate in candidates {
        if !seen.insert(path_key(&candidate)) || is_same_file(&candidate, path) {
            continue;
        }
        if converted.is_none() {
            let mut bytes = std::fs::read(path).ok()?;
            convert_in_place(&mut bytes).ok()?;
            converted = Some(bytes);
        }
        if converted
            .as_deref()
            .is_some_and(|bytes| std::fs::read(&candidate).is_ok_and(|c| c == bytes))
        {
            return Some(Twin {
                beside: is_beside(&candidate, path),
                path: candidate,
            });
        }
    }
    None
}

/// Whether `a` and `b` name one file, by any spelling.
fn is_same_file(a: &Path, b: &Path) -> bool {
    record::same_path(a, b)
        || matches!(
            (std::fs::canonicalize(a), std::fs::canonicalize(b)),
            (Ok(x), Ok(y)) if x == y
        )
}

/// Whether `a` sits in the same folder as `b` (any spelling of it).
fn is_beside(a: &Path, b: &Path) -> bool {
    match (a.parent(), b.parent()) {
        (Some(x), Some(y)) => is_same_file(x, y),
        _ => false,
    }
}

/// Whether `path` is a kept original by its name and its partner: a
/// `_p47` name whose `<stem>.dem` beside it is a protocol-48 demo.
fn is_kept_original(path: &Path) -> bool {
    partner_of_kept(path).is_some_and(|partner| {
        let mut head = [0u8; 16];
        std::fs::File::open(&partner)
            .and_then(|mut f| f.read_exact(&mut head))
            .is_ok_and(|()| {
                crate::demo_split::header_protocol(&head)
                    == Some(dem::protocol::NETWORK_PROTOCOL_48)
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::protocol47::tests_support::as_protocol_47;
    use crate::test_support::Scratch;

    /// The fixture (protocol 48), its last byte set to `n` so each `n` is
    /// another recording with the same first 64 KB.
    fn recording(n: u8) -> Vec<u8> {
        let mut bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        ))
        .unwrap();
        let last = bytes.len() - 1;
        bytes[last] = n;
        bytes
    }

    fn search<'a>(dir: &'a Scratch, records: &'a Path, keys: &'a Path) -> Search<'a> {
        Search {
            folder: dir.path(),
            recursive: true,
            record_dir: records,
            audit_keys: keys,
        }
    }

    fn find(dir: &Scratch) -> Listing {
        let (records, keys) = (dir.join("records"), dir.join("keys.json"));
        find_old_demos(
            search(dir, &records, &keys),
            &AtomicBool::new(false),
            &mut |_, _, _| {},
        )
    }

    fn names(old: &[OldDemo]) -> Vec<String> {
        old.iter()
            .map(|d| d.path.file_name().unwrap().to_string_lossy().to_string())
            .collect()
    }

    fn row<'a>(found: &'a Listing, name: &str) -> &'a OldDemo {
        found.old.iter().find(|d| d.path.ends_with(name)).unwrap()
    }

    #[test]
    fn only_protocol_47_demos_are_listed_by_their_contents() {
        let dir = Scratch::new("p47_find_contents");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("new.dem"), recording(1)).unwrap();
        std::fs::write(
            dir.join("sub").join("old.dem"),
            as_protocol_47(&recording(2)),
        )
        .unwrap();
        // Named like a converted copy, but protocol 47 inside: listed.
        std::fs::write(dir.join("looks_p48.dem"), as_protocol_47(&recording(3))).unwrap();
        std::fs::write(dir.join("short.dem"), b"HLDEMO").unwrap();
        let found = find(&dir);
        assert_eq!(names(&found.old), vec!["looks_p48.dem", "old.dem"]);
        let (records, keys) = (dir.join("records"), dir.join("keys.json"));
        let flat = find_old_demos(
            Search {
                recursive: false,
                ..search(&dir, &records, &keys)
            },
            &AtomicBool::new(false),
            &mut |_, _, _| {},
        );
        assert_eq!(names(&flat.old), vec!["looks_p48.dem"]);
    }

    #[test]
    fn a_kept_original_beside_its_converted_partner_is_not_offered_again() {
        let dir = Scratch::new("p47_find_kept");
        std::fs::write(dir.join("match.dem"), recording(1)).unwrap();
        std::fs::write(dir.join("match_p47.dem"), as_protocol_47(&recording(1))).unwrap();
        std::fs::write(dir.join("match_p47-2.dem"), as_protocol_47(&recording(2))).unwrap();
        assert!(find(&dir).old.is_empty());
    }

    #[test]
    fn a_demo_only_named_p47_with_no_converted_partner_is_offered() {
        let dir = Scratch::new("p47_find_named");
        // No partner at all.
        std::fs::write(dir.join("alone_p47.dem"), as_protocol_47(&recording(1))).unwrap();
        // A partner that is protocol 47 too: not a conversion of it.
        std::fs::write(dir.join("pair.dem"), as_protocol_47(&recording(2))).unwrap();
        std::fs::write(dir.join("pair_p47.dem"), as_protocol_47(&recording(3))).unwrap();
        // Not a kept name: "-x" is no counter.
        std::fs::write(dir.join("odd.dem"), recording(4)).unwrap();
        std::fs::write(dir.join("odd_p47-x.dem"), as_protocol_47(&recording(5))).unwrap();
        assert_eq!(
            names(&find(&dir).old),
            vec!["alone_p47.dem", "odd_p47-x.dem", "pair.dem", "pair_p47.dem"]
        );
    }

    #[test]
    fn a_converted_twin_is_found_by_its_contents_whatever_its_name() {
        let dir = Scratch::new("p47_find_twin");
        std::fs::write(dir.join("same.dem"), as_protocol_47(&recording(1))).unwrap();
        std::fs::write(dir.join("renamed by hand.dem"), recording(1)).unwrap();
        // The name says twin; the bytes (another recording) say no.
        std::fs::write(dir.join("other.dem"), as_protocol_47(&recording(2))).unwrap();
        std::fs::write(dir.join("other_p48.dem"), recording(3)).unwrap();
        std::fs::write(dir.join("none.dem"), as_protocol_47(&recording(4))).unwrap();
        let found = find(&dir);
        assert_eq!(
            row(&found, "same.dem").twin,
            Some(Twin {
                path: dir.join("renamed by hand.dem"),
                beside: true
            })
        );
        assert_eq!(row(&found, "same.dem").unrelated_p48, None);
        assert_eq!(row(&found, "other.dem").twin, None);
        assert_eq!(
            row(&found, "other.dem").unrelated_p48,
            Some(dir.join("other_p48.dem"))
        );
        assert_eq!(row(&found, "none.dem").twin, None);
        // The protocol-48 demos are never listed themselves.
        assert_eq!(found.old.len(), 3);
    }

    #[test]
    fn a_twin_in_another_folder_is_found_but_not_beside() {
        let dir = Scratch::new("p47_find_twin_elsewhere");
        std::fs::create_dir_all(dir.join("a")).unwrap();
        std::fs::create_dir_all(dir.join("b")).unwrap();
        std::fs::write(dir.join("a").join("old.dem"), as_protocol_47(&recording(1))).unwrap();
        std::fs::write(dir.join("b").join("old_p48.dem"), recording(1)).unwrap();
        let found = find(&dir);
        assert_eq!(
            row(&found, "old.dem").twin,
            Some(Twin {
                path: dir.join("b").join("old_p48.dem"),
                beside: false
            })
        );
    }

    /// A twin outside the folder is found through the Duplicates audit's keys,
    /// and only once its bytes are checked: a stale key alone is no twin.
    #[test]
    fn a_twin_the_audit_keyed_elsewhere_is_found_and_checked() {
        let dir = Scratch::new("p47_find_twin_audit");
        let (folder, elsewhere) = (dir.join("folder"), dir.join("elsewhere"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(folder.join("old.dem"), as_protocol_47(&recording(1))).unwrap();
        std::fs::write(folder.join("older.dem"), as_protocol_47(&recording(2))).unwrap();
        let twin = elsewhere.join("converted.dem");
        std::fs::write(&twin, recording(1)).unwrap();
        // Same key as recording(2) converted, other bytes.
        let stale = elsewhere.join("stale.dem");
        std::fs::write(&stale, recording(9)).unwrap();
        let keys = dir.join("keys.json");
        let mut cache = KeyCache::default();
        for path in [&twin, &stale] {
            let canonical = std::fs::canonicalize(path).unwrap();
            let stamp = hl_demo_auditor::stamp(&canonical).unwrap();
            let head = hl_demo_auditor::get_file_key(&canonical)
                .unwrap()
                .header_hash;
            cache.put(&canonical, stamp, head);
        }
        cache.save(&keys).unwrap();
        let records = dir.join("records");
        let found = find_old_demos(
            Search {
                folder: &folder,
                recursive: true,
                record_dir: &records,
                audit_keys: &keys,
            },
            &AtomicBool::new(false),
            &mut |_, _, _| {},
        );
        let one = row(&found, "old.dem").twin.clone().unwrap();
        assert!(is_same_file(&one.path, &twin));
        assert!(!one.beside);
        assert_eq!(row(&found, "older.dem").twin, None);
    }
}
