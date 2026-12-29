//! Finding the protocol-47 demos in a folder for the Demo Auditor's Repair
//! tab (#1553), and the ones Studio converted there that Undo can put back.
//!
//! A demo is protocol 47 by its header, never by its name. Left out:
//! - a kept original: a `<stem>_p47.dem` (or `_p47-2` and on) whose partner
//!   `<stem>.dem` beside it holds the same recording converted (`kept`), or
//!   one a conversion record lists (even when its converted demo is not at
//!   its recorded name: renamed or moved outside Studio, which is said on
//!   its row); a protocol-47 file that only happens to have such a name, or
//!   sits beside an unrelated `<stem>.dem`, is listed;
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
//!
//! Find only reads. Putting right a step cut short (`recover::recover`) and
//! removing part files nothing names (`recover::sweep_part_files`, over
//! [`Listing::folders`]) are steps of their own the caller runs.

use hl_demo_auditor::{KeyCache, comparable_path, fnv1a_hash};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::Step;
use super::kept::{has_kept_original, is_kept_original};
use super::record::{self, Live};
use crate::patch::protocol47::{
    convert_in_place, converted_path, is_protocol_47, with_protocol_swapped,
};
use crate::utils::demo_hasher::read_head;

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
    /// The record it is in, and its place there: Undo and Forget name this
    /// entry, never another stick's at the same path (#1561).
    pub record: PathBuf,
    pub index: usize,
    /// The converted demo is not at its recorded name (renamed or moved
    /// outside Studio); its kept original still is. Undo brings the
    /// original back under that name and leaves the converted demo wherever
    /// it went.
    pub missing: bool,
    /// Why Undo can't tell its files now (`record::Away`: another drive at
    /// the letter whose files are not these), for the row; `None` when Undo
    /// can work on it.
    pub away: Option<String>,
}

/// What [`find_old_demos`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Listing {
    pub old: Vec<OldDemo>,
    pub converted: Vec<ConvertedDemo>,
    /// The folders it looked in, for the part-file sweep.
    #[serde(skip)]
    pub folders: Vec<PathBuf>,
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

/// A file key: size and the FNV-1a of the first 64 KB.
type Key = (u64, u64);

/// The protocol-47 demos in the search's folder, sorted by path, each with
/// its converted twin when one is found, and the demos converted there that
/// the records can still undo. `progress(step, done, total, demo)` is called
/// before each demo is read ([`Step::Reading`]) and before each one's twin
/// is looked for ([`Step::Twins`]); `cancel` stops either pass, keeping what
/// it found.
pub fn find_old_demos(
    search: Search<'_>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Step, usize, usize, &Path),
) -> Listing {
    let mut demos = demos_in(search.folder, search.recursive, cancel);
    demos.sort();
    let converted = converted_in(
        search.folder,
        search.recursive,
        &record::converted_entries(search.record_dir),
    );
    let kept: HashSet<String> = converted.iter().map(|c| comparable_path(&c.kept)).collect();
    let total = demos.len();
    let mut old: Vec<(PathBuf, u64, Vec<u8>)> = Vec::new();
    let mut folder_keys: HashMap<Key, Vec<PathBuf>> = HashMap::new();
    for (done, path) in demos.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        progress(Step::Reading, done, total, path);
        let Some((size, head)) = read_head(path) else {
            continue;
        };
        if !is_protocol_47(&head) {
            folder_keys
                .entry((size, fnv1a_hash(&head)))
                .or_default()
                .push(path.clone());
        } else if !kept.contains(&comparable_path(path)) && !is_kept_original(path) {
            old.push((path.clone(), size, head));
        }
    }
    progress(Step::Reading, total, total, search.folder);
    let old = with_twins(old, &folder_keys, search.audit_keys, cancel, progress);
    let mut folders: Vec<PathBuf> = Vec::new();
    let mut seen = HashSet::new();
    for folder in std::iter::once(search.folder).chain(demos.iter().filter_map(|d| d.parent())) {
        if seen.insert(comparable_path(folder)) {
            folders.push(folder.to_path_buf());
        }
    }
    Listing {
        old,
        converted,
        folders,
    }
}

/// Each found demo as a row, with its converted twin when one is found
/// (the folder's own keys first, then the audit's). Each twin check can read
/// two whole demos, so it reports progress and stops on `cancel`: the rows
/// not reached are listed with no twin.
fn with_twins(
    old: Vec<(PathBuf, u64, Vec<u8>)>,
    folder_keys: &HashMap<Key, Vec<PathBuf>>,
    audit_keys: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Step, usize, usize, &Path),
) -> Vec<OldDemo> {
    let audit = (!old.is_empty()).then(|| KeyCache::load(audit_keys));
    let total = old.len();
    let rows: Vec<OldDemo> = old
        .into_iter()
        .enumerate()
        .map(|(i, (path, size, head))| {
            let twin = if cancel.load(Ordering::Relaxed) {
                None
            } else {
                progress(Step::Twins, i, total, &path);
                converted_head_key(&head, size)
                    .and_then(|key| find_twin(&path, key, folder_keys, audit.as_ref()))
            };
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
    if let Some(last) = rows.last() {
        progress(Step::Twins, total, total, &last.path);
    }
    rows
}

/// Every `.dem` in `folder`, or under it when `recursive`, less the test-made
/// ones (`test_demos`).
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
    crate::test_demos::leave_out(folder, &mut demos);
    demos
}

/// The records' converted demos that lie in `folder` (under it when
/// `recursive`) and are still there, or whose kept original still is
/// ([`ConvertedDemo::missing`]).
fn converted_in(folder: &Path, recursive: bool, entries: &[Live]) -> Vec<ConvertedDemo> {
    let root = comparable_path(folder);
    let sub = format!("{root}\\");
    entries
        .iter()
        .filter(|l| {
            let dir = l
                .entry
                .path
                .parent()
                .map(comparable_path)
                .unwrap_or_default();
            let inside = dir == root || (recursive && dir.starts_with(&sub));
            inside && (l.entry.path.is_file() || l.entry.kept.is_file())
        })
        .map(|l| ConvertedDemo {
            path: l.entry.path.clone(),
            kept: l.entry.kept.clone(),
            twin: l.entry.twin.clone(),
            record: l.record.clone(),
            index: l.index,
            missing: !l.entry.path.is_file(),
            away: record::away(&l.entry).map(|a| a.to_string()),
        })
        .collect()
}

/// The key a demo with this `head` and `size` has once converted: the
/// conversion keeps the size and changes only protocol bytes.
fn converted_head_key(head: &[u8], size: u64) -> Option<Key> {
    with_protocol_swapped(head).map(|converted| (size, fnv1a_hash(&converted)))
}

/// The first demo with `key` that holds exactly `path` converted: the
/// folder's own demos first, those beside `path` before the rest, then the
/// ones the Duplicates audit keyed. A demo with its own kept original beside
/// it is the converted half of another pair (two copies of one recording
/// convert to the same bytes), so it is never this demo's twin.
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
        if !seen.insert(comparable_path(&candidate))
            || is_same_file(&candidate, path)
            || has_kept_original(&candidate)
        {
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
            &mut |_, _, _, _| {},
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
    fn a_test_made_demo_is_left_out() {
        let dir = Scratch::new("p47_find_test_made");
        std::fs::write(dir.join("old.dem"), as_protocol_47(&recording(1))).unwrap();
        std::fs::write(dir.join("dstest_old.dem"), as_protocol_47(&recording(2))).unwrap();
        assert_eq!(names(&find(&dir).old), vec!["old.dem"]);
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
            &mut |_, _, _, _| {},
        );
        assert_eq!(names(&flat.old), vec!["looks_p48.dem"]);
    }

    #[test]
    fn a_kept_original_beside_its_converted_partner_is_not_offered_again() {
        let dir = Scratch::new("p47_find_kept");
        std::fs::write(dir.join("match.dem"), recording(1)).unwrap();
        std::fs::write(dir.join("match_p47.dem"), as_protocol_47(&recording(1))).unwrap();
        std::fs::write(dir.join("match_p47-2.dem"), as_protocol_47(&recording(1))).unwrap();
        assert!(find(&dir).old.is_empty());
    }

    /// `X_p47.dem` beside an unrelated protocol-48 `X.dem` is not a kept
    /// original: it holds another recording, so it is offered.
    #[test]
    fn a_p47_name_beside_an_unrelated_demo_is_offered() {
        let dir = Scratch::new("p47_find_unrelated_partner");
        std::fs::write(dir.join("match.dem"), recording(1)).unwrap();
        let mut other = recording(2);
        other[3000] ^= 1;
        std::fs::write(dir.join("match_p47.dem"), as_protocol_47(&other)).unwrap();
        assert_eq!(names(&find(&dir).old), vec!["match_p47.dem"]);
    }

    /// Two copies of one recording: once one is converted, its converted
    /// demo (which has its kept original beside it) is not the other's twin.
    #[test]
    fn a_converted_demo_with_its_kept_original_is_no_ones_twin() {
        let dir = Scratch::new("p47_find_twin_paired");
        std::fs::write(dir.join("a.dem"), recording(1)).unwrap();
        std::fs::write(dir.join("a_p47.dem"), as_protocol_47(&recording(1))).unwrap();
        std::fs::write(dir.join("b.dem"), as_protocol_47(&recording(1))).unwrap();
        let found = find(&dir);
        assert_eq!(names(&found.old), vec!["b.dem"]);
        assert_eq!(found.old[0].twin, None);
    }

    /// The twin pass reports its own step, and Cancel stops it: the rows
    /// not reached are listed with no twin.
    #[test]
    fn the_twin_pass_reports_progress_and_stops_on_cancel() {
        let dir = Scratch::new("p47_find_twin_progress");
        std::fs::write(dir.join("a.dem"), as_protocol_47(&recording(1))).unwrap();
        std::fs::write(dir.join("a_p48.dem"), recording(1)).unwrap();
        std::fs::write(dir.join("b.dem"), as_protocol_47(&recording(2))).unwrap();
        std::fs::write(dir.join("b_p48.dem"), recording(2)).unwrap();
        let (records, keys) = (dir.join("records"), dir.join("keys.json"));
        let mut steps = Vec::new();
        let found = find_old_demos(
            search(&dir, &records, &keys),
            &AtomicBool::new(false),
            &mut |step, done, total, _| steps.push((step, done, total)),
        );
        assert!(steps.contains(&(Step::Twins, 0, 2)));
        assert!(steps.contains(&(Step::Twins, 2, 2)));
        assert!(found.old.iter().all(|d| d.twin.is_some()));

        let cancel = AtomicBool::new(false);
        let found = find_old_demos(
            search(&dir, &records, &keys),
            &cancel,
            &mut |step, _, _, _| {
                if step == Step::Twins {
                    cancel.store(true, Ordering::SeqCst);
                }
            },
        );
        assert_eq!(found.old.len(), 2);
        assert!(found.old[0].twin.is_some());
        assert!(found.old[1].twin.is_none());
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
            &mut |_, _, _, _| {},
        );
        let one = row(&found, "old.dem").twin.clone().unwrap();
        assert!(is_same_file(&one.path, &twin));
        assert!(!one.beside);
        assert_eq!(row(&found, "older.dem").twin, None);
    }
}
