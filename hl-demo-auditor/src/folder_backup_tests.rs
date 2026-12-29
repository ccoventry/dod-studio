use super::*;
use crate::content_hashes;
use crate::test_support::Scratch;
use std::fs;
use std::time::{Duration, SystemTime};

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
    find_told(demos, backups, cloud, &|_| None, cache)
}

/// [`find`] on a cloud drive that tells `checksum` of a file.
fn find_told(
    demos: &[PathBuf],
    backups: &[PathBuf],
    cloud: &[PathBuf],
    checksum: &dyn Fn(&Path) -> Option<Md5>,
    cache: &mut KeyCache,
) -> FolderBackups {
    find_folder_backups(
        demos,
        backups,
        &mut BackupSearch {
            in_cloud: &mut |path| cloud.iter().any(|c| c == path),
            checksum: &mut |path| checksum(path),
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
            in_cloud: &mut |_| false,
            checksum: &mut |_| None,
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
fn a_whole_copy_says_when_it_was_read_not_when_the_demo_was() {
    let f = Folders::new("read_when");
    let demo = [f.write("demos/a.dem", &demo_of(1))];
    let copy = [f.write("backup/a.dem", &demo_of(1))];
    let mut cache = KeyCache::default();
    read_whole(&mut cache, &demo[0]);
    read_whole(&mut cache, &copy[0]);
    let file = f.0.join("audit_keys.json");
    cache.save(&file).unwrap();
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    for (path, at) in [(&demo[0], 7), (&copy[0], 9)] {
        let name = canonical_unopened(path).to_string_lossy().into_owned();
        json["entries"][&name]["full_at"] = at.into();
    }
    fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
    let found = find(&demo, &copy, &[], &mut KeyCache::load(&file));
    assert_eq!(found.demos[0].copies[0].read_whole_at, Some(9));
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

/// Stands in for a file's MD5.
fn md5(digit: char) -> Md5 {
    digit.to_string().repeat(32).parse().unwrap()
}

/// `path` as a compare that read all of it leaves it, with its MD5.
fn remember(cache: &mut KeyCache, path: &Path, md5: Md5) {
    let (canonical, stamp) = (canonical_unopened(path), stamp_unopened(path).unwrap());
    cache.remember_contents(&canonical, stamp, content_hashes(path).unwrap());
    cache.set_md5(&canonical, stamp, md5);
}

/// How each copy of the first demo was matched.
fn by_checksum(found: &FolderBackups) -> Vec<(Likeness, bool)> {
    let copies = found.demos[0].copies.iter();
    copies.map(|c| (c.likeness, c.by_checksum)).collect()
}

/// The checksum a cloud drive tells against the one remembered of the demo.
#[test]
fn a_checksum_settles_a_file_in_the_cloud_either_way() {
    let f = Folders::new("checksum");
    let demo = [f.write("demos/a.dem", &demo_of(1))];
    let copy = [f.write("backup/a.dem", &demo_of(9))];
    let mut cache = KeyCache::default();
    let told =
        |digit, cache: &mut KeyCache| find_told(&demo, &copy, &copy, &|_| Some(md5(digit)), cache);
    // Nothing is known of the demo's own yet: a compare can settle it.
    let found = told('a', &mut cache);
    assert_eq!(by_checksum(&found), [(Likeness::SizeOnly, true)]);
    assert_eq!(
        found.checksums,
        Checksums {
            told: 1,
            not_told: 0
        }
    );
    remember(&mut cache, &demo[0], md5('a'));
    let found = told('a', &mut cache);
    assert_eq!(by_checksum(&found), [(Likeness::Whole, true)]);
    assert_eq!(
        (found.demos[0].copies[0].read_whole_at, found.reads),
        (None, 0)
    );
    // The same name and size, and other contents.
    assert_eq!(by_checksum(&told('b', &mut cache)), []);
    // The drive stopped telling them.
    let found = find(&demo, &copy, &copy, &mut cache);
    assert_eq!(by_checksum(&found), [(Likeness::SizeOnly, false)]);
    assert_eq!(
        found.checksums,
        Checksums {
            told: 0,
            not_told: 1
        }
    );
}

/// By its size and name alone, the file would count for the wrong demo.
#[test]
fn a_checksum_finds_the_right_one_of_the_demos_of_a_size() {
    let f = Folders::new("checksum_crowded");
    let a = f.write("demos/a.dem", &demo_of(1));
    let b = f.write("demos/b.dem", &demo_of(2));
    let copy = [f.write("backup/a.dem", &demo_of(9))];
    let mut cache = KeyCache::default();
    remember(&mut cache, &a, md5('a'));
    remember(&mut cache, &b, md5('b'));
    let found = find_told(&[a, b], &copy, &copy, &|_| Some(md5('b')), &mut cache);
    assert_eq!(copies(&found.demos[0]), []);
    assert_eq!(copies(&found.demos[1]), [(&*copy[0], Likeness::Whole)]);
}

/// Two accounts of Google Drive's can show one file: it is no backup of itself,
/// and nothing told says that it isn't.
#[test]
fn two_files_in_the_cloud_are_only_ruled_out_by_their_checksums() {
    let f = Folders::new("checksum_both");
    let demo = f.write("demos/a.dem", &demo_of(1));
    let copy = f.write("backup/a.dem", &demo_of(9));
    let cloud = [demo.clone(), copy.clone()];
    let mut cache = KeyCache::default();
    let mut told = |of_copy: Option<char>| {
        let checksum = |path: &Path| match path == copy {
            true => of_copy.map(md5),
            false => Some(md5('a')),
        };
        let found = find_told(&cloud[..1], &cloud[1..], &cloud, &checksum, &mut cache);
        by_checksum(&found)
    };
    // No compare can settle it: reading either would download it.
    assert_eq!(told(Some('a')), [(Likeness::SizeOnly, false)]);
    assert_eq!(told(None), [(Likeness::SizeOnly, false)]);
    assert_eq!(told(Some('b')), []);
    // Nor once their starts and ends are known, as the Duplicates check leaves
    // them.
    let copy = f.write("backup/a.dem", &demo_of(1));
    let mut cache = KeyCache::default();
    find(&cloud[..1], &cloud[1..], &[], &mut cache);
    let same = |_: &Path| Some(md5('a'));
    let found = find_told(&cloud[..1], &[copy], &cloud, &same, &mut cache);
    assert_eq!(by_checksum(&found), [(Likeness::SizeOnly, false)]);
}

/// As the Duplicates check leaves them: it reads the ends of a file in Drive.
#[test]
fn a_file_in_the_cloud_with_known_ends_is_still_asked_for_its_checksum() {
    let f = Folders::new("checksum_ends");
    let demo = [f.write("demos/a.dem", &demo_of(1))];
    let copy = [f.write("backup/a.dem", &demo_of(1))];
    let mut cache = KeyCache::default();
    // Both are here: their ends are read.
    find(&demo, &copy, &[], &mut cache);
    let told = |digit, cache: &mut KeyCache| {
        by_checksum(&find_told(
            &demo,
            &copy,
            &copy,
            &|_| Some(md5(digit)),
            cache,
        ))
    };
    assert_eq!(told('a', &mut cache), [(Likeness::Ends, false)]);
    remember(&mut cache, &demo[0], md5('a'));
    assert_eq!(told('a', &mut cache), [(Likeness::Whole, true)]);
    assert_eq!(told('b', &mut cache), []);
}

/// A demo remembered from when it was here, and only in the cloud by now.
#[test]
fn a_checksum_can_not_be_compared_with_a_demo_that_would_be_downloaded() {
    let f = Folders::new("checksum_not_here");
    let demo = f.write("demos/a.dem", &demo_of(1));
    let copy = f.write("backup/a.dem", &demo_of(1));
    let mut cache = KeyCache::default();
    let stamp = stamp_unopened(&demo).unwrap();
    let hashes = content_hashes(&demo).unwrap();
    cache.remember_contents(&canonical_unopened(&demo), stamp, hashes);
    let cloud = [demo.clone(), copy.clone()];
    let told = |path: &Path| (path == copy).then(|| md5('a'));
    let found = find_told(&cloud[..1], &cloud[1..], &cloud, &told, &mut cache);
    assert_eq!(by_checksum(&found), [(Likeness::SizeOnly, false)]);
    // With its own MD5 remembered nothing has to be read any more.
    let mut known = KeyCache::default();
    remember(&mut known, &demo, md5('a'));
    let compared = |digit, cache: &mut KeyCache| {
        let told = |path: &Path| (path == copy).then(|| md5(digit));
        by_checksum(&find_told(&cloud[..1], &cloud[1..], &cloud, &told, cache))
    };
    assert_eq!(compared('a', &mut known), [(Likeness::Whole, true)]);
    assert_eq!(compared('b', &mut known), []);
    // Here, it can.
    let found = find_told(&cloud[..1], &cloud[1..], &cloud[1..], &told, &mut cache);
    assert_eq!(by_checksum(&found), [(Likeness::SizeOnly, true)]);
}

#[test]
fn two_files_here_are_compared_by_what_was_read_of_them() {
    let f = Folders::new("checksum_none_told");
    let demo = f.write("demos/a.dem", &demo_of(1));
    let copy = f.write("backup/a.dem", &demo_of(1));
    let mut cache = KeyCache::default();
    remember(&mut cache, &demo, md5('a'));
    remember(&mut cache, &copy, md5('a'));
    let found = find(&[demo], &[copy], &[], &mut cache);
    let copy = &found.demos[0].copies[0];
    assert_eq!((copy.likeness, copy.by_checksum), (Likeness::Whole, false));
    assert!(copy.read_whole_at.is_some());
}

/// One demo in two scanned folders of the cloud doesn't crowd its size.
#[test]
fn demos_in_the_cloud_with_one_checksum_are_one_demo() {
    let f = Folders::new("checksum_uncrowded");
    let demos = [
        f.write("demos/1/a.dem", &demo_of(1)),
        f.write("demos/2/b.dem", &demo_of(1)),
    ];
    let copy = [f.write("backup/renamed.dem", &demo_of(1))];
    let told = |same: bool| {
        let checksum = |path: &Path| Some(md5(if same || path == demos[0] { 'a' } else { 'b' }));
        let found = find_told(&demos, &copy, &demos, &checksum, &mut KeyCache::default());
        found
            .demos
            .iter()
            .map(|d| d.copies.len())
            .collect::<Vec<_>>()
    };
    assert_eq!(told(true), [1, 1]);
    assert_eq!(told(false), [0, 0]);
}

/// Its drive tells the checksum of before the change until it has uploaded it.
#[test]
fn a_copy_overwritten_since_its_checksum_was_told_is_a_size_match() {
    let f = Folders::new("checksum_old");
    let demo = [f.write("demos/a.dem", &demo_of(1))];
    let copy = [f.write("backup/a.dem", &demo_of(1))];
    let mut cache = KeyCache::default();
    remember(&mut cache, &demo[0], md5('a'));
    let found = |cache: &mut KeyCache| {
        by_checksum(&find_told(&demo, &copy, &copy, &|_| Some(md5('a')), cache))
    };
    assert_eq!(found(&mut cache), [(Likeness::Whole, true)]);
    fs::write(&copy[0], demo_of(9)).unwrap();
    let later = SystemTime::now() + Duration::from_secs(5);
    let file = fs::File::options().write(true).open(&copy[0]).unwrap();
    file.set_modified(later).unwrap();
    assert_eq!(found(&mut cache), [(Likeness::SizeOnly, false)]);
}

/// Its damaged copy has the checksum too, and the good one still says what the
/// demo was: only a compare of all of them can call it good again.
#[test]
fn a_check_keeps_the_mark_of_a_demo_in_the_cloud_that_went_bad() {
    let f = Folders::new("checksum_marked");
    let demo = f.write("demos/a.dem", &demo_of(1));
    let backups = [
        f.write("backup/bad.dem", &demo_of(9)),
        f.write("backup/good.dem", &demo_of(1)),
    ];
    let mut cache = KeyCache::default();
    remember(&mut cache, &backups[0], md5('b'));
    remember(&mut cache, &backups[1], md5('a'));
    let (name, stamp) = (canonical_unopened(&demo), stamp_unopened(&demo).unwrap());
    cache.remember_contents(&name, stamp, content_hashes(&demo).unwrap());
    cache.found_good(&name, stamp);
    cache.found_another(&name, stamp);
    let cloud = [demo.clone()];
    for _ in 0..2 {
        let found = find_told(&cloud, &backups, &cloud, &|_| Some(md5('b')), &mut cache);
        assert!(found.demos[0].went_bad);
        let good = [DifferentFile {
            path: backups[1].clone(),
            damaged: Damaged::Demo,
        }];
        assert_eq!(found.demos[0].different, good);
    }
}

/// `path` as Studio's analysis of it leaves it.
fn analyse(cache: &mut KeyCache, path: &Path, md5: Md5) {
    let (canonical, stamp) = (canonical_unopened(path), stamp_unopened(path).unwrap());
    let hashes = content_hashes(path).unwrap();
    cache.remember_analysed(&canonical, (stamp, None), hashes, md5);
}

/// The analysis stands for the demo, never for its backup: Windows may have had
/// that one's bytes in memory still.
#[test]
fn an_analysed_demo_needs_no_read_and_its_backup_does() {
    let f = Folders::new("analysed");
    let demo = [f.write("demos/a.dem", &demo_of(1))];
    let copy = [f.write("backup/a.dem", &demo_of(1))];
    let mut cache = KeyCache::default();
    analyse(&mut cache, &demo[0], md5('a'));
    analyse(&mut cache, &copy[0], md5('a'));
    let found = |cache: &mut KeyCache| by_checksum(&find(&demo, &copy, &[], cache));
    assert_eq!(found(&mut cache), [(Likeness::Ends, false)]);
    remember(&mut cache, &copy[0], md5('a'));
    assert_eq!(found(&mut cache), [(Likeness::Whole, false)]);

    // Against the checksum its cloud drive tells of the copy, analysed or not.
    let mut cache = KeyCache::default();
    analyse(&mut cache, &demo[0], md5('a'));
    analyse(&mut cache, &copy[0], md5('a'));
    let mut told = |digit| {
        let checksum = |_: &Path| Some(md5(digit));
        by_checksum(&find_told(&demo, &copy, &copy, &checksum, &mut cache))
    };
    assert_eq!(told('a'), [(Likeness::Whole, true)]);
    assert_eq!(told('b'), []);
}

/// What proves no backup can still tell that a file is none.
#[test]
fn a_file_analysed_as_another_demo_is_no_copy() {
    let f = Folders::new("analysed_other");
    let whole = demo_of(1);
    let mut damaged = whole.clone();
    let middle = damaged.len() / 2;
    damaged[middle] ^= 1;
    let demo = [f.write("demos/a.dem", &whole)];
    let copy = [f.write("backup/a.dem", &damaged)];
    for cloud in [&[][..], &copy] {
        let mut cache = KeyCache::default();
        analyse(&mut cache, &demo[0], md5('a'));
        assert_ne!(by_checksum(&find(&demo, &copy, cloud, &mut cache)), []);
        analyse(&mut cache, &copy[0], md5('b'));
        assert_eq!(by_checksum(&find(&demo, &copy, cloud, &mut cache)), []);
    }
}

/// Two accounts of Google Drive's can show one file, and an analysis reads it
/// through either.
#[test]
fn a_demo_analysed_from_the_cloud_is_not_its_own_backup() {
    let f = Folders::new("analysed_in_cloud");
    let demo = [f.write("one/a.dem", &demo_of(1))];
    let copy = [f.write("other/a.dem", &demo_of(1))];
    let cloud = [demo[0].clone(), copy[0].clone()];
    let found = |checksum, cache: &mut KeyCache| {
        by_checksum(&find_told(&demo, &copy, &cloud, &|_| checksum, cache))
    };
    for checksum in [None, Some(md5('a'))] {
        let mut cache = KeyCache::default();
        analyse(&mut cache, &demo[0], md5('a'));
        analyse(&mut cache, &copy[0], md5('a'));
        assert_eq!(found(checksum, &mut cache), [(Likeness::SizeOnly, false)]);
        // Nor where the other one was read whole.
        let (canonical, stamp) = (
            canonical_unopened(&copy[0]),
            stamp_unopened(&copy[0]).unwrap(),
        );
        cache.remember_contents(&canonical, stamp, content_hashes(&copy[0]).unwrap());
        assert_eq!(found(checksum, &mut cache), [(Likeness::SizeOnly, false)]);
    }
}
