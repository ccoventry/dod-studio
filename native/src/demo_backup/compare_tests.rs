//! Tests of `compare.rs`, on `tests.rs`'s folders.

use super::*;
use crate::demo_backup::compare::{CompareTools, compare_demos_with};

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
    let roots = outermost_roots(&[text(&f.path("demos"))]);
    let backups = outermost_roots(&[text(&f.path("backup"))]);
    let mut ask = |_: &Pair<'_>| of_trees(told);
    let mut tools = CompareTools {
        in_cloud,
        own: OwnFolders::new(&mut ask),
        cache: &mut audit_keys::load(&f.cache_file()),
        cache_file: &f.cache_file(),
        cancel,
        progress,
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

fn compared(report: &CompareReport) -> Vec<bool> {
    report.compared.iter().map(|c| c.same).collect()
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
    };
    let cancel = AtomicBool::new(false);
    let report = compare_demos(&request, &f.cache_file(), &cancel, &mut |_| {}).unwrap();
    assert_eq!(compared(&report), [false, true]);
    assert_eq!((report.failed, report.cancelled), (vec![], false));

    let scan = f.scan();
    assert_eq!(likeness(&scan), [None, Some(Likeness::Whole)]);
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
    assert_eq!(compared(&report), [false, true]);
}

#[test]
fn a_copy_that_can_not_be_read_is_named_unless_another_is_the_same() {
    let f = Folders::new("compare_unread");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let gone = f.path("backup/gone.dem");
    let there = f.write("backup/a.dem", &long_demo(1));
    let report = compare(
        &f,
        &[
            with_copies(&demo, &[&gone]),
            with_copies(&demo, &[&gone, &there]),
        ],
    );
    assert_eq!(compared(&report), [true]);
    assert_eq!(report.failed.len(), 1);
    assert!(report.failed[0].why.contains("gone.dem could not be read"));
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
    let elsewhere = f.write("elsewhere/a.dem", &long_demo(1));
    for (told, copy, why) in [
        (Answer::One, &copy, "is the demo itself"),
        (Answer::CantTell, &copy, "may be the demo itself"),
        (Answer::Apart, &link, "is the demo itself"),
        (Answer::Apart, &elsewhere, "not a demo in one of"),
    ] {
        let report = compare_with(
            &f,
            &[with_copies(&demo, &[copy])],
            told,
            &mut |_| false,
            &AtomicBool::new(false),
            &mut |_| {},
        );
        assert_eq!(report.compared, []);
        assert!(report.failed[0].why.contains(why), "{report:?}");
    }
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
                let file = fs::File::options().write(true).open(&demo).unwrap();
                let later = SystemTime::now() + Duration::from_secs(60);
                file.set_modified(later).unwrap();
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
    assert_eq!(compared(&report), [true]);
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
    assert_eq!(compared(&report), [true, true]);
    assert_eq!(seen[..2], [0, size], "the first is remembered");
    assert!(seen.is_sorted(), "{seen:?}");
    assert_eq!(seen.last(), Some(&(2 * size)));
}
