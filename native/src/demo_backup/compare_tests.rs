//! Tests of `compare.rs`, on `tests.rs`'s folders.

use super::*;
use crate::demo_backup::compare::{CompareTools, ReadFile, compare_demos_with};
use crate::demo_backup::whole_read::{ReadError, ReadWhole};
use crate::shared::partial_copy::CHUNK_BYTES;
use hl_demo_auditor::{Md5, Md5Reader, canonical_unopened, stamp_unopened};

/// `long_demo(1)` with one byte changed that neither its start nor its end has.
fn damaged() -> Vec<u8> {
    let mut middle = long_demo(1);
    middle[1024 * 1024] ^= 1;
    middle
}

fn with_copies(demo: &Path, copies: &[&Path]) -> DemoAndCopies {
    DemoAndCopies {
        demo: text(demo),
        copies: copies.iter().map(|c| text(c)).collect(),
    }
}

/// Compares `demos` where the drives say `told` and `in_cloud` names the files
/// that are only in the cloud, on the test's own cache file.
fn compare_with(
    f: &Folders,
    demos: &[DemoAndCopies],
    told: Answer,
    in_cloud: &mut dyn FnMut(&Path) -> bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&CompareProgress),
) -> CompareReport {
    let cloud: InCloud<'_> = (in_cloud, &mut |_| None);
    compare_in_cloud(f, demos, told, cloud, cancel, progress)
}

/// Which files are only in the cloud, and the checksum its drive tells of one.
type InCloud<'a> = (
    &'a mut dyn FnMut(&Path) -> bool,
    &'a mut dyn FnMut(&Path) -> Option<Md5>,
);

/// [`compare_with`] on a cloud drive that tells checksums.
fn compare_in_cloud(
    f: &Folders,
    demos: &[DemoAndCopies],
    told: Answer,
    cloud: InCloud<'_>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&CompareProgress),
) -> CompareReport {
    let read = &mut ReadWhole::from_drive;
    compare_job(f, demos, (told, false), (cloud, read), cancel, progress)
}

/// [`compare_in_cloud`], or with `again` the job that reads all backups again,
/// its files read by `read`.
fn compare_job(
    f: &Folders,
    demos: &[DemoAndCopies],
    (told, again): (Answer, bool),
    ((in_cloud, checksum), read): (InCloud<'_>, &mut ReadFile<'_>),
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&CompareProgress),
) -> CompareReport {
    let roots = outermost_roots(&[text(&f.path("demos"))]);
    let backups = outermost_roots(&[text(&f.path("backup"))]);
    let mut ask = |_: &Pair<'_>| of_trees(told);
    let mut tools = CompareTools {
        in_cloud,
        checksum,
        own: OwnFolders::new(&mut ask),
        read,
        cache: &mut audit_keys::load(&f.cache_file()),
        cache_file: &f.cache_file(),
        cancel,
        progress,
        again,
    };
    compare_demos_with(demos, (&roots, &backups), &mut tools)
}

/// [`compare_with`] on two disks, with nothing in the cloud.
fn compare(f: &Folders, demos: &[DemoAndCopies]) -> CompareReport {
    let cancel = AtomicBool::new(false);
    compare_with(
        f,
        demos,
        Answer::Apart,
        &mut |_| false,
        &cancel,
        &mut |_| {},
    )
}

fn found(report: &CompareReport) -> Vec<Found> {
    report.compared.iter().map(|c| c.found).collect()
}

/// What a scan says of the files that are no backup of its first demo.
fn told(scan: &Scan) -> Vec<&str> {
    let no_backup = scan.demos[0].no_backup.iter();
    no_backup.map(|file| file.why.as_str()).collect()
}

/// Changes `demo`'s date, as a tool that touches files does.
fn touch(demo: &Path, at: SystemTime) {
    let file = fs::File::options().write(true).open(demo).unwrap();
    file.set_modified(at).unwrap();
}

/// Whose word deletes demos: damage that the ends don't show.
#[test]
fn only_a_whole_compare_tells_a_damaged_copy_from_a_good_one() {
    let f = Folders::new("compare");
    let good = f.write("demos/good.dem", &long_demo(2));
    let bad = f.write("demos/bad.dem", &long_demo(1));
    let good_copy = f.write("backup/good.dem", &long_demo(2));
    let bad_copy = f.write("backup/bad.dem", &damaged());
    let likeness = |scan: &Scan| -> Vec<Option<Likeness>> {
        let demos = scan.demos.iter();
        demos
            .map(|d| d.copies.first().map(|c| c.likeness))
            .collect()
    };
    assert_eq!(likeness(&f.scan()), [Some(Likeness::Ends); 2]);

    let request = CompareRequest {
        demos: vec![
            with_copies(&bad, &[&bad_copy]),
            with_copies(&good, &[&good_copy]),
        ],
        folders: vec![text(&f.path("demos"))],
        backups: vec![text(&f.path("backup"))],
        again: false,
    };
    let cancel = AtomicBool::new(false);
    let report = compare_demos(&request, &f.cache_file(), &cancel, &mut |_| {}).unwrap();
    assert_eq!(found(&report), [Found::Different, Found::Same]);
    let why = report.compared[0].why.clone();
    assert_eq!((report.failed, report.cancelled), (vec![], false));

    let scan = f.scan();
    assert_eq!(likeness(&scan), [None, Some(Likeness::Whole)]);
    // And the next check still says which file to keep.
    let warned = &scan.demos[0].no_backup;
    assert!(warned[0].why.contains("Keep both"), "{warned:?}");
    assert_eq!(told(&scan), Vec::from_iter(why));
    assert_eq!(scan.demos[1].no_backup.len(), 0);
    assert!(scan.demos[1].copies[0].read_whole_at.is_some());
}

#[test]
fn the_copies_are_tried_until_one_is_the_same() {
    let f = Folders::new("compare_until");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copies = [
        f.write("backup/1.dem", &damaged()),
        f.write("backup/2.dem", &long_demo(1)),
        f.write("backup/3.dem", &long_demo(1)),
    ];
    let copies: Vec<&Path> = copies.iter().map(PathBuf::as_path).collect();
    let report = compare(&f, &[with_copies(&demo, &copies)]);
    assert_eq!(found(&report), [Found::Different, Found::Same]);
}

/// A drive with a bad sector, or a copy deleted since the check.
#[test]
fn a_copy_that_can_not_be_read_is_told_from_one_not_looked_at() {
    let f = Folders::new("compare_unread");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let gone = f.path("backup/gone.dem");
    // Opens on no system as a file does, and is there.
    let folder = f.path("backup/folder.dem");
    fs::create_dir_all(&folder).unwrap();
    let there = f.write("backup/a.dem", &long_demo(1));
    let report = compare(&f, &[with_copies(&demo, &[&gone, &folder, &there])]);
    let all = [Found::Unreadable, Found::Unreadable, Found::Same];
    assert_eq!(found(&report), all);
    let why = report.compared[0].why.as_deref().unwrap();
    assert!(why.contains("gone.dem could not be read"), "{why}");
    assert_eq!(report.compared[2].why, None);
    assert_eq!(report.failed, []);
    // The demo itself: its copy may be the only good one.
    let bad = f.path("demos/bad.dem");
    fs::create_dir_all(&bad).unwrap();
    let report = compare(&f, &[with_copies(&bad, &[&there])]);
    assert_eq!(report.compared, []);
    assert!(report.failed[0].why.contains("bad.dem could not be read"));
}

#[test]
fn a_backup_folder_that_goes_away_stops_the_compare() {
    let f = Folders::new("compare_pulled_out");
    let demos: Vec<_> = (1..=3)
        .map(|i| {
            let demo = f.write(&format!("demos/{i}.dem"), &long_demo(i));
            with_copies(
                &demo,
                &[&f.write(&format!("backup/{i}.dem"), &long_demo(i))],
            )
        })
        .collect();
    let mut last = 0;
    let report = compare_with(
        &f,
        &demos,
        Answer::Apart,
        &mut |_| false,
        &AtomicBool::new(false),
        &mut |p| {
            if p.demo == 2 && last != 2 {
                fs::remove_dir_all(f.path("backup")).unwrap();
            }
            last = p.demo;
        },
    );
    assert_eq!(found(&report), [Found::Same]);
    assert!(report.stopped.is_some());
    assert_eq!((last, report.failed), (2, vec![]));
}

/// A drive pulled out while a copy on it is read, with minutes gone into the
/// demo: that is no word on the copy.
#[test]
fn a_backup_folder_that_goes_away_during_a_read_says_nothing_of_the_copy() {
    let f = Folders::new("compare_pulled_mid");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let mut gone = false;
    let report = compare_with(
        &f,
        &[with_copies(&demo, &[&copy])],
        Answer::Apart,
        &mut |_| false,
        &AtomicBool::new(false),
        &mut |p| {
            // The demo is read, its copy not opened yet.
            if p.done_bytes == long_demo(1).len() as u64 / 2 && !gone {
                gone = true;
                fs::remove_dir_all(f.path("backup")).unwrap();
            }
        },
    );
    assert!(gone);
    assert_eq!((report.compared, report.failed), (vec![], vec![]));
    assert!(report.stopped.is_some());
}

/// The last bytes came, and then the drive went: the file has no date to go by,
/// as one that was written to. Windows deletes no folder with an open file.
#[cfg(unix)]
#[test]
fn a_drive_gone_as_the_copy_was_read_is_not_a_changed_file() {
    let f = Folders::new("compare_pulled_last");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let report = compare_with(
        &f,
        &[with_copies(&demo, &[&copy])],
        Answer::Apart,
        &mut |_| false,
        &AtomicBool::new(false),
        &mut |p| {
            if p.done_bytes > p.total_bytes / 2 {
                let _ = fs::remove_dir_all(f.path("backup"));
            }
        },
    );
    assert_eq!((report.compared, report.failed), (vec![], vec![]));
    assert!(report.stopped.is_some());
}

#[cfg(unix)]
#[test]
fn a_demo_drive_gone_during_a_compare_is_not_a_changed_file() {
    // As the demo is read, and as its copy is.
    for part in [0.4, 0.9] {
        let f = Folders::new(&format!("compare_demos_pulled_{part}"));
        let demo = f.write("demos/a.dem", &long_demo(1));
        let copy = f.write("backup/a.dem", &long_demo(1));
        let report = compare_with(
            &f,
            &[with_copies(&demo, &[&copy])],
            Answer::Apart,
            &mut |_| false,
            &AtomicBool::new(false),
            &mut |p| {
                if p.done_bytes as f64 >= p.total_bytes as f64 * part {
                    let _ = fs::remove_dir_all(f.path("demos"));
                }
            },
        );
        assert_eq!(report.compared, []);
        assert!(
            report.failed[0].why.contains("can't be reached"),
            "{report:?}"
        );
    }
}

/// Its demo can be gigabytes on a slow drive.
#[test]
fn a_demo_is_not_read_for_a_copy_that_is_gone() {
    let f = Folders::new("compare_gone_first");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let mut reads = 0;
    let report = compare_with(
        &f,
        &[with_copies(&demo, &[&f.path("backup/gone.dem")])],
        Answer::Apart,
        &mut |_| false,
        &AtomicBool::new(false),
        &mut |p| reads += usize::from(!p.done_bytes.is_multiple_of(p.total_bytes)),
    );
    assert_eq!(found(&report), [Found::Unreadable]);
    assert_eq!(reads, 0);
}

#[test]
fn a_file_that_differs_since_the_check_blames_neither() {
    let f = Folders::new("compare_replaced");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(2));
    let report = compare(&f, &[with_copies(&demo, &[&copy])]);
    assert_eq!(found(&report), [Found::Different]);
    let why = report.compared[0].why.as_deref().unwrap();
    assert!(why.contains("doesn't start and end as this demo does any more"));
    assert!(why.ends_with("Keep both until you know which."), "{why}");
    let copy = f.write("backup/b.dem", &damaged());
    let report = compare(&f, &[with_copies(&demo, &[&copy])]);
    let why = report.compared[0].why.as_deref().unwrap();
    assert!(why.contains("Keep both"), "{why}");
}

/// Windows keeps a writer out while a file is read.
#[cfg(unix)]
#[test]
fn a_file_that_gets_shorter_while_it_is_read_changed() {
    let f = Folders::new("compare_shrinks");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let mut cut = false;
    let read = ReadWhole::of(&demo, &AtomicBool::new(false), &mut |_| {
        if !cut {
            cut = true;
            let file = fs::File::options().write(true).open(&demo).unwrap();
            file.set_len(100).unwrap();
        }
    });
    let why = read.unwrap_err().to_string();
    assert!(why.contains("changed while"), "{why}");
}

/// A drive pulled out: the job has to see that, not take it for a change.
#[cfg(unix)]
#[test]
fn a_file_gone_while_it_is_read_stays_a_failed_read() {
    let f = Folders::new("compare_gone_mid");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let read = ReadWhole::of(&demo, &AtomicBool::new(false), &mut |_| {
        if let Ok(file) = fs::File::options().write(true).open(&demo) {
            file.set_len(100).unwrap();
            fs::remove_file(&demo).unwrap();
        }
    });
    let why = read.unwrap_err().to_string();
    assert!(why.contains("could not be read"), "{why}");
}

#[cfg(windows)]
#[test]
fn a_locked_copy_says_nothing() {
    let f = Folders::new("compare_locked");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let holder = fs::File::open(&copy).unwrap();
    holder.lock().unwrap();
    let report = compare(&f, &[with_copies(&demo, &[&copy])]);
    assert_eq!(report.compared, []);
    assert!(report.failed[0].why.contains("being written"), "{report:?}");
    drop(holder);
}

#[test]
fn a_copy_whose_folder_is_gone_says_so() {
    let f = Folders::new("compare_folder_gone");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let report = compare(&f, &[with_copies(&demo, &[&f.path("usb/a.dem")])]);
    assert_eq!((report.compared, report.stopped), (vec![], None));
    assert!(report.failed[0].why.contains("can't be reached"));
}

#[test]
fn a_cancel_is_heard_between_demos_that_need_no_reading() {
    let f = Folders::new("compare_cancel_idle");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let mut asked = 0;
    let report = compare_with(
        &f,
        &vec![with_copies(&demo, &[&copy]); 5],
        Answer::Apart,
        &mut |_| {
            asked += 1;
            true
        },
        &AtomicBool::new(true),
        &mut |_| {},
    );
    assert!(report.cancelled);
    assert_eq!(asked, 0);
}

#[test]
fn a_copy_in_the_cloud_that_studio_remembers_whole_is_compared() {
    let f = Folders::new("compare_cloud_known");
    let demo = f.write("demos/a.dem", &long_demo(1));
    f.copy(&[&demo]);
    let copy = f.path("backup/demos/a.dem");
    touch(&demo, SystemTime::now() + Duration::from_secs(60));
    assert_eq!(f.scan().demos[0].copies[0].likeness, Likeness::Ends);
    let report = compare_with(
        &f,
        &[with_copies(&demo, &[&copy])],
        Answer::Apart,
        &mut |path| path == copy,
        &AtomicBool::new(false),
        &mut |_| {},
    );
    assert_eq!(found(&report), [Found::Same]);
}

/// Two shares of one server, the demos' only to read.
#[test]
fn a_copy_studio_made_is_compared_where_the_drives_do_not_tell() {
    let f = Folders::new("compare_own_sure");
    let demo = f.write("demos/a.dem", &long_demo(1));
    f.copy(&[&demo]);
    let pair = with_copies(&demo, &[&f.path("backup/demos/a.dem")]);
    touch(&demo, SystemTime::now() + Duration::from_secs(60));
    let compare = |told| {
        let (cancel, demos) = (AtomicBool::new(false), std::slice::from_ref(&pair));
        let report = compare_with(&f, demos, told, &mut |_| false, &cancel, &mut |_| {});
        found(&report)
    };
    assert_eq!(compare(Answer::CantTell), [Found::Same]);
    assert_eq!(compare(Answer::One), [Found::TheDemo]);
}

/// People delete by the day a copy was last read.
#[test]
fn a_remembered_copy_keeps_the_day_it_was_read() {
    let f = Folders::new("compare_day");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let report = compare(&f, &[with_copies(&demo, &[&copy])]);
    let read_now = report.compared[0].read_whole_at.unwrap();
    let mut saved: serde_json::Value =
        serde_json::from_slice(&fs::read(f.cache_file()).unwrap()).unwrap();
    for (path, entry) in saved["entries"].as_object_mut().unwrap() {
        if Path::new(path).ends_with("backup/a.dem") {
            assert_eq!(entry["full_at"], read_now);
            entry["full_at"] = 1000.into();
        }
    }
    fs::write(f.cache_file(), saved.to_string()).unwrap();
    touch(&demo, SystemTime::now() + Duration::from_secs(60));
    let report = compare(&f, &[with_copies(&demo, &[&copy])]);
    assert_eq!(report.compared[0].read_whole_at, Some(1000));
}

#[test]
fn a_job_saves_what_it_compared_as_it_goes() {
    let f = Folders::new("compare_saves");
    let demos: Vec<_> = (1..=6)
        .map(|i| {
            let demo = f.write(&format!("demos/{i}.dem"), &long_demo(i));
            with_copies(
                &demo,
                &[&f.write(&format!("backup/{i}.dem"), &long_demo(i))],
            )
        })
        .collect();
    let mut saved_at = None;
    let cancel = AtomicBool::new(false);
    compare_with(
        &f,
        &demos,
        Answer::Apart,
        &mut |_| false,
        &cancel,
        &mut |p| {
            if saved_at.is_none() && f.cache_file().exists() {
                saved_at = Some(p.demo);
            }
        },
    );
    assert_eq!(saved_at, Some(6), "a Studio closed here knows five demos");
}

#[test]
fn the_bar_never_goes_back_for_a_second_copy() {
    let f = Folders::new("compare_bar");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copies = [
        f.write("backup/1.dem", &damaged()),
        f.write("backup/2.dem", &long_demo(1)),
    ];
    let mut seen = Vec::new();
    compare_with(
        &f,
        &[with_copies(&demo, &[&copies[0], &copies[1]])],
        Answer::Apart,
        &mut |_| false,
        &AtomicBool::new(false),
        &mut |p| seen.push(p.done_bytes),
    );
    assert!(seen.is_sorted(), "{seen:?}");
}

/// Half a copy, or one that a sync program is writing.
#[test]
fn a_copy_written_to_while_it_is_read_says_nothing() {
    let f = Folders::new("compare_copy_changed");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let half = long_demo(1).len() as u64 / 2;
    let mut touched = false;
    let report = compare_with(
        &f,
        &[with_copies(&demo, &[&copy])],
        Answer::Apart,
        &mut |_| false,
        &AtomicBool::new(false),
        &mut |p| {
            // Windows keeps writers out, but not a change of the date.
            if p.done_bytes > half && !touched {
                touched = true;
                let later = SystemTime::now() + Duration::from_secs(60);
                let file = fs::File::options().write(true).open(&copy);
                if let Ok(file) = file {
                    file.set_modified(later).unwrap();
                }
            }
        },
    );
    if cfg!(windows) {
        assert_eq!(found(&report), [Found::Same]);
    } else {
        assert_eq!(report.compared, []);
        assert!(report.failed[0].why.contains("changed while"), "{report:?}");
    }
}

#[test]
fn a_file_only_in_the_cloud_is_not_read() {
    let f = Folders::new("compare_cloud");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    for far in [&demo, &copy] {
        let report = compare_with(
            &f,
            &[with_copies(&demo, &[&copy])],
            Answer::Apart,
            &mut |path| path == far,
            &AtomicBool::new(false),
            &mut |p| assert_eq!(p.done_bytes % p.total_bytes, 0, "nothing is read"),
        );
        assert_eq!(report.compared, []);
        assert!(report.failed[0].why.contains("only in the cloud"));
        // Back Up asks before it downloads one.
        assert_eq!(report.in_cloud.len(), usize::from(far == &demo));
    }
}

/// A demo compared with itself is the same, and no backup.
#[test]
fn a_copy_that_is_or_may_be_the_demo_is_not_compared() {
    let f = Folders::new("compare_itself");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let link = f.path("backup/link.dem");
    fs::hard_link(&demo, &link).unwrap();
    for (told, copy, is_demo, why) in [
        (Answer::One, &copy, Found::TheDemo, "is the demo itself"),
        (
            Answer::CantTell,
            &copy,
            Found::MayBeDemo,
            "may be the demo itself",
        ),
        (Answer::Apart, &link, Found::TheDemo, "is the demo itself"),
    ] {
        let report = compare_with(
            &f,
            &[with_copies(&demo, &[copy])],
            told,
            &mut |_| false,
            &AtomicBool::new(false),
            &mut |_| {},
        );
        assert_eq!(found(&report), [is_demo]);
        let text = report.compared[0].why.as_deref().unwrap();
        assert!(text.contains(why), "{report:?}");
    }
    let elsewhere = f.write("elsewhere/a.dem", &long_demo(1));
    let report = compare(&f, &[with_copies(&demo, &[&elsewhere])]);
    assert!(report.failed[0].why.contains("not a demo in one of"));
}

/// It may be of another stick that was at this letter.
#[test]
fn what_is_remembered_without_its_drive_is_read_again() {
    let f = Folders::new("compare_no_drive");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let mut before = KeyCache::default();
    let no_cancel = AtomicBool::new(false);
    let read = ReadWhole::of(&demo, &no_cancel, &mut |_| {}).unwrap();
    read.remember(&demo, &mut before);
    assert!(ReadWhole::remembered(&demo, &before).is_some());
    before.save(&f.cache_file()).unwrap();
    let now = KeyCache::load(&f.cache_file()).by_drive(|_| Some(1));
    assert!(ReadWhole::remembered(&demo, &now).is_none());
}

#[test]
fn a_demo_changed_while_its_copy_is_read_is_not_the_same() {
    let f = Folders::new("compare_changed");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let size = long_demo(1).len() as u64;
    let mut changed = false;
    let report = compare_with(
        &f,
        &[with_copies(&demo, &[&copy])],
        Answer::Apart,
        &mut |_| false,
        &AtomicBool::new(false),
        &mut |p| {
            // The second half is the copy's.
            if p.done_bytes > size / 2 && !changed {
                changed = true;
                fs::write(&demo, damaged()).unwrap();
                touch(&demo, SystemTime::now() + Duration::from_secs(60));
            }
        },
    );
    assert!(changed);
    assert_eq!(report.compared, []);
    assert!(report.failed[0].why.contains("changed while"), "{report:?}");
}

#[test]
fn a_cancel_keeps_what_was_compared_and_the_next_job_reads_only_the_rest() {
    let f = Folders::new("compare_cancel");
    let files: Vec<_> = (1..=2)
        .map(|i| {
            let demo = f.write(&format!("demos/{i}.dem"), &long_demo(i));
            (demo, f.write(&format!("backup/{i}.dem"), &long_demo(i)))
        })
        .collect();
    let demos: Vec<_> = files.iter().map(|(d, c)| with_copies(d, &[c])).collect();
    let cancel = AtomicBool::new(false);
    let report = compare_with(
        &f,
        &demos,
        Answer::Apart,
        &mut |_| false,
        &cancel,
        &mut |p| cancel.store(p.demo == 2, Ordering::Relaxed),
    );
    assert!(report.cancelled);
    assert_eq!(found(&report), [Found::Same]);
    assert_eq!(report.failed, []);

    let size = long_demo(1).len() as u64;
    let mut seen = Vec::new();
    let report = compare_with(
        &f,
        &demos,
        Answer::Apart,
        &mut |_| false,
        &AtomicBool::new(false),
        &mut |p| {
            assert_eq!((p.demos, p.total_bytes), (2, 2 * size));
            seen.push(p.done_bytes);
        },
    );
    assert_eq!(found(&report), [Found::Same; 2]);
    assert_eq!(seen[..2], [0, size], "the first is remembered");
    assert!(seen.is_sorted(), "{seen:?}");
    assert_eq!(seen.last(), Some(&(2 * size)));
}

/// Reads all backups of `demos` again, on two disks, by `read`.
fn read_again_by(
    f: &Folders,
    demos: &[DemoAndCopies],
    read: &mut ReadFile<'_>,
    progress: &mut dyn FnMut(&CompareProgress),
) -> CompareReport {
    let on_disk: InCloud<'_> = (&mut |_| false, &mut |_| None);
    let cancel = AtomicBool::new(false);
    let job = (Answer::Apart, true);
    compare_job(f, demos, job, (on_disk, read), &cancel, progress)
}

fn read_again(f: &Folders, demos: &[DemoAndCopies]) -> CompareReport {
    read_again_by(f, demos, &mut ReadWhole::from_drive, &mut |_| {})
}

/// Writes `contents` over `file` and leaves its date, as a failing drive does.
fn spoil(file: &Path, contents: &[u8]) {
    let date = fs::metadata(file).unwrap().modified().unwrap();
    fs::write(file, contents).unwrap();
    touch(file, date);
}

/// A drive with a bad sector in `bad`: its size and date still show.
fn bad_sector_in(
    bad: &Path,
) -> impl FnMut(&Path, &AtomicBool, &mut dyn FnMut(u64)) -> Result<ReadWhole, ReadError> {
    let bad = bad.to_path_buf();
    move |path, cancel, on_bytes| match path == bad {
        true => Err(ReadError::Failed {
            path: path.to_path_buf(),
            source: std::io::Error::other("bad sector"),
        }),
        false => ReadWhole::from_drive(path, cancel, on_bytes),
    }
}

fn whys(report: &CompareReport) -> Vec<&str> {
    let compared = report.compared.iter();
    compared.filter_map(|c| c.why.as_deref()).collect()
}

#[test]
fn a_backup_that_went_bad_since_is_found_when_it_is_read_again() {
    let f = Folders::new("again_bad_copy");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copies = [
        f.write("backup/a.dem", &long_demo(1)),
        f.write("backup/b.dem", &long_demo(1)),
    ];
    let pair = [with_copies(&demo, &[&copies[0], &copies[1]])];
    // Each copy is read, not just one.
    assert_eq!(found(&read_again(&f, &pair)), [Found::Same; 2]);
    // The second one, with a good one before it.
    spoil(&copies[1], &damaged());
    // Neither a check nor a plain compare can know.
    let whole = |scan: &Scan| -> Vec<_> {
        let copies = scan.demos[0].copies.iter();
        copies.map(|c| c.likeness).collect()
    };
    assert_eq!(whole(&f.scan()), [Likeness::Whole; 2]);
    assert_eq!(found(&compare(&f, &pair)), [Found::Same]);

    let report = read_again(&f, &pair);
    assert_eq!(found(&report), [Found::Same, Found::Different]);
    assert!(whys(&report)[0].contains("the copy was damaged"));
    let scan = f.scan();
    assert_eq!(whole(&scan), [Likeness::Whole]);
    // The next check still knows which of the two it is.
    assert_eq!(told(&scan), whys(&report));
}

#[test]
fn a_demo_that_went_bad_since_is_told_from_its_good_backups() {
    let f = Folders::new("again_bad_demo");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copies = ["1", "2"].map(|n| f.write(&format!("backup/{n}.dem"), &long_demo(1)));
    let pair = [with_copies(&demo, &[&copies[0], &copies[1]])];
    read_again(&f, &pair);
    spoil(&demo, &damaged());
    let mut reads = Vec::new();
    let mut read = |path: &Path, cancel: &AtomicBool, on_bytes: &mut dyn FnMut(u64)| {
        reads.push(path.to_path_buf());
        ReadWhole::from_drive(path, cancel, on_bytes)
    };
    let report = read_again_by(&f, &pair, &mut read, &mut |_| {});
    // The demo is read once for both.
    assert_eq!(reads, [demo.clone(), copies[0].clone(), copies[1].clone()]);
    assert_eq!(found(&report), [Found::DemoWentBad; 2]);
    assert!(
        whys(&report)
            .iter()
            .all(|why| why.contains("Keep that copy"))
    );
    assert_eq!(report.failed, []);
    assert_eq!(report.went_bad, [text(&demo)]);
    // The next check still says so.
    let bad = f.scan();
    assert_eq!(bad.demos[0].copies[0].likeness, Likeness::Ends);
    assert!(bad.demos[0].went_bad);
    // Not repaired, it is found again, also where only one of the two is read.
    assert_eq!(found(&compare(&f, &pair)), [Found::DemoWentBad; 2]);
    assert!(f.scan().demos[0].went_bad);
    // Repaired as the row says, with the same date, it is backed up again.
    spoil(&demo, &long_demo(1));
    assert_eq!(found(&compare(&f, &pair)), [Found::Same; 2]);
    let good = f.scan();
    assert_eq!(good.demos[0].copies[0].likeness, Likeness::Whole);
    assert!(!good.demos[0].went_bad);
}

#[test]
fn two_alike_demos_are_told_the_same_of_the_copy_they_share() {
    let f = Folders::new("again_shared");
    let demos = ["a", "b"].map(|n| f.write(&format!("demos/{n}.dem"), &long_demo(1)));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let pairs = demos.each_ref().map(|demo| with_copies(demo, &[&copy]));
    read_again(&f, &pairs);
    spoil(&copy, &damaged());
    let report = read_again(&f, &pairs);
    assert_eq!(found(&report), [Found::Different; 2]);
    assert!(
        whys(&report)
            .iter()
            .all(|why| why.contains("the copy was damaged"))
    );
}

#[test]
fn a_backup_that_can_not_be_read_any_more_is_no_sure_one_at_the_next_check() {
    let f = Folders::new("again_unreadable");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let pair = [with_copies(&demo, &[&copy])];
    read_again(&f, &pair);
    let report = read_again_by(&f, &pair, &mut bad_sector_in(&copy), &mut |_| {});
    assert_eq!(found(&report), [Found::Unreadable]);
    assert_eq!(f.scan().demos[0].copies[0].likeness, Likeness::Ends);
}

#[test]
fn a_demo_that_can_not_be_read_is_tried_once_and_keeps_its_backups() {
    let f = Folders::new("again_unreadable_demo");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copies = ["1", "2"].map(|n| f.write(&format!("backup/{n}.dem"), &long_demo(1)));
    let pair = [with_copies(&demo, &[&copies[0], &copies[1]])];
    read_again(&f, &pair);
    let report = read_again_by(&f, &pair, &mut bad_sector_in(&demo), &mut |_| {});
    assert_eq!((report.compared.len(), report.failed.len()), (0, 1));
    assert!(report.failed[0].why.ends_with("Keep this demo's backups."));
    assert_eq!(f.scan().demos[0].copies[0].likeness, Likeness::Whole);
}

#[test]
fn a_damaged_demo_is_named_also_when_its_copy_was_not_read() {
    let f = Folders::new("again_cut_short");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let pair = [with_copies(&demo, &[&copy])];
    read_again(&f, &pair);
    let mut cancelled =
        |path: &Path, cancel: &AtomicBool, on_bytes: &mut dyn FnMut(u64)| match path == copy {
            true => Err(ReadError::Cancelled),
            false => ReadWhole::from_drive(path, cancel, on_bytes),
        };
    let report = read_again_by(&f, &pair, &mut cancelled, &mut |_| {});
    assert_eq!((report.cancelled, report.went_bad), (true, vec![]));

    spoil(&demo, &damaged());
    let report = read_again_by(&f, &pair, &mut cancelled, &mut |_| {});
    assert!(report.cancelled);
    assert_eq!(report.went_bad, [text(&demo)]);

    // Repaired and read, and then damaged again.
    spoil(&demo, &long_demo(1));
    compare(&f, &pair);
    spoil(&demo, &damaged());
    let mut unreadable = bad_sector_in(&copy);
    let report = read_again_by(&f, &pair, &mut unreadable, &mut |_| {});
    assert_eq!(found(&report), [Found::Unreadable]);
    assert_eq!(report.went_bad, [text(&demo)]);
}

/// A drive pulled out says nothing of the copies on it.
#[test]
fn a_backup_whose_drive_went_keeps_its_day() {
    let f = Folders::new("again_pulled");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let pair = [with_copies(&demo, &[&copy])];
    read_again(&f, &pair);
    let (backup, away) = (f.path("backup"), f.path("away"));
    let mut pulled = |path: &Path, cancel: &AtomicBool, on_bytes: &mut dyn FnMut(u64)| {
        if path == copy {
            fs::rename(&backup, &away).unwrap();
            return bad_sector_in(path)(path, cancel, on_bytes);
        }
        ReadWhole::from_drive(path, cancel, on_bytes)
    };
    let report = read_again_by(&f, &pair, &mut pulled, &mut |_| {});
    assert!(report.stopped.is_some() && report.compared.is_empty());
    fs::rename(&away, &backup).unwrap();
    assert_eq!(f.scan().demos[0].copies[0].likeness, Likeness::Whole);
}

#[test]
fn a_demo_only_in_the_cloud_is_named_once_for_all_its_backups() {
    let f = Folders::new("again_cloud_demo");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copies = ["1", "2"].map(|n| f.write(&format!("backup/{n}.dem"), &long_demo(1)));
    let pair = [with_copies(&demo, &[&copies[0], &copies[1]])];
    let in_cloud = &mut |path: &Path| path == demo;
    let cancel = AtomicBool::new(false);
    let report = compare_with(&f, &pair, Answer::Apart, in_cloud, &cancel, &mut |_| {});
    assert_eq!(report.failed.len(), 1);
}

/// Studio closed before the job ended must not call it a backup.
#[test]
fn a_bad_backup_is_saved_before_the_next_demo_is_read() {
    let f = Folders::new("again_saves");
    let pairs: Vec<_> = (1..=2)
        .map(|i| {
            let demo = f.write(&format!("demos/{i}.dem"), &long_demo(i));
            let copy = f.write(&format!("backup/{i}.dem"), &long_demo(i));
            with_copies(&demo, &[&copy])
        })
        .collect();
    read_again(&f, &pairs);
    spoil(&f.path("backup/1.dem"), &damaged());
    let mut at_the_second = None;
    let report = read_again_by(&f, &pairs, &mut ReadWhole::from_drive, &mut |p| {
        if p.demo == 2 && at_the_second.is_none() {
            at_the_second = Some(f.scan().demos[0].copies.len());
        }
    });
    assert_eq!(found(&report), [Found::Different, Found::Same]);
    assert_eq!(at_the_second, Some(0));
    assert!(!report.not_saved);
}

/// The demo's record goes, so a Studio that starts again doesn't trust it.
#[test]
fn a_demo_that_went_bad_is_saved_before_the_next_one_is_read() {
    let f = Folders::new("again_saves_demo");
    let pairs = [1, 2].map(|i| {
        let demo = f.write(&format!("demos/{i}.dem"), &long_demo(i));
        let copy = f.write(&format!("backup/{i}.dem"), &long_demo(i));
        with_copies(&demo, &[&copy])
    });
    read_again(&f, &pairs);
    let (demo, copy) = (f.path("demos/1.dem"), f.path("backup/1.dem"));
    spoil(&demo, &damaged());
    let mut read =
        |path: &Path, cancel: &AtomicBool, on_bytes: &mut dyn FnMut(u64)| match path == copy {
            true => Err(ReadError::InUse(path.to_path_buf())),
            false => ReadWhole::from_drive(path, cancel, on_bytes),
        };
    let mut known = None;
    read_again_by(&f, &pairs, &mut read, &mut |p| {
        if p.demo == 2 && known.is_none() {
            let cache = audit_keys::load(&f.cache_file());
            known = Some(ReadWhole::remembered(&demo, &cache).is_some());
        }
    });
    assert_eq!(known, Some(false));
}

/// A folder with something in it can't be replaced by a file.
fn block(file: &Path) {
    fs::create_dir_all(file.join("held")).unwrap();
}

fn unsaved_file(f: &Folders) -> PathBuf {
    f.cache_file().with_file_name("audit_keys.unsaved.json")
}

#[test]
fn a_job_says_when_its_memory_was_not_saved() {
    let f = Folders::new("again_not_saved");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let pair = [with_copies(&demo, &[&copy])];
    block(&f.cache_file());
    assert!(!compare(&f, &pair).not_saved, "it is in the other file");
    block(&unsaved_file(&f).with_extension("json.tmp"));
    assert!(compare(&f, &pair).not_saved);
    // What it finds bad would be lost, so nothing is read again.
    let report = read_again(&f, &pair);
    assert!(
        report
            .stopped
            .unwrap()
            .contains("audit_keys.unsaved.json (")
    );
    assert_eq!(report.compared, []);
}

/// The PC test's: found bad while another program held the memory file, and
/// Studio closed before it let go.
#[test]
fn a_backup_found_bad_stays_so_when_the_memory_file_was_locked() {
    let f = Folders::new("again_locked");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let pair = [with_copies(&demo, &[&copy])];
    read_again(&f, &pair);
    spoil(&copy, &damaged());
    let memory = fs::read(f.cache_file()).unwrap();
    let mut read = |path: &Path, cancel: &AtomicBool, on_bytes: &mut dyn FnMut(u64)| {
        if path == copy {
            fs::remove_file(f.cache_file()).unwrap();
            block(&f.cache_file());
        }
        ReadWhole::from_drive(path, cancel, on_bytes)
    };
    let report = read_again_by(&f, &pair, &mut read, &mut |_| {});
    assert_eq!(found(&report), [Found::Different]);
    assert!(!report.not_saved);
    fs::remove_dir_all(f.cache_file()).unwrap();
    fs::write(f.cache_file(), memory).unwrap();
    audit_keys::start_anew(&f.cache_file());
    let scan = f.scan();
    assert_eq!(scan.demos[0].copies, []);
    assert_eq!(scan.demos[0].no_backup.len(), 1);
}

/// Nobody knows what it would have found of the demo at hand.
#[test]
fn a_studio_that_ends_while_it_reads_a_backup_again_does_not_trust_that_one() {
    let f = Folders::new("again_killed");
    let pairs = [1, 2, 3].map(|i| {
        let demo = f.write(&format!("demos/{i}.dem"), &long_demo(i));
        let copy = f.write(&format!("backup/{i}.dem"), &long_demo(i));
        with_copies(&demo, &[&copy])
    });
    read_again(&f, &pairs);
    let mut note = Vec::new();
    let at = f.path("backup/2.dem");
    let mut read = |path: &Path, cancel: &AtomicBool, on_bytes: &mut dyn FnMut(u64)| {
        if path == at {
            note = fs::read(unsaved_file(&f)).unwrap();
        }
        ReadWhole::from_drive(path, cancel, on_bytes)
    };
    read_again_by(&f, &pairs, &mut read, &mut |_| {});
    // A job that ended leaves none.
    assert!(!unsaved_file(&f).exists());
    fs::write(unsaved_file(&f), note).unwrap();
    audit_keys::start_anew(&f.cache_file());
    let likeness: Vec<_> = f
        .scan()
        .demos
        .iter()
        .map(|d| d.copies[0].likeness)
        .collect();
    assert_eq!(likeness, [Likeness::Whole, Likeness::Ends, Likeness::Whole]);
}

/// A second copy that no compare had read, beside a sure one.
#[test]
fn a_copy_that_only_looks_right_is_read_with_the_sure_one() {
    let f = Folders::new("again_second");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let sure = f.write("backup/a.dem", &long_demo(1));
    compare(&f, &[with_copies(&demo, &[&sure])]);
    let bad = f.write("backup/b.dem", &damaged());
    let good = f.write("backup/c.dem", &long_demo(1));
    let report = read_again(&f, &[with_copies(&demo, &[&sure, &bad, &good])]);
    assert_eq!(found(&report), [Found::Same, Found::Different, Found::Same]);
    let scan = f.scan();
    let likeness: Vec<_> = scan.demos[0].copies.iter().map(|c| c.likeness).collect();
    assert_eq!(likeness, [Likeness::Whole; 2]);
    assert_eq!(scan.demos[0].no_backup.len(), 1);
}

#[test]
fn each_backup_that_is_only_in_the_cloud_is_named_and_not_downloaded() {
    let f = Folders::new("again_cloud");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copies = ["1", "2", "3", "4"].map(|n| f.write(&format!("backup/{n}.dem"), &long_demo(1)));
    let pair = [with_copies(&demo, &copies.each_ref().map(|c| c.as_path()))];
    read_again(&f, &pair);
    spoil(&copies[1], &damaged());
    let mut read = Vec::new();
    let demo_read = std::cell::Cell::new(false);
    let mut read_file = |path: &Path, cancel: &AtomicBool, on_bytes: &mut dyn FnMut(u64)| {
        read.push(path.to_path_buf());
        demo_read.set(true);
        ReadWhole::from_drive(path, cancel, on_bytes)
    };
    let report = compare_job(
        &f,
        &pair,
        (Answer::Apart, true),
        (
            (
                // The demo's sync program frees its space once it was read.
                &mut |path| match path == demo {
                    true => demo_read.get(),
                    false => copies[2..].iter().any(|c| c == path),
                },
                &mut |_| None,
            ),
            &mut read_file,
        ),
        &AtomicBool::new(false),
        &mut |_| {},
    );
    assert_eq!(read, [demo.clone(), copies[0].clone(), copies[1].clone()]);
    assert_eq!(found(&report), [Found::Same, Found::Different]);
    assert_eq!(report.failed.len(), 2);
    assert!(
        report
            .failed
            .iter()
            .all(|f| f.why.contains("only in the cloud"))
    );
    // It has a backup, so there is nothing to download for one.
    assert_eq!(report.in_cloud, Vec::<String>::new());
    // The others are still backups by their last read.
    assert_eq!(f.scan().demos[0].copies.len(), 3);
}

#[test]
fn the_bar_shares_a_demo_out_over_all_that_is_read_again() {
    let f = Folders::new("again_bar");
    let demo = f.write("demos/a.dem", &long_demo(1));
    // One got longer since the check.
    let mut longer = long_demo(1);
    longer.extend(long_demo(1));
    let copies = [
        f.write("backup/1.dem", &long_demo(1)),
        f.write("backup/2.dem", &long_demo(1)),
        f.write("backup/3.dem", &longer),
    ];
    let last = f.write("demos/b.dem", &long_demo(2));
    let pairs = [
        with_copies(&demo, &copies.each_ref().map(|c| c.as_path())),
        with_copies(&last, &[&f.write("backup/b.dem", &long_demo(2))]),
    ];
    let mut seen = Vec::new();
    let mut read = ReadWhole::from_drive;
    read_again_by(&f, &pairs, &mut read, &mut |p| {
        seen.push((p.demo, p.done_bytes * 100 / p.total_bytes));
    });
    assert!(seen.is_sorted());
    let first: Vec<_> = seen.iter().filter(|at| at.0 == 1).map(|at| at.1).collect();
    // Two demos of one size: the first has half of the bar, an eighth a file.
    for eighth in [12, 25, 37, 50] {
        let is_near = |at: &u64| at.abs_diff(eighth) <= 1;
        assert!(first.iter().any(is_near), "{first:?}");
    }
    // Its own read is one of four, not half.
    let own = seen.iter().take_while(|at| at.1 <= 12).count();
    assert!(
        own > 2 && seen[own].1 > 12 && seen[own - 1].1 >= 11,
        "{first:?}"
    );
    assert_eq!(first.last(), Some(&50));
    assert_eq!(seen.last(), Some(&(2, 100)));
}

#[test]
fn where_both_went_bad_neither_is_called_the_good_one() {
    let f = Folders::new("again_both_bad");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let pair = [with_copies(&demo, &[&copy])];
    read_again(&f, &pair);
    let mut other = damaged();
    other[1024 * 1024 + 1] ^= 1;
    spoil(&demo, &damaged());
    spoil(&copy, &other);
    let report = read_again(&f, &pair);
    assert_eq!(found(&report), [Found::Different]);
    assert!(whys(&report)[0].contains("Keep both"));
    assert_eq!(report.went_bad, [text(&demo)]);
    // Nor by the next check, which offers to compare them once one is repaired.
    let scan = f.scan();
    assert!(scan.demos[0].went_bad && !has_good_copy(&scan));
    assert_eq!(scan.demos[0].copies[0].likeness, Likeness::Ends);
}

/// A bad sector that a repair of the drive replaced.
#[test]
fn a_copy_whose_start_went_bad_is_no_backup_at_any_later_check() {
    let f = Folders::new("again_bad_start");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let pair = [with_copies(&demo, &[&copy])];
    read_again(&f, &pair);
    read_again_by(&f, &pair, &mut bad_sector_in(&copy), &mut |_| {});
    let mut start = long_demo(1);
    start[100] ^= 1;
    spoil(&copy, &start);
    for _ in 0..2 {
        assert_eq!(f.scan().demos[0].copies, []);
    }
}

#[test]
fn a_demo_and_copy_replaced_by_the_same_new_file_are_a_backup() {
    let f = Folders::new("again_both_new");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let pair = [with_copies(&demo, &[&copy])];
    read_again(&f, &pair);
    spoil(&demo, &damaged());
    spoil(&copy, &damaged());
    let report = read_again(&f, &pair);
    assert_eq!(found(&report), [Found::Same]);
    assert_eq!(report.went_bad, Vec::<String>::new());
}

/// Its drives don't tell the two apart, so that Studio made it is the proof.
#[test]
fn a_copy_studio_made_that_can_not_be_read_stays_its_own() {
    let f = Folders::new("again_own_copy");
    let demo = f.write("demos/a.dem", &long_demo(1));
    f.copy(&[&demo]);
    let copy = f.path("backup/demos/a.dem");
    let pair = [with_copies(&demo, &[&copy])];
    let report = read_again_by(&f, &pair, &mut bad_sector_in(&copy), &mut |_| {});
    assert_eq!(found(&report), [Found::Unreadable]);
    let cancel = AtomicBool::new(false);
    let on_disk = &mut |_: &Path| false;
    let report = compare_with(&f, &pair, Answer::CantTell, on_disk, &cancel, &mut |_| {});
    assert_eq!(found(&report), [Found::Same]);
}

#[test]
fn a_demo_whose_folder_is_gone_is_named_once_for_all_its_backups() {
    let f = Folders::new("again_demo_folder_gone");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copies = ["1", "2"].map(|n| f.write(&format!("backup/{n}.dem"), &long_demo(1)));
    let pair = [with_copies(&demo, &[&copies[0], &copies[1]])];
    fs::remove_dir_all(f.path("demos")).unwrap();
    assert_eq!(read_again(&f, &pair).failed.len(), 1);
}

/// Its start shows nothing of the demo any more.
#[test]
fn a_backup_whose_start_went_bad_is_named_at_the_next_check_too() {
    let f = Folders::new("again_start_named");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let pair = [with_copies(&demo, &[&copy])];
    read_again(&f, &pair);
    let mut start = long_demo(1);
    start[100] ^= 1;
    spoil(&copy, &start);
    let report = read_again(&f, &pair);
    let scan = f.scan();
    assert_eq!(scan.demos[0].copies, []);
    assert_eq!(told(&scan), whys(&report));
    assert!(whys(&report)[0].contains("the copy was damaged"));
}

/// Nothing is remembered of the second copy, but it holds what the demo did.
#[test]
fn a_demo_that_went_bad_is_told_from_a_copy_no_compare_had_read() {
    let f = Folders::new("again_bad_demo_new_copy");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let sure = f.write("backup/a.dem", &long_demo(1));
    read_again(&f, &[with_copies(&demo, &[&sure])]);
    let new = f.write("backup/b.dem", &long_demo(1));
    spoil(&demo, &damaged());
    let report = read_again(&f, &[with_copies(&demo, &[&sure, &new])]);
    assert_eq!(found(&report), [Found::DemoWentBad; 2]);
}

/// A bad copy, whose demo was written to while it was read: nothing is said of
/// the two, but what was read must not go with a Studio that is closed.
#[test]
fn a_bad_backup_is_saved_also_when_its_demo_changed_meanwhile() {
    let f = Folders::new("again_changed_saved");
    let demos = [1, 2].map(|i| f.write(&format!("demos/{i}.dem"), &long_demo(i)));
    let copies = [1, 2].map(|i| f.write(&format!("backup/{i}.dem"), &long_demo(i)));
    let pairs = [0, 1].map(|i| with_copies(&demos[i], &[&copies[i]]));
    read_again(&f, &pairs);
    spoil(&copies[0], &damaged());
    let mut known = None;
    let mut read = |path: &Path, cancel: &AtomicBool, on_bytes: &mut dyn FnMut(u64)| {
        if path == copies[0] {
            touch(&demos[0], SystemTime::now() + Duration::from_secs(60));
        }
        if path == demos[1] {
            let saved = KeyCache::load(&f.cache_file());
            let stamp = hl_demo_auditor::stamp_unopened(&copies[0]).unwrap();
            let entry = saved.entry(&hl_demo_auditor::canonical_unopened(&copies[0]), stamp);
            known = entry.and_then(|e| e.was);
        }
        ReadWhole::from_drive(path, cancel, on_bytes)
    };
    let report = read_again_by(&f, &pairs, &mut read, &mut |_| {});
    assert_eq!(report.failed.len(), 1);
    assert!(known.is_some(), "a Studio closed here knows it changed");
}

/// Has another part of Studio read all of `path`, say to tell two demos apart.
fn read_elsewhere(f: &Folders, path: &Path) {
    let canonical = hl_demo_auditor::canonical_unopened(path);
    let stamp = hl_demo_auditor::stamp_unopened(path).unwrap();
    let hashes = hl_demo_auditor::content_hashes(path).unwrap();
    let mut cache = audit_keys::load(&f.cache_file());
    cache.remember_contents(&canonical, stamp, hashes);
    assert!(audit_keys::save(&mut cache, &f.cache_file()));
}

/// A demo with one backup, both read whole and the same.
fn backed_up_demo(tag: &str) -> (Folders, PathBuf, PathBuf) {
    let f = Folders::new(tag);
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let report = read_again(&f, &[with_copies(&demo, &[&copy])]);
    assert_eq!(found(&report), [Found::Same]);
    (f, demo, copy)
}

/// Whether a scan found what its first demo held before that went bad.
fn has_good_copy(scan: &Scan) -> bool {
    scan.demos[0].no_backup.iter().any(|file| file.is_good)
}

/// Whether the first demo went bad, has its good copy there, and what is said.
fn verdict(scan: &Scan) -> (bool, bool, Vec<&str>) {
    let demo = &scan.demos[0];
    (demo.went_bad, has_good_copy(scan), told(scan))
}

#[test]
fn a_demo_that_something_else_read_damaged_is_named() {
    let (f, demo, copy) = backed_up_demo("again_bad_read_elsewhere");
    spoil(&demo, &damaged());
    read_elsewhere(&f, &demo);
    let bad = f.scan();
    let good_copy = messages::demo_went_bad(copy.display());
    assert_eq!(verdict(&bad), (true, true, vec![good_copy.as_str()]));
    assert_eq!(bad.demos[0].copies[0].likeness, Likeness::Ends);
    // Remembered as it was read, a repair by hand would never show.
    spoil(&demo, &long_demo(1));
    assert_eq!(
        found(&compare(&f, &[with_copies(&demo, &[&copy])])),
        [Found::Same]
    );
    let good = f.scan();
    assert_eq!(verdict(&good), (false, false, vec![]));
    assert_eq!(good.demos[0].copies[0].likeness, Likeness::Whole);
    // And the damaged one of the two is the copy, where that was read.
    spoil(&copy, &damaged());
    read_elsewhere(&f, &copy);
    let bad_copy = messages::copy_went_bad(copy.display());
    assert_eq!(verdict(&f.scan()), (false, false, vec![bad_copy.as_str()]));
}

/// Its good copy is on a stick that isn't connected.
#[test]
fn a_demo_that_went_bad_is_named_also_when_its_backup_is_not_there() {
    let (f, demo, copy) = backed_up_demo("again_bad_no_backup");
    spoil(&demo, &damaged());
    read_again(&f, &[with_copies(&demo, &[&copy])]);
    let away = f.path("away.dem");
    fs::rename(&copy, &away).unwrap();
    let alone = f.scan();
    assert_eq!(verdict(&alone), (true, false, vec![]));
    assert_eq!(alone.demos[0].copies, []);
    // Backed up all the same, it is no less damaged.
    let damaged_copy = f.write("backup/b.dem", &damaged());
    read_elsewhere(&f, &damaged_copy);
    let copied = f.scan();
    assert_eq!(verdict(&copied), (true, false, vec![]));
    assert_eq!(copied.demos[0].copies[0].likeness, Likeness::Ends);
    // With the stick back, comparing it with both finds the good one.
    fs::rename(&away, &copy).unwrap();
    let pair = [with_copies(&demo, &[&damaged_copy, &copy])];
    let report = compare(&f, &pair);
    assert_eq!(found(&report), [Found::Same, Found::DemoWentBad]);
    assert_eq!(report.went_bad, [text(&demo)]);
    let good_copy = messages::demo_went_bad(copy.display());
    assert_eq!(verdict(&f.scan()), (true, true, vec![good_copy.as_str()]));
}

/// The first compare read a damaged file, which was then repaired by hand.
#[test]
fn a_file_repaired_after_its_first_read_is_known_when_it_goes_bad_again() {
    for is_demo in [true, false] {
        let f = Folders::new(&format!("again_bad_first_{is_demo}"));
        let demo = f.write("demos/a.dem", &long_demo(1));
        let copy = f.write("backup/a.dem", &long_demo(1));
        let pair = [with_copies(&demo, &[&copy])];
        let bad = if is_demo { &demo } else { &copy };
        spoil(bad, &damaged());
        assert_eq!(found(&compare(&f, &pair)), [Found::Different]);
        spoil(bad, &long_demo(1));
        assert_eq!(found(&read_again(&f, &pair)), [Found::Same]);
        assert_eq!(verdict(&f.scan()), (false, false, vec![]));
        spoil(bad, &damaged());
        let expected = match is_demo {
            true => (Found::DemoWentBad, messages::demo_went_bad(copy.display())),
            false => (Found::Different, messages::copy_went_bad(copy.display())),
        };
        let report = read_again(&f, &pair);
        assert_eq!(found(&report), [expected.0]);
        assert_eq!(whys(&report), [expected.1.as_str()]);
        assert_eq!(
            verdict(&f.scan()),
            (is_demo, is_demo, vec![expected.1.as_str()])
        );
    }
}

#[test]
fn a_damaged_copy_beside_a_good_one_counts_again_once_it_is_repaired() {
    let (f, demo, copy) = backed_up_demo("again_repaired_beside");
    let other = f.write("backup/b.dem", &long_demo(1));
    let pair = [with_copies(&demo, &[&copy, &other])];
    read_again(&f, &pair);
    spoil(&other, &damaged());
    assert_eq!(
        found(&read_again(&f, &pair)),
        [Found::Same, Found::Different]
    );
    assert_eq!(f.scan().demos[0].no_backup[0].path, text(&other));
    spoil(&other, &long_demo(1));
    assert_eq!(found(&read_again(&f, &pair)), [Found::Same; 2]);
    let scan = f.scan();
    assert_eq!(verdict(&scan), (false, false, vec![]));
    let likeness = scan.demos[0].copies.iter().map(|c| c.likeness);
    assert_eq!(Vec::from_iter(likeness), [Likeness::Whole; 2]);
}

/// The demo went bad, and Studio made a copy of it while the good one was away.
#[test]
fn a_compare_that_did_not_reach_the_good_copy_leaves_a_demo_bad() {
    let (f, demo, good) = backed_up_demo("again_bad_not_reached");
    spoil(&demo, &damaged());
    let made = f.write("backup/made.dem", &damaged());
    let both = [with_copies(&demo, &[&made, &good])];
    // Its contents forgotten when Studio was ended, and known as bad.
    for is_forgotten in [true, false] {
        if !is_forgotten {
            read_elsewhere(&f, &demo);
        }
        // What is remembered of the good copy would do without a read.
        let forgotten = [good.clone(), demo.clone()];
        let forgotten = &forgotten[..=usize::from(is_forgotten)];
        audit_keys::note_reading(&f.cache_file(), forgotten).unwrap();
        audit_keys::start_anew(&f.cache_file());
        // Cancelled as the good copy is read, or that one is in use.
        for is_cancelled in [true, false] {
            let cancel = AtomicBool::new(false);
            let mut read = |path: &Path, on: &AtomicBool, on_bytes: &mut dyn FnMut(u64)| {
                if path != good {
                    return ReadWhole::from_drive(path, on, on_bytes);
                }
                Err(match is_cancelled {
                    true => ReadError::Cancelled,
                    false => ReadError::InUse(path.to_path_buf()),
                })
            };
            let mut in_cloud = |_: &Path| false;
            let report = compare_job(
                &f,
                &both,
                (Answer::Apart, false),
                ((&mut in_cloud, &mut |_| None), &mut read),
                &cancel,
                &mut |_| {},
            );
            assert_eq!(found(&report), [Found::Same]);
            assert_eq!(report.went_bad, [text(&demo)]);
            assert!(f.scan().demos[0].went_bad);
        }
    }
    let report = compare(&f, &both);
    assert_eq!(found(&report), [Found::Same, Found::DemoWentBad]);
    // Only its own copy left, and nothing else to go by.
    fs::remove_file(&good).unwrap();
    let report = compare(&f, &[with_copies(&demo, &[&made])]);
    assert_eq!(found(&report), [Found::Same]);
    assert_eq!(verdict(&f.scan()), (false, false, vec![]));
}

/// Studio was ended while it read the demo again, so nothing of what that holds
/// is remembered but what it was.
#[test]
fn a_demo_whose_start_changed_while_studio_was_ended_is_named() {
    for is_changed in [false, true] {
        let (f, demo, copy) = backed_up_demo(&format!("again_start_forgotten_{is_changed}"));
        audit_keys::note_reading(&f.cache_file(), std::slice::from_ref(&demo)).unwrap();
        audit_keys::start_anew(&f.cache_file());
        if is_changed {
            let mut start = long_demo(1);
            start[100] ^= 1;
            spoil(&demo, &start);
        }
        let good_copy = messages::demo_went_bad(copy.display());
        let lines = is_changed.then_some(good_copy.as_str());
        let expected = (is_changed, is_changed, Vec::from_iter(lines));
        assert_eq!(verdict(&f.scan()), expected);
        // Also at the next check, which reads its start again.
        assert_eq!(verdict(&f.scan()), expected);
    }
}

/// Read whole by a scan for highlights, with no compare, and the same.
#[test]
fn files_that_something_else_read_the_same_are_known_when_one_goes_bad() {
    let f = Folders::new("again_read_elsewhere");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    read_elsewhere(&f, &demo);
    read_elsewhere(&f, &copy);
    assert_eq!(f.scan().demos[0].copies[0].likeness, Likeness::Whole);
    spoil(&demo, &damaged());
    let report = read_again(&f, &[with_copies(&demo, &[&copy])]);
    assert_eq!(found(&report), [Found::DemoWentBad]);
}

/// Its start and end are all of it, so its own damaged copy shows as whole.
#[test]
fn a_short_demo_that_went_bad_is_not_backed_up_by_a_copy_of_the_damage() {
    let f = Folders::new("again_short_made");
    let demo = f.write("demos/a.dem", b"a short demo");
    let good = f.write("backup/a.dem", b"a short demo");
    read_again(&f, &[with_copies(&demo, &[&good])]);
    spoil(&demo, b"a shorn demo");
    f.write("backup/made.dem", b"a shorn demo");
    read_again(&f, &[with_copies(&demo, &[&good])]);
    let good_copy = messages::demo_went_bad(good.display());
    let scan = f.scan();
    assert_eq!(scan.demos[0].copies[0].likeness, Likeness::Whole);
    assert_eq!(verdict(&scan), (true, true, vec![good_copy.as_str()]));
}

/// Two demos share it, and a sync program puts another file there after the
/// first one's compare.
#[test]
fn a_copy_that_changed_during_the_job_is_read_again() {
    let f = Folders::new("again_changed_between");
    let demos = [1, 2].map(|i| f.write(&format!("demos/{i}.dem"), &long_demo(1)));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let pairs = [0, 1].map(|i| with_copies(&demos[i], &[&copy]));
    let mut read = |path: &Path, cancel: &AtomicBool, on_bytes: &mut dyn FnMut(u64)| {
        if path == demos[1] {
            fs::write(&copy, damaged()).unwrap();
            touch(&copy, SystemTime::now() + Duration::from_secs(60));
        }
        ReadWhole::from_drive(path, cancel, on_bytes)
    };
    let report = read_again_by(&f, &pairs, &mut read, &mut |_| {});
    assert_eq!(found(&report), [Found::Same, Found::Different]);
}

/// Damaged when it was first compared, and repaired by hand: Back Up reads it
/// and finds its backup there, or makes one under a name of its own.
#[test]
fn a_file_repaired_before_a_backup_is_good_after_it() {
    for (is_demo, name) in [(true, "a.dem"), (true, "other.dem"), (false, "a.dem")] {
        let f = Folders::new(&format!("again_repaired_backup_{is_demo}_{name}"));
        let demo = f.write("demos/a.dem", &long_demo(1));
        let copy = f.write(&format!("backup/demos/{name}"), &long_demo(1));
        let pair = [with_copies(&demo, &[&copy])];
        let bad = if is_demo { &demo } else { &copy };
        spoil(bad, &damaged());
        assert_eq!(found(&compare(&f, &pair)), [Found::Different]);
        spoil(bad, &long_demo(1));
        let report = f.copy(&[&demo]);
        assert_eq!((report.copied.len(), report.went_bad), (1, vec![]));
        let scan = f.scan();
        assert!(!scan.demos[0].went_bad);
        assert_eq!(scan.demos[0].copies[0].likeness, Likeness::Whole);
        // From here on it is known which of the two goes bad.
        if name == "a.dem" {
            spoil(bad, &damaged());
            let expected = if is_demo {
                Found::DemoWentBad
            } else {
                Found::Different
            };
            let report = read_again(&f, &pair);
            assert_eq!(found(&report), [expected]);
            assert!(!whys(&report)[0].contains("Keep both"), "{report:?}");
        }
    }
}

/// Nothing knew of it before the copy job read it.
#[test]
fn a_backup_says_which_demos_went_bad_before_it() {
    let (f, demo, good) = backed_up_demo("again_backup_of_bad");
    let other = f.write("demos/b.dem", &long_demo(2));
    let away = f.path("away.dem");
    fs::rename(&good, &away).unwrap();
    spoil(&demo, &damaged());
    let report = f.copy(&[&demo, &other]);
    assert_eq!(report.copied.len(), 2);
    assert_eq!(report.went_bad, [text(&demo)]);
    assert!(f.scan().demos[0].went_bad);
    // The copy is there now, and is of the damaged demo all the same.
    let report = f.copy(&[&demo, &other]);
    assert!(report.copied.iter().all(|c| !c.made));
    assert_eq!(report.went_bad, [text(&demo)]);
    fs::rename(&away, &good).unwrap();
    let report = compare(&f, &[with_copies(&demo, &[&good])]);
    assert_eq!(found(&report), [Found::DemoWentBad]);
    let good_copy = messages::demo_went_bad(good.display());
    assert_eq!(verdict(&f.scan()), (true, true, vec![good_copy.as_str()]));
}

/// A check may read the damaged demo before it is repaired.
#[test]
fn a_demo_that_went_bad_in_its_start_shows_its_repair_after_a_check() {
    let shorn = |mut bytes: Vec<u8>| {
        bytes[5] ^= 1;
        bytes
    };
    let short = b"a short demo".to_vec();
    for (good, after_repair) in [(short, Likeness::Whole), (long_demo(1), Likeness::Ends)] {
        let f = Folders::new("again_bad_start_repaired");
        let demo = f.write("demos/a.dem", &good);
        let copy = f.write("backup/a.dem", &good);
        let pair = [with_copies(&demo, &[&copy])];
        read_again(&f, &pair);
        spoil(&demo, &shorn(good.clone()));
        assert_eq!(found(&read_again(&f, &pair)), [Found::DemoWentBad]);
        let bad = f.scan();
        assert!(bad.demos[0].went_bad);
        assert_eq!(bad.demos[0].copies, []);
        spoil(&demo, &good);
        let repaired = f.scan();
        assert_eq!(repaired.demos[0].copies[0].likeness, after_repair);
        // Only a compare can tell of a longer one.
        assert_eq!(repaired.demos[0].went_bad, after_repair == Likeness::Ends);
        compare(&f, &pair);
        let compared = f.scan();
        assert!(!compared.demos[0].went_bad);
        assert_eq!(compared.demos[0].copies[0].likeness, Likeness::Whole);
    }
}

/// The demo was replaced first, and its copy with the same file once the demo
/// had been found to be another: Explorer keeps the date of both.
#[test]
fn a_demo_and_its_copy_replaced_one_after_the_other_are_a_backup() {
    let mut other_start = long_demo(1);
    other_start[100] ^= 1;
    let mut other_end = long_demo(1);
    *other_end.last_mut().unwrap() ^= 1;
    for new in [damaged(), other_start, other_end] {
        let (f, demo, copy) = backed_up_demo("again_replaced_in_turn");
        let pair = [with_copies(&demo, &[&copy])];
        spoil(&demo, &new);
        assert_eq!(found(&read_again(&f, &pair)), [Found::DemoWentBad]);
        assert!(has_good_copy(&f.scan()));
        spoil(&copy, &new);
        let checked = f.scan();
        assert_eq!(checked.demos[0].copies[0].likeness, Likeness::Ends);
        // With another byte in the middle only the compare can tell.
        assert_eq!(has_good_copy(&checked), new == damaged());
        assert_eq!(found(&compare(&f, &pair)), [Found::Same]);
        let compared = f.scan();
        assert_eq!(verdict(&compared), (false, false, vec![]));
        assert_eq!(compared.demos[0].copies[0].likeness, Likeness::Whole);
    }
}

#[test]
fn the_good_copy_of_a_bad_demo_is_read_before_it_is_called_so() {
    let (f, demo, copy) = backed_up_demo("again_good_copy_read");
    let pair = [with_copies(&demo, &[&copy])];
    spoil(&demo, &damaged());
    read_again(&f, &pair);
    let cancel = AtomicBool::new(false);
    let job = (Answer::Apart, false);
    let read = &mut bad_sector_in(&copy);
    let report = compare_job(
        &f,
        &pair,
        job,
        ((&mut |_| false, &mut |_| None), read),
        &cancel,
        &mut |_| {},
    );
    assert_eq!(found(&report), [Found::Unreadable]);
    assert!(!has_good_copy(&f.scan()));
}

/// Compares `demos` of which `copy` is a backup. How often that was read.
fn reads_of(copy: &Path, f: &Folders, demos: &[DemoAndCopies], is_in_cloud: bool) -> usize {
    let mut reads = 0;
    let read: &mut ReadFile<'_> = &mut |path, cancel, on_bytes| {
        reads += usize::from(path == copy);
        ReadWhole::from_drive(path, cancel, on_bytes)
    };
    let in_cloud = &mut |path: &Path| is_in_cloud && path == copy;
    let cancel = AtomicBool::new(false);
    let job = (Answer::Apart, false);
    let report = compare_job(
        f,
        demos,
        job,
        ((in_cloud, &mut |_| None), read),
        &cancel,
        &mut |_| {},
    );
    assert!(found(&report).iter().all(|&f| f == Found::DemoWentBad));
    reads
}

/// Reading it would download it, and what was read of it still tells.
#[test]
fn the_good_copy_of_a_bad_demo_stays_known_when_it_is_only_in_the_cloud() {
    let (f, demo, copy) = backed_up_demo("again_good_copy_in_cloud");
    spoil(&demo, &damaged());
    read_elsewhere(&f, &demo);
    assert_eq!(
        reads_of(&copy, &f, &[with_copies(&demo, &[&copy])], true),
        0
    );
}

#[test]
fn the_good_copy_of_two_bad_demos_is_read_once() {
    let f = Folders::new("again_shared_good_copy");
    let demos = ["a", "b"].map(|n| f.write(&format!("demos/{n}.dem"), &long_demo(1)));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let pairs = demos.each_ref().map(|demo| with_copies(demo, &[&copy]));
    read_again(&f, &pairs);
    demos.iter().for_each(|demo| spoil(demo, &damaged()));
    demos.iter().for_each(|demo| read_elsewhere(&f, demo));
    assert_eq!(reads_of(&copy, &f, &pairs, false), 1);
}

/// `b` was backed up by what `copy` held, which only `a`'s compare reads anew.
#[test]
fn a_shared_copy_that_changed_is_named_and_saved_at_once() {
    for (is_read_first, is_readable) in [(false, true), (true, true), (true, false)] {
        let f = Folders::new("again_shared_changed");
        let [a, b] = ["a", "b"].map(|n| f.write(&format!("demos/{n}.dem"), &long_demo(1)));
        let last = f.write("demos/last.dem", &long_demo(3));
        let copy = f.write("backup/a.dem", &long_demo(1));
        let copy_of_last = f.write("backup/last.dem", &long_demo(3));
        read_again(&f, &[&a, &b].map(|demo| with_copies(demo, &[&copy])));
        spoil(&a, &damaged());
        read_elsewhere(&f, &a);
        spoil(&copy, &damaged());
        let mut demos = vec![with_copies(&b, &[&copy]), with_copies(&a, &[&copy])];
        if is_read_first {
            demos.swap(0, 1);
            demos.pop();
        }
        demos.push(with_copies(&last, &[&copy_of_last]));
        let mut bad = bad_sector_in(&copy);
        let mut likeness_by_then = None;
        let read: &mut ReadFile<'_> = &mut |path, cancel, on_bytes| {
            if path == last {
                // As a Studio killed here leaves it.
                let mut scan = f.scan().demos.into_iter();
                let b = scan.find(|demo| demo.path == text(&b)).unwrap();
                likeness_by_then = b.copies.first().map(|c| c.likeness);
            }
            match is_readable {
                true => ReadWhole::from_drive(path, cancel, on_bytes),
                false => bad(path, cancel, on_bytes),
            }
        };
        let cancel = AtomicBool::new(false);
        let job = (Answer::Apart, false);
        let report = compare_job(
            &f,
            &demos,
            job,
            ((&mut |_| false, &mut |_| None), read),
            &cancel,
            &mut |_| {},
        );
        assert_eq!(report.changed, [text(&copy)]);
        assert!(report.compared.iter().all(|c| c.demo != text(&b)));
        let of_a = if is_readable {
            Found::Same
        } else {
            Found::Unreadable
        };
        assert_eq!(found(&report), [of_a, Found::Same]);
        assert_ne!(likeness_by_then, Some(Likeness::Whole));
    }
}

/// Three alike demos with two copies, of which only the last demo went bad.
#[test]
fn copies_found_changed_cost_only_the_demos_before_them_their_results() {
    let f = Folders::new("again_many_changed");
    let demos = ["a", "b", "c"].map(|n| f.write(&format!("demos/{n}.dem"), &long_demo(1)));
    let copies = ["x", "y"].map(|n| f.write(&format!("backup/{n}.dem"), &long_demo(1)));
    let copies = copies.each_ref().map(|copy| copy.as_path());
    let all = demos.each_ref().map(|demo| with_copies(demo, &copies));
    read_again(&f, &all);
    let [.., c] = &demos;
    spoil(c, &damaged());
    read_elsewhere(&f, c);
    copies.iter().for_each(|copy| spoil(copy, &damaged()));
    let report = compare(&f, &all);
    let results = report.compared.iter();
    let results: Vec<_> = results.map(|r| (&*r.demo, &*r.copy, r.found)).collect();
    let (c, copies) = (text(c), copies.map(text));
    let same = copies.each_ref().map(|copy| (&*c, &**copy, Found::Same));
    assert_eq!(results, same);
    assert_eq!(report.changed, copies);
    let scan = f.scan();
    let is_sure = |demo: &ScannedDemo| demo.copies.iter().any(|c| c.likeness == Likeness::Whole);
    assert_eq!(
        scan.demos.iter().map(is_sure).collect::<Vec<_>>(),
        [false, false, true]
    );
}

#[test]
fn a_copy_that_went_after_it_was_the_same_is_no_sure_one_of_an_earlier_demo() {
    let f = Folders::new("again_changed_then_gone");
    let demos = ["a", "b", "c"].map(|n| f.write(&format!("demos/{n}.dem"), &long_demo(1)));
    let copy = f.write("backup/x.dem", &long_demo(1));
    let all = demos.each_ref().map(|demo| with_copies(demo, &[&copy]));
    read_again(&f, &all);
    demos
        .iter()
        .chain([&copy])
        .for_each(|file| spoil(file, &damaged()));
    let mut remove_before_the_last = |at: &CompareProgress| {
        if at.demo == 3 {
            // Each step of the last demo comes by here.
            let _ = fs::remove_file(&copy);
        }
    };
    let read = &mut ReadWhole::from_drive;
    let report = read_again_by(&f, &all, read, &mut remove_before_the_last);
    assert_eq!(found(&report), [Found::Unreadable]);
    assert_eq!(report.changed, [text(&copy)]);
}

fn md5_of(contents: &[u8]) -> Md5 {
    let mut reader = Md5Reader::new(contents);
    std::io::copy(&mut reader, &mut std::io::sink()).unwrap();
    reader.finish()
}

/// [`compare_in_cloud`] of `demo` with `copy`, each only in the cloud when
/// `told` answers for it: the checksum its drive tells.
fn compare_told(
    f: &Folders,
    demo: &Path,
    copy: &Path,
    told: &dyn Fn(&Path) -> Option<Option<Md5>>,
) -> CompareReport {
    compare_in_cloud(
        f,
        &[with_copies(demo, &[copy])],
        Answer::Apart,
        (&mut |path| told(path).is_some(), &mut |path| told(path)?),
        &AtomicBool::new(false),
        &mut |_| {},
    )
}

/// What Google Drive tells of a copy settles it. What stands in for the copy
/// holds other bytes, so opening it would show.
#[test]
fn a_copy_in_the_cloud_is_compared_by_the_checksum_its_drive_tells() {
    let f = Folders::new("compare_checksum");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(9));
    let f = &f;
    let of =
        |md5: Option<Md5>| move |path: &Path| path.starts_with(f.path("backup")).then_some(md5);
    let right = Some(md5_of(&long_demo(1)));

    let report = compare_told(f, &demo, &copy, &of(right));
    assert_eq!(
        (found(&report), &report.failed),
        (vec![Found::Same], &vec![])
    );
    let compared = &report.compared[0];
    assert!(compared.by_checksum && compared.read_whole_at.is_none());

    // The next scan knows the demo's own, and asks the drive again.
    let scan = |told: Option<Md5>| {
        let request = ScanRequest {
            folders: vec![text(&f.path("demos"))],
            backups: vec![text(&f.path("backup"))],
        };
        let mut tools = ScanTools {
            in_cloud: &mut |path| path == copy,
            checksum: &mut |_| told,
            ask_drives: &mut |_| of_trees(Answer::Apart),
            cancel: &AtomicBool::new(false),
            progress: None,
        };
        let scan = super::super::scan_with(&request, &f.cache_file(), &mut tools).unwrap();
        let copies = scan.demos[0].copies.iter();
        copies
            .map(|c| (c.likeness, c.by_checksum))
            .collect::<Vec<_>>()
    };
    assert_eq!(scan(right), [(Likeness::Whole, true)]);
    assert_eq!(scan(None), [(Likeness::SizeOnly, false)]);
    assert_eq!(scan(Some(md5_of(b"other"))), []);

    // Other contents there, by the checksum alone.
    let report = compare_told(f, &demo, &copy, &of(Some(md5_of(&damaged()))));
    assert_eq!(found(&report), [Found::Different]);
    let why = report.compared[0].why.as_deref().unwrap();
    assert!(why.contains("holds something else"), "{why}");
    assert!(why.ends_with("Keep both until you know which."), "{why}");
    assert!(!report.compared[0].by_checksum);

    // Not asked for by any answer that is no checksum.
    let report = compare_told(f, &demo, &copy, &of(None));
    assert_eq!(report.compared, []);
    assert!(report.failed[0].why.contains("only in the cloud"));

    // The demo is another one since: its old MD5 says nothing.
    fs::write(&demo, long_demo(2)).unwrap();
    touch(&demo, SystemTime::now() + Duration::from_secs(5));
    let report = compare_told(f, &demo, &copy, &of(right));
    assert_eq!(found(&report), [Found::Different]);
}

/// Read again: the demo from its drive, and of its copy what Google Drive says
/// now. What the demo was before says which of the two changed.
#[test]
fn a_backup_in_the_cloud_is_asked_for_its_checksum_when_all_are_read_again() {
    let f = Folders::new("again_checksum");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(9));
    let pair = [with_copies(&demo, &[&copy])];
    let right = md5_of(&long_demo(1));
    let again = |there: &Path, told: Md5| {
        let cloud: InCloud<'_> = (&mut |path| path == there, &mut |_| Some(told));
        let read = &mut ReadWhole::from_drive;
        let cancel = AtomicBool::new(false);
        let job = (Answer::Apart, true);
        compare_job(&f, &pair, job, (cloud, read), &cancel, &mut |_| {})
    };
    let report = again(&copy, right);
    assert_eq!(found(&report), [Found::Same]);
    assert!(report.compared[0].by_checksum);
    // Another copy there, the demo as it was.
    let report = again(&copy, md5_of(b"other"));
    assert_eq!(found(&report), [Found::Different]);
    assert!(whys(&report)[0].contains("Keep both"));

    spoil(&demo, &damaged());
    // A plain compare goes by the last read, and can't know.
    let told = |path: &Path| (path == copy).then_some(Some(right));
    assert_eq!(found(&compare_told(&f, &demo, &copy, &told)), [Found::Same]);
    let report = again(&copy, right);
    assert_eq!(found(&report), [Found::DemoWentBad]);
    assert_eq!(report.went_bad, [text(&demo)]);
    assert!(whys(&report)[0].contains("Keep that copy"));

    // The demo there, and its copy here went bad.
    fs::write(&copy, long_demo(1)).unwrap();
    assert_eq!(found(&again(&demo, right)), [Found::Same]);
    spoil(&copy, &damaged());
    let report = again(&demo, right);
    assert_eq!(found(&report), [Found::Different]);
    assert!(whys(&report)[0].contains("the copy was damaged"));
    assert_eq!(report.went_bad, Vec::<String>::new());
}

/// [`compare_job`] that reads all again, `there` being the one file in Google
/// Drive, which tells `told` of it.
fn again_told(f: &Folders, pair: &[DemoAndCopies], there: &Path, told: Md5) -> CompareReport {
    let cloud: InCloud<'_> = (&mut |path| path == there, &mut |path| {
        (path == there).then_some(told)
    });
    let read = &mut ReadWhole::from_drive;
    let cancel = AtomicBool::new(false);
    let job = (Answer::Apart, true);
    compare_job(f, pair, job, (cloud, read), &cancel, &mut |_| {})
}

/// Both were read whole before. That is no proof any more once Drive tells
/// another checksum, or the next check would call it backed up again.
#[test]
fn a_file_of_which_drive_tells_another_checksum_is_no_backup_at_the_next_check() {
    for is_copy_there in [true, false] {
        let (f, demo, copy) = backed_up_demo(&format!("again_disproved_{is_copy_there}"));
        let likeness = || Vec::from_iter(f.scan().demos[0].copies.iter().map(|c| c.likeness));
        assert_eq!(likeness(), [Likeness::Whole]);
        let (there, expected) = match is_copy_there {
            true => (
                &copy,
                (Found::Different, messages::copy_went_bad(copy.display())),
            ),
            false => (
                &demo,
                (Found::DemoWentBad, messages::demo_went_bad(copy.display())),
            ),
        };
        let pair = [with_copies(&demo, &[&copy])];
        let report = again_told(&f, &pair, there, md5_of(&damaged()));
        assert_eq!(
            (found(&report), whys(&report)),
            (vec![expected.0], vec![&*expected.1])
        );
        assert_eq!(report.went_bad.is_empty(), is_copy_there);
        // Another demo it is a copy of has it no more either.
        assert_eq!(report.changed.is_empty(), !is_copy_there);
        assert_eq!(likeness(), [Likeness::Ends], "{is_copy_there}");
        assert_eq!(f.scan().demos[0].went_bad, !is_copy_there);
        // Right again in Drive, it is a backup, and what went bad is forgotten.
        let report = again_told(&f, &pair, there, md5_of(&long_demo(1)));
        assert_eq!(found(&report), [Found::Same]);
        assert_eq!(report.went_bad, Vec::<String>::new());
        assert!(!f.scan().demos[0].went_bad);
    }
}

/// Studio's own copies and most reads keep no MD5, so what Drive tells can't be
/// held against what the demo was. That the demo changed shows all the same.
#[test]
fn a_file_that_went_bad_is_told_without_an_md5_of_it_from_before() {
    let f = Folders::new("again_no_md5");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let here = f.write("backup/b.dem", &long_demo(1));
    let pair = [with_copies(&demo, &[&copy, &here])];
    assert_eq!(found(&read_again(&f, &pair)), [Found::Same; 2]);
    spoil(&demo, &damaged());
    let report = again_told(&f, &pair, &copy, md5_of(&long_demo(1)));
    assert_eq!(found(&report), [Found::DemoWentBad; 2]);
    assert!(whys(&report)[0].contains("check that copy before"));
    assert!(whys(&report)[1].contains("Keep that copy"));
    assert_eq!(report.went_bad, [text(&demo)]);

    let f = Folders::new("again_no_md5_copy");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let pair = [with_copies(&demo, &[&copy])];
    assert_eq!(found(&read_again(&f, &pair)), [Found::Same]);
    spoil(&copy, &damaged());
    let report = again_told(&f, &pair, &demo, md5_of(&long_demo(1)));
    assert_eq!(found(&report), [Found::Different]);
    assert!(whys(&report)[0].contains("the copy was damaged"));
    assert_eq!(report.went_bad, Vec::<String>::new());
}

/// The copy was never read, as one that Drive's checksum settled, and is here by
/// now.
#[test]
fn a_demo_that_went_bad_is_told_by_a_copy_that_was_never_read() {
    let f = Folders::new("again_copy_unread");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let pair = [with_copies(&demo, &[&copy])];
    let right = md5_of(&long_demo(1));
    assert_eq!(found(&again_told(&f, &pair, &copy, right)), [Found::Same]);
    spoil(&demo, &damaged());
    let report = read_again(&f, &pair);
    assert_eq!(found(&report), [Found::DemoWentBad]);
    assert_eq!(report.went_bad, [text(&demo)]);
}

/// Neither is damaged, and copying one over the other would lose a demo.
#[test]
fn a_demo_and_copy_that_were_swapped_are_both_kept() {
    let f = Folders::new("again_swapped");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &damaged());
    let pair = [with_copies(&demo, &[&copy])];
    assert_eq!(found(&read_again(&f, &pair)), [Found::Different]);
    spoil(&demo, &damaged());
    spoil(&copy, &long_demo(1));
    let report = read_again(&f, &pair);
    assert_eq!(found(&report), [Found::Different]);
    assert!(whys(&report)[0].contains("Keep both"));
}

/// Both changed: that one is now what the other was says nothing of which is good.
#[test]
fn a_file_that_became_what_the_other_was_is_not_called_the_good_one() {
    for (tag, demo_is, copy_is) in [
        ("copy_is_the_demo", long_demo(3), long_demo(1)),
        ("demo_is_the_copy", damaged(), long_demo(3)),
    ] {
        let f = Folders::new(&format!("again_became_{tag}"));
        let demo = f.write("demos/a.dem", &long_demo(1));
        let copy = f.write("backup/a.dem", &damaged());
        let pair = [with_copies(&demo, &[&copy])];
        assert_eq!(found(&read_again(&f, &pair)), [Found::Different]);
        spoil(&demo, &demo_is);
        spoil(&copy, &copy_is);
        let report = read_again(&f, &pair);
        assert_eq!(found(&report), [Found::Different], "{tag}");
        assert!(whys(&report)[0].contains("Keep both"), "{tag}");
    }
}

/// The demo is in the cloud with nothing told of it, and was read before without
/// its MD5: only the copy on this PC can be compared with it.
#[test]
fn a_copy_that_can_not_be_told_leaves_the_ones_that_can_be_read() {
    let f = Folders::new("told_or_read");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let there = f.write("backup/a.dem", &long_demo(1));
    let here = f.write("backup/b.dem", &long_demo(1));
    let mut cache = audit_keys::load(&f.cache_file());
    let read = ReadWhole::of(&demo, &AtomicBool::new(false), &mut |_| {}).unwrap();
    read.remember(&demo, &mut cache);
    audit_keys::save(&mut cache, &f.cache_file());
    let report = compare_in_cloud(
        &f,
        &[with_copies(&demo, &[&there, &here])],
        Answer::Apart,
        (&mut |path| path != here, &mut |path| {
            (path == there).then(|| md5_of(&long_demo(1)))
        }),
        &AtomicBool::new(false),
        &mut |_| {},
    );
    assert_eq!(found(&report), [Found::Same]);
    assert_eq!(report.compared[0].copy, text(&here));
    // With two of them there, the row says once that the demo is in the cloud.
    let also_there = f.write("backup/c.dem", &long_demo(1));
    let report = compare_in_cloud(
        &f,
        &[with_copies(&demo, &[&there, &also_there])],
        Answer::Apart,
        (&mut |_| true, &mut |path| {
            (path != demo).then(|| md5_of(&long_demo(1)))
        }),
        &AtomicBool::new(false),
        &mut |_| {},
    );
    assert_eq!((report.compared, report.failed.len()), (vec![], 1));
}

/// Its sync program frees the copy's space while the demo is read.
#[test]
fn a_copy_that_goes_to_the_cloud_meanwhile_is_not_downloaded() {
    let f = Folders::new("freed_meanwhile");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let is_demo_read = std::cell::Cell::new(false);
    let mut read = |path: &Path, cancel: &AtomicBool, on_bytes: &mut dyn FnMut(u64)| {
        assert_eq!(path, demo);
        is_demo_read.set(true);
        ReadWhole::from_drive(path, cancel, on_bytes)
    };
    let cloud: InCloud<'_> = (&mut |path| path == copy && is_demo_read.get(), &mut |_| {
        None
    });
    let cancel = AtomicBool::new(false);
    let pair = [with_copies(&demo, &[&copy])];
    let job = (Answer::Apart, false);
    let report = compare_job(&f, &pair, job, (cloud, &mut read), &cancel, &mut |_| {});
    assert_eq!(report.compared, []);
    assert!(report.failed[0].why.contains("only in the cloud"));
}

/// Reading the demo takes minutes, and the copy can change meanwhile.
#[test]
fn a_checksum_that_changes_while_the_demo_is_read_settles_nothing() {
    let f = Folders::new("compare_checksum_late");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let right = md5_of(&long_demo(1));
    for later in [None, Some(md5_of(&damaged()))] {
        let asked = std::cell::Cell::new(0);
        let report = compare_in_cloud(
            &f,
            &[with_copies(&demo, &[&copy])],
            Answer::Apart,
            (&mut |path| path == copy, &mut |_| {
                asked.set(asked.get() + 1);
                if asked.get() == 1 { Some(right) } else { later }
            }),
            &AtomicBool::new(false),
            &mut |_| {},
        );
        assert_eq!((report.compared, asked.get()), (vec![], 2));
        assert!(report.failed[0].why.contains("changed while"));
    }
}

#[test]
fn a_demo_in_the_cloud_is_compared_with_a_copy_here_or_there() {
    let f = Folders::new("compare_checksum_demo");
    let demo = f.write("demos/a.dem", &long_demo(9));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let right = Some(md5_of(&long_demo(1)));
    let demo_told = |path: &Path| (path == demo).then_some(right);
    let report = compare_told(&f, &demo, &copy, &demo_told);
    assert_eq!(found(&report), [Found::Same]);
    // The copy was read, all of it, for that.
    assert!(report.compared[0].read_whole_at.is_some());

    // Both there, where one file can show twice; then one that tells none, first
    // unknown and then remembered without its MD5, which would be downloaded.
    let there = f.write("backup/there.dem", &long_demo(8));
    let refused = |of_copy: Option<Md5>| {
        let told = |path: &Path| Some(if path == demo { right } else { of_copy });
        let report = compare_told(&f, &demo, &there, &told);
        assert_eq!(report.compared, []);
        assert!(report.failed[0].why.contains("only in the cloud"));
    };
    refused(right);
    refused(None);
    let mut cache = audit_keys::load(&f.cache_file());
    let no_cancel = AtomicBool::new(false);
    let read = ReadWhole::of(&there, &no_cancel, &mut |_| {}).unwrap();
    read.remember(&there, &mut cache);
    audit_keys::save(&mut cache, &f.cache_file());
    refused(None);
}

/// A program can replace the copy while the demo is read, and its drive can go
/// on telling the old checksum for a while.
#[test]
fn a_copy_replaced_behind_its_checksum_is_not_the_same() {
    let f = Folders::new("compare_checksum_stale");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let right = Some(md5_of(&long_demo(1)));
    let told = |path: &Path| (path == copy).then_some(right);
    let report = compare_in_cloud(
        &f,
        &[with_copies(&demo, &[&copy])],
        Answer::Apart,
        (&mut |path| path == copy, &mut |_| right),
        &AtomicBool::new(false),
        &mut |p| {
            if p.done_bytes > 0 {
                touch(&copy, SystemTime::now() + Duration::from_secs(9));
            }
        },
    );
    assert_eq!(report.compared, []);
    assert!(report.failed[0].why.contains("changed while"));
    // Replaced before the compare, by a file of another size.
    f.write("backup/a.dem", b"short");
    let report = compare_told(&f, &demo, &copy, &told);
    assert_eq!(found(&report), [Found::Different]);
    let compared = &report.compared[0];
    assert!(!compared.by_checksum && compared.why.as_deref().unwrap().contains("any more"));
    // The same with the demo in the cloud: no checksum is asked for.
    let report = compare_in_cloud(
        &f,
        &[with_copies(&demo, &[&copy])],
        Answer::Apart,
        (&mut |path| path == demo, &mut |_| unreachable!()),
        &AtomicBool::new(false),
        &mut |_| {},
    );
    assert_eq!(found(&report), [Found::Different]);
}

#[test]
fn a_demo_whose_checksum_changes_while_its_copy_is_read_settles_nothing() {
    let f = Folders::new("compare_checksum_demo_late");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let mut asked = 0;
    let report = compare_in_cloud(
        &f,
        &[with_copies(&demo, &[&copy])],
        Answer::Apart,
        (&mut |path| path == demo, &mut |_| {
            asked += 1;
            Some(md5_of(&long_demo(asked)))
        }),
        &AtomicBool::new(false),
        &mut |_| {},
    );
    assert_eq!((report.compared, asked), (vec![], 2));
    assert!(report.failed[0].why.contains("a.dem changed while"));
}

/// Google Drive that was closed meanwhile takes its letter along.
#[test]
fn a_drive_that_goes_away_while_the_demo_is_read_stops_the_job() {
    let f = Folders::new("compare_checksum_gone");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let report = compare_in_cloud(
        &f,
        &[with_copies(&demo, &[&copy])],
        Answer::Apart,
        (&mut |path| path.ends_with("backup/a.dem"), &mut |_| {
            Some(md5_of(&long_demo(1)))
        }),
        &AtomicBool::new(false),
        &mut |p| {
            if p.done_bytes > 0 {
                let _ = fs::remove_dir_all(f.path("backup"));
            }
        },
    );
    assert_eq!((report.compared, report.failed), (vec![], vec![]));
    assert!(report.stopped.is_some());
}

/// A copy here, then one in the cloud that settles it: only the demo is read.
/// What Drive told is another demo's: that one read serves the copy here too.
#[test]
fn a_copy_in_the_cloud_is_compared_before_one_that_must_be_read() {
    for (tag, of_there, expected, reads) in [
        ("same", long_demo(1), vec![Found::Same], 1),
        (
            "other",
            long_demo(3),
            vec![Found::Different, Found::Same],
            2,
        ),
    ] {
        let f = Folders::new(&format!("compare_checksum_first_{tag}"));
        let demo = f.write("demos/a.dem", &long_demo(1));
        let here = f.write("backup/a.dem", &long_demo(1));
        let there = f.write("backup/there.dem", &long_demo(1));
        // Read whole before, for a copy that needed no MD5.
        let mut cache = audit_keys::load(&f.cache_file());
        let no_cancel = AtomicBool::new(false);
        let read = ReadWhole::of(&demo, &no_cancel, &mut |_| {}).unwrap();
        read.remember(&demo, &mut cache);
        audit_keys::save(&mut cache, &f.cache_file());
        let mut steps = Vec::new();
        let report = compare_in_cloud(
            &f,
            &[with_copies(&demo, &[&here, &there])],
            Answer::Apart,
            (&mut |path| path == there, &mut |_| Some(md5_of(&of_there))),
            &no_cancel,
            &mut |p| steps.push(p.done_bytes),
        );
        assert_eq!(found(&report), expected);
        // One when it starts, one for each chunk, one at its end.
        let chunks = long_demo(1).len().div_ceil(CHUNK_BYTES);
        assert_eq!(steps.len(), 1 + reads * chunks + 1, "{steps:?}");
    }
}

/// Its drive was pulled out: the copy is no worse for it.
#[test]
fn a_demo_that_is_gone_says_nothing_of_its_copy_in_the_cloud() {
    let f = Folders::new("compare_checksum_no_demo");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let told = |path: &Path| (path == copy).then(|| Some(md5_of(&long_demo(1))));
    let with_demo = compare_told(&f, &demo, &copy, &told);
    fs::remove_file(&demo).unwrap();
    let report = compare_told(&f, &demo, &copy, &told);
    assert_eq!(report.compared, []);
    assert!(report.failed[0].why.contains("a.dem could not be read"));

    // One file was read there, two are where both are here.
    let demo = f.write("demos/b.dem", &long_demo(2));
    let copy = f.write("backup/b.dem", &long_demo(2));
    let both_here = compare(&f, &[with_copies(&demo, &[&copy])]);
    assert_eq!(2 * with_demo.from_memory, both_here.from_memory);
}

/// Its drive tells the checksum of before the change until it has uploaded it.
#[test]
fn a_copy_overwritten_since_its_checksum_was_told_is_not_the_same() {
    let f = Folders::new("compare_checksum_old");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let told = |path: &Path| (path == copy).then(|| Some(md5_of(&long_demo(1))));
    assert_eq!(found(&compare_told(&f, &demo, &copy, &told)), [Found::Same]);
    fs::write(&copy, long_demo(3)).unwrap();
    touch(&copy, SystemTime::now() + Duration::from_secs(5));
    let report = compare_told(&f, &demo, &copy, &told);
    assert_eq!(report.compared, []);
    assert_eq!(report.failed.len(), 1);
}

/// The demo is only in Drive, where it was replaced with a damaged one that has a
/// copy too: whichever is looked at first, the good copy says that it went bad.
#[test]
fn a_demo_in_the_cloud_that_went_bad_with_one_copy_is_told_by_the_other() {
    for is_bad_first in [true, false] {
        let (f, demo, good) = backed_up_demo(&format!("told_bad_twice_{is_bad_first}"));
        let bad = f.write("backup/bad.dem", &damaged());
        let copies = match is_bad_first {
            true => [&bad, &good],
            false => [&good, &bad],
        };
        let pair = [with_copies(&demo, &copies.map(|c| c.as_path()))];
        let told = |path: &Path| (path == demo).then_some(Some(md5_of(&damaged())));
        let cloud: InCloud<'_> = (&mut |path| told(path).is_some(), &mut |path| told(path)?);
        let cancel = AtomicBool::new(false);
        let report = compare_in_cloud(&f, &pair, Answer::Apart, cloud, &cancel, &mut |_| {});
        let mut found = found(&report);
        found.sort_by_key(|found| *found != Found::Same);
        assert_eq!(found, [Found::Same, Found::DemoWentBad], "{is_bad_first}");
        assert_eq!(report.went_bad, [text(&demo)]);
        assert!(f.scan().demos[0].went_bad);
    }
}

/// The copy in Drive was read once as the good demo, and holds what the demo went
/// bad to by now: no later check takes it for the good one.
#[test]
fn an_older_read_of_a_copy_that_went_bad_with_its_demo_is_no_proof() {
    let (f, demo, good) = backed_up_demo("told_bad_with_demo");
    let bad = f.write("backup/bad.dem", &long_demo(1));
    read_elsewhere(&f, &bad);
    spoil(&demo, &damaged());
    spoil(&bad, &damaged());
    let pair = [with_copies(&demo, &[&bad, &good])];
    let report = again_told(&f, &pair, &bad, md5_of(&damaged()));
    assert_eq!(found(&report), [Found::Same, Found::DemoWentBad]);
    let named = f.scan();
    let good_ones = named.demos[0].no_backup.iter().filter(|file| file.is_good);
    assert_eq!(
        Vec::from_iter(good_ones.map(|file| &file.path)),
        [&text(&good)]
    );
    // Repaired from the good one, which is gone then.
    spoil(&demo, &long_demo(1));
    fs::remove_file(&good).unwrap();
    read_elsewhere(&f, &demo);
    let copies = f.scan().demos.remove(0).copies;
    assert!(copies.iter().all(|copy| copy.likeness != Likeness::Whole));
}

/// What Drive tells is what the demo was, but the copy was read as something
/// else before: the next check must not take it for a backup of that.
#[test]
fn an_older_read_of_a_copy_is_no_proof_once_drive_tells_another_checksum() {
    let f = Folders::new("told_older_read");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &damaged());
    let pair = [with_copies(&demo, &[&copy])];
    assert_eq!(
        found(&again_told(&f, &pair, &copy, md5_of(&long_demo(1)))),
        [Found::Same]
    );
    read_elsewhere(&f, &copy);
    spoil(&demo, &long_demo(3));
    let report = again_told(&f, &pair, &copy, md5_of(&long_demo(1)));
    assert_eq!(found(&report), [Found::DemoWentBad]);
    let entry = audit_keys::load(&f.cache_file()).entry(
        &hl_demo_auditor::canonical_unopened(&copy),
        hl_demo_auditor::stamp_unopened(&copy).unwrap(),
    );
    assert_eq!(entry.and_then(|entry| entry.full), None);
}

/// `path` as Studio's analysis of it leaves it in Studio's memory.
fn analyse(f: &Folders, path: &Path) {
    let hashes = hl_demo_auditor::content_hashes(path).unwrap();
    let stamp = stamp_unopened(path).unwrap();
    let mut cache = audit_keys::load(&f.cache_file());
    let md5 = md5_of(&fs::read(path).unwrap());
    let canonical = canonical_unopened(path);
    let volume = crate::sys::volume::serial_of(canonical.parent().unwrap());
    cache.remember_analysed(&canonical, (stamp, volume), hashes, md5);
    audit_keys::save(&mut cache, &f.cache_file());
}

/// The compare reads only what no analysis can stand for: the copy.
#[test]
fn a_demo_that_was_analysed_is_not_read_for_its_copies() {
    let chunks = long_demo(1).len().div_ceil(CHUNK_BYTES);
    for (tag, copy_holds, is_in_cloud, expected, reads) in [
        ("here", long_demo(1), false, Found::Same, chunks),
        ("damaged", damaged(), false, Found::Different, chunks),
        ("told", long_demo(1), true, Found::Same, 0),
        ("told_other", long_demo(3), true, Found::Different, 0),
    ] {
        let f = Folders::new(&format!("compare_analysed_{tag}"));
        let demo = f.write("demos/a.dem", &long_demo(1));
        let copy = f.write("backup/a.dem", &copy_holds);
        analyse(&f, &demo);
        analyse(&f, &copy);
        let mut steps = 0;
        let report = compare_in_cloud(
            &f,
            &[with_copies(&demo, &[&copy])],
            Answer::Apart,
            (&mut |path| is_in_cloud && path == copy, &mut |_| {
                Some(md5_of(&copy_holds))
            }),
            &AtomicBool::new(false),
            &mut |_| steps += 1,
        );
        assert_eq!(found(&report), [expected], "{tag}");
        // One when it starts and one at its end.
        assert_eq!(steps, 1 + reads + 1, "{tag}");
    }
}

/// The demo in the cloud, its backup here: that one is read, whatever an
/// analysis found of it.
#[test]
fn an_analysed_copy_of_a_demo_in_the_cloud_is_read() {
    let f = Folders::new("compare_analysed_copy");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    analyse(&f, &demo);
    analyse(&f, &copy);
    let mut steps = 0;
    let report = compare_in_cloud(
        &f,
        &[with_copies(&demo, &[&copy])],
        Answer::Apart,
        (&mut |path| path == demo, &mut |_| {
            Some(md5_of(&long_demo(1)))
        }),
        &AtomicBool::new(false),
        &mut |_| steps += 1,
    );
    assert_eq!(found(&report), [Found::Same]);
    assert_eq!(steps, 1 + long_demo(1).len().div_ceil(CHUNK_BYTES) + 1);
}

/// An analysis of a demo that is only in the cloud by now opens no way to
/// download it again.
#[test]
fn a_demo_in_the_cloud_that_was_only_analysed_is_not_read() {
    let f = Folders::new("compare_analysed_freed");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    analyse(&f, &demo);
    let mut steps = 0;
    let report = compare_in_cloud(
        &f,
        &[with_copies(&demo, &[&copy])],
        Answer::Apart,
        (&mut |path| path == demo, &mut |_| None),
        &AtomicBool::new(false),
        &mut |_| steps += 1,
    );
    assert_eq!((report.compared, report.failed.len()), (vec![], 1));
    assert!(report.failed[0].why.contains("only in the cloud"));
    // One when it starts and one at its end.
    assert_eq!(steps, 2);
}

/// Two accounts of Google Drive's that show one file, where the drive tells its
/// checksum only by one of them.
#[test]
fn a_demo_analysed_from_the_cloud_is_not_the_same_as_itself() {
    let f = Folders::new("compare_analysed_in_cloud");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/a.dem", &long_demo(1));
    let mut cache = audit_keys::load(&f.cache_file());
    let read = ReadWhole::of(&demo, &AtomicBool::new(false), &mut |_| {}).unwrap();
    read.remember(&demo, &mut cache);
    audit_keys::save(&mut cache, &f.cache_file());
    analyse(&f, &demo);
    let report = compare_in_cloud(
        &f,
        &[with_copies(&demo, &[&copy])],
        Answer::Apart,
        (&mut |_| true, &mut |path| {
            (path == copy).then(|| md5_of(&long_demo(1)))
        }),
        &AtomicBool::new(false),
        &mut |_| {},
    );
    assert_eq!(report.compared, []);
    assert_eq!(report.failed.len(), 1);
}

/// The analysis had all of the demo in memory once, so it knows as well as a read
/// what the demo was. It never stands for reading it again.
#[test]
fn an_analysed_demo_that_went_bad_is_told_when_all_are_read_again() {
    for is_in_cloud in [false, true] {
        let f = Folders::new(&format!("again_analysed_{is_in_cloud}"));
        let demo = f.write("demos/a.dem", &long_demo(1));
        let copy = f.write("backup/a.dem", &long_demo(1));
        analyse(&f, &demo);
        analyse(&f, &copy);
        let pair = [with_copies(&demo, &[&copy])];
        let compare = |again| {
            let cloud: InCloud<'_> = (&mut |path| is_in_cloud && path == copy, &mut |_| {
                Some(md5_of(&long_demo(1)))
            });
            let read = &mut ReadWhole::from_drive;
            let cancel = AtomicBool::new(false);
            let job = (Answer::Apart, again);
            compare_job(&f, &pair, job, (cloud, read), &cancel, &mut |_| {})
        };
        assert_eq!(found(&compare(false)), [Found::Same]);
        spoil(&demo, &damaged());
        // Its size and date are the same, so nothing shows yet.
        assert_eq!(found(&compare(false)), [Found::Same]);
        let report = compare(true);
        assert_eq!(found(&report), [Found::DemoWentBad], "{is_in_cloud}");
        assert_eq!(report.went_bad, [text(&demo)]);
        // And the analysis is not gone by any more.
        assert_eq!(found(&compare(false)), [Found::DemoWentBad]);
    }
}

/// Nothing remembered of it counts, but what this job read does.
#[test]
fn a_demo_that_went_bad_is_read_once_for_all_its_copies() {
    let (f, demo, copy) = backed_up_demo("bad_demo_read_once");
    let copies = ["b", "c"].map(|n| f.write(&format!("backup/{n}.dem"), &long_demo(1)));
    spoil(&demo, &damaged());
    let pair = [with_copies(&demo, &[&copy, &copies[0], &copies[1]])];
    read_again(&f, &pair);
    let mut reads = 0;
    let mut read = |path: &Path, cancel: &AtomicBool, on_bytes: &mut dyn FnMut(u64)| {
        reads += usize::from(path == demo);
        ReadWhole::from_drive(path, cancel, on_bytes)
    };
    let on_disk: InCloud<'_> = (&mut |_| false, &mut |_| None);
    let cancel = AtomicBool::new(false);
    let job = (Answer::Apart, false);
    let report = compare_job(&f, &pair, job, (on_disk, &mut read), &cancel, &mut |_| {});
    assert_eq!(found(&report), [Found::DemoWentBad; 3]);
    assert_eq!(reads, 1);
}
