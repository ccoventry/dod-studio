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
            &mut |_, _, _, _| {},
        )
    }
}

fn no_cancel() -> AtomicBool {
    AtomicBool::new(false)
}

fn state_of(records: &Path, i: usize) -> EntryState {
    record::batches(records)[0].batch.entries[i].state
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
    let outcome = convert_all(
        &picks(&[&a, &b]),
        s.places(),
        7,
        &no_cancel(),
        &mut |step, d, t, _| {
            if step == Step::Converting {
                seen.push((d, t))
            }
        },
    )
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

    let undone = undo(
        &UndoWhich::LastBatch,
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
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
    convert_all(
        &picks(&[&a, &b]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let undone = undo(
        &UndoWhich::Demos(vec![by_path(&s, &b)]),
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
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
    let outcome = convert_all(
        &picks(&[&new, &a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    assert_eq!(outcome.done.len(), 1);
    assert_eq!(outcome.skipped.len(), 1);
    assert_eq!(outcome.skipped[0].path, new);
    assert!(outcome.skipped[0].reason.contains("already a protocol 48"));
}

#[test]
fn a_converted_demo_changed_since_is_refused_and_never_offered_again() {
    let s = Setup::new("p47_run_changed");
    let a = s.old("a.dem", 1);
    convert_all(
        &picks(&[&a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    std::fs::write(&a, recording(5)).unwrap();
    let undone = undo(
        &UndoWhich::LastBatch,
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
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
    let outcome = convert_all(&[pick], s.places(), 7, &no_cancel(), &mut |_, _, _, _| {}).unwrap();
    assert_eq!(outcome.done[0].twin.as_deref(), Some(twin.as_path()));
    assert!(!twin.exists());
    undo(
        &UndoWhich::LastBatch,
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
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
    analysis::cache::store(
        &s.analyzer,
        &a,
        &analysis::cache::DemoRead::now(&a, &info).unwrap(),
        &analysis,
    )
    .unwrap();

    let outcome = convert_all(
        &picks(&[&a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let kept = &outcome.done[0].kept;
    let (_, at_kept) = analysis::cache::load(&s.analyzer, kept).unwrap();
    assert_eq!(at_kept.demo_info.network_protocol, 47);
    let (converted_info, at_path) = analysis::cache::load(&s.analyzer, &a).unwrap();
    assert_eq!(at_path.demo_info.network_protocol, 48);
    assert_eq!(at_path.demo_info.map_name, analysis.demo_info.map_name);
    assert_eq!(converted_info.name, "a.dem");

    undo(
        &UndoWhich::LastBatch,
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    let (_, back) = analysis::cache::load(&s.analyzer, &a).unwrap();
    assert_eq!(back.demo_info.network_protocol, 47);
}

/// The Duplicates audit's key cache learns both files at once, so its next
/// scan reads neither, and the two (different bytes) are no duplicates.
#[test]
fn the_audit_keys_learn_both_files() {
    let s = Setup::new("p47_run_keys");
    let a = s.old("a.dem", 1);
    let outcome = convert_all(
        &picks(&[&a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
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
    let outcome = convert_all(&[], s.places(), 7, &no_cancel(), &mut |_, _, _, _| {}).unwrap();
    assert_eq!(outcome, Outcome::default());
    assert!(record::batches(&s.records).is_empty());
}

#[test]
fn the_same_demo_picked_twice_is_converted_once() {
    let s = Setup::new("p47_run_twice");
    let a = s.old("a.dem", 1);
    let outcome = convert_all(
        &picks(&[&a, &a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    assert_eq!(outcome.done.len(), 1);
    assert_eq!(outcome.skipped.len(), 1);
    assert!(!s.demos.join("a_p47-2.dem").exists());
}

/// The record is on disk after each demo, not only at the end: a batch cut
/// short after its first demo still has that demo's Undo.
#[test]
fn the_record_is_saved_after_each_demo() {
    let s = Setup::new("p47_run_saved_each");
    let a = s.old("a.dem", 1);
    let b = s.old("b.dem", 2);
    let mut after_first = None;
    convert_all(
        &picks(&[&a, &b]),
        s.places(),
        7,
        &no_cancel(),
        &mut |step, d, _, _| {
            if step == Step::Converting && d == 1 {
                after_first = Some(record::batches(&s.records)[0].batch.entries.clone());
            }
        },
    )
    .unwrap();
    let first = after_first.unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].state, EntryState::Converted);
    assert_eq!(first[0].path, a);
}

/// Cancel stops the batch between two demos: the ones done stay done and
/// recorded, the rest are as they were.
#[test]
fn cancel_stops_between_two_demos() {
    let s = Setup::new("p47_run_cancel");
    let a = s.old("a.dem", 1);
    let b = s.old("b.dem", 2);
    let cancel = AtomicBool::new(false);
    let outcome = convert_all(
        &picks(&[&a, &b]),
        s.places(),
        7,
        &cancel,
        &mut |step, d, _, _| {
            if step == Step::Converting && d == 1 {
                cancel.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        },
    )
    .unwrap();
    assert!(outcome.cancelled);
    assert_eq!(outcome.done.len(), 1);
    assert_eq!(std::fs::read(&b).unwrap(), as_protocol_47(&recording(2)));
    assert_eq!(undoable(&s.records).unwrap().count, 1);
}

/// A record that can't be saved mid-batch stops the batch: the next demo
/// is not converted with no Undo, and the outcome says why. The record is
/// writable again before the third demo, so a batch that only skipped the
/// demo and carried on would convert it.
#[test]
fn a_record_that_cannot_be_saved_stops_the_batch() {
    let s = Setup::new("p47_run_record_fails");
    let a = s.old("a.dem", 1);
    let b = s.old("b.dem", 2);
    let c = s.old("c.dem", 3);
    let mut locked: Option<PathBuf> = None;
    let outcome = convert_all(
        &picks(&[&a, &b, &c]),
        s.places(),
        7,
        &no_cancel(),
        &mut |step, d, _, _| {
            if step != Step::Converting {
                return;
            }
            if d == 1 {
                // A folder where the temporary file goes: the record can't
                // be saved.
                let rec = record::batches(&s.records)[0].path.clone();
                let tmp = record::tmp_path(&rec);
                std::fs::create_dir_all(&tmp).unwrap();
                locked = Some(tmp);
            } else if d == 2
                && let Some(tmp) = &locked
            {
                std::fs::remove_dir_all(tmp).unwrap();
            }
        },
    )
    .unwrap();
    assert_eq!(outcome.done.len(), 1);
    assert!(outcome.stopped.is_some());
    assert_eq!(std::fs::read(&b).unwrap(), as_protocol_47(&recording(2)));
    assert_eq!(std::fs::read(&c).unwrap(), as_protocol_47(&recording(3)));
    assert!(!s.demos.join("b_p47.dem").exists());
}

/// A demo in use when Undo runs is refused for now, and offered again.
#[cfg(windows)]
#[test]
fn an_undo_refused_for_a_file_in_use_stays_on_offer() {
    let s = Setup::new("p47_run_undo_in_use");
    let a = s.old("a.dem", 1);
    convert_all(
        &picks(&[&a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let held = std::fs::File::open(&a).unwrap();
    let undone = undo(
        &UndoWhich::LastBatch,
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    drop(held);
    assert_eq!(undone.skipped.len(), 1);
    assert_eq!(state_of(&s.records, 0), EntryState::Converted);
    assert_eq!(undoable(&s.records).unwrap().count, 1);
    let again = undo(
        &UndoWhich::LastBatch,
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    assert_eq!(again.done.len(), 1);
}

/// Undo with the folder away (a drive unplugged): not marked changed, the
/// batch is passed over by Undo Last, and it works once the folder is back.
#[test]
fn undo_with_the_folder_away_keeps_the_entry() {
    let s = Setup::new("p47_run_undo_away");
    let a = s.old("a.dem", 1);
    convert_all(
        &picks(&[&a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let away = s.demos.with_file_name("dod-away");
    std::fs::rename(&s.demos, &away).unwrap();
    let undone = undo(
        &UndoWhich::Demos(vec![by_path(&s, &a)]),
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    assert!(undone.done.is_empty());
    // The row's Undo says why, never nothing.
    assert_eq!(
        undone.skipped[0].reason,
        crate::messages::protocol47::undo_away(record::Away::FolderMissing)
    );
    assert_eq!(state_of(&s.records, 0), EntryState::Converted);
    assert!(undoable(&s.records).is_none());
    std::fs::rename(&away, &s.demos).unwrap();
    let info = undoable(&s.records).unwrap();
    assert_eq!(
        (info.count, info.folders.clone()),
        (1, vec![s.demos.clone()])
    );
    let back = undo(
        &UndoWhich::LastBatch,
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    assert_eq!(back.done.len(), 1);
    assert_eq!(std::fs::read(&a).unwrap(), as_protocol_47(&recording(1)));
}

/// Undo on another stick at the same letter (the folder is there, none of
/// the demo's files): the entry is away, not changed, so it stays on record
/// and is undone once the right stick is back.
#[test]
fn undo_with_another_drive_at_the_folders_path_keeps_the_entry() {
    let s = Setup::new("p47_run_undo_other_stick");
    let a = s.old("a.dem", 1);
    convert_all(
        &picks(&[&a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let away = s.demos.with_file_name("dod-away");
    std::fs::rename(&s.demos, &away).unwrap();
    std::fs::create_dir_all(&s.demos).unwrap();
    std::fs::write(s.demos.join("someone else's.dem"), b"x").unwrap();
    let undone = undo(
        &UndoWhich::Demos(vec![by_path(&s, &a)]),
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    assert!(undone.done.is_empty());
    assert_eq!(state_of(&s.records, 0), EntryState::Converted);
    assert!(undoable(&s.records).is_none());
    std::fs::remove_dir_all(&s.demos).unwrap();
    std::fs::rename(&away, &s.demos).unwrap();
    let back = undo(
        &UndoWhich::LastBatch,
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    assert_eq!(back.done.len(), 1);
}

/// A step cut short whose files are away for good can be forgotten, so it
/// stops waiting.
#[test]
fn a_cut_short_step_can_be_forgotten() {
    let s = Setup::new("p47_run_forget_cut_short");
    let a = s.demos.join("a.dem");
    let mut file = record::start_batch(&s.records, 1).unwrap();
    file.batch.entries.push(ConvertEntry {
        path: a.clone(),
        kept: s.demos.join("a_p47.dem"),
        size_bytes: 1,
        hash: "00".into(),
        twin: None,
        part: None,
        aside: None,
        volume: None,
        state: EntryState::Converting,
    });
    record::save(&file).unwrap();
    assert_eq!(record::cut_short_entries(&s.records).len(), 1);
    assert_eq!(forget(&[by_path(&s, &a)], &s.records).unwrap(), 1);
    assert!(record::cut_short_entries(&s.records).is_empty());
}

/// A demo forgotten is never offered again, and its files stay.
#[test]
fn a_forgotten_demo_is_no_longer_offered() {
    let s = Setup::new("p47_run_forget");
    let a = s.old("a.dem", 1);
    convert_all(
        &picks(&[&a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    assert_eq!(forget(&[by_path(&s, &a)], &s.records).unwrap(), 1);
    assert!(undoable(&s.records).is_none());
    assert_eq!(state_of(&s.records, 0), EntryState::Forgotten);
    assert_eq!(std::fs::read(&a).unwrap(), recording(1));
    assert!(s.demos.join("a_p47.dem").exists());
}

/// Undo of one batch of many demos reads its record once per batch and
/// leaves every entry undone.
#[test]
fn undo_of_a_batch_marks_every_entry() {
    let s = Setup::new("p47_run_undo_many");
    let demos: Vec<PathBuf> = (0..5).map(|n| s.old(&format!("d{n}.dem"), n)).collect();
    let refs: Vec<&PathBuf> = demos.iter().collect();
    convert_all(
        &picks(&refs),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let undone = undo(
        &UndoWhich::LastBatch,
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    assert_eq!(undone.done.len(), 5);
    let batch = &record::batches(&s.records)[0].batch;
    assert!(batch.entries.iter().all(|e| e.state == EntryState::Undone));
}

/// Rename Demos renames a converted demo with its kept original and the
/// record follows: Find lists the pair under the new name and offers
/// nothing, and Undo puts the original back under the new name.
#[test]
fn a_converted_demo_renamed_by_rename_demos_undoes_under_its_new_name() {
    let s = Setup::new("p47_run_rename_then_undo");
    let a = s.old("a.dem", 1);
    convert_all(
        &picks(&[&a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let b = s.demos.join("renamed.dem");
    let pair = crate::demo_rename::RenamePair {
        from: a.to_string_lossy().to_string(),
        to: b.to_string_lossy().to_string(),
    };
    let renamed = crate::demo_rename::apply(&[pair], &s.demos.join("logs"), &s.records);
    assert!(renamed.failed.is_empty(), "{renamed:?}");
    assert!(s.demos.join("renamed_p47.dem").exists());
    let listing = s.find();
    assert!(listing.old.is_empty(), "{listing:?}");
    assert_eq!(listing.converted.len(), 1);
    assert_eq!(listing.converted[0].path, b);
    assert!(!listing.converted[0].missing);
    let undone = undo(
        &UndoWhich::Demos(vec![by_path(&s, &b)]),
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    assert_eq!(undone.done.len(), 1, "{undone:?}");
    assert_eq!(std::fs::read(&b).unwrap(), as_protocol_47(&recording(1)));
    assert!(!a.exists());
    assert!(!s.demos.join("renamed_p47.dem").exists());
}

/// A converted demo renamed outside Studio can't be followed: Find does not
/// offer its kept original as a fresh protocol-47 demo, and lists the
/// conversion as not at its recorded name.
#[test]
fn a_converted_demo_renamed_outside_studio_is_said_so() {
    let s = Setup::new("p47_run_renamed_by_hand");
    let a = s.old("a.dem", 1);
    convert_all(
        &picks(&[&a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    std::fs::rename(&a, s.demos.join("by hand.dem")).unwrap();
    let listing = s.find();
    assert!(listing.old.is_empty(), "{listing:?}");
    assert_eq!(listing.converted.len(), 1);
    assert!(listing.converted[0].missing);
}

/// A convert records the serial of the volume the demo is on, so another
/// stick at the same letter is told apart later.
#[cfg(windows)]
#[test]
fn a_convert_records_the_volume_its_demo_is_on() {
    let s = Setup::new("p47_run_volume");
    let a = s.old("a.dem", 1);
    convert_all(
        &picks(&[&a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let serial = crate::sys::volume::serial_of(&s.demos);
    assert!(serial.is_some());
    assert_eq!(
        record::batches(&s.records)[0].batch.entries[0].volume,
        serial
    );
}

/// Puts `serial` in every entry of the newest record, as if the demos had
/// been converted on another volume.
fn record_volume(records: &Path, serial: u32) {
    let mut file = record::batches(records).remove(0);
    for e in &mut file.batch.entries {
        e.volume = Some(serial);
    }
    record::save(&file).unwrap();
}

/// The library copied to a new drive at the same letter (another serial,
/// the same files): Undo still works, by the files' contents.
#[cfg(windows)]
#[test]
fn undo_on_a_new_drive_with_the_same_files_works() {
    let s = Setup::new("p47_run_new_drive");
    let a = s.old("a.dem", 1);
    convert_all(
        &picks(&[&a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let now = crate::sys::volume::serial_of(&s.demos).unwrap();
    record_volume(&s.records, now.wrapping_add(1));
    assert_eq!(s.find().converted[0].away, None);
    let undone = undo(
        &UndoWhich::Demos(vec![by_path(&s, &a)]),
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    assert_eq!(undone.done.len(), 1, "{undone:?}");
    assert_eq!(std::fs::read(&a).unwrap(), as_protocol_47(&recording(1)));
}

/// Another drive at the letter with other files at the demo's names: the
/// row says why it can't be undone, and its Undo says so too and moves
/// nothing.
#[cfg(windows)]
#[test]
fn a_row_on_another_drive_says_why_it_cant_be_undone() {
    let s = Setup::new("p47_run_other_drive_row");
    let a = s.old("a.dem", 1);
    convert_all(
        &picks(&[&a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let now = crate::sys::volume::serial_of(&s.demos).unwrap();
    record_volume(&s.records, now.wrapping_add(1));
    std::fs::write(&a, b"another stick's demo").unwrap();
    std::fs::write(s.demos.join("a_p47.dem"), b"another stick's original").unwrap();
    let why = record::Away::OtherVolume.to_string();
    assert_eq!(s.find().converted[0].away.as_deref(), Some(why.as_str()));
    let undone = undo(
        &UndoWhich::Demos(vec![by_path(&s, &a)]),
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    assert!(undone.done.is_empty());
    assert_eq!(
        undone.skipped[0].reason,
        crate::messages::protocol47::undo_away(record::Away::OtherVolume)
    );
    assert_eq!(state_of(&s.records, 0), EntryState::Converted);
    assert_eq!(std::fs::read(&a).unwrap(), b"another stick's demo");
}

/// Undo of a demo no record offers any more says so.
#[test]
fn undo_of_a_demo_no_record_offers_says_so() {
    let s = Setup::new("p47_run_not_on_record");
    let undone = undo(
        &UndoWhich::Demos(vec![by_path(&s, &s.demos.join("x.dem"))]),
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    assert_eq!(
        undone.skipped[0].reason,
        crate::messages::protocol47::UNDO_NOT_ON_RECORD
    );
}

/// A demo whose original was put back outside Studio and then converted
/// again: once the new convert is undone, the older entry is not offered.
#[test]
fn converting_a_demo_again_retires_its_older_entry() {
    let s = Setup::new("p47_run_convert_again");
    let a = s.old("a.dem", 1);
    convert_all(
        &picks(&[&a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    // Put back by hand: the converted demo removed, the original renamed home.
    std::fs::remove_file(&a).unwrap();
    std::fs::rename(s.demos.join("a_p47.dem"), &a).unwrap();
    convert_all(
        &picks(&[&a]),
        s.places(),
        8,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    undo(
        &UndoWhich::LastBatch,
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    assert!(undoable(&s.records).is_none());
    assert!(s.find().converted.is_empty());
}

/// Two sticks used at one drive letter, the same demo path converted on
/// each (#1561): this stick's `a.dem` converted here, and a newer entry for
/// the other stick, whose files are not here. Returns the demo.
fn two_sticks(s: &Setup) -> PathBuf {
    let a = s.old("a.dem", 1);
    convert_all(
        &picks(&[&a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let here = record::batches(&s.records)[0].batch.entries[0].clone();
    let mut other = record::start_batch(&s.records, 8).unwrap();
    other.batch.entries.push(ConvertEntry {
        size_bytes: 1,
        hash: "00".into(),
        volume: here.volume.map(|v| v.wrapping_add(1)),
        ..here
    });
    record::save(&other).unwrap();
    a
}

/// The state of the entry for `a.dem` on this stick (the older record) and
/// on the other stick (the newer one).
fn both_states(records: &Path) -> (EntryState, EntryState) {
    let b = record::batches(records);
    (b[1].batch.entries[0].state, b[0].batch.entries[0].state)
}

/// The ref of the newest entry for `path`, as a row listed from it would
/// carry it; one on no record gets a ref no entry answers to.
fn by_path(s: &Setup, path: &Path) -> EntryRef {
    record::live_entries(&s.records)
        .into_iter()
        .find(|l| record::same_path(&l.entry.path, path))
        .map_or_else(
            || EntryRef {
                path: path.to_path_buf(),
                record: s.records.join("convert_0_000.json"),
                index: 0,
            },
            |l| EntryRef {
                path: l.entry.path,
                record: l.record,
                index: l.index,
            },
        )
}

/// The ref of the Find row listed from `record`'s entry `index`.
fn row_of(s: &Setup, records_newest_first: usize) -> EntryRef {
    let record = record::batches(&s.records)[records_newest_first]
        .path
        .clone();
    let row = s
        .find()
        .converted
        .into_iter()
        .find(|c| c.record == record)
        .unwrap();
    EntryRef {
        path: row.path,
        record: row.record,
        index: row.index,
    }
}

/// Undo on a row acts on that stick's entry, never the other stick's at the
/// same path (#1561): this stick's row is put back; the other stick's row
/// says its files are away and moves nothing.
#[cfg(windows)]
#[test]
fn undo_of_a_row_acts_on_its_own_sticks_entry() {
    let s = Setup::new("p47_run_two_sticks_undo");
    let a = two_sticks(&s);
    assert_eq!(s.find().converted.len(), 2);
    let undone = undo(
        &UndoWhich::Demos(vec![row_of(&s, 0)]),
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    assert!(undone.done.is_empty(), "{undone:?}");
    assert_eq!(std::fs::read(&a).unwrap(), recording(1));
    let undone = undo(
        &UndoWhich::Demos(vec![row_of(&s, 1)]),
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    assert_eq!(undone.done.len(), 1, "{undone:?}");
    assert_eq!(std::fs::read(&a).unwrap(), as_protocol_47(&recording(1)));
    assert_eq!(
        both_states(&s.records),
        (EntryState::Undone, EntryState::Converted)
    );
}

/// Forget on a row forgets that stick's entry only (#1561).
#[cfg(windows)]
#[test]
fn forget_of_a_row_forgets_only_its_own_sticks_entry() {
    let s = Setup::new("p47_run_two_sticks_forget");
    two_sticks(&s);
    assert_eq!(forget(&[row_of(&s, 0)], &s.records).unwrap(), 1);
    assert_eq!(
        both_states(&s.records),
        (EntryState::Converted, EntryState::Forgotten)
    );
    assert_eq!(s.find().converted.len(), 1);
}

/// A row listed before its entry changed (undone or forgotten elsewhere)
/// names nothing now, even with another entry at its path: said as not on
/// record, nothing moved.
#[cfg(windows)]
#[test]
fn a_stale_row_never_falls_back_to_another_entry() {
    let s = Setup::new("p47_run_two_sticks_stale_row");
    let a = two_sticks(&s);
    let other = row_of(&s, 0);
    forget(std::slice::from_ref(&other), &s.records).unwrap();
    let undone = undo(
        &UndoWhich::Demos(vec![other]),
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    assert!(undone.done.is_empty(), "{undone:?}");
    assert_eq!(
        undone.skipped[0].reason,
        crate::messages::protocol47::UNDO_NOT_ON_RECORD
    );
    assert_eq!(std::fs::read(&a).unwrap(), recording(1));
}

/// A record written before volumes or rows' entries were kept (no `volume`
/// field) still loads, lists and undoes from its row (#1561).
#[test]
fn a_record_from_before_still_undoes_from_its_row() {
    let s = Setup::new("p47_run_old_record");
    let a = s.old("a.dem", 1);
    convert_all(
        &picks(&[&a]),
        s.places(),
        7,
        &no_cancel(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let path = record::batches(&s.records)[0].path.clone();
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    json["entries"][0].as_object_mut().unwrap().remove("volume");
    std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    assert_eq!(record::batches(&s.records)[0].batch.entries[0].volume, None);
    let undone = undo(
        &UndoWhich::Demos(vec![row_of(&s, 0)]),
        s.places(),
        &no_cancel(),
        &mut |_, _, _, _| {},
    );
    assert_eq!(undone.done.len(), 1, "{undone:?}");
    assert_eq!(std::fs::read(&a).unwrap(), as_protocol_47(&recording(1)));
}
