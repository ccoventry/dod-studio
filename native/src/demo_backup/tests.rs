use std::fs;
use std::time::{Duration, SystemTime};

use super::copy::copy_demos_with;
use super::*;
use crate::shared::movie_copy::FREE_SPACE_HEADROOM_BYTES;
use crate::shared::partial_copy::PARTIAL_SUFFIX;
use crate::test_support::Scratch;

/// A folder of demos, a backup folder and a key cache file.
struct Folders {
    dir: Scratch,
}

impl Folders {
    fn new(tag: &str) -> Self {
        let dir = Scratch::new(format_args!("demo_backup_{tag}"));
        for folder in ["demos", "backup"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        Self { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        name.split('/').fold(self.dir.join(""), |p, n| p.join(n))
    }

    fn write(&self, name: &str, contents: &[u8]) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        path
    }

    fn cache_file(&self) -> PathBuf {
        self.path("audit_keys.json")
    }

    fn scan_of(&self, folders: &[&str], backups: &[&str]) -> Result<Scan, BackupError> {
        let texts = |names: &[&str]| names.iter().map(|n| text(&self.path(n))).collect();
        let request = ScanRequest {
            folders: texts(folders),
            backups: texts(backups),
        };
        scan(&request, &self.cache_file(), &AtomicBool::new(false), None)
    }

    fn scan(&self) -> Scan {
        self.scan_of(&["demos"], &["backup"]).unwrap()
    }

    /// Each demo's path below the test's folder, and whether it is backed up.
    fn backed_up(&self) -> Vec<(String, bool)> {
        let scan = self.scan();
        let rows = scan.demos.iter();
        rows.map(|d| (self.below(&d.path), !d.copies.is_empty()))
            .collect()
    }

    fn below(&self, path: &str) -> String {
        let rest = Path::new(path).strip_prefix(self.path("")).unwrap();
        text(rest).replace('\\', "/")
    }

    fn request(&self, demos: &[&Path]) -> CopyRequest {
        CopyRequest {
            demos: demos.iter().map(|d| text(d)).collect(),
            folders: vec![text(&self.path("demos"))],
            backup: text(&self.path("backup")),
        }
    }

    fn copy(&self, demos: &[&Path]) -> CopyReport {
        let request = self.request(demos);
        let cancel = AtomicBool::new(false);
        copy_demos(&request, &self.cache_file(), &cancel, &mut |_| {}).unwrap()
    }

    /// [`copy_demos_with`] with a drive that has `free` bytes, and `progress`.
    fn copy_with(
        &self,
        request: &CopyRequest,
        free: Option<u64>,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(&CopyProgress),
    ) -> CopyReport {
        let roots = outermost_roots(&request.folders);
        let mut cache = KeyCache::default();
        copy_demos_with(request, &roots, &|_| free, &mut cache, cancel, progress)
    }

    /// Every file under the backup folder, sorted.
    fn backup_files(&self) -> Vec<String> {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, out);
                } else {
                    out.push(path);
                }
            }
        }
        let mut files = Vec::new();
        walk(&self.path("backup"), &mut files);
        let mut names: Vec<String> = files.iter().map(|f| self.below(&text(f))).collect();
        names.sort();
        names
    }
}

/// More than two chunks of a copy, different in each part.
fn long_demo(seed: u8) -> Vec<u8> {
    (0..2 * 1024 * 1024 + 77)
        .map(|i| (i / 999) as u8 ^ seed)
        .collect()
}

#[test]
fn a_scan_says_which_demos_are_backed_up_and_where() {
    let f = Folders::new("scan");
    f.write("demos/league/a.dem", b"HLDEMO one");
    f.write("demos/b.dem", b"HLDEMO two");
    let copy = f.write("backup/2026/renamed.dem", b"HLDEMO one");
    let scan = f.scan();
    let places: Vec<String> = scan.demos.iter().map(|d| f.below(&d.path)).collect();
    assert_eq!(places, ["demos/b.dem", "demos/league/a.dem"]);
    assert_eq!(scan.demos[0].copies, []);
    assert_eq!(
        scan.demos[1].copies,
        [BackupCopy {
            path: text(&copy),
            size_only: false
        }]
    );
    assert_eq!(scan.demos[1].size_bytes, 10);
}

#[test]
fn a_backup_folder_inside_the_scanned_one_holds_backups_not_demos() {
    let f = Folders::new("nested");
    f.write("demos/a.dem", b"HLDEMO one");
    let copy = f.write("demos/backup/a.dem", b"HLDEMO one");
    f.write("demos/backup/only-there.dem", b"HLDEMO older");
    let scan = f.scan_of(&["demos"], &["demos/backup"]).unwrap();
    assert_eq!(scan.demos.len(), 1);
    assert_eq!(scan.demos[0].copies[0].path, text(&copy));
}

#[test]
fn a_scanned_folder_inside_a_backup_folder_is_refused() {
    let f = Folders::new("own_backup");
    f.write("backup/league/a.dem", b"HLDEMO one");
    for folder in ["backup", "backup/league"] {
        let refused = f.scan_of(&["demos", folder], &["backup"]);
        assert_eq!(
            refused,
            Err(BackupError::InsideBackup {
                folder: f.path(folder),
                backup: f.path("backup"),
            })
        );
    }
}

#[test]
fn an_unplugged_backup_folder_is_named_and_the_others_are_looked_in() {
    let f = Folders::new("unplugged");
    f.write("demos/a.dem", b"HLDEMO one");
    f.write("backup/a.dem", b"HLDEMO one");
    let scan = f.scan_of(&["demos", "gone"], &["usb", "backup"]).unwrap();
    assert_eq!(scan.missing_backups, [text(&f.path("usb"))]);
    assert_eq!(scan.missing_folders, [text(&f.path("gone"))]);
    assert_eq!(scan.demos[0].copies.len(), 1);
    // With none there, every demo would read as not backed up.
    assert_eq!(
        f.scan_of(&["demos"], &["usb"]),
        Err(BackupError::NoBackupFolder(vec![text(&f.path("usb"))]))
    );
}

#[test]
fn a_cancelled_scan_lists_nothing() {
    let f = Folders::new("cancelled_scan");
    f.write("demos/a.dem", b"HLDEMO one");
    let request = ScanRequest {
        folders: vec![text(&f.path("demos"))],
        backups: vec![text(&f.path("backup"))],
    };
    let scan = scan(&request, &f.cache_file(), &AtomicBool::new(true), None).unwrap();
    assert!(scan.cancelled);
    assert_eq!(scan.demos, []);
}

#[test]
fn the_missing_demos_are_copied_with_their_folders_bytes_and_dates() {
    let f = Folders::new("copy");
    let demo = f.write("demos/league/w1/a.dem", &long_demo(1));
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let file = fs::OpenOptions::new().write(true).open(&demo).unwrap();
    file.set_modified(old).unwrap();
    drop(file);
    assert_eq!(f.backed_up(), [("demos/league/w1/a.dem".into(), false)]);

    let report = f.copy(&[&demo]);

    let to = f.path("backup/demos/league/w1/a.dem");
    assert_eq!(
        report,
        CopyReport {
            copied: vec![CopiedDemo {
                from: text(&demo),
                to: text(&to),
                made: true
            }],
            ..CopyReport::default()
        }
    );
    assert_eq!(fs::read(&to).unwrap(), long_demo(1));
    assert_eq!(fs::metadata(&to).unwrap().modified().unwrap(), old);
    assert_eq!(fs::read(&demo).unwrap(), long_demo(1), "the original stays");
    assert_eq!(f.backup_files(), ["backup/demos/league/w1/a.dem"]);
    assert_eq!(f.backed_up(), [("demos/league/w1/a.dem".into(), true)]);
}

#[test]
fn another_demo_of_the_name_is_left_alone_and_the_copy_gets_the_next_name() {
    let f = Folders::new("same_name");
    let demo = f.write("demos/a.dem", b"HLDEMO mine");
    let there = f.write("backup/demos/a.dem", b"HLDEMO other one");
    let same_size = f.write("backup/demos/a (2).dem", b"HLDEMO tine");
    let report = f.copy(&[&demo]);
    assert_eq!(report.copied[0].to, text(&f.path("backup/demos/a (3).dem")));
    assert_eq!(fs::read(there).unwrap(), b"HLDEMO other one");
    assert_eq!(fs::read(same_size).unwrap(), b"HLDEMO tine");
    assert_eq!(f.backed_up(), [("demos/a.dem".into(), true)]);
}

#[test]
fn a_demo_already_there_since_the_scan_is_used_as_it_is() {
    let f = Folders::new("already");
    let demo = f.write("demos/a.dem", &long_demo(1));
    f.write("backup/demos/a.dem", &long_demo(1));
    let report = f.copy(&[&demo]);
    assert!(!report.copied[0].made);
    assert_eq!(f.backup_files(), ["backup/demos/a.dem"]);
}

#[test]
fn of_two_demos_with_the_same_contents_one_is_copied() {
    let f = Folders::new("twins");
    let a = f.write("demos/a.dem", &long_demo(1));
    let twin = f.write("demos/old/a-again.dem", &long_demo(1));
    // The same size and ends, another middle: a demo of its own.
    let mut middle = long_demo(1);
    middle[1024 * 1024] ^= 1;
    let other = f.write("demos/other.dem", &middle);
    let report = f.copy(&[&a, &twin, &other]);
    let made: Vec<bool> = report.copied.iter().map(|c| c.made).collect();
    assert_eq!(made, [true, false, true]);
    assert_eq!(report.copied[1].to, report.copied[0].to);
    assert_eq!(
        f.backup_files(),
        ["backup/demos/a.dem", "backup/demos/other.dem"]
    );
}

#[test]
fn a_cancel_keeps_the_finished_copies_and_nothing_of_the_one_under_way() {
    for cancel_in in [CopyStep::Copying, CopyStep::Checking] {
        let f = Folders::new(&format!("cancel_{cancel_in:?}"));
        let first = f.write("demos/a.dem", b"HLDEMO first");
        let second = f.write("demos/b.dem", &long_demo(2));
        let third = f.write("demos/c.dem", b"HLDEMO third one");
        let cancel = AtomicBool::new(false);
        let request = f.request(&[&first, &second, &third]);
        let report = f.copy_with(&request, None, &cancel, &mut |p| {
            if p.demo == 2 && p.step == cancel_in {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert!(report.cancelled);
        assert_eq!(report.copied.len(), 1);
        assert_eq!(report.failed, []);
        assert_eq!(f.backup_files(), ["backup/demos/a.dem"]);
    }
}

#[test]
fn a_demo_the_drive_has_no_room_for_fails_and_a_smaller_one_is_copied() {
    let f = Folders::new("no_room");
    let big = f.write("demos/big.dem", &long_demo(1));
    let small = f.write("demos/small.dem", b"HLDEMO");
    let free = Some(FREE_SPACE_HEADROOM_BYTES + 1000);
    let request = f.request(&[&big, &small]);
    let report = f.copy_with(&request, free, &AtomicBool::new(false), &mut |_| {});
    assert_eq!(report.failed.len(), 1);
    assert!(report.failed[0].why.contains("GB free"), "{report:?}");
    assert_eq!(f.backup_files(), ["backup/demos/small.dem"]);
}

#[test]
fn a_backup_folder_that_goes_away_stops_the_job() {
    let f = Folders::new("pulled_out");
    let first = f.write("demos/a.dem", b"HLDEMO first");
    let second = f.write("demos/b.dem", b"HLDEMO second one");
    let third = f.write("demos/c.dem", b"HLDEMO the third one");
    let backup = f.path("backup");
    let request = f.request(&[&first, &second, &third]);
    // Before the second demo: the folder is a file, as nothing can be made in
    // a drive that is gone.
    let mut gone = false;
    let report = f.copy_with(&request, None, &AtomicBool::new(false), &mut |p| {
        if p.demo == 2 && !gone {
            gone = true;
            fs::remove_dir_all(&backup).unwrap();
            fs::write(&backup, b"").unwrap();
        }
    });
    assert_eq!(report.copied.len(), 1);
    assert!(report.stopped.is_some(), "{report:?}");
    assert_eq!(report.failed, []);
}

#[test]
fn a_demo_written_to_while_it_is_copied_has_no_copy() {
    use std::io::Write;
    let f = Folders::new("changed");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let mut grown = false;
    let request = f.request(&[&demo]);
    let report = f.copy_with(&request, None, &AtomicBool::new(false), &mut |p| {
        if p.done_bytes > 0 && !grown {
            grown = true;
            let mut file = fs::OpenOptions::new().append(true).open(&demo).unwrap();
            file.write_all(b"more").unwrap();
        }
    });
    assert!(report.failed[0].why.contains("changed while"), "{report:?}");
    assert_eq!(f.backup_files(), Vec::<String>::new());
}

/// A drive that says it wrote what it didn't.
#[test]
fn a_copy_that_reads_back_differently_is_not_kept() {
    let f = Folders::new("bad_drive");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let folder = f.path("backup/demos");
    let mut spoilt = false;
    let request = f.request(&[&demo]);
    let report = f.copy_with(&request, None, &AtomicBool::new(false), &mut |p| {
        if p.step == CopyStep::Checking && !spoilt {
            spoilt = true;
            let partial = fs::read_dir(&folder).unwrap().next().unwrap().unwrap();
            assert!(text(&partial.path()).ends_with(PARTIAL_SUFFIX));
            let mut bytes = long_demo(1);
            bytes[1_500_000] ^= 1;
            fs::write(partial.path(), bytes).unwrap();
        }
    });
    assert!(report.failed[0].why.contains("read back"), "{report:?}");
    assert_eq!(f.backup_files(), Vec::<String>::new());
}

#[test]
fn a_file_that_is_no_scanned_demo_is_not_copied() {
    let f = Folders::new("not_scanned");
    let elsewhere = f.write("other/a.dem", b"HLDEMO");
    let no_demo = f.write("demos/config.cfg", b"bind");
    let climbs = f.path("demos").join("..").join("other").join("a.dem");
    let report = f.copy(&[&elsewhere, &no_demo, &climbs]);
    assert_eq!(report.failed.len(), 3);
    assert_eq!(f.backup_files(), Vec::<String>::new());
}

#[test]
fn the_progress_only_grows_and_ends_at_the_demos_sizes() {
    let f = Folders::new("progress");
    let a = f.write("demos/a.dem", &long_demo(1));
    let b = f.write("demos/b.dem", b"HLDEMO second");
    let total = 2 * 1024 * 1024 + 77 + 13;
    let mut seen = Vec::new();
    let request = f.request(&[&a, &b]);
    f.copy_with(&request, None, &AtomicBool::new(false), &mut |p| {
        assert_eq!(p.total_bytes, total);
        seen.push(p.done_bytes);
    });
    assert!(seen.is_sorted(), "{seen:?}");
    assert_eq!(seen.last(), Some(&total));
}

#[test]
fn a_folder_inside_another_is_scanned_once_and_a_repeat_is_dropped() {
    let f = Folders::new("roots");
    f.write("demos/league/a.dem", b"HLDEMO one");
    let scan = f
        .scan_of(&["demos/league", "demos", "demos"], &["backup"])
        .unwrap();
    assert_eq!(scan.demos.len(), 1);
}

#[test]
fn a_folder_says_whether_it_is_there() {
    let f = Folders::new("states");
    let states = folder_states(&[text(&f.path("backup")), text(&f.path("gone"))]);
    assert!(states[0].exists && !states[1].exists);
    assert_eq!(states[1].free_bytes, None);
}
