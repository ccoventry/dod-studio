use super::*;
use crate::test_support::Scratch;
use std::fs;

/// A folder of demos and a backup folder.
struct Folders(Scratch);

impl Folders {
    fn new(tag: &str) -> Self {
        Self(Scratch::new(&format!("folder_backup_{tag}")))
    }

    fn write(&self, name: &str, contents: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        path
    }
}

/// Longer than the first and last 64 KiB together, all of one byte.
fn demo_of(byte: u8) -> Vec<u8> {
    vec![byte; 200 * 1024]
}

/// The search with the files in `cloud` only in the cloud.
fn find(
    demos: &[PathBuf],
    backups: &[PathBuf],
    cloud: &[PathBuf],
    cache: &mut KeyCache,
) -> FolderBackups {
    find_folder_backups(
        demos,
        backups,
        &mut BackupSearch {
            is_same_file: |a, b| a == b,
            in_cloud: &mut |path| cloud.iter().any(|c| c == path),
            cache,
            cancel: &AtomicBool::new(false),
            progress: &None,
        },
    )
    .unwrap()
}

fn copies(status: &DemoStatus) -> Vec<(&Path, Likeness)> {
    let copies = status.copies.iter();
    copies.map(|c| (c.path.as_path(), c.likeness)).collect()
}

#[test]
fn a_renamed_copy_in_another_folder_counts_and_a_demo_with_none_does_not() {
    let f = Folders::new("renamed");
    let backed_up = f.write("demos/a.dem", &demo_of(1));
    let missing = f.write("demos/b.dem", &demo_of(2)[1..]);
    let copy = f.write("backup/2026/renamed.dem", &demo_of(1));
    let found = find(
        &[backed_up.clone(), missing.clone()],
        std::slice::from_ref(&copy),
        &[],
        &mut KeyCache::default(),
    );
    assert_eq!(copies(&found.demos[0]), [(&*copy, Likeness::Ends)]);
    assert_eq!(found.demos[1].path, missing);
    assert_eq!(found.demos[1].copies, []);
    // The demo whose size no backup has is not opened.
    assert_eq!(found.reads, 2);
}

#[test]
fn every_folder_holding_the_demo_is_listed_by_path() {
    let f = Folders::new("every_folder");
    let demo = f.write("demos/a.dem", &demo_of(1));
    let usb = f.write("usb/a.dem", &demo_of(1));
    let nas = f.write("nas/a.dem", &demo_of(1));
    let found = find(
        &[demo],
        &[usb.clone(), nas.clone()],
        &[],
        &mut KeyCache::default(),
    );
    assert_eq!(
        copies(&found.demos[0]),
        [(&*nas, Likeness::Ends), (&*usb, Likeness::Ends)]
    );
}

/// A copy that stopped partway can have the full size and zeros at its end
/// (#2059), and a cut of the same recording shares its start.
#[test]
fn a_file_of_the_same_size_that_ends_differently_is_no_copy() {
    let f = Folders::new("cut_off");
    let demo = f.write("demos/a.dem", &demo_of(1));
    let mut cut = demo_of(1);
    cut[100 * 1024..].fill(0);
    let copy = f.write("backup/a.dem", &cut);
    let found = find(&[demo], &[copy], &[], &mut KeyCache::default());
    assert_eq!(found.demos[0].copies, []);
}

#[test]
fn a_copy_only_in_the_cloud_is_matched_by_its_size_and_not_opened() {
    let f = Folders::new("cloud");
    let demo = f.write("demos/a.dem", &demo_of(1));
    // Other bytes: opening it would show it is no copy.
    let copy = f.write("backup/other-name.dem", &demo_of(9));
    let cloud = std::slice::from_ref(&copy);
    let found = find(&[demo], cloud, cloud, &mut KeyCache::default());
    assert_eq!(copies(&found.demos[0]), [(&*copy, Likeness::SizeOnly)]);
    assert_eq!(found.reads, 1);
}

/// Studio's own copies are remembered when they are made, so one that only
/// stayed in the cloud since is still matched by its contents.
#[test]
fn a_remembered_file_in_the_cloud_is_matched_by_what_it_held() {
    let f = Folders::new("remembered");
    let demo = f.write("demos/a.dem", &demo_of(1));
    let same = f.write("backup/a.dem", &demo_of(1));
    let other = f.write("backup/b.dem", &demo_of(2));
    let backups = [same.clone(), other];
    let mut cache = KeyCache::default();
    find(std::slice::from_ref(&demo), &backups, &[], &mut cache);
    let found = find(&[demo], &backups, &backups, &mut cache);
    assert_eq!(copies(&found.demos[0]), [(&*same, Likeness::Ends)]);
    assert_eq!(found.reads, 0);
}

#[test]
fn where_different_demos_share_a_size_a_file_in_the_cloud_needs_the_name_too() {
    let f = Folders::new("crowded");
    let a = f.write("demos/a.dem", &demo_of(1));
    let b = f.write("demos/b.dem", &demo_of(2));
    let copy = f.write("backup/B.dem", &demo_of(2));
    let cloud = std::slice::from_ref(&copy);
    let found = find(&[a, b], cloud, cloud, &mut KeyCache::default());
    assert_eq!(found.demos[0].copies, []);
    assert_eq!(copies(&found.demos[1]), [(&*copy, Likeness::SizeOnly)]);
}

#[test]
fn two_copies_of_one_demo_do_not_crowd_its_size() {
    let f = Folders::new("twins");
    let a = f.write("demos/a.dem", &demo_of(1));
    let twin = f.write("demos/old/a2.dem", &demo_of(1));
    let copy = f.write("backup/x.dem", &demo_of(1));
    let cloud = std::slice::from_ref(&copy);
    let found = find(&[a, twin], cloud, cloud, &mut KeyCache::default());
    for demo in &found.demos {
        assert_eq!(copies(demo), [(&*copy, Likeness::SizeOnly)]);
    }
}

#[test]
fn a_second_look_opens_nothing() {
    let f = Folders::new("second");
    let demo = [f.write("demos/a.dem", &demo_of(1))];
    let copy = [f.write("backup/a.dem", &demo_of(1))];
    let mut cache = KeyCache::default();
    let first = find(&demo, &copy, &[], &mut cache);
    assert_eq!(first.reads, 2);
    let second = find(&demo, &copy, &[], &mut cache);
    assert_eq!(second.reads, 0);
    assert_eq!(second.demos, first.demos);
}

#[test]
fn whole_files_known_to_differ_are_no_copies() {
    let f = Folders::new("full");
    let mut other = demo_of(1);
    other[100 * 1024] = 7;
    let demo = f.write("demos/a.dem", &demo_of(1));
    let copy = f.write("backup/a.dem", &other);
    let mut cache = KeyCache::default();
    let (demo, copy) = ([demo], [copy]);
    // The ends agree, so without the whole-file hashes they match.
    assert_eq!(find(&demo, &copy, &[], &mut cache).demos[0].copies.len(), 1);
    for path in [&demo[0], &copy[0]] {
        let (canonical, stamp) = (canonical_unopened(path), stamp_unopened(path).unwrap());
        cache.remember_contents(&canonical, stamp, crate::content_hashes(path).unwrap());
    }
    assert_eq!(find(&demo, &copy, &[], &mut cache).demos[0].copies, []);
}

#[test]
fn a_demo_that_is_gone_is_unreadable_not_missing_from_the_backup() {
    let f = Folders::new("gone");
    let gone = f.0.join("demos/gone.dem");
    let found = find(
        std::slice::from_ref(&gone),
        &[],
        &[],
        &mut KeyCache::default(),
    );
    assert!(found.demos[0].unreadable);
    assert_eq!(found.demos[0].path, gone);
}

#[test]
fn a_cancel_gives_no_answer() {
    let f = Folders::new("cancel");
    let demo = [f.write("demos/a.dem", &demo_of(1))];
    let found = find_folder_backups(
        &demo,
        &demo,
        &mut BackupSearch {
            is_same_file: |a, b| a == b,
            in_cloud: &mut |_| false,
            cache: &mut KeyCache::default(),
            cancel: &AtomicBool::new(true),
            progress: &None,
        },
    );
    assert_eq!(found, None);
}

/// The cache is shared with Duplicates, which names a file by its canonical
/// path.
#[test]
fn a_file_has_the_name_the_duplicates_check_gives_it() {
    let f = Folders::new("canonical");
    let demo = f.write("demos/a.dem", &demo_of(1));
    assert_eq!(canonical_unopened(&demo), fs::canonicalize(&demo).unwrap());
    assert_eq!(stamp_unopened(&demo), crate::stamp(&demo));
}

/// A copy with the right size and ends can still have a bad middle, so the
/// answer says which copies were compared whole.
#[test]
fn a_copy_is_whole_only_when_every_byte_of_both_was_read() {
    let f = Folders::new("whole");
    let demo = [f.write("demos/a.dem", &demo_of(1))];
    let copy = [f.write("backup/a.dem", &demo_of(1))];
    let mut cache = KeyCache::default();
    let likeness =
        |cache: &mut KeyCache| find(&demo, &copy, &[], cache).demos[0].copies[0].likeness;
    for path in [&demo[0], &copy[0]] {
        assert_eq!(likeness(&mut cache), Likeness::Ends);
        let (canonical, stamp) = (canonical_unopened(path), stamp_unopened(path).unwrap());
        cache.remember_contents(&canonical, stamp, crate::content_hashes(path).unwrap());
    }
    assert_eq!(likeness(&mut cache), Likeness::Whole);
    let found = find(&demo, &copy, &[], &mut cache);
    assert!(found.demos[0].copies[0].read_whole_at.is_some());
}

/// Two USB sticks take turns at one letter: the same path, size and date.
#[test]
fn a_backup_on_another_stick_at_the_same_letter_is_read_anew() {
    let f = Folders::new("two_sticks");
    let demo = [f.write("demos/a.dem", &demo_of(1))];
    let copy = [f.write("backup/a.dem", &demo_of(1))];
    let mut cache = KeyCache::default().by_drive(|_| Some(1));
    for path in [&demo[0], &copy[0]] {
        let (canonical, stamp) = (canonical_unopened(path), stamp_unopened(path).unwrap());
        cache.remember_contents(&canonical, stamp, crate::content_hashes(path).unwrap());
    }
    let first = find(&demo, &copy, &[], &mut cache);
    assert_eq!(copies(&first.demos[0]), [(&*copy[0], Likeness::Whole)]);
    let date = fs::metadata(&copy[0]).unwrap().modified().unwrap();
    fs::write(&copy[0], demo_of(2)).unwrap();
    let file = fs::File::options().write(true).open(&copy[0]).unwrap();
    file.set_modified(date).unwrap();
    drop(file);
    let mut cache = cache.by_drive(|_| Some(2));
    assert_eq!(find(&demo, &copy, &[], &mut cache).demos[0].copies, []);
}

#[test]
fn a_demo_no_longer_than_its_start_and_end_is_compared_whole() {
    let f = Folders::new("short");
    let demo = [f.write("demos/a.dem", &[1; 128 * 1024])];
    let copy = [f.write("backup/a.dem", &[1; 128 * 1024])];
    let found = find(&demo, &copy, &[], &mut KeyCache::default());
    assert_eq!(copies(&found.demos[0]), [(&*copy[0], Likeness::Whole)]);
    let demo = [f.write("demos/b.dem", &[1; 128 * 1024 + 1])];
    let copy = [f.write("backup/b.dem", &[1; 128 * 1024 + 1])];
    let found = find(&demo, &copy, &[], &mut KeyCache::default());
    assert_eq!(copies(&found.demos[0]), [(&*copy[0], Likeness::Ends)]);
}

/// Remembers all of `path` as read whole.
fn read_whole(cache: &mut KeyCache, path: &Path) {
    let (canonical, stamp) = (canonical_unopened(path), stamp_unopened(path).unwrap());
    cache.remember_contents(&canonical, stamp, crate::content_hashes(path).unwrap());
}

/// As a Studio before #1331 left it.
#[test]
fn an_entry_without_its_drive_is_read_anew_by_a_scan() {
    let f = Folders::new("no_drive");
    let demo = [f.write("demos/a.dem", &demo_of(1))];
    let copy = [f.write("backup/a.dem", &demo_of(1))];
    let mut cache = KeyCache::default();
    read_whole(&mut cache, &demo[0]);
    read_whole(&mut cache, &copy[0]);
    let mut cache = cache.by_drive(|_| Some(1));
    for reads in [2, 0] {
        let found = find(&demo, &copy, &[], &mut cache);
        assert_eq!(copies(&found.demos[0]), [(&*copy[0], Likeness::Ends)]);
        assert_eq!(found.reads, reads);
    }
}

#[test]
fn a_whole_copy_says_when_the_first_of_the_two_was_read() {
    let f = Folders::new("read_when");
    let demo = [f.write("demos/a.dem", &demo_of(1))];
    let copy = [f.write("backup/a.dem", &demo_of(1))];
    let mut cache = KeyCache::default();
    read_whole(&mut cache, &demo[0]);
    read_whole(&mut cache, &copy[0]);
    let file = f.0.join("audit_keys.json");
    cache.save(&file).unwrap();
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    for times in [(7, 9), (9, 7)] {
        for (path, at) in [(&demo[0], times.0), (&copy[0], times.1)] {
            let name = canonical_unopened(path).to_string_lossy().into_owned();
            json["entries"][&name]["full_at"] = at.into();
        }
        fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
        let found = find(&demo, &copy, &[], &mut KeyCache::load(&file));
        assert_eq!(found.demos[0].copies[0].read_whole_at, Some(7));
    }
}

#[test]
fn a_backup_file_that_can_not_be_read_is_named() {
    let f = Folders::new("unread");
    let demo = [f.write("demos/a.dem", &demo_of(1))];
    let gone = [f.0.join("backup/a.dem")];
    let found = find(&demo, &gone, &[], &mut KeyCache::default());
    assert_eq!(found.demos[0].copies, []);
    assert_eq!(found.unread_backups, gone);
}

#[test]
fn the_walk_names_the_folders_it_left_out() {
    let f = Folders::new("left_out");
    f.write("demos/a.dem", &demo_of(1));
    f.write("demos/node_modules/never.dem", &demo_of(1));
    let deep: PathBuf = std::iter::repeat_n("d", 33).collect();
    f.write(&format!("demos/{}/b.dem", deep.display()), &demo_of(2));
    let gone = f.0.join("gone");
    let walked = crate::scan_roots_and_left_out(
        &[f.0.join("demos"), gone.clone()],
        false,
        &AtomicBool::new(false),
        &None,
    );
    assert_eq!(walked.demos, [f.0.join("demos/a.dem")]);
    let mut left_out = walked.left_out;
    left_out.sort();
    assert_eq!(left_out, [f.0.join("demos").join(deep), gone]);
}

/// It may have been replaced along with the demo, under the same size and date.
#[test]
fn the_good_copy_of_a_bad_demo_is_looked_at_anew_unless_that_downloads_it() {
    let f = Folders::new("good_copy_anew");
    let demo = f.write("demos/a.dem", &demo_of(1));
    let copy = f.write("backup/a.dem", &demo_of(1));
    let mut cache = KeyCache::default();
    for path in [&demo, &copy] {
        let name = canonical_unopened(path);
        let stamp = crate::stamp_unopened(path).unwrap();
        cache.remember_contents(&name, stamp, crate::content_hashes(path).unwrap());
        cache.found_good(&name, stamp);
    }
    let stamp = crate::stamp_unopened(&demo).unwrap();
    let mut spoiled = demo_of(1);
    spoiled[100 * 1024] = 2;
    let other = f.write("spoiled.dem", &spoiled);
    let hashes = crate::content_hashes(&other).unwrap();
    cache.remember_contents(&canonical_unopened(&demo), stamp, hashes);
    let backups = [copy];
    for (cloud, reads) in [(&backups[..], 1), (&[], 2)] {
        let found = find(std::slice::from_ref(&demo), &backups, cloud, &mut cache);
        assert_eq!(found.reads, reads);
        assert!(found.demos[0].went_bad);
    }
}
