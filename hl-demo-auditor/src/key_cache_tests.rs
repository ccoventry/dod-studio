use super::*;
use crate::test_support::Scratch;

const STAMP: Stamp = Stamp {
    size: 10,
    modified_ns: 1_000,
};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("auditor_cache_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn an_entry_holds_only_for_the_same_size_and_modified_time() {
    let mut cache = KeyCache::default();
    let a = Path::new("a.dem");
    cache.put(a, STAMP, 7);
    assert_eq!(cache.entry(a, STAMP).map(|e| e.head), Some(7));
    let resized = Stamp { size: 11, ..STAMP };
    let touched = Stamp {
        modified_ns: 2_000,
        ..STAMP
    };
    assert_eq!(cache.entry(a, resized), None);
    assert_eq!(cache.entry(a, touched), None);
    assert_eq!(cache.entry(Path::new("b.dem"), STAMP), None);
    // A file the system gives no modified time is never remembered.
    cache.put(
        Path::new("c.dem"),
        Stamp {
            size: 1,
            modified_ns: 0,
        },
        1,
    );
    assert_eq!(
        cache.entry(
            Path::new("c.dem"),
            Stamp {
                size: 1,
                modified_ns: 0
            }
        ),
        None
    );
}

#[test]
fn a_new_key_drops_the_old_stamps_hashes() {
    let mut cache = KeyCache::default();
    let a = Path::new("a.dem");
    let hashes = ContentHashes {
        size: 10,
        head: 1,
        tail: 2,
        full: 3,
    };
    cache.remember_contents(a, STAMP, hashes);
    assert_eq!(cache.entry(a, STAMP).and_then(|e| e.full), Some(3));
    let touched = Stamp {
        modified_ns: 2_000,
        ..STAMP
    };
    cache.put(a, touched, 9);
    let entry = cache.entry(a, touched).unwrap();
    assert_eq!((entry.head, entry.tail, entry.full), (9, None, None));
    // A tail for a stamp that no longer holds is not kept.
    cache.set_tail(a, STAMP, 5);
    assert_eq!(cache.entry(a, touched).unwrap().tail, None);
    cache.set_tail(a, touched, 5);
    assert_eq!(cache.entry(a, touched).unwrap().tail, Some(5));
}

#[test]
fn it_survives_a_save_and_load_and_a_bad_file_starts_empty() {
    let dir = scratch("roundtrip");
    let file = dir.join("audit_keys.json");
    let mut cache = KeyCache::default();
    cache.put(Path::new(r"C:\demos\a.dem"), STAMP, 7);
    assert!(cache.has_changes());
    cache.save(&file).unwrap();
    assert!(!cache.has_changes());
    let loaded = KeyCache::load(&file);
    assert_eq!(
        loaded
            .entry(Path::new(r"C:\demos\a.dem"), STAMP)
            .map(|e| e.head),
        Some(7)
    );
    std::fs::write(&file, b"{not json").unwrap();
    assert!(KeyCache::load(&file).entries.is_empty());
    std::fs::write(&file, br#"{"version":999,"entries":{}}"#).unwrap();
    assert!(KeyCache::load(&file).entries.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_save_keeps_what_another_run_saved_meanwhile() {
    let dir = scratch("merge");
    let file = dir.join("audit_keys.json");
    let (a, b) = (Path::new("a.dem"), Path::new("b.dem"));
    // A scan loads the cache, then a delete remembers a's full hash.
    let mut scan = KeyCache::load(&file);
    let mut delete = KeyCache::load(&file);
    let hashes = ContentHashes {
        size: 10,
        head: 7,
        tail: 2,
        full: 3,
    };
    delete.remember_contents(a, STAMP, hashes);
    delete.save(&file).unwrap();
    // The scan saves its own key for a, without the full hash, and b.
    scan.put(a, STAMP, 7);
    scan.put(b, STAMP, 8);
    scan.save(&file).unwrap();
    let both = KeyCache::load(&file);
    assert_eq!(both.entry(a, STAMP).and_then(|e| e.full), Some(3));
    assert_eq!(both.entry(b, STAMP).map(|e| e.head), Some(8));
    // A forgotten file goes from the file too.
    let mut later = KeyCache::load(&file);
    later.forget(b);
    later.save(&file).unwrap();
    assert_eq!(KeyCache::load(&file).entry(b, STAMP), None);
    let _ = std::fs::remove_dir_all(&dir);
}

fn zip_listing() -> Vec<ZipDemoEntry> {
    vec![ZipDemoEntry {
        name: "a.dem".into(),
        size: 10,
        crc32: 5,
        no_crc: false,
        hashes: None,
        error: None,
    }]
}

#[test]
fn a_zips_listing_and_hashes_hold_for_its_stamp_and_survive_a_save() {
    let dir = scratch("zips");
    let file = dir.join("audit_keys.json");
    let zip = Path::new(r"C:\demos\pack.zip");
    let hashes = ContentHashes {
        size: 10,
        head: 1,
        tail: 0,
        full: 3,
    };
    let mut cache = KeyCache::default();
    cache.put_archive(zip, STAMP, Ok(zip_listing()));
    cache.set_archive_hashes(zip, STAMP, "a.dem", Ok(hashes));
    let touched = Stamp {
        modified_ns: 2_000,
        ..STAMP
    };
    assert!(cache.archive(zip, touched).is_none());
    // A scan that loaded before this save lists the zip again without
    // the hashes: the save keeps them.
    let mut other = KeyCache::load(&file);
    cache.save(&file).unwrap();
    other.put_archive(zip, STAMP, Ok(zip_listing()));
    other.save(&file).unwrap();
    let loaded = KeyCache::load(&file);
    let entry = loaded.archive(zip, STAMP).unwrap();
    assert_eq!(entry.demos[0].hashes, Some(hashes));
    // A zip that can't be read is remembered with why.
    let mut bad = KeyCache::default();
    bad.put_archive(zip, STAMP, Err("not a zip".into()));
    assert_eq!(
        bad.archive(zip, STAMP).unwrap().error.as_deref(),
        Some("not a zip")
    );
    // An older file, without zips, still loads.
    std::fs::write(&file, br#"{"version":1,"entries":{}}"#).unwrap();
    assert!(KeyCache::load(&file).archives.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn zip_listings_saved_with_zip_4s_names_are_listed_again_but_demo_keys_stay() {
    let dir = scratch("zip_names");
    let file = dir.join("audit_keys.json");
    let zip = Path::new(r"C:\demos\pack.zip");
    let demo = Path::new(r"C:\demos\a.dem");
    let mut cache = KeyCache::default();
    cache.put(demo, STAMP, 7);
    cache.put_archive(zip, STAMP, Ok(zip_listing()));
    cache.save(&file).unwrap();
    assert!(KeyCache::load(&file).archive(zip, STAMP).is_some());
    // The same file as a zip 4 build wrote it: no `archive_names`.
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    json.as_object_mut().unwrap().remove("archive_names");
    std::fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
    let loaded = KeyCache::load(&file);
    assert!(loaded.archive(zip, STAMP).is_none());
    assert_eq!(loaded.entry(demo, STAMP).map(|e| e.head), Some(7));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn entries_under_a_walked_root_that_the_walk_missed_are_dropped() {
    let dir = std::fs::canonicalize(scratch("prune")).unwrap();
    let (here, gone) = (dir.join("here.dem"), dir.join("gone.dem"));
    let elsewhere = PathBuf::from(r"Z:\elsewhere\x.dem");
    let mut cache = KeyCache::default();
    for p in [&here, &gone, &elsewhere] {
        cache.put(p, STAMP, 1);
    }
    let gone_zip = dir.join("gone.zip");
    cache.put_archive(&gone_zip, STAMP, Ok(zip_listing()));
    cache.mark_seen(&here);
    // A walk that didn't list zips keeps them.
    cache.prune_unseen_under(std::slice::from_ref(&dir), &[], false);
    assert!(cache.archive(&gone_zip, STAMP).is_some());
    assert!(cache.entry(&gone, STAMP).is_none());
    cache.prune_unseen_under(std::slice::from_ref(&dir), &[], true);
    assert!(cache.archive(&gone_zip, STAMP).is_none());
    assert!(cache.entry(&here, STAMP).is_some());
    assert!(cache.entry(&gone, STAMP).is_none());
    assert!(cache.entry(&elsewhere, STAMP).is_some(), "not walked");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A drive that is there and lists nothing yet: Google Drive starting.
#[test]
fn nothing_under_a_folder_that_listed_no_file_is_dropped() {
    let dir = std::fs::canonicalize(scratch("prune_empty")).unwrap();
    let (full, empty) = (dir.join("full"), dir.join("empty"));
    for folder in [&full, &empty] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let (here, gone) = (full.join("here.dem"), full.join("gone.dem"));
    let not_listed = empty.join("a.dem");
    let mut cache = KeyCache::default();
    for p in [&here, &gone, &not_listed] {
        cache.put(p, STAMP, 1);
    }
    cache.mark_seen(&here);
    cache.prune_unseen_under(&[full, empty], &[], false);
    assert!(cache.entry(&gone, STAMP).is_none());
    assert!(cache.entry(&not_listed, STAMP).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_cut_off_file_is_set_aside_not_overwritten() {
    let dir = scratch("cut_off");
    let file = dir.join("audit_keys.json");
    let mut cache = KeyCache::default();
    cache.put(Path::new("a.dem"), STAMP, 7);
    cache.save(&file).unwrap();
    let whole = std::fs::read(&file).unwrap();
    let cut_off = &whole[..whole.len() / 2];
    std::fs::write(&file, cut_off).unwrap();
    assert!(KeyCache::read(&file).is_err());
    let mut later = KeyCache::load(&file);
    later.put(Path::new("b.dem"), STAMP, 8);
    let set_aside = later.save(&file).unwrap();
    assert_eq!(set_aside, Some(dir.join(BROKEN_NAME)));
    assert_eq!(std::fs::read(dir.join(BROKEN_NAME)).unwrap(), cut_off);
    assert!(KeyCache::read(&file).is_ok(), "the new one is whole");
    assert!(
        KeyCache::load(&file)
            .entry(Path::new("b.dem"), STAMP)
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_may_still_be_there_is_not_dropped() {
    let dir = std::fs::canonicalize(scratch("prune_kept")).unwrap();
    let hashes = ContentHashes {
        size: 10,
        head: 1,
        tail: 2,
        full: 3,
    };
    let closed = dir.join("closed");
    std::fs::create_dir_all(&closed).unwrap();
    let (here, in_closed) = (dir.join("here.dem"), closed.join("a.dem"));
    let (whole, ends) = (dir.join("whole.dem"), dir.join("ends.dem"));
    let mut cache = KeyCache::default().by_drive(|_| Some(7));
    cache.remember_contents(&whole, STAMP, hashes);
    for p in [&here, &in_closed, &ends] {
        cache.put(p, STAMP, 1);
    }
    cache.mark_seen(&here);
    cache.prune_unseen_under(std::slice::from_ref(&dir), &[closed], false);
    let is_kept = [&here, &in_closed, &whole, &ends].map(|p| cache.entry(p, STAMP).is_some());
    assert_eq!(is_kept, [true, true, true, false]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_another_drive_at_the_same_letter_held_is_not_this_ones() {
    let dir = scratch("two_sticks");
    let file = dir.join("audit_keys.json");
    let demo = Path::new(r"E:\demos\a.dem");
    let hashes = ContentHashes {
        size: 10,
        head: 1,
        tail: 2,
        full: 3,
    };
    // A Studio before #1331 names no drive.
    let mut older = KeyCache::load(&file);
    older.remember_contents(demo, STAMP, hashes);
    older.save(&file).unwrap();
    let mut one = KeyCache::load(&file).by_drive(|_| Some(1));
    assert!(one.entry(demo, STAMP).is_some());
    assert_eq!(one.sure_entry(demo, STAMP), None);
    // Read again, it is this drive's, without what nobody read of it.
    one.put(demo, STAMP, 9);
    one.save(&file).unwrap();
    let one = KeyCache::load(&file).by_drive(|_| Some(1));
    let entry = one.sure_entry(demo, STAMP).unwrap();
    assert_eq!((entry.head, entry.tail, entry.full), (9, None, None));
    let other = KeyCache::load(&file).by_drive(|_| Some(2));
    assert_eq!(other.entry(demo, STAMP), None);
    // The drive says nothing now, as a server can.
    let silent = KeyCache::load(&file).by_drive(|_| None);
    assert_eq!(silent.entry(demo, STAMP), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A virus scan or a sync program can hold it for a moment.
#[test]
fn a_file_that_can_not_be_read_now_is_left_as_it_is() {
    let dir = scratch("unreadable");
    // A folder in its place can't be read on any system.
    let file = dir.join("audit_keys.json");
    std::fs::create_dir_all(&file).unwrap();
    let mut cache = KeyCache::load(&file);
    cache.put(Path::new("a.dem"), STAMP, 7);
    assert!(cache.save(&file).is_err());
    assert!(cache.has_changes(), "for a later save");
    assert!(file.is_dir());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Windows allows such a name too; only here can the test write one.
#[cfg(unix)]
#[test]
fn two_names_that_are_no_text_are_not_one() {
    use std::os::unix::ffi::OsStrExt;
    let named = |bytes: &'static [u8]| Path::new(std::ffi::OsStr::from_bytes(bytes));
    let mut cache = KeyCache::default();
    cache.put(named(b"a\xff.dem"), STAMP, 7);
    assert_eq!(cache.entry(named(b"a\xfe.dem"), STAMP), None);
}

const WHOLE: ContentHashes = ContentHashes {
    size: 10,
    head: 1,
    tail: 2,
    full: 3,
};

#[test]
fn what_a_failed_write_did_not_save_is_saved_by_the_next() {
    let dir = scratch("failed_write");
    let file = dir.join("audit_keys.json");
    // A folder where the new file is written: the write fails.
    let in_the_way = dir.join("audit_keys.json.tmp");
    std::fs::create_dir_all(&in_the_way).unwrap();
    let demo = Path::new("a.dem");
    let mut cache = KeyCache::load(&file);
    cache.remember_contents(demo, STAMP, WHOLE);
    assert!(cache.save(&file).is_err());
    std::fs::remove_dir(&in_the_way).unwrap();
    cache.save(&file).unwrap();
    let saved = KeyCache::load(&file).entry(demo, STAMP);
    assert_eq!(saved.and_then(|e| e.full), Some(3));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Another program can have the file open when the new one takes its place.
#[test]
fn what_a_failed_rename_did_not_save_is_saved_by_the_next() {
    let dir = scratch("failed_rename");
    let file = dir.join("audit_keys.json");
    std::fs::write(&file, b"{\"version\":1,").unwrap();
    let demo = Path::new("a.dem");
    let mut cache = KeyCache::load(&file);
    cache.remember_contents(demo, STAMP, WHOLE);
    // The damaged one is set aside, and the new one can't take its place.
    let refused = |from: &Path, to: &Path| match to == file {
        true => Err(io::ErrorKind::PermissionDenied.into()),
        false => std::fs::rename(from, to),
    };
    assert!(cache.save_by(&file, refused).is_err());
    assert!(cache.has_changes());
    // Told by the save that works, once.
    let aside = dir.join(BROKEN_NAME);
    assert_eq!(cache.save(&file).unwrap(), Some(aside));
    let saved = KeyCache::load(&file).entry(demo, STAMP);
    assert_eq!(saved.and_then(|e| e.full), Some(3));
    cache.put(Path::new("b.dem"), STAMP, 1);
    assert_eq!(cache.save(&file).unwrap(), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_damaged_file_stays_until_a_new_one_is_written() {
    let dir = scratch("broken_stays");
    let file = dir.join("audit_keys.json");
    std::fs::write(&file, b"{\"version\":1,").unwrap();
    std::fs::create_dir_all(dir.join("audit_keys.json.tmp")).unwrap();
    let mut cache = KeyCache::load(&file);
    cache.put(Path::new("a.dem"), STAMP, 1);
    assert!(cache.save(&file).is_err());
    assert!(file.is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Windows allows such a folder name too; only here can the test write one.
#[cfg(unix)]
#[test]
fn a_demo_whose_path_is_no_text_costs_no_save() {
    use std::os::unix::ffi::OsStrExt;
    let dir = scratch("copy_of_no_text");
    let file = dir.join("audit_keys.json");
    let (copy, demo) = (
        Path::new("copy.dem"),
        std::ffi::OsStr::from_bytes(b"d\xff/a.dem"),
    );
    let mut cache = KeyCache::load(&file);
    cache.remember_copy_of(copy, STAMP, WHOLE, Path::new(demo));
    cache.save(&file).unwrap();
    let entry = KeyCache::load(&file).entry(copy, STAMP).unwrap();
    assert_eq!((entry.full, entry.copy_of), (Some(3), None));
    let _ = std::fs::remove_dir_all(&dir);
}

/// It may be of another stick that was at this letter.
#[test]
fn a_proof_without_its_drive_is_not_taken_over() {
    let dir = scratch("proof_no_drive");
    let file = dir.join("audit_keys.json");
    let (copy, demo) = (Path::new("copy.dem"), Path::new("a.dem"));
    let mut before = KeyCache::load(&file);
    before.remember_copy_of(copy, STAMP, WHOLE, demo);
    before.save(&file).unwrap();
    let mut now = KeyCache::load(&file).by_drive(|_| Some(1));
    now.remember_contents(copy, STAMP, WHOLE);
    assert_eq!(now.entry(copy, STAMP).unwrap().copy_of, None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Duplicates looks while Back Up runs.
#[test]
fn a_prune_does_not_drop_what_was_read_whole_meanwhile() {
    let dir = std::fs::canonicalize(scratch("prune_newer")).unwrap();
    let file = dir.join("audit_keys.json");
    let (here, copy) = (dir.join("here.dem"), dir.join("copy.dem"));
    let mut before = KeyCache::load(&file);
    before.put(&copy, STAMP, 1);
    before.save(&file).unwrap();
    let mut scan = KeyCache::load(&file);
    let mut backup = KeyCache::load(&file);
    backup.remember_contents(&copy, STAMP, WHOLE);
    backup.save(&file).unwrap();
    scan.mark_seen(&here);
    scan.prune_unseen_under(std::slice::from_ref(&dir), &[], false);
    scan.save(&file).unwrap();
    let saved = KeyCache::load(&file).entry(&copy, STAMP);
    assert_eq!(saved.and_then(|e| e.full), Some(3));
    // One that nobody read since goes.
    let mut scan = KeyCache::load(&file);
    let gone = dir.join("gone.dem");
    scan.put(&gone, STAMP, 1);
    scan.save(&file).unwrap();
    scan.mark_seen(&here);
    scan.prune_unseen_under(std::slice::from_ref(&dir), &[], false);
    scan.save(&file).unwrap();
    assert_eq!(KeyCache::load(&file).entry(&gone, STAMP), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_save_keeps_when_and_from_what_a_whole_file_was_remembered() {
    let dir = scratch("merge_whole");
    let file = dir.join("audit_keys.json");
    let (copy, demo) = (Path::new("copy.dem"), Path::new("a.dem"));
    let mut scan = KeyCache::load(&file);
    let mut backup = KeyCache::load(&file);
    backup.remember_copy_of(copy, STAMP, WHOLE, demo);
    backup.save(&file).unwrap();
    scan.put(copy, STAMP, 1);
    scan.save(&file).unwrap();
    let mut both = KeyCache::load(&file);
    let entry = both.entry(copy, STAMP).unwrap();
    assert!(entry.full_at.is_some());
    assert_eq!(entry.copy_of.as_deref(), Some(demo));
    // Compared again, it is still that copy; changed, it may be anything.
    both.remember_contents(copy, STAMP, WHOLE);
    assert_eq!(both.entry(copy, STAMP).unwrap().copy_of, entry.copy_of);
    let touched = Stamp {
        modified_ns: 2_000,
        ..STAMP
    };
    both.remember_contents(copy, touched, WHOLE);
    assert_eq!(both.entry(copy, touched).unwrap().copy_of, None);
    let _ = std::fs::remove_dir_all(&dir);
}
/// The changes of a job that learned `hashes` of `path` and couldn't save.
fn unsaved_read(path: &Path) -> Changes {
    let mut job = KeyCache::default();
    job.remember_contents(path, STAMP, WHOLE);
    job.unsaved()
}

#[test]
fn a_delete_stays_a_delete_after_a_save_that_failed() {
    let demo = Path::new("a.dem");
    // Deleted by a job that knew of the read, and by one that didn't.
    let mut knew = KeyCache::default();
    knew.take_in(unsaved_read(demo));
    knew.forget(demo);
    let mut did_not = KeyCache::default();
    did_not.forget(demo);
    for (i, mut job) in [knew, did_not].into_iter().enumerate() {
        let file = scratch(&format!("deleted_{i}")).join("audit_keys.json");
        job.take_in(unsaved_read(demo));
        job.save(&file).unwrap();
        assert_eq!(KeyCache::load(&file).entry(demo, STAMP), None);
    }
}

/// The next save must not learn it back from the file on the disk, also not
/// when a scan has the file again first, or after a save that failed.
#[test]
fn what_was_forgotten_is_not_learned_back() {
    let demo = Path::new("a.dem");
    let forget: [fn(&mut KeyCache, &Path); 2] = [KeyCache::forget, |job, demo| {
        job.forget_contents(demo, None)
    }];
    for (i, forget) in forget.into_iter().enumerate() {
        let saved = |name: &str| {
            let file = scratch(&format!("{name}_{i}")).join("audit_keys.json");
            let mut job = KeyCache::default();
            job.remember_copy_of(demo, STAMP, WHOLE, Path::new("of.dem"));
            job.save(&file).unwrap();
            (KeyCache::load(&file), file)
        };
        let check = |mut job: KeyCache, file: &Path| {
            job.put(demo, STAMP, 1);
            job.set_tail(demo, STAMP, 2);
            job.save(file).unwrap();
            let entry = KeyCache::load(file).entry(demo, STAMP).unwrap();
            assert_eq!((entry.tail, entry.full), (Some(2), None));
        };
        let (mut same_job, file) = saved("same_job");
        forget(&mut same_job, demo);
        check(same_job, &file);

        let (mut failed, file) = saved("next_job");
        forget(&mut failed, demo);
        let mut next = KeyCache::load(&file);
        next.take_in(failed.unsaved());
        assert_eq!(next.entry(demo, STAMP).and_then(|e| e.full), None);
        check(next, &file);

        // The next job had begun before the save failed.
        let (mut next, file) = saved("overlapping");
        next.put(demo, STAMP, 1);
        let mut failed = KeyCache::load(&file);
        forget(&mut failed, demo);
        next.take_in(failed.unsaved());
        check(next, &file);
    }
}

/// The next job's walk missed the file.
#[test]
fn a_prune_leaves_nothing_of_what_was_forgotten() {
    let dir = scratch("forgotten_pruned");
    let file = dir.join("audit_keys.json");
    let demos = ["a.dem", "b.dem"].map(|name| {
        std::fs::write(dir.join(name), b"x").unwrap();
        std::fs::canonicalize(dir.join(name)).unwrap()
    });
    let mut job = KeyCache::default();
    job.remember_contents(&demos[0], STAMP, WHOLE);
    job.save(&file).unwrap();
    job.forget_contents(&demos[0], None);
    job.mark_seen(&demos[1]);
    job.prune_unseen_under(std::slice::from_ref(&dir), &[], false);
    job.save(&file).unwrap();
    assert_eq!(KeyCache::load(&file).entry(&demos[0], STAMP), None);
}

#[test]
fn a_key_put_after_an_older_one_that_replaced_learns_from_that_one_only() {
    let demo = Path::new("a.dem");
    let file = scratch("replaced_older").join("audit_keys.json");
    let mut saved = KeyCache::default();
    saved.remember_contents(demo, STAMP, WHOLE);
    saved.save(&file).unwrap();
    let mut older = KeyCache::load(&file);
    older.forget(demo);
    older.put(demo, STAMP, 1);
    older.set_tail(demo, STAMP, 7);
    let mut job = KeyCache::default();
    job.put(demo, STAMP, 1);
    job.take_in(older.unsaved());
    job.save(&file).unwrap();
    let entry = KeyCache::load(&file).entry(demo, STAMP).unwrap();
    assert_eq!((entry.tail, entry.full), (Some(7), None));
}

#[test]
fn a_copy_whose_contents_are_forgotten_is_still_the_one_studio_made() {
    let copy = Path::new("a.dem");
    let mut job = KeyCache::default();
    job.remember_copy_of(copy, STAMP, WHOLE, Path::new("of.dem"));
    job.forget_contents(copy, None);
    let entry = job.entry(copy, STAMP).unwrap();
    assert_eq!(
        (entry.head, entry.tail, entry.full),
        (WHOLE.head, None, None)
    );
    assert_eq!(entry.copy_of, Some(PathBuf::from("of.dem")));
    // Read again, it is remembered again.
    job.remember_contents(copy, STAMP, WHOLE);
    assert_eq!(job.entry(copy, STAMP).unwrap().full, Some(WHOLE.full));
}

/// What a file holds that isn't [`WHOLE`] any more, though it starts and ends so.
const SPOILT: ContentHashes = ContentHashes { full: 4, ..WHOLE };

fn a() -> &'static Path {
    Path::new("a.dem")
}

/// What `job` knows of a.dem: its hash, the one before, and whether it went bad.
fn known(job: &KeyCache) -> (Option<u64>, Option<u64>, bool) {
    let entry = job.entry(a(), STAMP).unwrap();
    (entry.full, entry.was, entry.went_bad)
}

/// Has `job` find what a.dem holds, and that it is the same as its copy.
fn read_good(job: &mut KeyCache, hashes: ContentHashes) {
    job.remember_contents(a(), STAMP, hashes);
    job.found_good(a(), STAMP);
}

/// Makes what `job` found last of a.dem a finding of the second `at`.
fn found_at(job: &mut KeyCache, at: Option<u64>) {
    let key = text(a());
    if let Some(entry) = job.entries.get_mut(&key) {
        entry.full_at = at;
    }
    if let Some(Change::Set(own) | Change::Replaced(own)) = job.changes.entries.get_mut(&key) {
        own.full_at = at;
    }
}

/// What the file has after a job that found a.dem good, and then `then`, at
/// second 100, and `other`, which knew nothing of that.
fn saved_after(name: &str, then: ContentHashes, other: &mut KeyCache) -> KeyCache {
    let file = scratch(name).join("audit_keys.json");
    let mut job = KeyCache::default();
    read_good(&mut job, WHOLE);
    job.remember_contents(a(), STAMP, then);
    found_at(&mut job, Some(100));
    job.save(&file).unwrap();
    other.save(&file).unwrap();
    KeyCache::load(&file)
}

/// Two jobs that didn't know of each other: the time of the reads decides, not
/// the time of the saves, and where it can't, there is no proof.
#[test]
fn of_two_jobs_the_last_read_counts() {
    let spoilt = (Some(4), Some(3), true);
    let good = (Some(3), None, false);
    let ahead = seconds_now().map(|now| now + 10_000);
    for (name, then, other, at, expected) in [
        ("older_good", SPOILT, WHOLE, Some(99), spoilt),
        ("later_good", SPOILT, WHOLE, Some(101), good),
        (
            "same_second",
            SPOILT,
            WHOLE,
            Some(100),
            (None, Some(3), true),
        ),
        ("ahead", SPOILT, WHOLE, ahead, (None, Some(3), true)),
        ("no_time", WHOLE, WHOLE, ahead, good),
        ("later_bad", WHOLE, SPOILT, Some(101), spoilt),
        ("older_bad", WHOLE, SPOILT, Some(99), good),
        (
            "bad_same_second",
            WHOLE,
            SPOILT,
            Some(100),
            (None, Some(3), false),
        ),
    ] {
        let mut job = KeyCache::default();
        job.remember_contents(a(), STAMP, other);
        found_at(&mut job, at);
        let saved = saved_after(name, then, &mut job);
        assert_eq!(known(&saved), expected, "{name}");
        // What was good stays the measure of the next read.
        let mut next = saved;
        next.remember_contents(a(), STAMP, ContentHashes { full: 5, ..WHOLE });
        assert_eq!(known(&next), (Some(5), Some(3), true), "{name}");
    }
}

/// A job that found more of the file than the other one, and all of it before.
#[test]
fn two_older_findings_do_not_go_over_a_later_one() {
    let mut job = KeyCache::default();
    job.remember_contents(a(), STAMP, SPOILT);
    read_good(&mut job, WHOLE);
    found_at(&mut job, Some(99));
    let saved = saved_after("two_older", SPOILT, &mut job);
    assert_eq!(known(&saved), (Some(4), Some(3), true));
    // Nor where it forgot what it knew first.
    let mut job = KeyCache::default();
    job.remember_contents(a(), STAMP, SPOILT);
    job.forget_contents(a(), None);
    read_good(&mut job, WHOLE);
    found_at(&mut job, Some(99));
    let saved = saved_after("older_replaced", SPOILT, &mut job);
    assert_eq!(known(&saved), (Some(4), Some(3), true));
}

/// A copy that can't be read, of which nothing was known.
#[test]
fn a_file_that_can_not_be_read_is_not_good_by_an_older_read() {
    let file = scratch("forgotten_unread").join("audit_keys.json");
    let mut older = KeyCache::default();
    read_good(&mut older, WHOLE);
    found_at(&mut older, Some(99));
    let mut job = KeyCache::default();
    job.forget_contents(a(), Some(STAMP));
    job.save(&file).unwrap();
    older.save(&file).unwrap();
    let mut scan = KeyCache::load(&file);
    assert_eq!(known(&scan), (None, None, false));
    // Its start isn't known either, which says nothing of what it holds.
    scan.put(a(), STAMP, 1);
    scan.set_tail(a(), STAMP, 2);
    assert_eq!(known(&scan), (None, None, false));
    read_good(&mut scan, WHOLE);
    assert_eq!(known(&scan), (Some(3), None, false));
}

/// A scan that reads only the ends has nothing to say against a whole read,
/// unless they aren't what they were.
#[test]
fn a_scan_that_began_before_a_read_leaves_what_that_found() {
    let scan = |head, tail| {
        let mut scan = KeyCache::default();
        scan.put(a(), STAMP, head);
        scan.set_tail(a(), STAMP, tail);
        scan
    };
    for (name, then, expected) in [
        ("ends_bad", SPOILT, (Some(4), Some(3), true)),
        ("ends_good", WHOLE, (Some(3), None, false)),
    ] {
        assert_eq!(known(&saved_after(name, then, &mut scan(1, 2))), expected);
    }
    for (name, head, tail) in [("other_head", 9, 2), ("other_tail", 1, 9)] {
        let saved = saved_after(name, WHOLE, &mut scan(head, tail));
        assert_eq!(known(&saved), (None, Some(3), true), "{name}");
        let entry = saved.entry(a(), STAMP).unwrap();
        assert_eq!((entry.head, entry.tail), (head, Some(tail)));
    }
}

/// The end goes with the read it is of.
#[test]
fn the_later_of_two_reads_counts_whole() {
    for (name, at, tail) in [("tail_older", 99, 2), ("tail_later", 101, 9)] {
        let mut job = KeyCache::default();
        job.remember_contents(a(), STAMP, ContentHashes { tail: 9, ..SPOILT });
        found_at(&mut job, Some(at));
        let saved = saved_after(name, WHOLE, &mut job);
        assert_eq!(saved.entry(a(), STAMP).unwrap().tail, Some(tail), "{name}");
    }
}

/// The clock doesn't matter to a job that knew what was found before.
#[test]
fn a_job_that_knew_of_a_read_goes_over_it() {
    let file = scratch("knew").join("audit_keys.json");
    let mut first = KeyCache::default();
    read_good(&mut first, WHOLE);
    found_at(&mut first, seconds_now().map(|now| now + 10_000));
    first.save(&file).unwrap();
    let mut job = KeyCache::load(&file);
    job.remember_contents(a(), STAMP, SPOILT);
    job.save(&file).unwrap();
    assert_eq!(known(&KeyCache::load(&file)), (Some(4), Some(3), true));
    let names = std::fs::read_to_string(&file).unwrap();
    assert!(!names.contains("knew"), "the file has no use for it");
    // And one that saves twice.
    read_good(&mut job, WHOLE);
    job.save(&file).unwrap();
    assert_eq!(known(&KeyCache::load(&file)), (Some(3), None, false));
}

/// Any order of loads, reads and saves by three jobs, on one file that is good
/// at some reads and spoilt at others: once all have saved, it is what the last
/// read found, or has no proof.
#[test]
fn whatever_the_order_a_later_bad_read_is_never_a_good_one() {
    let mut random = 7_u64;
    let mut pick = |of: u64| {
        random = random
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (random >> 33) % of
    };
    let file = scratch("any_order").join("audit_keys.json");
    for run in 0..1_000 {
        let _ = std::fs::remove_file(&file);
        let mut jobs = [(); 3].map(|()| KeyCache::default());
        let mut last = [None; 3];
        let mut saved = None;
        for second in 1..=12 {
            let one = usize::try_from(pick(3)).unwrap();
            let job = &mut jobs[one];
            match pick(6) {
                0 => {
                    (*job, last[one]) = (KeyCache::load(&file), None);
                    continue;
                }
                1 => {
                    job.save(&file).unwrap();
                    saved = saved.max(last[one].take());
                    continue;
                }
                2 => {
                    job.put(a(), STAMP, 1);
                    job.set_tail(a(), STAMP, 2);
                    continue;
                }
                3 => job.forget_contents(a(), Some(STAMP)),
                4 => job.remember_contents(a(), STAMP, SPOILT),
                _ => read_good(job, WHOLE),
            }
            let is_good = job.entry(a(), STAMP).is_some_and(|e| e.full == Some(3));
            found_at(job, Some(second));
            last[one] = Some((second, is_good));
        }
        for (job, last) in jobs.iter_mut().zip(&mut last) {
            job.save(&file).unwrap();
            saved = saved.max(last.take());
        }
        let is_good = KeyCache::load(&file)
            .entry(a(), STAMP)
            .is_some_and(|e| e.full == Some(3));
        assert!(!is_good || saved.is_some_and(|(_, good)| good), "run {run}");
    }
}

/// Repaired, compared the same, and spoilt again: it is the last good contents
/// that count, not the first ones.
#[test]
fn only_what_was_found_good_is_what_a_later_read_has_to_find() {
    let mut job = KeyCache::default();
    // Read once, spoilt, which nothing says yet, and repaired.
    job.remember_contents(a(), STAMP, SPOILT);
    read_good(&mut job, WHOLE);
    assert_eq!(known(&job), (Some(3), None, false));
    job.remember_contents(a(), STAMP, SPOILT);
    assert_eq!(known(&job), (Some(4), Some(3), true));
    job.remember_contents(a(), STAMP, ContentHashes { full: 5, ..WHOLE });
    assert_eq!(known(&job), (Some(5), Some(3), true));
    job.remember_contents(a(), STAMP, WHOLE);
    assert_eq!(known(&job), (Some(3), None, false));
    job.remember_contents(a(), STAMP, SPOILT);
    assert_eq!(known(&job), (Some(4), Some(3), true));
    // One that Studio made anew under its name never was another.
    job.remember_copy_of(a(), STAMP, WHOLE, Path::new("of.dem"));
    assert_eq!(known(&job), (Some(3), None, false));
    job.remember_contents(a(), STAMP, SPOILT);
    assert_eq!(known(&job), (Some(4), Some(3), true));
    // Nothing is good that no read is known of.
    job.forget_contents(a(), None);
    job.found_good(a(), STAMP);
    assert_eq!(known(&job), (None, Some(3), true));
    // Another file under its name says nothing of it.
    let other = Stamp {
        modified_ns: 2_000,
        ..STAMP
    };
    job.remember_contents(a(), other, SPOILT);
    let entry = job.entry(a(), other).unwrap();
    assert_eq!((entry.was, entry.went_bad), (None, false));
}

#[test]
fn a_new_key_of_a_file_that_was_read_keeps_what_it_was() {
    let mut job = KeyCache::default();
    read_good(&mut job, WHOLE);
    job.remember_contents(a(), STAMP, SPOILT);
    job.put(a(), STAMP, 1);
    assert_eq!(known(&job), (Some(4), Some(3), true));
    job.put(a(), STAMP, 9);
    assert_eq!(known(&job), (None, Some(3), true));
    assert!(job.entry(a(), STAMP).unwrap().full_at.is_some());
}

/// A drive that lists half its files: the mark must not go with the walk.
#[test]
fn a_prune_keeps_a_file_that_went_bad() {
    let dir = scratch("prune_bad");
    let [there, gone] = ["there.dem", "gone.dem"].map(|name| {
        std::fs::write(dir.join(name), b"x").unwrap();
        std::fs::canonicalize(dir.join(name)).unwrap()
    });
    let mut job = KeyCache::default().by_drive(|_| Some(7));
    job.remember_contents(&gone, STAMP, WHOLE);
    job.found_good(&gone, STAMP);
    job.remember_contents(&gone, STAMP, SPOILT);
    job.forget_contents(&gone, None);
    job.mark_seen(&there);
    job.prune_unseen_under(&[dir], &[], false);
    assert!(job.entry(&gone, STAMP).unwrap().went_bad);
}

/// A walk that missed a file, after another job couldn't save that it was
/// forgotten: what the disk has of it must not count again.
#[test]
fn a_prune_does_not_bring_back_what_another_job_forgot() {
    let demo = Path::new("a.dem");
    let file = scratch("prune_forgot").join("audit_keys.json");
    let mut saved = KeyCache::default();
    saved.remember_contents(demo, STAMP, WHOLE);
    saved.save(&file).unwrap();
    for deleted in [true, false] {
        let mut other = KeyCache::load(&file);
        match deleted {
            true => other.forget(demo),
            false => other.forget_contents(demo, None),
        }
        let seen = other.entry(demo, STAMP);
        let mut job = KeyCache::load(&file);
        let entry = seen.unwrap_or_else(|| job.entry(demo, STAMP).unwrap());
        let change = Change::Pruned(entry);
        job.changes.entries.insert(text(demo), change);
        job.take_in(other.unsaved());
        assert!(matches!(job.changes.entries[&text(demo)], Change::Forgot));
    }
}

/// What a second file left was saved: that stays known also after saves that
/// know nothing of it, up to a number of them.
#[test]
fn a_file_says_what_it_has_taken_in() {
    let file = scratch("taken_in").join("audit_keys.json");
    let save = |ids: &[u64], head| {
        let mut job = KeyCache::load(&file);
        // That number takes no place.
        job.mark_taken_in(0);
        ids.iter().for_each(|&id| job.mark_taken_in(id));
        job.put(Path::new("a.dem"), STAMP, head);
        job.save(&file).unwrap();
        ids.iter().for_each(|&id| assert!(job.has_taken_in(id)));
    };
    save(&[], 1);
    // The number of a file that names nothing.
    assert!(!KeyCache::load(&file).has_taken_in(0));
    save(&[5, 6], 2);
    save(&[], 3);
    let kept = |id| KeyCache::load(&file).has_taken_in(id);
    assert_eq!([5, 6, 7].map(kept), [true, true, false]);
    // One that is named again takes no other one's place.
    for head in 4..20 {
        save(&[7, 7], head);
    }
    assert_eq!([5, 6, 7].map(kept), [true; 3]);
    save(&[11, 12, 13, 14, 15, 16], 20);
    assert_eq!([5, 6, 16].map(kept), [false, true, true]);
}

#[test]
fn a_prune_does_not_drop_what_could_not_be_saved_meanwhile() {
    let demo = Path::new("a.dem");
    let unsaved = unsaved_read(demo);
    let pruned = |entry: KeyEntry| {
        let mut job = KeyCache::default();
        let change = Change::Pruned(entry);
        job.changes.entries.insert(text(demo), change);
        job.take_in(unsaved.clone());
        job.entry(demo, STAMP).and_then(|e| e.full)
    };
    let mut only_head = KeyCache::default();
    only_head.put(demo, STAMP, 1);
    assert_eq!(pruned(only_head.entry(demo, STAMP).unwrap()), Some(3));
    let mut whole = KeyCache::default();
    whole.take_in(unsaved.clone());
    assert_eq!(pruned(whole.entry(demo, STAMP).unwrap()), None);
}

#[test]
fn what_a_job_read_itself_is_newer_than_what_it_takes_in() {
    let demo = Path::new("a.dem");
    let mut job = KeyCache::default();
    let changed = Stamp {
        modified_ns: 2_000,
        ..STAMP
    };
    job.put(demo, changed, 5);
    job.take_in(unsaved_read(demo));
    assert_eq!(job.entry(demo, changed).map(|e| e.head), Some(5));
}

#[test]
fn a_zip_read_in_full_is_known_after_a_save_that_failed() {
    let zip = Path::new("a.zip");
    let demo = |hashes| ZipDemoEntry {
        name: "a.dem".into(),
        size: 10,
        crc32: 0,
        no_crc: false,
        hashes,
        error: None,
    };
    let listed = |hashes| {
        let mut job = KeyCache::default();
        job.put_archive(zip, STAMP, Ok(vec![demo(hashes)]));
        job
    };
    let hashes = |job: &KeyCache| job.archive(zip, STAMP).unwrap().demos[0].hashes;
    let unsaved = listed(Some(WHOLE)).unsaved();
    for mut job in [KeyCache::default(), listed(None)] {
        job.take_in(unsaved.clone());
        assert_eq!(hashes(&job), Some(WHOLE));
    }
}

#[test]
fn two_jobs_that_could_not_read_a_file_keep_what_it_was() {
    let file = scratch("both_unread").join("audit_keys.json");
    let mut job = KeyCache::default();
    let mut other = KeyCache::default();
    read_good(&mut job, WHOLE);
    for job in [&mut job, &mut other] {
        job.forget_contents(a(), Some(STAMP));
        job.save(&file).unwrap();
    }
    assert_eq!(
        known(&KeyCache::load(&file)),
        (None, Some(WHOLE.full), false)
    );
}

#[test]
fn a_start_that_was_not_read_is_not_known() {
    let file = scratch("no_start").join("audit_keys.json");
    let mut job = KeyCache::default();
    job.put(a(), STAMP, 5);
    job.save(&file).unwrap();
    let mut other = KeyCache::default();
    other.forget_contents(a(), Some(STAMP));
    assert_eq!(other.head(a(), STAMP), None);
    other.save(&file).unwrap();
    let mut saved = KeyCache::load(&file);
    assert_eq!(saved.head(a(), STAMP), Some(5));
    other.put(a(), STAMP, 6);
    assert_eq!(other.head(a(), STAMP), Some(6));
    saved.take_in(other.unsaved());
    assert_eq!(saved.head(a(), STAMP), Some(6));
}

/// A drive can spoil only the end of a file, too.
#[test]
fn a_file_with_another_end_is_not_what_was_read() {
    let mut job = KeyCache::default();
    read_good(&mut job, WHOLE);
    job.set_tail(a(), STAMP, WHOLE.tail);
    assert_eq!(known(&job), (Some(WHOLE.full), None, false));
    job.set_tail(a(), STAMP, WHOLE.tail + 1);
    assert_eq!(known(&job), (None, Some(WHOLE.full), true));
}

fn md5(digit: char) -> Md5 {
    digit.to_string().repeat(32).parse().unwrap()
}

/// Google Drive goes on telling the old checksum until a change is uploaded.
#[test]
fn a_checksum_that_stays_while_its_file_changes_counts_for_nothing() {
    const LATER: Stamp = Stamp {
        modified_ns: 2_000,
        ..STAMP
    };
    const AGAIN: Stamp = Stamp {
        modified_ns: 3_000,
        ..STAMP
    };
    const LONGER: Stamp = Stamp { size: 11, ..LATER };
    const WEEK: u64 = ONLY_THE_DATE_SECONDS;
    let demo = Path::new("a.dem");
    let mut cache = KeyCache::default();
    for (when, stamp, digit, counts) in [
        (0, STAMP, 'a', true),
        (5, STAMP, 'a', true),
        (10, LATER, 'a', false),
        (20, LATER, 'a', false),
        // Uploaded.
        (30, LATER, 'b', true),
        (40, LATER, 'b', true),
        // Its own old checksum is as old as any other's.
        (50, AGAIN, 'b', false),
        (60, STAMP, 'b', false),
        (60 + WEEK - 1, STAMP, 'b', false),
        (60 + WEEK, STAMP, 'b', true),
        (61 + WEEK, STAMP, 'b', true),
        // The clock was ahead, and is set right.
        (100 * WEEK, LATER, 'b', false),
        (5, LATER, 'b', false),
        (5 + WEEK, LATER, 'b', true),
        // Another size is no other date.
        (6 + WEEK, LONGER, 'b', false),
        (9 + 3 * WEEK, LONGER, 'b', false),
    ] {
        let found = cache.is_told_at(demo, stamp, md5(digit), when);
        assert_eq!(found, counts, "after {when} s");
    }
    // Without a date nothing shows a change.
    let undated = Stamp {
        modified_ns: 0,
        ..STAMP
    };
    assert!(!cache.is_told_at(demo, undated, md5('c'), 0));
}

#[test]
fn what_a_drive_told_is_remembered_past_a_delete() {
    let dir = Scratch::new("key_cache_told");
    let file = dir.join("keys.json");
    let root = std::fs::canonicalize(&*dir).unwrap();
    let (demo, other) = (root.join("a.dem"), root.join("b.dem"));
    let later = Stamp {
        modified_ns: 2_000,
        ..STAMP
    };
    let mut cache = KeyCache::load(&file);
    for path in [&demo, &other] {
        assert!(cache.is_told_of_it_now(path, STAMP, md5('a')));
    }
    cache.forget(&demo);
    cache.save(&file).unwrap();
    assert!(!cache.has_changes());
    let mut cache = KeyCache::load(&file);
    assert!(!cache.is_told_of_it_now(&demo, later, md5('a')));
    // Gone at the next scan.
    cache.mark_seen(&demo);
    cache.prune_unseen_under(&[root], &[], false);
    cache.save(&file).unwrap();
    let mut cache = KeyCache::load(&file);
    assert!(!cache.is_told_of_it_now(&demo, later, md5('a')));
    assert!(cache.is_told_of_it_now(&other, later, md5('a')));
}

#[test]
fn what_a_drive_told_two_runs_is_all_kept() {
    let dir = Scratch::new("key_cache_told_twice");
    let file = dir.join("keys.json");
    let root = std::fs::canonicalize(&*dir).unwrap();
    let (one, other) = (root.join("a.dem"), root.join("b.dem"));
    let later = Stamp {
        modified_ns: 2_000,
        ..STAMP
    };
    let mut before = KeyCache::load(&file);
    before.is_told_of_it_now(&one, STAMP, md5('a'));
    before.save(&file).unwrap();
    // One run misses a file that the other is told anew.
    let (mut walk, mut asks) = (KeyCache::load(&file), KeyCache::load(&file));
    asks.is_told_of_it_now(&one, later, md5('b'));
    asks.save(&file).unwrap();
    walk.is_told_of_it_now(&other, STAMP, md5('a'));
    walk.mark_seen(&other);
    walk.prune_unseen_under(&[root], &[], false);
    walk.save(&file).unwrap();
    let mut after = KeyCache::load(&file);
    assert!(!after.is_told_of_it_now(&one, STAMP, md5('b')));
    assert!(!after.is_told_of_it_now(&other, later, md5('a')));
}

#[test]
fn what_a_drive_told_outlives_a_save_that_failed() {
    let (demo, other) = (Path::new("a.dem"), Path::new("b.dem"));
    let later = Stamp {
        modified_ns: 2_000,
        ..STAMP
    };
    let mut failed = KeyCache::default();
    failed.is_told_of_it_now(demo, STAMP, md5('a'));
    failed.is_told_of_it_now(other, STAMP, md5('a'));
    let mut next = KeyCache::default();
    // Asked anew since: that is the newer.
    next.is_told_of_it_now(other, later, md5('b'));
    next.take_in(failed.unsaved());
    assert!(!next.is_told_of_it_now(demo, later, md5('a')));
    assert!(next.is_told_of_it_now(other, later, md5('b')));
    assert!(!next.is_told_of_it_now(other, STAMP, md5('b')));
}

#[test]
fn an_md5_stays_with_the_contents_it_is_of() {
    let dir = Scratch::new("key_cache_md5");
    let (file, demo) = (dir.join("keys.json"), Path::new("/demos/a.dem"));
    let stamp = Stamp {
        size: 3,
        modified_ns: 5,
    };
    let hashes = |full| ContentHashes {
        size: 3,
        head: 1,
        tail: 0,
        full,
    };
    let md5: Md5 = "a".repeat(32).parse().unwrap();
    let of = |cache: &KeyCache| cache.entry(demo, stamp).and_then(|e| e.md5);

    let mut cache = KeyCache::default();
    // Of a file whose contents aren't known it says nothing.
    cache.put(demo, stamp, 1);
    cache.set_md5(demo, stamp, md5);
    assert_eq!(of(&cache), None);
    cache.remember_contents(demo, stamp, hashes(7));
    cache.set_md5(demo, stamp, md5);
    cache.save(&file).unwrap();
    assert_eq!(of(&KeyCache::load(&file)), Some(md5));

    // A run that read the same contents and knows no MD5 keeps it.
    let mut other = KeyCache::default();
    other.remember_contents(demo, stamp, hashes(7));
    other.save(&file).unwrap();
    assert_eq!(of(&KeyCache::load(&file)), Some(md5));
    cache.remember_contents(demo, stamp, hashes(7));
    assert_eq!(of(&cache), Some(md5));
    // Other contents, though the size and date are the same.
    cache.remember_contents(demo, stamp, hashes(8));
    assert_eq!(of(&cache), None);
    cache.set_md5(demo, stamp, md5);
    assert_eq!(of(&cache), Some(md5));
    cache.forget_contents(demo, None);
    cache.save(&file).unwrap();
    assert_eq!(of(&KeyCache::load(&file)), None);
}

/// Another Studio's save, which only the lock beside the file tells of.
#[test]
fn a_save_waits_for_another_studios() {
    let dir = Scratch::new("key_cache_two_studios");
    let file = dir.join("keys.json");
    let (one, other) = (dir.join("a.dem"), dir.join("b.dem"));
    let theirs = dir.join("theirs.json");
    let mut cache = KeyCache::default();
    cache.put(&other, STAMP, 2);
    cache.save(&theirs).unwrap();
    let held = crate::save_lock::hold(&file).unwrap();
    std::thread::scope(|scope| {
        let save = scope.spawn(|| {
            let mut cache = KeyCache::load(&file);
            cache.put(&one, STAMP, 1);
            cache.save(&file).unwrap();
        });
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!file.exists() && !save.is_finished());
        std::fs::copy(&theirs, &file).unwrap();
        drop(held);
    });
    let after = KeyCache::load(&file);
    assert!(after.entry(&one, STAMP).is_some() && after.entry(&other, STAMP).is_some());
}

#[test]
fn an_analysis_says_what_a_demo_holds_and_proves_no_backup() {
    let demo = Path::new("a.dem");
    let (one, other): (Md5, Md5) = (
        "a".repeat(32).parse().unwrap(),
        "b".repeat(32).parse().unwrap(),
    );
    let damaged = ContentHashes { full: 8, ..WHOLE };
    assert_ne!(WHOLE.full, damaged.full);
    let known = |cache: &KeyCache| {
        let entry = cache.entry(demo, STAMP).unwrap();
        (entry.full, entry.full_of_demo(), entry.md5_of_demo())
    };
    let mut cache = KeyCache::default();
    cache.remember_analysed(demo, (STAMP, None), WHOLE, one);
    assert_eq!(known(&cache), (None, Some(WHOLE.full), Some(one)));
    // Read from the drive too, it keeps both.
    cache.remember_contents(demo, STAMP, WHOLE);
    assert_eq!(
        known(&cache),
        (Some(WHOLE.full), Some(WHOLE.full), Some(one))
    );
    cache.remember_analysed(demo, (STAMP, None), WHOLE, one);
    assert_eq!(known(&cache).0, Some(WHOLE.full));
    // Other contents, though its size and date say nothing of it: what
    // either read found of the old ones is gone.
    cache.remember_analysed(demo, (STAMP, None), damaged, other);
    assert_eq!(known(&cache), (None, Some(damaged.full), Some(other)));
    cache.remember_contents(demo, STAMP, WHOLE);
    assert_eq!(known(&cache), (Some(WHOLE.full), Some(WHOLE.full), None));
    // A changed file, and one that isn't as long as what was read.
    let touched = Stamp {
        modified_ns: STAMP.modified_ns + 1,
        ..STAMP
    };
    assert_eq!(cache.entry(demo, touched), None);
    let longer = Stamp {
        size: STAMP.size + 1,
        ..STAMP
    };
    cache.remember_analysed(demo, (longer, None), WHOLE, one);
    assert_eq!(cache.entry(demo, longer), None);
}

/// The drive can go, or another take its letter, before an analysis is saved.
#[test]
fn an_analysis_saved_without_its_drive_changes_nothing() {
    let md5: Md5 = "a".repeat(32).parse().unwrap();
    let demo = Path::new("/stick/a.dem");
    let here = |serial_of| {
        let mut cache = KeyCache::default().by_drive(|_| Some(1));
        cache.remember_contents(demo, STAMP, WHOLE);
        cache.by_drive(serial_of)
    };
    for (serial_of, read_on) in [
        ((|_| None) as fn(&Path) -> Option<u32>, Some(1)),
        (|_| None, None),
        (|_| Some(2), Some(1)),
        (|_| Some(1), None),
    ] {
        let mut cache = here(serial_of);
        let before = cache.entries.clone();
        cache.remember_analysed(demo, (STAMP, read_on), WHOLE, md5);
        assert_eq!(cache.entries, before);
    }
    let mut cache = here(|_| Some(1));
    cache.remember_analysed(demo, (STAMP, Some(1)), WHOLE, md5);
    let entry = cache.sure_entry(demo, STAMP).unwrap();
    assert_eq!(
        (entry.full, entry.md5_of_demo()),
        (Some(WHOLE.full), Some(md5))
    );
}

#[test]
fn an_analysis_of_other_contents_keeps_from_what_studio_made_the_file() {
    let (copy, demo) = (Path::new("copy.dem"), Path::new("a.dem"));
    let md5: Md5 = "a".repeat(32).parse().unwrap();
    for other in [
        ContentHashes {
            head: 9,
            full: 8,
            ..WHOLE
        },
        ContentHashes {
            tail: 9,
            full: 8,
            ..WHOLE
        },
    ] {
        let mut cache = KeyCache::default();
        cache.remember_copy_of(copy, STAMP, WHOLE, demo);
        cache.remember_analysed(copy, (STAMP, None), other, md5);
        let entry = cache.entry(copy, STAMP).unwrap();
        assert_eq!((entry.head, entry.tail), (other.head, Some(other.tail)));
        assert_eq!((entry.full, entry.copy_of.as_deref()), (None, Some(demo)));
    }
}

#[test]
fn a_demo_that_is_gone_is_forgotten_though_it_was_analysed() {
    let dir = Scratch::new("prune_analysed");
    let root = std::fs::canonicalize(&*dir).unwrap();
    let (there, gone) = (root.join("a.dem"), root.join("gone.dem"));
    let mut cache = KeyCache::default().by_drive(|_| Some(1));
    for demo in [&there, &gone] {
        let md5 = "a".repeat(32).parse().unwrap();
        cache.remember_analysed(demo, (STAMP, Some(1)), WHOLE, md5);
    }
    cache.mark_seen(&there);
    cache.prune_unseen_under(&[root], &[], false);
    assert!(cache.entry(&there, STAMP).is_some());
    assert_eq!(cache.entry(&gone, STAMP), None);
}

#[test]
fn what_two_runs_learned_of_a_demo_is_saved_together_unless_they_disagree() {
    let demo = Path::new("a.dem");
    let md5: Md5 = "a".repeat(32).parse().unwrap();
    let damaged = ContentHashes { full: 8, ..WHOLE };
    for (analysed, first, expected) in [
        (WHOLE, true, (Some(WHOLE.full), true)),
        (WHOLE, false, (Some(WHOLE.full), true)),
        // In the same second, nothing tells which of the two is the newer.
        (damaged, true, (None, false)),
        (damaged, false, (None, false)),
    ] {
        let dir = Scratch::new(&format!("two_runs_{}_{first}", analysed.full));
        let file = dir.join("keys.json");
        let (mut scan, mut backup) = (KeyCache::default(), KeyCache::default());
        scan.remember_analysed(demo, (STAMP, None), analysed, md5);
        backup.remember_contents(demo, STAMP, WHOLE);
        let mut runs = [&mut scan, &mut backup];
        if !first {
            runs.reverse();
        }
        for run in runs {
            run.save(&file).unwrap();
        }
        let entry = KeyCache::load(&file).entry(demo, STAMP).unwrap();
        assert_eq!((entry.full, entry.analysed.is_some()), expected);
    }
}

/// An analysis tells what a demo holds as well as a read does.
#[test]
fn an_analysis_tells_a_demo_that_went_bad_and_not_that_it_is_repaired() {
    let demo = Path::new("a.dem");
    let damaged = ContentHashes { full: 8, ..WHOLE };
    let marks = |cache: &KeyCache| {
        let entry = cache.entry(demo, STAMP).unwrap();
        (entry.held_before(), entry.went_bad)
    };
    let mut cache = KeyCache::default();
    cache.remember_contents(demo, STAMP, WHOLE);
    cache.found_good(demo, STAMP);
    cache.remember_analysed(demo, (STAMP, None), damaged, md5('b'));
    assert_eq!(marks(&cache), (Some(WHOLE.full), true));
    // Windows can have the good contents in memory still.
    assert!(!cache.remember_analysed(demo, (STAMP, None), WHOLE, md5('a')));
    assert_eq!(marks(&cache), (Some(WHOLE.full), true));

    // Found good by an analysis alone, and then read, also by another job.
    let dir = Scratch::new("analysed_good");
    let file = dir.join("keys.json");
    let mut cache = KeyCache::default();
    cache.remember_analysed(demo, (STAMP, None), WHOLE, md5('a'));
    assert_eq!(marks(&cache), (None, false));
    cache.found_good(demo, STAMP);
    let held = cache.entry(demo, STAMP).unwrap().md5_held_before();
    assert_eq!(
        (marks(&cache), held),
        ((Some(WHOLE.full), false), Some(md5('a')))
    );
    let mut other = KeyCache::default();
    other.remember_contents(demo, STAMP, WHOLE);
    other.save(&file).unwrap();
    cache.save(&file).unwrap();
    let mut cache = KeyCache::load(&file);
    let entry = cache.entry(demo, STAMP).unwrap();
    assert_eq!((entry.full, entry.held_before()), (Some(3), Some(3)));
    cache.remember_contents(demo, STAMP, damaged);
    assert_eq!(marks(&cache), (Some(WHOLE.full), true));
}

/// Two jobs, the later one an analysis.
#[test]
fn a_later_analysis_takes_nothing_from_what_a_read_found() {
    let demo = Path::new("a.dem");
    let damaged = ContentHashes { full: 8, ..WHOLE };
    let analysed = |is_good: bool| {
        let mut cache = KeyCache::default();
        cache.remember_analysed(demo, (STAMP, None), WHOLE, md5('a'));
        if is_good {
            cache.found_good(demo, STAMP);
        }
        cache.entry(demo, STAMP).unwrap()
    };
    let earlier = |read: ContentHashes| {
        let mut cache = KeyCache::default();
        cache.remember_contents(demo, STAMP, WHOLE);
        cache.found_good(demo, STAMP);
        cache.remember_contents(demo, STAMP, read);
        let entry = cache.entry(demo, STAMP).unwrap();
        KeyEntry {
            full_at: entry.full_at.map(|at| at - 5),
            ..entry
        }
    };
    for is_good in [false, true] {
        for is_read_newer in [false, true] {
            let merge = |read: KeyEntry| {
                let (mut new, old) = match is_read_newer {
                    true => (read, analysed(is_good)),
                    false => (analysed(is_good), read),
                };
                new.learn_from(&old);
                (new.full, new.held_before(), new.went_bad)
            };
            let whole = Some(WHOLE.full);
            assert_eq!(merge(earlier(WHOLE)), (whole, whole, false));
            let (_, held, went_bad) = merge(earlier(damaged));
            assert_eq!((held, went_bad), (whole, true), "{is_good} {is_read_newer}");
        }
    }
}
