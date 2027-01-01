use super::*;
use crate::patch::protocol47_files::record::{ConvertEntry, EntryState, start_batch};
use crate::patch::protocol47_files::swap::hash_text;
use crate::test_support::Scratch;

fn entry(path: &Path, state: EntryState) -> ConvertEntry {
    ConvertEntry {
        path: path.to_path_buf(),
        kept: path.with_extension("kept"),
        size_bytes: 1,
        hash: "00".into(),
        twin: None,
        part: None,
        aside: None,
        volume: None,
        state,
    }
}

/// An entry whose converted demo is `bytes`.
fn placed(path: &Path, bytes: &[u8]) -> ConvertEntry {
    ConvertEntry {
        size_bytes: bytes.len() as u64,
        hash: hash_text(bytes),
        ..entry(path, EntryState::Converted)
    }
}

/// The files moved, so the records follow: prepared and committed at once.
fn follow_rename(
    dir: &Path,
    moves: &[(PathBuf, PathBuf)],
    volume: Option<u32>,
) -> Result<usize, FollowError> {
    prepare_follow(dir, moves, volume)?.commit()
}

fn paths_in(file: &BatchFile) -> Vec<PathBuf> {
    read(&file.path)
        .unwrap()
        .batch
        .entries
        .into_iter()
        .map(|e| e.path)
        .collect()
}

/// Rename Demos moves an entry's demo and kept original to their new
/// names, in every record naming them.
#[test]
fn a_rename_is_followed_by_every_record() {
    let dir = Scratch::new("p47_follow_every");
    let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
    let mut old = start_batch(dir.path(), 1).unwrap();
    old.batch.entries.push(entry(&a, EntryState::Undone));
    save(&old).unwrap();
    let mut new = start_batch(dir.path(), 2).unwrap();
    new.batch.entries.push(entry(&a, EntryState::Converted));
    new.batch
        .entries
        .push(entry(&dir.join("other.dem"), EntryState::Converted));
    save(&new).unwrap();
    let kept = a.with_extension("kept");
    let moves = [(a.clone(), b.clone()), (kept, dir.join("b_p47.dem"))];
    assert_eq!(follow_rename(dir.path(), &moves, None).unwrap(), 2);
    let got = read(&new.path).unwrap();
    assert_eq!(got.batch.entries[0].path, b);
    assert_eq!(got.batch.entries[0].kept, dir.join("b_p47.dem"));
    assert_eq!(got.batch.entries[1].path, dir.join("other.dem"));
    assert_eq!(read(&old.path).unwrap().batch.entries[0].path, b);
    assert!(!follow_tmp_path(&new.path).exists());
}

/// A rename no record names writes nothing.
#[test]
fn a_rename_no_record_names_writes_nothing() {
    let dir = Scratch::new("p47_follow_none");
    let none = [(dir.join("x.dem"), dir.join("y.dem"))];
    assert_eq!(follow_rename(dir.path(), &none, None).unwrap(), 0);
}

/// The records follow a rename whole or not at all: one that can't be
/// written leaves every record as it was.
#[test]
fn a_rename_is_followed_by_every_record_or_none() {
    let dir = Scratch::new("p47_follow_all_or_none");
    let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
    let mut old = start_batch(dir.path(), 1).unwrap();
    old.batch.entries.push(entry(&a, EntryState::Undone));
    save(&old).unwrap();
    let mut new = start_batch(dir.path(), 2).unwrap();
    new.batch.entries.push(entry(&a, EntryState::Converted));
    save(&new).unwrap();
    // The older record (renamed in last) can't be replaced.
    let readonly = |on: bool| {
        let mut perms = std::fs::metadata(&old.path).unwrap().permissions();
        perms.set_readonly(on);
        std::fs::set_permissions(&old.path, perms).unwrap();
    };
    readonly(true);
    let result = follow_rename(dir.path(), &[(a.clone(), b.clone())], None);
    readonly(false);
    assert!(matches!(result, Err(FollowError::Io(_))), "{result:?}");
    assert_eq!(read(&new.path).unwrap().batch.entries[0].path, a);
    assert_eq!(read(&old.path).unwrap().batch.entries[0].path, a);
    // The one that could not be renamed in stays until the caller has put
    // the files back (R1): it is judged by where they are if that is cut off.
    assert!(!follow_tmp_path(&new.path).exists() && follow_tmp_path(&old.path).exists());
}

/// A rename onto a name a live entry not being moved holds (a converted
/// demo renamed away outside Studio) is refused: one would hide the
/// other.
#[test]
fn a_rename_onto_a_live_entrys_name_is_refused() {
    let dir = Scratch::new("p47_follow_taken");
    let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
    let mut file = start_batch(dir.path(), 1).unwrap();
    file.batch.entries.push(entry(&b, EntryState::Converted));
    file.batch.entries.push(entry(&a, EntryState::Converted));
    save(&file).unwrap();
    let result = follow_rename(dir.path(), &[(a.clone(), b.clone())], None);
    assert!(
        matches!(result, Err(FollowError::Taken(ref p)) if *p == b),
        "{result:?}"
    );
    assert_eq!(read(&file.path).unwrap().batch.entries[1].path, a);
}

/// History at the name a rename takes is no reason to refuse it.
#[test]
fn a_rename_onto_an_undone_entrys_name_is_followed() {
    let dir = Scratch::new("p47_follow_taken_history");
    let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
    let mut file = start_batch(dir.path(), 1).unwrap();
    file.batch.entries.push(entry(&b, EntryState::Undone));
    file.batch.entries.push(entry(&a, EntryState::Converted));
    save(&file).unwrap();
    assert_eq!(follow_rename(dir.path(), &[(a, b)], None).unwrap(), 1);
}

/// The entries of one path on three volumes (1, 2 and none recorded), the
/// demo on disk at `a`, so that a rename of it can say whose it is.
fn three_sticks(dir: &Scratch, bytes: &[u8]) -> BatchFile {
    let a = dir.join("a.dem");
    let mut file = start_batch(dir.path(), 1).unwrap();
    for volume in [Some(1), Some(2), None] {
        let mut e = entry(&a, EntryState::Converted);
        e.volume = volume;
        file.batch.entries.push(e);
    }
    save(&file).unwrap();
    std::fs::write(&a, bytes).unwrap();
    file
}

/// A rename on one volume moves that volume's entry (and one whose
/// volume is not known) and leaves another volume's entry for the same
/// path alone (#1561).
#[test]
fn a_rename_is_followed_only_on_its_own_volume() {
    let dir = Scratch::new("p47_follow_volume");
    let file = three_sticks(&dir, b"this stick's converted demo");
    let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
    assert_eq!(
        follow_rename(dir.path(), &[(a.clone(), b.clone())], Some(1)).unwrap(),
        2
    );
    assert_eq!(paths_in(&file), vec![b.clone(), a, b]);
}

/// The files being moved are another volume's own (a library copied to a
/// new drive, its serial not adopted yet): that entry follows.
#[test]
fn a_rename_follows_another_volumes_entry_whose_files_these_are() {
    let dir = Scratch::new("p47_follow_volume_own_files");
    let bytes = b"volume 2's converted demo";
    let mut file = three_sticks(&dir, bytes);
    file.batch.entries[1].size_bytes = bytes.len() as u64;
    file.batch.entries[1].hash = hash_text(bytes);
    save(&file).unwrap();
    let (a, c) = (dir.join("a.dem"), dir.join("c.dem"));
    assert_eq!(
        follow_rename(dir.path(), &[(a.clone(), c.clone())], Some(1)).unwrap(),
        3
    );
    assert_eq!(paths_in(&file), vec![c.clone(), c.clone(), c]);
}

/// With no readable serial, an entry with none recorded follows and one
/// with a volume does not: no serial means no proof it is this stick.
#[test]
fn a_rename_without_a_readable_serial_leaves_entries_of_a_known_volume_alone() {
    let dir = Scratch::new("p47_follow_no_serial");
    let file = three_sticks(&dir, b"a stick's converted demo");
    let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
    assert_eq!(
        follow_rename(dir.path(), &[(a.clone(), b.clone())], None).unwrap(),
        1
    );
    assert_eq!(paths_in(&file), vec![a.clone(), a, b]);
}

/// With no readable serial, an entry with a volume whose files these are
/// follows.
#[test]
fn a_rename_without_a_readable_serial_follows_an_entry_whose_files_these_are() {
    let dir = Scratch::new("p47_follow_no_serial_own");
    let bytes = b"volume 1's converted demo";
    let mut file = three_sticks(&dir, bytes);
    file.batch.entries[0].size_bytes = bytes.len() as u64;
    file.batch.entries[0].hash = hash_text(bytes);
    save(&file).unwrap();
    let (a, c) = (dir.join("a.dem"), dir.join("c.dem"));
    assert_eq!(
        follow_rename(dir.path(), &[(a.clone(), c.clone())], None).unwrap(),
        2
    );
    assert_eq!(paths_in(&file), vec![c.clone(), a, c]);
}

/// With no readable serial, a demo that can't be read now is neither this
/// stick's nor another's: the follow is refused to be tried again, and
/// nothing is written (#1561).
#[cfg(windows)]
#[test]
fn a_rename_without_a_readable_serial_waits_for_a_demo_that_cannot_be_read() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("p47_follow_unreadable");
    let bytes = b"volume 1's converted demo";
    let mut file = three_sticks(&dir, bytes);
    file.batch.entries[0].size_bytes = bytes.len() as u64;
    file.batch.entries[0].hash = hash_text(bytes);
    save(&file).unwrap();
    let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
    // Open with no sharing: its size is readable, its bytes are not.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&a)
        .unwrap();
    let result = follow_rename(dir.path(), &[(a.clone(), b.clone())], None);
    assert!(
        matches!(result, Err(FollowError::Unreadable(_))),
        "{result:?}"
    );
    assert_eq!(paths_in(&file), vec![a.clone(), a.clone(), a.clone()]);
    drop(held);
    assert_eq!(follow_rename(dir.path(), &[(a, b)], None).unwrap(), 2);
}

/// Rename's Undo goes back onto the name another stick's entry carries
/// when that entry's files are not there, whether the serial can be read
/// or not: it is another stick's, not another converted demo here (#1561).
#[test]
fn a_rename_goes_back_onto_a_name_another_sticks_entry_holds() {
    for volume in [None, Some(1)] {
        let dir = Scratch::new("p47_follow_back_taken");
        let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
        let mut file = start_batch(dir.path(), 1).unwrap();
        // This stick's demo at b (volume not recorded), another stick's at a.
        file.batch.entries.push(entry(&b, EntryState::Converted));
        let mut other = entry(&a, EntryState::Converted);
        other.volume = Some(7);
        file.batch.entries.push(other);
        save(&file).unwrap();
        std::fs::write(&b, b"x").unwrap();
        let moved = follow_rename(dir.path(), &[(b.clone(), a.clone())], volume);
        assert_eq!(moved.unwrap(), 1, "serial {volume:?}");
        assert_eq!(paths_in(&file), vec![a.clone(), a.clone()]);
    }
}

/// Another stick's entry whose files ARE at the name still takes it.
#[test]
fn a_rename_onto_a_name_another_sticks_files_are_at_is_refused() {
    let dir = Scratch::new("p47_follow_back_taken_files");
    let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
    let bytes = b"another stick's converted demo";
    let mut file = start_batch(dir.path(), 1).unwrap();
    file.batch.entries.push(entry(&b, EntryState::Converted));
    let mut other = placed(&a, bytes);
    other.volume = Some(7);
    file.batch.entries.push(other);
    save(&file).unwrap();
    std::fs::write(&a, bytes).unwrap();
    let result = follow_rename(dir.path(), &[(b, a.clone())], None);
    assert!(
        matches!(result, Err(FollowError::Taken(ref p)) if *p == a),
        "{result:?}"
    );
}

/// The record is written to its temporary file before the files move, and
/// only renamed in after; cancelling leaves it as it was.
#[test]
fn the_record_is_written_before_the_files_move_and_renamed_in_after() {
    let dir = Scratch::new("p47_follow_intent");
    let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
    let mut file = start_batch(dir.path(), 1).unwrap();
    file.batch.entries.push(entry(&a, EntryState::Converted));
    save(&file).unwrap();
    let moves = [(a.clone(), b.clone())];
    let prepared = prepare_follow(dir.path(), &moves, None).unwrap();
    assert!(follow_tmp_path(&file.path).exists());
    assert_eq!(paths_in(&file), vec![a.clone()]);
    prepared.cancel();
    assert!(!follow_tmp_path(&file.path).exists());
    let prepared = prepare_follow(dir.path(), &moves, None).unwrap();
    assert_eq!(prepared.commit().unwrap(), 1);
    assert_eq!(paths_in(&file), vec![b]);
    assert!(!follow_tmp_path(&file.path).exists());
}

// ---- recovery of a half-done rename ----

/// The pid of a Studio that is not running.
const DEAD: u32 = 4_294_000_001;

/// A record with one converted demo `a.dem` whose temporary record, written
/// by a Studio that was cut off, says it was being renamed to `b.dem`.
struct Half {
    dir: Scratch,
    record: BatchFile,
    tmp: PathBuf,
    a: PathBuf,
    b: PathBuf,
    bytes: &'static [u8],
}

impl Half {
    fn new(name: &str) -> Self {
        let dir = Scratch::new(name);
        let bytes: &'static [u8] = b"a converted demo";
        let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
        let mut record = start_batch(dir.path(), 1).unwrap();
        record.batch.entries.push(placed(&a, bytes));
        save(&record).unwrap();
        let mut planned = record.clone();
        planned.batch.entries[0].path = b.clone();
        let tmp = dir.join(format!("convert_1_000.json.{DEAD}.follow.tmp"));
        std::fs::write(&tmp, serde_json::to_vec_pretty(&planned.batch).unwrap()).unwrap();
        Self {
            dir,
            record,
            tmp,
            a,
            b,
            bytes,
        }
    }

    fn recover(&self) -> Vec<FollowOutcome> {
        recover_follow_tmps(self.dir.path(), &|_| false)
    }

    fn path_in_record(&self) -> PathBuf {
        paths_in(&self.record).remove(0)
    }
}

/// The files at the new names, the Studio gone: the record follows and the
/// temporary record goes.
#[test]
fn a_half_done_rename_is_finished_when_the_files_are_at_the_new_names() {
    let h = Half::new("p47_half_finished");
    std::fs::write(&h.b, h.bytes).unwrap();
    let got = h.recover();
    assert_eq!(got.len(), 1);
    assert_eq!(
        got[0].kind,
        FollowKind::Finished(vec![(h.a.clone(), h.b.clone())])
    );
    assert_eq!(h.path_in_record(), h.b);
    assert!(!h.tmp.exists());
}

/// The files never moved: nothing to finish, the temporary record goes.
#[test]
fn a_half_done_rename_is_dropped_when_the_files_are_back_at_the_old_names() {
    let h = Half::new("p47_half_dropped");
    std::fs::write(&h.a, h.bytes).unwrap();
    let got = h.recover();
    assert!(matches!(got[0].kind, FollowKind::Dropped(_)), "{got:?}");
    assert_eq!(h.path_in_record(), h.a);
    assert!(!h.tmp.exists());
}

/// A file at both names (a copy) is left alone: neither is decided.
#[test]
fn a_half_done_rename_is_dropped_when_a_file_is_at_both_names() {
    let h = Half::new("p47_half_both");
    std::fs::write(&h.a, h.bytes).unwrap();
    std::fs::write(&h.b, h.bytes).unwrap();
    assert!(matches!(h.recover()[0].kind, FollowKind::Dropped(_)));
    assert_eq!(h.path_in_record(), h.a);
}

/// A different file at the new name is not Studio's: not finished.
#[test]
fn a_half_done_rename_is_dropped_when_another_file_is_at_the_new_name() {
    let h = Half::new("p47_half_other_file");
    std::fs::write(&h.b, b"another file entirely").unwrap();
    assert!(matches!(h.recover()[0].kind, FollowKind::Dropped(_)));
    assert_eq!(h.path_in_record(), h.a);
}

/// The demo moved and its kept original did not: the entry takes the names
/// its files are at.
#[test]
fn a_half_done_rename_cut_off_between_the_demo_and_its_kept_original_follows_the_demo() {
    let h = Half::new("p47_half_between");
    // The temporary record also names a new kept name; only the demo moved.
    let mut planned = h.record.clone();
    planned.batch.entries[0].path = h.b.clone();
    planned.batch.entries[0].kept = h.dir.join("b_p47.dem");
    std::fs::write(&h.tmp, serde_json::to_vec_pretty(&planned.batch).unwrap()).unwrap();
    std::fs::write(&h.b, h.bytes).unwrap();
    std::fs::write(h.a.with_extension("kept"), b"the original").unwrap();
    let got = h.recover();
    assert_eq!(
        got[0].kind,
        FollowKind::Finished(vec![(h.a.clone(), h.b.clone())])
    );
    let entry = read(&h.record.path).unwrap().batch.entries.remove(0);
    assert_eq!(entry.path, h.b);
    assert_eq!(entry.kept, h.a.with_extension("kept"));
}

/// The drive is away: the temporary record waits, and finishes once the
/// drive and files are back.
#[test]
fn a_half_done_rename_waits_while_its_drive_is_away() {
    let dir = Scratch::new("p47_half_away");
    let bytes: &[u8] = b"a converted demo";
    let folder = dir.join("stick");
    let (a, b) = (folder.join("a.dem"), folder.join("b.dem"));
    let mut record = start_batch(dir.path(), 1).unwrap();
    record.batch.entries.push(placed(&a, bytes));
    save(&record).unwrap();
    let mut planned = record.clone();
    planned.batch.entries[0].path = b.clone();
    let tmp = dir.join(format!("convert_1_000.json.{DEAD}.follow.tmp"));
    std::fs::write(&tmp, serde_json::to_vec_pretty(&planned.batch).unwrap()).unwrap();
    for _ in 0..2 {
        let got = recover_follow_tmps(dir.path(), &|_| false);
        assert!(matches!(got[0].kind, FollowKind::Waiting(_)), "{got:?}");
        assert!(tmp.exists());
        assert_eq!(paths_in(&record), vec![a.clone()]);
    }
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(&b, bytes).unwrap();
    let got = recover_follow_tmps(dir.path(), &|_| false);
    assert!(matches!(got[0].kind, FollowKind::Finished(_)), "{got:?}");
    assert_eq!(paths_in(&record), vec![b]);
    assert!(!tmp.exists());
}

/// The demo at the new name can't be read now (another program has it
/// open): the temporary record waits.
#[cfg(windows)]
#[test]
fn a_half_done_rename_waits_while_its_demo_cannot_be_read() {
    use std::os::windows::fs::OpenOptionsExt;
    let h = Half::new("p47_half_in_use");
    std::fs::write(&h.b, h.bytes).unwrap();
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&h.b)
        .unwrap();
    assert!(matches!(h.recover()[0].kind, FollowKind::Waiting(_)));
    assert!(h.tmp.exists());
    assert_eq!(h.path_in_record(), h.a);
    drop(held);
    assert!(matches!(h.recover()[0].kind, FollowKind::Finished(_)));
}

/// The record can't be saved now (another program holds it): the temporary
/// record waits.
#[test]
fn a_half_done_rename_waits_while_its_record_cannot_be_saved() {
    let h = Half::new("p47_half_record_open");
    std::fs::write(&h.b, h.bytes).unwrap();
    let readonly = |on: bool| {
        let mut perms = std::fs::metadata(&h.record.path).unwrap().permissions();
        perms.set_readonly(on);
        std::fs::set_permissions(&h.record.path, perms).unwrap();
    };
    readonly(true);
    let got = h.recover();
    readonly(false);
    assert!(matches!(got[0].kind, FollowKind::Waiting(_)), "{got:?}");
    assert!(h.tmp.exists());
    assert_eq!(h.path_in_record(), h.a);
    assert!(matches!(h.recover()[0].kind, FollowKind::Finished(_)));
}

/// A Studio still running is not interrupted: its temporary record stays.
#[test]
fn a_half_done_renames_record_of_a_running_studio_is_left_alone() {
    let h = Half::new("p47_half_running");
    std::fs::write(&h.b, h.bytes).unwrap();
    let got = recover_follow_tmps(h.dir.path(), &|pid| pid == DEAD);
    assert!(got.is_empty());
    assert!(h.tmp.exists());
    assert_eq!(h.path_in_record(), h.a);
}

/// This process's own temporary record is never judged: its writer is
/// still working.
#[test]
fn a_half_done_renames_record_of_this_process_is_left_alone() {
    let h = Half::new("p47_half_own");
    std::fs::write(&h.b, h.bytes).unwrap();
    let own = h.dir.join(format!(
        "convert_1_000.json.{}.follow.tmp",
        std::process::id()
    ));
    std::fs::rename(&h.tmp, &own).unwrap();
    assert!(h.recover().is_empty());
    assert!(own.exists());
    assert_eq!(h.path_in_record(), h.a);
}

/// Only a `.follow.tmp` is a half-done rename: a plain temporary record
/// with the same content is never renamed in.
#[test]
fn a_plain_temporary_record_is_not_a_half_done_rename() {
    let h = Half::new("p47_half_plain_tmp");
    std::fs::write(&h.b, h.bytes).unwrap();
    let plain = h.dir.join(format!("convert_1_000.json.{DEAD}.tmp"));
    std::fs::rename(&h.tmp, &plain).unwrap();
    assert!(h.recover().is_empty());
    assert!(plain.exists());
    assert_eq!(h.path_in_record(), h.a);
}

/// A temporary record that names nothing the record doesn't is dropped,
/// never reported as finished.
#[test]
fn a_temporary_record_identical_to_its_record_is_dropped() {
    let h = Half::new("p47_half_identical");
    std::fs::write(&h.b, h.bytes).unwrap();
    std::fs::write(&h.tmp, serde_json::to_vec_pretty(&h.record.batch).unwrap()).unwrap();
    assert!(matches!(h.recover()[0].kind, FollowKind::Dropped(_)));
    assert_eq!(h.path_in_record(), h.a);
}

/// A temporary record of another batch (another creation time, another
/// number of entries) is not this record's.
#[test]
fn a_temporary_record_of_another_batch_is_dropped() {
    for other in ["time", "entries"] {
        let h = Half::new("p47_half_other_batch");
        std::fs::write(&h.b, h.bytes).unwrap();
        let mut planned = h.record.clone();
        planned.batch.entries[0].path = h.b.clone();
        match other {
            "time" => planned.batch.created_unix_secs += 1,
            _ => planned
                .batch
                .entries
                .push(entry(&h.dir.join("z.dem"), EntryState::Converted)),
        }
        std::fs::write(&h.tmp, serde_json::to_vec_pretty(&planned.batch).unwrap()).unwrap();
        assert!(
            matches!(h.recover()[0].kind, FollowKind::Dropped(_)),
            "{other}"
        );
        assert_eq!(h.path_in_record(), h.a, "{other}");
    }
}

/// An entry that changed since (undone, forgotten) is not given back its
/// old paths' successors: its state is not what the temporary record saw.
#[test]
fn a_half_done_rename_is_dropped_when_the_entry_changed_since() {
    let h = Half::new("p47_half_changed");
    std::fs::write(&h.b, h.bytes).unwrap();
    let mut file = read(&h.record.path).unwrap();
    file.batch.entries[0].state = EntryState::Forgotten;
    save(&file).unwrap();
    assert!(matches!(h.recover()[0].kind, FollowKind::Dropped(_)));
    assert_eq!(h.path_in_record(), h.a);
}

/// Only the renamed entry's paths are written: another entry changed in
/// the record since stays as it is now.
#[test]
fn a_finished_half_done_rename_keeps_the_records_other_changes() {
    let h = Half::new("p47_half_keeps");
    std::fs::write(&h.b, h.bytes).unwrap();
    let z = h.dir.join("z.dem");
    let mut file = read(&h.record.path).unwrap();
    file.batch.entries.push(entry(&z, EntryState::Converted));
    // The temporary record saw z converted; since, z was forgotten, and a
    // later batch's tmp must not bring it back.
    let mut planned = file.clone();
    planned.batch.entries[0].path = h.b.clone();
    std::fs::write(&h.tmp, serde_json::to_vec_pretty(&planned.batch).unwrap()).unwrap();
    file.batch.entries[1].state = EntryState::Forgotten;
    save(&file).unwrap();
    assert!(matches!(h.recover()[0].kind, FollowKind::Finished(_)));
    let got = read(&h.record.path).unwrap().batch.entries;
    assert_eq!(got[0].path, h.b);
    assert_eq!(got[1].state, EntryState::Forgotten);
}

/// Start-up recovery runs it: a planted temporary record is finished and
/// removed by `put_right`.
#[test]
fn start_up_recovery_finishes_a_half_done_rename() {
    let h = Half::new("p47_half_put_right");
    std::fs::write(&h.b, h.bytes).unwrap();
    let lock = super::super::lock::try_hold(h.dir.path()).unwrap();
    super::super::put_right(h.dir.path(), &lock);
    assert_eq!(h.path_in_record(), h.b);
    assert!(!h.tmp.exists());
}

/// And it leaves one that waits where it is.
#[test]
fn start_up_recovery_leaves_a_waiting_half_done_rename_for_next_time() {
    let h = Half::new("p47_half_put_right_waits");
    // The demos' folder is not there (a drive unplugged).
    let away = h.dir.join("stick");
    let mut file = read(&h.record.path).unwrap();
    file.batch.entries[0].path = away.join("a.dem");
    save(&file).unwrap();
    let mut planned = file.clone();
    planned.batch.entries[0].path = away.join("b.dem");
    std::fs::write(&h.tmp, serde_json::to_vec_pretty(&planned.batch).unwrap()).unwrap();
    let lock = super::super::lock::try_hold(h.dir.path()).unwrap();
    super::super::put_right(h.dir.path(), &lock);
    assert!(h.tmp.exists());
}

/// The demo and its kept original both moved: the entry takes both names.
#[test]
fn a_half_done_rename_finished_follows_the_kept_original_too() {
    let h = Half::new("p47_half_kept_too");
    let new_kept = h.dir.join("b_p47.dem");
    let mut planned = h.record.clone();
    planned.batch.entries[0].path = h.b.clone();
    planned.batch.entries[0].kept = new_kept.clone();
    std::fs::write(&h.tmp, serde_json::to_vec_pretty(&planned.batch).unwrap()).unwrap();
    std::fs::write(&h.b, h.bytes).unwrap();
    std::fs::write(&new_kept, b"the original").unwrap();
    let got = h.recover();
    assert_eq!(
        got[0].kind,
        FollowKind::Finished(vec![
            (h.a.clone(), h.b.clone()),
            (h.a.with_extension("kept"), new_kept.clone())
        ])
    );
    let entry = read(&h.record.path).unwrap().batch.entries.remove(0);
    assert_eq!((entry.path, entry.kept), (h.b.clone(), new_kept));
}

/// A drive that answers a name with an error (here a name no drive takes)
/// says nothing about where the file is: wait, never drop the rename.
#[test]
fn a_half_done_rename_waits_when_a_name_cannot_be_looked_up() {
    let h = Half::new("p47_half_unsure");
    let mut planned = h.record.clone();
    planned.batch.entries[0].path = h.dir.join("b\0.dem");
    std::fs::write(&h.tmp, serde_json::to_vec_pretty(&planned.batch).unwrap()).unwrap();
    let got = h.recover();
    assert!(
        matches!(got[0].kind, FollowKind::Waiting(_)),
        "{:?}",
        got[0].kind
    );
    assert!(h.tmp.exists());
}

/// The activity log names the demos a finished rename moved and the reason
/// a half-done one was dropped or waits, not just the record file.
#[test]
fn the_log_lines_of_a_half_done_rename_name_the_demos_and_the_reason() {
    use crate::messages::protocol47 as m;
    let done = m::rename_follow_finished("old.dem", "new.dem");
    assert!(
        done.contains("old.dem") && done.contains("new.dem"),
        "{done}"
    );
    let dropped = m::rename_follow_dropped("x.follow.tmp", m::FOLLOW_WHY_NOT_MOVED);
    assert!(dropped.contains(m::FOLLOW_WHY_NOT_MOVED), "{dropped}");
    let waits = m::rename_follow_waits("x.follow.tmp", m::FOLLOW_WHY_AWAY);
    assert!(waits.contains(m::FOLLOW_WHY_AWAY), "{waits}");
}

/// A process that reuses a dead Studio's id is not that Studio: only a
/// process running this program keeps a temporary record waiting.
#[test]
fn a_process_that_reuses_a_dead_studios_id_does_not_keep_its_record_waiting() {
    let mut other = std::process::Command::new("ping")
        .args(["-n", "6", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let processes = crate::sys::process::snapshot();
    let stranger = super::super::studio_runs_as(&processes, other.id());
    let itself = super::super::studio_runs_as(&processes, std::process::id());
    other.kill().unwrap();
    other.wait().unwrap();
    assert!(!stranger, "another program's process id counted as Studio");
    assert!(itself, "this program's own process id did not count");
}

/// What `decide` says about a rename whose files are at neither name, for
/// an entry with `volume` recorded, the folder's serial reading `serial`.
fn neither_name_there(volume: Option<u32>, serial: Option<u32>) -> FollowKind {
    let h = Half::new(&format!("p47_half_neither_{volume:?}_{serial:?}"));
    let mut now = h.record.clone();
    now.batch.entries[0].volume = volume;
    let mut then = now.clone();
    then.batch.entries[0].path = h.b.clone();
    match decide(&then, now, &|_| serial) {
        Decision::Settled(kind) => kind,
        Decision::Follow(..) => panic!("nothing is at the new name"),
    }
}

/// With no volume recorded the files at neither name may be on another
/// stick at this letter: wait, never drop.
#[test]
fn a_half_done_rename_waits_when_an_entry_without_a_volume_has_none_of_its_files() {
    assert!(matches!(
        neither_name_there(None, Some(7)),
        FollowKind::Waiting(_)
    ));
    assert!(matches!(
        neither_name_there(None, None),
        FollowKind::Waiting(_)
    ));
}

/// Another stick at the letter, or a serial that can't be read, waits too.
#[test]
fn a_half_done_rename_waits_when_another_stick_is_at_the_letter() {
    assert!(matches!(
        neither_name_there(Some(7), Some(8)),
        FollowKind::Waiting(_)
    ));
    assert!(matches!(
        neither_name_there(Some(7), None),
        FollowKind::Waiting(_)
    ));
}

/// Only the volume it was converted on, at the letter, has really lost them.
#[test]
fn a_half_done_rename_is_dropped_when_its_own_volume_has_none_of_its_files() {
    assert!(matches!(
        neither_name_there(Some(7), Some(7)),
        FollowKind::Dropped(_)
    ));
}

/// A leftover temporary record that cannot be removed is reported as
/// waiting, not as removed.
#[cfg(windows)]
#[test]
fn a_judged_temporary_record_that_cannot_be_removed_is_reported_as_waiting() {
    let h = Half::new("p47_half_tmp_stuck");
    // Files back at the old names: dropped, but another program holds the
    // temporary record open without sharing its delete.
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::write(&h.a, h.bytes).unwrap();
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&h.tmp)
        .unwrap();
    let got = h.recover();
    drop(held);
    assert!(matches!(got[0].kind, FollowKind::Waiting(_)), "{got:?}");
    assert!(h.tmp.exists());
}
