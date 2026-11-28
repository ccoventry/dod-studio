use super::*;
use crate::patch::protocol47::tests_support::as_protocol_47;
use crate::patch::protocol47_files::swap::hash_text;
use crate::test_support::Scratch;

fn p48() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    ))
    .unwrap()
}

/// A demo folder and record folder, and one entry's names, with nothing
/// written yet.
struct Case {
    _dir: Scratch,
    records: PathBuf,
    path: PathBuf,
    kept: PathBuf,
    part: PathBuf,
    aside: PathBuf,
    old: Vec<u8>,
    new: Vec<u8>,
}

impl Case {
    fn new(tag: &str) -> Self {
        let dir = Scratch::new(tag);
        let demos = dir.join("dod");
        std::fs::create_dir_all(&demos).unwrap();
        let new = p48();
        Self {
            records: dir.join("records"),
            path: demos.join("match.dem"),
            kept: demos.join("match_p47.dem"),
            part: demos.join("match.dem.1-0.part"),
            aside: demos.join("match.dem.1-0.undo.part"),
            old: as_protocol_47(&new),
            new,
            _dir: dir,
        }
    }

    /// Records the entry in `state` with the part or aside name it uses.
    fn record(&self, state: EntryState) {
        let mut file = record::start_batch(&self.records, 1).unwrap();
        file.batch.entries.push(ConvertEntry {
            path: self.path.clone(),
            kept: self.kept.clone(),
            size_bytes: self.new.len() as u64,
            hash: hash_text(&self.new),
            twin: None,
            part: (state == EntryState::Converting).then(|| self.part.clone()),
            aside: (state == EntryState::Undoing).then(|| self.aside.clone()),
            state,
        });
        record::save(&file).unwrap();
    }

    fn state(&self) -> EntryState {
        record::batches(&self.records)[0].batch.entries[0].state
    }

    fn read(&self, path: &Path) -> Option<Vec<u8>> {
        std::fs::read(path).ok()
    }
}

#[test]
fn a_convert_cut_before_the_first_rename_is_rolled_back_and_its_part_removed() {
    let c = Case::new("p47_recover_none_moved");
    std::fs::write(&c.path, &c.old).unwrap();
    std::fs::write(&c.part, &c.new).unwrap();
    c.record(EntryState::Converting);
    let done = recover(&c.records);
    assert_eq!(done.put_back, vec![c.path.clone()]);
    assert_eq!(done.removed, vec![c.part.clone()]);
    assert_eq!(c.state(), EntryState::RolledBack);
    assert_eq!(c.read(&c.path), Some(c.old.clone()));
    assert!(!c.part.exists());
}

#[test]
fn a_convert_cut_between_the_renames_is_finished_from_its_part_file() {
    let c = Case::new("p47_recover_between");
    std::fs::write(&c.kept, &c.old).unwrap();
    std::fs::write(&c.part, &c.new).unwrap();
    c.record(EntryState::Converting);
    let done = recover(&c.records);
    assert_eq!(done.converted, vec![c.path.clone()]);
    assert_eq!(c.state(), EntryState::Converted);
    assert_eq!(c.read(&c.path), Some(c.new.clone()));
    assert_eq!(c.read(&c.kept), Some(c.old.clone()));
    assert!(!c.part.exists());
    // Recorded as converted now, it is on offer for Undo.
    assert_eq!(record::undoable_entries(&c.records).len(), 1);
}

#[test]
fn a_convert_cut_between_the_renames_with_no_part_file_puts_the_original_back() {
    let c = Case::new("p47_recover_between_no_part");
    std::fs::write(&c.kept, &c.old).unwrap();
    c.record(EntryState::Converting);
    recover(&c.records);
    assert_eq!(c.state(), EntryState::RolledBack);
    assert_eq!(c.read(&c.path), Some(c.old.clone()));
    assert!(!c.kept.exists());
}

#[test]
fn renames_done_but_the_record_not_saved_is_recorded_converted() {
    let c = Case::new("p47_recover_unsaved");
    std::fs::write(&c.kept, &c.old).unwrap();
    std::fs::write(&c.path, &c.new).unwrap();
    c.record(EntryState::Converting);
    recover(&c.records);
    assert_eq!(c.state(), EntryState::Converted);
    assert_eq!(c.read(&c.path), Some(c.new.clone()));
}

#[test]
fn a_step_whose_folder_is_away_waits_on_record() {
    let c = Case::new("p47_recover_away");
    std::fs::write(&c.kept, &c.old).unwrap();
    std::fs::write(&c.part, &c.new).unwrap();
    c.record(EntryState::Converting);
    let folder = c.path.parent().unwrap().to_path_buf();
    let away = folder.with_file_name("away");
    std::fs::rename(&folder, &away).unwrap();
    let done = recover(&c.records);
    assert_eq!(done.waiting, vec![c.path.clone()]);
    assert_eq!(c.state(), EntryState::Converting);
    std::fs::rename(&away, &folder).unwrap();
    recover(&c.records);
    assert_eq!(c.state(), EntryState::Converted);
}

#[test]
fn a_convert_whose_files_changed_since_is_left_alone() {
    let c = Case::new("p47_recover_changed");
    std::fs::write(&c.path, b"someone else's file").unwrap();
    c.record(EntryState::Converting);
    let done = recover(&c.records);
    assert_eq!(done.changed, vec![c.path.clone()]);
    assert_eq!(c.state(), EntryState::ChangedSince);
    assert_eq!(c.read(&c.path), Some(b"someone else's file".to_vec()));
}

#[test]
fn an_undo_cut_after_the_converted_demo_moved_aside_is_finished() {
    let c = Case::new("p47_recover_undo_between");
    std::fs::write(&c.kept, &c.old).unwrap();
    std::fs::write(&c.aside, &c.new).unwrap();
    c.record(EntryState::Undoing);
    let done = recover(&c.records);
    assert_eq!(done.put_back, vec![c.path.clone()]);
    assert_eq!(c.state(), EntryState::Undone);
    assert_eq!(c.read(&c.path), Some(c.old.clone()));
    assert!(!c.kept.exists() && !c.aside.exists());
}

#[test]
fn an_undo_cut_before_its_clean_up_removes_the_aside_file() {
    let c = Case::new("p47_recover_undo_cleanup");
    std::fs::write(&c.path, &c.old).unwrap();
    std::fs::write(&c.aside, &c.new).unwrap();
    c.record(EntryState::Undoing);
    recover(&c.records);
    assert_eq!(c.state(), EntryState::Undone);
    assert!(!c.aside.exists());
    assert_eq!(c.read(&c.path), Some(c.old.clone()));
}

#[test]
fn an_undo_cut_before_anything_moved_is_converted_again() {
    let c = Case::new("p47_recover_undo_none");
    std::fs::write(&c.path, &c.new).unwrap();
    std::fs::write(&c.kept, &c.old).unwrap();
    c.record(EntryState::Undoing);
    recover(&c.records);
    assert_eq!(c.state(), EntryState::Converted);
    assert_eq!(c.read(&c.path), Some(c.new.clone()));
}

#[test]
fn only_studios_own_part_file_names_are_recognised() {
    assert_eq!(part_file_pid("match.dem.123-0.part"), Some(123));
    assert_eq!(part_file_pid("Match.DEM.7-12.undo.part"), Some(7));
    assert_eq!(part_file_pid("match.dem.part"), None);
    assert_eq!(part_file_pid("match.bsp.1-0.part"), None);
    assert_eq!(part_file_pid(".dem.1-0.part"), None);
    assert_eq!(part_file_pid("match.dem.x-0.part"), None);
    assert_eq!(part_file_pid("notes.txt"), None);
}

/// Only old part files of a process that is gone are removed (pid 999999 is
/// never a Windows pid: those are multiples of 4). One made just now stays
/// even when it is dated years back, as a conversion dates its part file
/// like the demo; so do this process's own and anything else.
#[cfg(windows)]
#[test]
fn the_sweep_removes_only_old_part_files_of_other_processes() {
    use std::os::windows::fs::FileTimesExt;
    let dir = Scratch::new("p47_recover_sweep");
    let old_part = dir.join("a.dem.999999-0.part");
    let old_aside = dir.join("a.dem.999999-1.undo.part");
    let fresh = dir.join("b.dem.999999-0.part");
    let own = dir.join(format!("c.dem.{}-0.part", std::process::id()));
    let other = dir.join("notes.part");
    for p in [&old_part, &old_aside, &fresh, &own, &other] {
        std::fs::write(p, b"x").unwrap();
    }
    let long_ago = SystemTime::now() - ORPHAN_PART_AGE - Duration::from_secs(60);
    let open = |p: &Path| std::fs::File::options().write(true).open(p).unwrap();
    for p in [&old_part, &old_aside, &own, &other] {
        let times = std::fs::FileTimes::new()
            .set_modified(long_ago)
            .set_created(long_ago);
        open(p).set_times(times).unwrap();
    }
    // Written just now, dated like a demo from 2004.
    open(&fresh).set_modified(long_ago).unwrap();
    let mut removed = sweep_part_files([dir.path()], SystemTime::now());
    removed.sort();
    assert_eq!(removed, vec![old_part.clone(), old_aside.clone()]);
    assert!(fresh.exists() && own.exists() && other.exists());
}
