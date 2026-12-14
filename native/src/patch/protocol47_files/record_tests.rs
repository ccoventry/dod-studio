use super::*;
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

/// `path` as a file on disk, so its entry is not away.
fn on_disk(path: &Path) -> &Path {
    std::fs::write(path, b"x").unwrap();
    path
}

#[test]
fn a_batch_is_kept_on_disk_and_read_back_newest_first() {
    let dir = Scratch::new("p47_record_order");
    let demo = on_disk(&dir.join("a.dem")).to_path_buf();
    let mut first = start_batch(dir.path(), 100).unwrap();
    first
        .batch
        .entries
        .push(entry(&demo, EntryState::Converted));
    save(&first).unwrap();
    let second = start_batch(dir.path(), 100).unwrap();
    assert_ne!(first.path, second.path);
    let third = start_batch(dir.path(), 99).unwrap();

    let read = batches(dir.path());
    assert_eq!(
        read.iter().map(|b| &b.path).collect::<Vec<_>>(),
        vec![&second.path, &first.path, &third.path]
    );
    assert_eq!(read[1].batch, first.batch);
    // The empty newer batch has nothing to undo: Undo reaches the first.
    assert_eq!(newest_undoable(dir.path()).unwrap().0, first.path);
    // No temporary file is left beside it.
    assert!(!tmp_path(&first.path).exists());
}

#[test]
fn an_entry_is_found_by_any_spelling_of_its_path_while_still_converted() {
    let dir = Scratch::new("p47_record_entry");
    let mut b = start_batch(dir.path(), 5).unwrap();
    b.batch
        .entries
        .push(entry(&dir.join("gone.dem"), EntryState::Undone));
    b.batch.entries.push(entry(
        on_disk(&dir.join("Match.dem")),
        EntryState::Converted,
    ));
    save(&b).unwrap();
    let spelled = format!(
        "{}/match.DEM",
        dir.path().to_string_lossy().replace('\\', "/")
    );
    let found = entry_for(dir.path(), Path::new(&spelled)).unwrap();
    assert_eq!((found.record, found.index), (b.path, 1));
    assert!(entry_for(dir.path(), &dir.join("gone.dem")).is_none());
    assert_eq!(converted_entries(dir.path()).len(), 1);
}

/// Two live records naming one demo give one entry, the newer: the
/// older one is never offered, even while it still says "converted".
#[test]
fn an_older_record_of_the_same_demo_is_dead() {
    let dir = Scratch::new("p47_record_dead");
    let demo = on_disk(&dir.join("a.dem")).to_path_buf();
    let mut old = start_batch(dir.path(), 1).unwrap();
    old.batch.entries.push(entry(&demo, EntryState::Converted));
    save(&old).unwrap();
    let mut new = start_batch(dir.path(), 2).unwrap();
    new.batch.entries.push(entry(&demo, EntryState::Converting));
    save(&new).unwrap();
    let live = live_entries(dir.path());
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].record, new.path);
    assert!(converted_entries(dir.path()).is_empty());
    assert!(newest_undoable(dir.path()).is_none());
}

/// History never hides a live entry: a converted pair Rename Demos moved
/// onto the name of a demo a newer batch converted and undid stays
/// offered.
#[test]
fn a_newer_undone_entry_never_hides_a_live_one() {
    let dir = Scratch::new("p47_record_dead_no_shadow");
    let demo = on_disk(&dir.join("b.dem")).to_path_buf();
    let mut old = start_batch(dir.path(), 1).unwrap();
    old.batch.entries.push(entry(&demo, EntryState::Converted));
    save(&old).unwrap();
    for state in [EntryState::Undone, EntryState::Forgotten] {
        let mut new = start_batch(dir.path(), 2).unwrap();
        new.batch.entries.push(entry(&demo, state));
        save(&new).unwrap();
    }
    assert_eq!(newest_undoable(dir.path()).unwrap().0, old.path);
}

/// The same path on two volumes (two sticks used at one letter) is two
/// demos: a newer entry on one never hides a step cut short on the other.
#[test]
fn the_same_path_on_another_volume_is_another_demo() {
    let dir = Scratch::new("p47_record_two_volumes");
    let demo = dir.join("a.dem");
    let mut old = start_batch(dir.path(), 1).unwrap();
    let mut cut_short = entry(&demo, EntryState::Converting);
    cut_short.volume = Some(1);
    old.batch.entries.push(cut_short);
    save(&old).unwrap();
    let mut new = start_batch(dir.path(), 2).unwrap();
    let mut other = entry(&demo, EntryState::Converted);
    other.volume = Some(2);
    new.batch.entries.push(other.clone());
    save(&new).unwrap();
    assert_eq!(live_entries(dir.path()).len(), 2);
    assert_eq!(cut_short_entries(dir.path())[0].record, old.path);
    // A newer entry with no volume can't speak for a known one, as in
    // `retires`, so it does not hide it either (#1561 review).
    other.volume = None;
    new.batch.entries[0] = other.clone();
    save(&new).unwrap();
    assert_eq!(cut_short_entries(dir.path())[0].record, old.path);
    // A newer entry on the same volume does hide it.
    other.volume = Some(1);
    new.batch.entries[0] = other;
    save(&new).unwrap();
    assert!(cut_short_entries(dir.path()).is_empty());
}

/// A new convert of a demo makes every older live entry for it history,
/// so none comes back once the new one is undone.
#[test]
fn a_new_convert_supersedes_older_entries() {
    let dir = Scratch::new("p47_record_supersede");
    let demo = dir.join("a.dem");
    let mut old = start_batch(dir.path(), 1).unwrap();
    old.batch.entries.push(entry(&demo, EntryState::Converted));
    old.batch
        .entries
        .push(entry(&dir.join("b.dem"), EntryState::Converted));
    save(&old).unwrap();
    let mut new = start_batch(dir.path(), 2).unwrap();
    new.batch.entries.push(entry(&demo, EntryState::Converted));
    save(&new).unwrap();
    assert_eq!(supersede_older(dir.path(), &new.path, 0).unwrap(), 1);
    let got = read(&old.path).unwrap().batch.entries;
    assert_eq!(got[0].state, EntryState::ChangedSince);
    assert_eq!(got[1].state, EntryState::Converted);
    assert_eq!(
        read(&new.path).unwrap().batch.entries[0].state,
        EntryState::Converted
    );
}

/// An entry whose real size and hash `bytes` give, at `path`.
fn placed_entry(path: &Path, bytes: &[u8]) -> ConvertEntry {
    std::fs::write(path, bytes).unwrap();
    ConvertEntry {
        size_bytes: bytes.len() as u64,
        hash: super::super::swap::hash_text(bytes),
        ..entry(path, EntryState::Converted)
    }
}

/// Another serial with the files still the ones Studio placed (a library
/// copied to a new drive at the same letter, a drive formatted and
/// restored) is not away; with other files there it is.
#[test]
fn another_serial_with_the_same_files_is_not_away() {
    let dir = Scratch::new("p47_record_new_drive");
    let mut e = placed_entry(&dir.join("a.dem"), b"converted bytes");
    e.volume = Some(7);
    assert_eq!(away_by(&e, &|_| Some(8)), None);
    std::fs::write(&e.path, b"another stick's").unwrap();
    assert_eq!(away_by(&e, &|_| Some(8)), Some(Away::OtherVolume));
}

/// Once its files are found on the new volume, the entry takes that
/// volume's serial, so the next look reads nothing; another stick's
/// files leave it as it is.
#[test]
fn an_entry_takes_the_new_volume_of_its_files() {
    let dir = Scratch::new("p47_record_adopt_volume");
    let mut e = placed_entry(&dir.join("a.dem"), b"converted bytes");
    e.volume = Some(7);
    let mut other = placed_entry(&dir.join("b.dem"), b"b bytes");
    other.volume = Some(7);
    std::fs::write(&other.path, b"not b's").unwrap();
    let mut b = start_batch(dir.path(), 1).unwrap();
    b.batch.entries = vec![e, other];
    save(&b).unwrap();
    assert_eq!(adopt_volumes_by(dir.path(), &|_| Some(8)).unwrap(), 1);
    let got = read(&b.path).unwrap().batch.entries;
    assert_eq!((got[0].volume, got[1].volume), (Some(8), Some(7)));
}

/// A batch whose folder is away (a drive unplugged) is passed over, and
/// comes back once the folder does.
#[test]
fn a_batch_on_a_missing_drive_does_not_hold_undo_last() {
    let dir = Scratch::new("p47_record_away");
    let here = on_disk(&dir.join("a.dem")).to_path_buf();
    let away = dir.join("unplugged").join("b.dem");
    let mut old = start_batch(dir.path(), 1).unwrap();
    old.batch.entries.push(entry(&here, EntryState::Converted));
    save(&old).unwrap();
    let mut new = start_batch(dir.path(), 2).unwrap();
    new.batch.entries.push(entry(&away, EntryState::Converted));
    save(&new).unwrap();
    assert_eq!(newest_undoable(dir.path()).unwrap().0, old.path);
    std::fs::create_dir_all(dir.join("unplugged")).unwrap();
    on_disk(&away);
    assert_eq!(newest_undoable(dir.path()).unwrap().0, new.path);
}

/// Another stick at the same letter: the folder is there, but the
/// volume is not the recorded one, or (in a record made before volumes
/// were kept) not one of the entry's files is there. Either way the
/// entry is away, never judged against those files.
#[test]
fn another_volume_at_the_same_path_is_away() {
    let dir = Scratch::new("p47_record_other_volume");
    let mut e = entry(on_disk(&dir.join("a.dem")), EntryState::Converted);
    e.volume = Some(7);
    assert_eq!(away_by(&e, &|_| Some(7)), None);
    // Another serial, and the file there is not the one Studio placed.
    assert_eq!(away_by(&e, &|_| Some(8)), Some(Away::OtherVolume));
    // The serial can't be read: decided by the files.
    assert_eq!(away_by(&e, &|_| None), None);
    e.volume = None;
    assert_eq!(away_by(&e, &|_| Some(8)), None);
    // At a drive root the folder is always there; none of its files is.
    std::fs::remove_file(&e.path).unwrap();
    assert_eq!(away_by(&e, &|_| None), Some(Away::NoFiles));
    // The kept original alone is enough to tell.
    on_disk(&e.kept);
    assert_eq!(away_by(&e, &|_| None), None);
    e.path = dir.join("gone").join("a.dem");
    assert_eq!(away_by(&e, &|_| None), Some(Away::FolderMissing));
}

/// Only live entries' part files are kept from the sweep.
#[test]
fn a_forgotten_steps_part_file_is_nobodys() {
    let dir = Scratch::new("p47_record_named_parts");
    let mut file = start_batch(dir.path(), 1).unwrap();
    let mut e = entry(&dir.join("a.dem"), EntryState::Converting);
    e.part = Some(dir.join("a.dem.1-0.part"));
    file.batch.entries.push(e);
    save(&file).unwrap();
    assert_eq!(named_part_files(dir.path()).len(), 1);
    file.batch.entries[0].state = EntryState::Forgotten;
    save(&file).unwrap();
    assert!(named_part_files(dir.path()).is_empty());
}

/// A temporary record file of a Studio no longer running is removed;
/// a running one's, and anything else, stays.
#[test]
fn stale_temporary_records_are_removed() {
    let dir = Scratch::new("p47_record_stale_tmps");
    let names = [
        "convert_1_000.json.4242.tmp",
        "convert_1_000.json.4242.follow.tmp",
        "convert_1_000.json.77.tmp",
        "convert_1_000.json",
        "notes.4242.tmp",
    ];
    for n in names {
        std::fs::write(dir.join(n), b"{}").unwrap();
    }
    let removed = remove_stale_tmps(dir.path(), &|pid| pid == 77);
    assert_eq!(removed.len(), 1);
    assert!(!dir.join(names[0]).exists());
    // A half-done rename's record is judged by recovery, never swept.
    assert!(names[1..].iter().all(|n| dir.join(n).exists()));
}

/// An entry with no volume (its serial unreadable) can't speak for a
/// known volume: retiring it leaves other volumes' entries for the path
/// alone. A known volume still retires an unknown one, which may be it
/// (#1561).
#[test]
fn an_entry_with_no_volume_retires_only_entries_with_none() {
    let dir = Scratch::new("p47_record_retire_no_volume");
    let demo = dir.join("a.dem");
    let mut file = start_batch(dir.path(), 1).unwrap();
    for volume in [None, Some(1), Some(2)] {
        let mut e = entry(&demo, EntryState::Converted);
        e.volume = volume;
        file.batch.entries.push(e);
    }
    save(&file).unwrap();
    let states = || -> Vec<EntryState> {
        read(&file.path)
            .unwrap()
            .batch
            .entries
            .iter()
            .map(|e| e.state)
            .collect()
    };
    assert_eq!(
        retire(dir.path(), &demo, None, None, EntryState::Forgotten).unwrap(),
        1
    );
    use EntryState::{Converted, Forgotten};
    assert_eq!(states(), vec![Forgotten, Converted, Converted]);
    file.batch.entries[0].state = Converted;
    save(&file).unwrap();
    assert_eq!(
        retire(dir.path(), &demo, Some(1), None, EntryState::Forgotten).unwrap(),
        2
    );
    assert_eq!(states(), vec![Forgotten, Forgotten, Converted]);
}

/// A newer entry hides exactly the older ones retiring it retires:
/// forgetting the listed row never brings back one it was hiding
/// (#1561 review, finding 3).
#[test]
fn forgetting_a_listed_entry_never_brings_back_a_hidden_one() {
    let dir = Scratch::new("p47_record_hide_as_retire");
    let demo = dir.join("a.dem");
    let listed = |d: &Path| -> Vec<(usize, Option<u32>)> {
        live_entries(d)
            .iter()
            .map(|l| (l.index, l.entry.volume))
            .collect()
    };
    for (older, newer) in [(Some(1), None), (None, Some(1)), (Some(1), Some(1))] {
        let records = dir.join(format!("r{older:?}{newer:?}"));
        let mut file = start_batch(&records, 1).unwrap();
        for volume in [older, newer] {
            let mut e = entry(&demo, EntryState::Converted);
            e.volume = volume;
            file.batch.entries.push(e);
        }
        save(&file).unwrap();
        let before = listed(&records);
        assert_eq!(before[0], (1, newer), "{older:?} {newer:?}");
        retire(&records, &demo, newer, None, EntryState::Forgotten).unwrap();
        let after = listed(&records);
        assert!(
            after.iter().all(|row| before.contains(row)),
            "{older:?} then {newer:?}: {before:?} -> {after:?}"
        );
    }
}

/// A row from the page names its record entry; one missing its record
/// or index is refused when read, never matched by its path instead
/// (#1561 review).
#[test]
fn a_half_filled_row_is_refused_not_matched_by_path() {
    let full: EntryRef =
        serde_json::from_str(r#"{"path":"a.dem","record":"r.json","index":0}"#).unwrap();
    assert_eq!(
        full,
        EntryRef {
            path: "a.dem".into(),
            record: "r.json".into(),
            index: 0
        }
    );
    for half in [
        r#"{"path":"a.dem","record":"r.json"}"#,
        r#"{"path":"a.dem","index":0}"#,
        r#"{"path":"a.dem","record":null,"index":null}"#,
        r#"{"path":"a.dem"}"#,
    ] {
        assert!(serde_json::from_str::<EntryRef>(half).is_err(), "{half}");
    }
}

#[test]
fn no_record_folder_means_nothing_to_undo() {
    let dir = Scratch::new("p47_record_none");
    assert!(batches(&dir.path().join("missing")).is_empty());
    assert!(newest_undoable(&dir.path().join("missing")).is_none());
}
