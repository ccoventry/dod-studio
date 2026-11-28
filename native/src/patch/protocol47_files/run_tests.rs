use super::*;
use crate::patch::protocol47::tests_support::as_protocol_47;
use crate::test_support::Scratch;
use std::sync::atomic::AtomicBool;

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

struct Setup {
    _dir: Scratch,
    demos: PathBuf,
    records: PathBuf,
    analyzer: PathBuf,
    keys: PathBuf,
}

impl Setup {
    fn new(tag: &str) -> Self {
        let dir = Scratch::new(tag);
        let demos = dir.join("dod");
        std::fs::create_dir_all(&demos).unwrap();
        Self {
            records: dir.join("records"),
            analyzer: dir.join("analyzer_cache"),
            keys: dir.join("audit_keys.json"),
            demos,
            _dir: dir,
        }
    }

    fn places(&self) -> Places<'_> {
        Places {
            record_dir: &self.records,
            analyzer_root: &self.analyzer,
            audit_keys: &self.keys,
        }
    }

    fn old(&self, name: &str, n: u8) -> PathBuf {
        let path = self.demos.join(name);
        std::fs::write(&path, as_protocol_47(&recording(n))).unwrap();
        path
    }

    fn find(&self) -> find::Listing {
        find::find_old_demos(
            find::Search {
                folder: &self.demos,
                recursive: true,
                record_dir: &self.records,
                audit_keys: &self.keys,
            },
            &AtomicBool::new(false),
            &mut |_, _, _| {},
        )
    }
}

fn picks(paths: &[&PathBuf]) -> Vec<Pick> {
    paths
        .iter()
        .map(|p| Pick {
            path: (*p).clone(),
            twin: None,
        })
        .collect()
}

#[test]
fn a_batch_converts_each_demo_records_it_and_undo_puts_them_all_back() {
    let s = Setup::new("p47_run_batch");
    let a = s.old("a.dem", 1);
    let b = s.old("b.dem", 2);
    let mut seen = Vec::new();
    let outcome = convert_all(&picks(&[&a, &b]), s.places(), 7, &mut |d, t, _| {
        seen.push((d, t))
    })
    .unwrap();
    assert_eq!(seen, vec![(1, 2), (2, 2)]);
    assert_eq!(outcome.done.len(), 2);
    assert!(outcome.skipped.is_empty());
    assert_eq!(std::fs::read(&a).unwrap(), recording(1));
    // Converted demos and their kept originals are not offered again.
    let listing = s.find();
    assert!(listing.old.is_empty(), "{listing:?}");
    assert_eq!(listing.converted.len(), 2);
    assert_eq!(undoable(&s.records).unwrap().count, 2);

    let undone = undo(&UndoWhich::LastBatch, s.places(), &mut |_, _, _| {});
    assert_eq!(undone.done.len(), 2);
    assert_eq!(std::fs::read(&a).unwrap(), as_protocol_47(&recording(1)));
    assert_eq!(std::fs::read(&b).unwrap(), as_protocol_47(&recording(2)));
    assert!(undoable(&s.records).is_none());
    // Put back, they are offered again.
    assert_eq!(s.find().old.len(), 2);
    let mut left: Vec<_> = std::fs::read_dir(&s.demos)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    left.sort();
    assert_eq!(left, vec!["a.dem", "b.dem"]);
}

#[test]
fn one_demo_is_put_back_on_its_own() {
    let s = Setup::new("p47_run_one");
    let a = s.old("a.dem", 1);
    let b = s.old("b.dem", 2);
    convert_all(&picks(&[&a, &b]), s.places(), 7, &mut |_, _, _| {}).unwrap();
    let undone = undo(
        &UndoWhich::Demos(vec![b.clone()]),
        s.places(),
        &mut |_, _, _| {},
    );
    assert_eq!(undone.done.len(), 1);
    assert_eq!(std::fs::read(&a).unwrap(), recording(1));
    assert_eq!(std::fs::read(&b).unwrap(), as_protocol_47(&recording(2)));
    assert_eq!(undoable(&s.records).unwrap().count, 1);
}

#[test]
fn a_skipped_demo_does_not_stop_the_rest() {
    let s = Setup::new("p47_run_skip");
    let new = s.demos.join("new.dem");
    std::fs::write(&new, recording(3)).unwrap();
    let a = s.old("a.dem", 1);
    let outcome = convert_all(&picks(&[&new, &a]), s.places(), 7, &mut |_, _, _| {}).unwrap();
    assert_eq!(outcome.done.len(), 1);
    assert_eq!(outcome.skipped.len(), 1);
    assert_eq!(outcome.skipped[0].path, new);
    assert!(outcome.skipped[0].reason.contains("already a protocol 48"));
}

#[test]
fn a_converted_demo_changed_since_is_refused_and_never_offered_again() {
    let s = Setup::new("p47_run_changed");
    let a = s.old("a.dem", 1);
    convert_all(&picks(&[&a]), s.places(), 7, &mut |_, _, _| {}).unwrap();
    std::fs::write(&a, recording(5)).unwrap();
    let undone = undo(&UndoWhich::LastBatch, s.places(), &mut |_, _, _| {});
    assert!(undone.done.is_empty());
    assert_eq!(undone.skipped.len(), 1);
    assert_eq!(std::fs::read(&a).unwrap(), recording(5));
    assert!(undoable(&s.records).is_none());
    let batch = &record::batches(&s.records)[0].batch;
    assert_eq!(batch.entries[0].state, EntryState::ChangedSince);
}

#[test]
fn an_adopted_twin_converts_and_undoes_like_a_written_one() {
    let s = Setup::new("p47_run_twin");
    let a = s.old("a.dem", 1);
    let twin = s.demos.join("a_p48.dem");
    std::fs::write(&twin, recording(1)).unwrap();
    let found = s.find();
    let row = &found.old[0];
    assert_eq!(
        row.twin,
        Some(find::Twin {
            path: twin.clone(),
            beside: true
        })
    );
    let pick = Pick {
        path: a.clone(),
        twin: row.twin.as_ref().map(|t| t.path.clone()),
    };
    let outcome = convert_all(&[pick], s.places(), 7, &mut |_, _, _| {}).unwrap();
    assert_eq!(outcome.done[0].twin.as_deref(), Some(twin.as_path()));
    assert!(!twin.exists());
    undo(&UndoWhich::LastBatch, s.places(), &mut |_, _, _| {});
    assert_eq!(std::fs::read(&twin).unwrap(), recording(1));
    assert_eq!(std::fs::read(&a).unwrap(), as_protocol_47(&recording(1)));
}

/// The analyzer cache follows the files: the kept original keeps the
/// original's entry, the converted demo gets one saying protocol 48, and
/// Undo gives the original its entry back. None needs a parse.
#[test]
fn the_analyzer_cache_entry_is_carried_both_ways() {
    let s = Setup::new("p47_run_cache");
    let a = s.old("a.dem", 1);
    let (info, analysis) = crate::run_analyzer(&a).unwrap();
    assert_eq!(analysis.demo_info.network_protocol, 47);
    analysis::cache::store(&s.analyzer, &a, &info, &analysis).unwrap();

    let outcome = convert_all(&picks(&[&a]), s.places(), 7, &mut |_, _, _| {}).unwrap();
    let kept = &outcome.done[0].kept;
    let (_, at_kept) = analysis::cache::load(&s.analyzer, kept).unwrap();
    assert_eq!(at_kept.demo_info.network_protocol, 47);
    let (converted_info, at_path) = analysis::cache::load(&s.analyzer, &a).unwrap();
    assert_eq!(at_path.demo_info.network_protocol, 48);
    assert_eq!(at_path.demo_info.map_name, analysis.demo_info.map_name);
    assert_eq!(converted_info.name, "a.dem");

    undo(&UndoWhich::LastBatch, s.places(), &mut |_, _, _| {});
    let (_, back) = analysis::cache::load(&s.analyzer, &a).unwrap();
    assert_eq!(back.demo_info.network_protocol, 47);
}

/// The Duplicates audit's key cache learns both files at once, so its next
/// scan reads neither, and the two (different bytes) are no duplicates.
#[test]
fn the_audit_keys_learn_both_files() {
    let s = Setup::new("p47_run_keys");
    let a = s.old("a.dem", 1);
    let outcome = convert_all(&picks(&[&a]), s.places(), 7, &mut |_, _, _| {}).unwrap();
    let cache = hl_demo_auditor::KeyCache::load(&s.keys);
    let entry = |p: &Path| {
        let canonical = std::fs::canonicalize(p).unwrap();
        cache
            .entry(&canonical, hl_demo_auditor::stamp(&canonical).unwrap())
            .unwrap()
    };
    let (converted, kept) = (entry(&a), entry(&outcome.done[0].kept));
    assert!(converted.full.is_some() && kept.full.is_some());
    assert_ne!(converted.head, kept.head);
    assert_ne!(converted.full, kept.full);
}

#[test]
fn an_empty_batch_converts_nothing_and_records_nothing() {
    let s = Setup::new("p47_run_empty");
    let outcome = convert_all(&[], s.places(), 7, &mut |_, _, _| {}).unwrap();
    assert_eq!(outcome, Outcome::default());
    assert!(record::batches(&s.records).is_empty());
}

#[test]
fn the_same_demo_picked_twice_is_converted_once() {
    let s = Setup::new("p47_run_twice");
    let a = s.old("a.dem", 1);
    let outcome = convert_all(&picks(&[&a, &a]), s.places(), 7, &mut |_, _, _| {}).unwrap();
    assert_eq!(outcome.done.len(), 1);
    assert_eq!(outcome.skipped.len(), 1);
    assert!(!s.demos.join("a_p47-2.dem").exists());
}
