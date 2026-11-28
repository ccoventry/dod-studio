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
            volume: None,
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

fn waiting_paths(done: &Recovered) -> Vec<PathBuf> {
    done.waiting.iter().map(|w| w.path.clone()).collect()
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
    assert_eq!(waiting_paths(&done), vec![c.path.clone()]);
    assert_eq!(done.waiting[0].why, m::AWAY_FOLDER_MISSING);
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
    let mut removed = sweep_part_files([dir.path()], &HashSet::new(), SystemTime::now()).removed;
    removed.sort();
    assert_eq!(removed, vec![old_part.clone(), old_aside.clone()]);
    assert!(fresh.exists() && own.exists() && other.exists());
}

/// An old part file `dir/name`, dated well past [`ORPHAN_PART_AGE`].
#[cfg(windows)]
fn old_part_file(dir: &Scratch, name: &str) -> PathBuf {
    use std::os::windows::fs::FileTimesExt;
    let path = dir.join(name);
    std::fs::write(&path, b"x").unwrap();
    let long_ago = SystemTime::now() - ORPHAN_PART_AGE - Duration::from_secs(60);
    let times = std::fs::FileTimes::new()
        .set_modified(long_ago)
        .set_created(long_ago);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(times)
        .unwrap();
    path
}

/// A part file a record names is recovery's: the sweep leaves it, however
/// old and whoever made it.
#[cfg(windows)]
#[test]
fn the_sweep_leaves_a_part_file_a_record_names() {
    let dir = Scratch::new("p47_recover_sweep_named");
    let named = old_part_file(&dir, "a.dem.999999-0.part");
    let orphan = old_part_file(&dir, "b.dem.999999-0.part");
    let names: HashSet<String> = std::iter::once(comparable_path(&named)).collect();
    let swept = sweep_part_files([dir.path()], &names, SystemTime::now());
    assert_eq!(swept.removed, vec![orphan]);
    assert_eq!(swept.left_for_recovery, vec![named.clone()]);
    assert!(named.exists());
}

/// A part file another program has open, or one whose process still runs
/// (pid 4 is Windows' System process, always running), is left.
#[cfg(windows)]
#[test]
fn the_sweep_spares_a_file_in_use_and_a_running_process() {
    let dir = Scratch::new("p47_recover_sweep_spares");
    let open = old_part_file(&dir, "a.dem.999999-0.part");
    let running = old_part_file(&dir, "b.dem.4-0.part");
    let held = std::fs::File::open(&open).unwrap();
    let swept = sweep_part_files([dir.path()], &HashSet::new(), SystemTime::now());
    assert!(swept.removed.is_empty(), "{swept:?}");
    drop(held);
    let swept = sweep_part_files([dir.path()], &HashSet::new(), SystemTime::now());
    assert_eq!(swept.removed, vec![open]);
    assert!(running.exists());
}

/// Only each demo's newest entry is acted on: an older batch still saying
/// "converting" for a demo a newer batch has converted is left alone, files
/// and record both.
#[test]
fn an_older_cut_short_entry_is_not_acted_on() {
    let c = Case::new("p47_recover_older");
    // The older batch: converting, with its part file named.
    c.record(EntryState::Converting);
    let mut newer = record::start_batch(&c.records, 2).unwrap();
    newer.batch.entries.push(ConvertEntry {
        path: c.path.clone(),
        kept: c.kept.clone(),
        size_bytes: c.new.len() as u64,
        hash: hash_text(&c.new),
        twin: None,
        part: None,
        aside: None,
        volume: None,
        state: EntryState::Converted,
    });
    record::save(&newer).unwrap();
    // The files as the newer batch left them, plus a file at the part name
    // the older one names.
    std::fs::write(&c.path, &c.new).unwrap();
    std::fs::write(&c.kept, &c.old).unwrap();
    std::fs::write(&c.part, b"not ours to touch").unwrap();
    let done = recover(&c.records);
    assert!(done.is_empty(), "{done:?}");
    assert!(c.part.exists());
    let older = record::batches(&c.records)
        .into_iter()
        .find(|b| b.path != newer.path)
        .unwrap();
    assert_eq!(older.batch.entries[0].state, EntryState::Converting);
}

/// Another stick at the same letter (or the demos at a drive root): the
/// folder is there and none of the entry's files is. That is away, not
/// "changed": the step waits, and finishes once the right drive is back.
#[test]
fn a_step_with_none_of_its_files_there_waits() {
    let c = Case::new("p47_recover_none_there");
    c.record(EntryState::Converting);
    let done = recover(&c.records);
    assert_eq!(waiting_paths(&done), vec![c.path.clone()]);
    assert_eq!(c.state(), EntryState::Converting);
    std::fs::write(&c.kept, &c.old).unwrap();
    std::fs::write(&c.part, &c.new).unwrap();
    recover(&c.records);
    assert_eq!(c.state(), EntryState::Converted);
}

/// A convert that adopted a twin and was cut short between the renames is
/// finished from the twin, which takes the demo's name.
#[test]
fn a_convert_cut_short_with_a_twin_is_finished_from_it() {
    let c = Case::new("p47_recover_twin");
    let twin = c.path.with_file_name("match_p48.dem");
    std::fs::write(&c.kept, &c.old).unwrap();
    std::fs::write(&twin, &c.new).unwrap();
    let mut file = record::start_batch(&c.records, 1).unwrap();
    file.batch.entries.push(ConvertEntry {
        path: c.path.clone(),
        kept: c.kept.clone(),
        size_bytes: c.new.len() as u64,
        hash: hash_text(&c.new),
        twin: Some(twin.clone()),
        part: None,
        aside: None,
        volume: None,
        state: EntryState::Converting,
    });
    record::save(&file).unwrap();
    let done = recover(&c.records);
    assert_eq!(done.converted, vec![c.path.clone()]);
    assert_eq!(c.read(&c.path), Some(c.new.clone()));
    assert!(!twin.exists());
    assert_eq!(c.state(), EntryState::Converted);
}

/// A file another program holds open waits, with the reason, and the step
/// is finished once it is free.
#[cfg(windows)]
#[test]
fn a_step_with_a_file_in_use_waits_and_says_why() {
    let c = Case::new("p47_recover_in_use");
    std::fs::write(&c.kept, &c.old).unwrap();
    std::fs::write(&c.part, &c.new).unwrap();
    c.record(EntryState::Converting);
    let held = std::fs::File::open(&c.part).unwrap();
    let done = recover(&c.records);
    drop(held);
    assert_eq!(waiting_paths(&done), vec![c.path.clone()]);
    assert!(
        done.waiting[0].why.contains("could not be moved"),
        "{:?}",
        done.waiting
    );
    assert_eq!(c.state(), EntryState::Converting);
    recover(&c.records);
    assert_eq!(c.state(), EntryState::Converted);
}
