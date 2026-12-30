use std::fs;
use std::time::{Duration, SystemTime};

use hl_demo_auditor::KeyCache;

#[cfg(unix)]
use super::copy::dead_link_at;
use super::copy::{CopyTools, copy_demos_with};
use super::own_folder::{Holds, OwnFolders};
use super::whole_read::ReadWhole;
use super::*;
use crate::shared::movie_copy::FREE_SPACE_HEADROOM_BYTES;
use crate::shared::partial_copy::{CHUNK_BYTES, PARTIAL_SUFFIX};
use crate::sys::one_folder::Folders as Answer;
use crate::test_support::Scratch;

#[path = "compare_tests.rs"]
mod compare_tests;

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

    fn scan_with(
        &self,
        request: &ScanRequest,
        in_cloud: &mut dyn FnMut(&Path) -> bool,
        ask_drives: &mut dyn FnMut(&Pair<'_>) -> Told,
        cancel: &AtomicBool,
    ) -> Result<Scan, BackupError> {
        let mut tools = ScanTools {
            in_cloud,
            checksum: &mut |_| None,
            ask_drives,
            cancel,
            progress: None,
        };
        super::scan_with(request, &self.cache_file(), &mut tools)
    }

    /// [`Self::scan`] on drives that say `told` of any two folders.
    fn scan_told(&self, told: impl Fn(&Pair<'_>) -> Answer) -> Result<Scan, BackupError> {
        let request = ScanRequest {
            folders: vec![text(&self.path("demos"))],
            backups: vec![text(&self.path("backup"))],
        };
        let cancel = AtomicBool::new(false);
        let mut ask = |pair: &Pair<'_>| of_trees(told(pair));
        self.scan_with(&request, &mut |_| false, &mut ask, &cancel)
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
        self.copy_in_cloud(request, free, &mut |_| false, cancel, progress)
    }

    /// [`Self::copy_with`] with the files `in_cloud` names only in the cloud.
    fn copy_in_cloud(
        &self,
        request: &CopyRequest,
        free: Option<u64>,
        in_cloud: &mut dyn FnMut(&Path) -> bool,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(&CopyProgress),
    ) -> CopyReport {
        let roots = outermost_roots(&request.folders);
        let backup = outermost_roots(std::slice::from_ref(&request.backup));
        let mut apart = |_: &Pair<'_>| of_trees(Answer::Apart);
        let mut tools = CopyTools {
            free: &|_| free,
            in_cloud,
            own: OwnFolders::new(&mut apart),
            cache: &mut KeyCache::default(),
            cache_file: &self.cache_file(),
            cancel,
            progress,
        };
        copy_demos_with(request, &roots, &backup, &mut tools)
    }

    /// Copies `demos` on drives that say `told` of any two files.
    fn copy_told(&self, demos: &[&Path], told: Answer, cache: &mut KeyCache) -> CopyReport {
        self.copy_asking(demos, &mut |_| of_trees(told), cache)
    }

    /// Copies `demos` on drives that answer as `ask`.
    fn copy_asking(
        &self,
        demos: &[&Path],
        ask: &mut dyn FnMut(&Pair<'_>) -> Told,
        cache: &mut KeyCache,
    ) -> CopyReport {
        let request = self.request(demos);
        let mut tools = CopyTools {
            free: &|_| None,
            in_cloud: &mut |_| false,
            own: OwnFolders::new(ask),
            cache,
            cache_file: &self.cache_file(),
            cancel: &AtomicBool::new(false),
            progress: &mut |_| {},
        };
        let roots = outermost_roots(&request.folders);
        let backup = outermost_roots(std::slice::from_ref(&request.backup));
        copy_demos_with(&request, &roots, &backup, &mut tools)
    }

    /// Links `link` to the folder `target`.
    fn link_folder(&self, link: &str, target: &str) {
        let (link, target) = (self.path(link), self.path(target));
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        #[cfg(windows)]
        crate::sys::junction::create(&link, &target).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).unwrap();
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

/// Drives that say `folders` of any two, for all that is in them.
fn of_trees(folders: Answer) -> Told {
    Told {
        folders,
        holds: Holds::BothTrees,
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
            // Shorter than the start and the end that are compared.
            likeness: Likeness::Whole,
            read_whole_at: None,
            may_be_demo: false,
            by_checksum: false,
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
            // Only Windows reads past its memory.
            read_from_drive: usize::from(cfg!(windows)),
            ..CopyReport::default()
        }
    );
    assert_eq!(fs::read(&to).unwrap(), long_demo(1));
    assert_eq!(fs::metadata(&to).unwrap().modified().unwrap(), old);
    assert_eq!(fs::read(&demo).unwrap(), long_demo(1), "the original stays");
    assert_eq!(f.backup_files(), ["backup/demos/league/w1/a.dem"]);
    assert_eq!(f.backed_up(), [("demos/league/w1/a.dem".into(), true)]);
    // Every byte of a copy Studio made was compared, and the scan knows.
    assert_eq!(f.scan().demos[0].copies[0].likeness, Likeness::Whole);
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
    // The next check knows of each that every byte was compared.
    let scan = f.scan();
    let surest = scan.demos.iter().map(|d| d.copies[0].likeness);
    assert_eq!(surest.collect::<Vec<_>>(), [Likeness::Whole; 3]);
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
fn a_cancelled_job_leaves_no_empty_folders() {
    let f = Folders::new("empty_folders");
    let demo = f.write("demos/league/w1/a.dem", &long_demo(1));
    f.write("backup/readme.txt", b"mine");
    fs::create_dir_all(f.path("backup/empty")).unwrap();
    let cancel = AtomicBool::new(false);
    let report = f.copy_with(&f.request(&[&demo]), None, &cancel, &mut |p| {
        if p.done_bytes > 0 {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    assert!(report.cancelled);
    assert!(!f.path("backup/demos").exists());
    assert!(f.path("backup/empty").exists(), "not this job's folder");
}

#[test]
fn a_job_saves_what_it_copied_as_it_goes() {
    let f = Folders::new("saves");
    let demos: Vec<PathBuf> = (10..21)
        .map(|i| f.write(&format!("demos/{i}.dem"), format!("HLDEMO {i}").as_bytes()))
        .collect();
    let demos: Vec<&Path> = demos.iter().map(PathBuf::as_path).collect();
    let mut saved_at = None;
    f.copy_with(
        &f.request(&demos),
        None,
        &AtomicBool::new(false),
        &mut |p| {
            if saved_at.is_none() && f.cache_file().exists() {
                saved_at = Some(p.demo);
            }
        },
    );
    assert_eq!(saved_at, Some(11), "a Studio closed here knows ten copies");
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

/// Windows keeps a writer out for as long as the copy reads the demo;
/// elsewhere the copy is dropped.
#[test]
fn a_demo_written_to_while_it_is_copied_has_no_half_copy() {
    use std::io::Write;
    let f = Folders::new("changed");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let mut refused = None;
    let request = f.request(&[&demo]);
    let report = f.copy_with(&request, None, &AtomicBool::new(false), &mut |p| {
        if p.done_bytes > 0 && refused.is_none() {
            let file = fs::OpenOptions::new().append(true).open(&demo);
            refused = Some(file.is_err());
            if let Ok(mut file) = file {
                file.write_all(b"more").unwrap();
            }
        }
    });
    assert_eq!(refused, Some(cfg!(windows)));
    if cfg!(windows) {
        assert_eq!(report.copied.len(), 1);
    } else {
        assert!(report.failed[0].why.contains("changed while"), "{report:?}");
        assert_eq!(f.backup_files(), Vec::<String>::new());
    }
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

/// Windows' own memory of the copy would never show a drive that fails.
#[cfg(windows)]
#[test]
fn a_copy_on_this_pcs_disk_is_checked_from_the_disk() {
    let f = Folders::new("read_back");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let report = f.copy(&[&demo]);
    assert_eq!(report.copied.len(), 1, "{report:?}");
    assert_eq!(report.read_from_drive, 1);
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

#[test]
fn a_hard_link_to_the_demo_is_no_backup() {
    let f = Folders::new("hard_link");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let link = f.path("backup/demos/a.dem");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    fs::hard_link(&demo, &link).unwrap();
    assert_eq!(f.backed_up(), [("demos/a.dem".into(), false)]);
    let report = f.copy(&[&demo]);
    assert_eq!(report.copied[0].to, text(&f.path("backup/demos/a (2).dem")));
    assert!(report.copied[0].made);
    assert_eq!(f.backed_up(), [("demos/a.dem".into(), true)]);
}

#[test]
fn a_folder_that_leads_back_to_the_demos_is_no_backup() {
    let f = Folders::new("leads_back");
    let demo = f.write("demos/a.dem", &long_demo(1));
    f.link_folder("backup/demos", "demos");
    let scan = f.scan();
    assert_eq!(scan.demos[0].copies, []);
    assert_eq!(scan.left_out, [text(&f.path("backup/demos"))]);
    let report = f.copy(&[&demo]);
    assert!(
        report.failed[0].why.contains("by another path"),
        "{report:?}"
    );
    let there: Vec<_> = fs::read_dir(f.path("demos")).unwrap().collect();
    assert_eq!(there.len(), 1, "nothing was put among the demos");
}

/// A mapped drive and its network name are two paths to one folder, as a
/// folder and a link to it are.
#[test]
fn one_folder_picked_by_two_paths_is_refused_as_its_own_backup() {
    let f = Folders::new("two_paths");
    f.write("demos/league/a.dem", b"HLDEMO one");
    f.link_folder("other name", "demos");
    let by_text = |path: &str| Root {
        canonical: f.path(path),
        ..Root::new(&f.path(path))
    };
    let (demos, other) = (by_text("demos"), by_text("other name"));
    assert_ne!(demos.canonical, other.canonical);
    assert_eq!(other.place_of(&demos), Some(PathBuf::new()));
    let league = by_text("demos/league");
    assert_eq!(other.place_of(&league), Some(PathBuf::from("league")));
    assert_eq!(league.place_of(&other), None);
    assert!(matches!(
        f.scan_of(&["demos"], &["other name"]),
        Err(BackupError::InsideBackup { .. })
    ));
}

#[test]
fn a_linked_folder_is_named_not_skipped_silently() {
    let f = Folders::new("linked");
    f.write("demos/a.dem", b"HLDEMO one");
    f.write("elsewhere/b.dem", b"HLDEMO two");
    f.link_folder("demos/more", "elsewhere");
    let scan = f.scan();
    assert_eq!(scan.demos.len(), 1);
    assert_eq!(scan.left_out, [text(&f.path("demos/more"))]);
    // One that leads to a listed folder was looked in there.
    let scan = f.scan_of(&["demos", "elsewhere"], &["backup"]).unwrap();
    assert_eq!(scan.demos.len(), 2);
    assert_eq!(scan.left_out, Vec::<String>::new());
}

/// A disk mounted as a folder is a link by its file type, and its canonical
/// path is the folder it is mounted at.
#[test]
fn only_a_link_to_another_place_leads_elsewhere() {
    let f = Folders::new("mounted");
    let folder = f.path("demos");
    let canonical = fs::canonicalize(&folder).unwrap();
    assert!(!leads_elsewhere(&folder, &canonical));
    f.link_folder("link", "demos");
    assert!(leads_elsewhere(&f.path("link"), &canonical));
    // One that can't be resolved keeps the path it was given.
    let gone = f.path("gone");
    assert!(!leads_elsewhere(&gone, &gone));
}

#[test]
fn a_link_whose_drive_is_off_stays() {
    let f = Folders::new("link_off");
    let demo = f.write("demos/a.dem", b"HLDEMO one");
    fs::create_dir_all(f.path("off")).unwrap();
    f.link_folder("backup/demos", "off");
    fs::remove_dir(f.path("off")).unwrap();
    let report = f.copy(&[&demo]);
    assert_eq!(report.failed.len(), 1, "{report:?}");
    let why = &report.failed[0].why;
    assert!(why.contains("is a link to a folder that can't"), "{why}");
    assert!(fs::symlink_metadata(f.path("backup/demos")).is_ok());
}

#[test]
fn a_file_in_a_folders_place_is_no_link() {
    let f = Folders::new("file_for_folder");
    let demo = f.write("demos/a.dem", b"HLDEMO one");
    f.write("backup/demos", b"a file");
    let why = &f.copy(&[&demo]).failed[0].why;
    assert!(!why.contains("is a link"), "{why}");
}

#[cfg(unix)]
#[test]
fn a_link_is_dead_only_when_its_folder_is_gone() {
    let f = Folders::new("link_alive");
    fs::create_dir_all(f.path("there")).unwrap();
    f.link_folder("backup/demos", "there");
    let link = f.path("backup/demos");
    assert_eq!(dead_link_at(&link.join("league")), None);
    fs::remove_dir(f.path("there")).unwrap();
    assert_eq!(dead_link_at(&link.join("league")), Some(link));
}

/// A demo is read, and the file in its place in the backup folder after it.
#[cfg(unix)]
#[test]
fn a_demo_drive_gone_during_a_back_up_is_not_a_changed_file() {
    let f = Folders::new("copy_demos_pulled");
    let demo = f.write("demos/a.dem", &long_demo(1));
    f.write("backup/demos/a.dem", &long_demo(1));
    let mut compared = 0;
    let report = f.copy_with(
        &f.request(&[&demo]),
        None,
        &AtomicBool::new(false),
        &mut |p| {
            compared += usize::from(p.step == CopyStep::Comparing);
            if compared == 2 {
                let _ = fs::remove_dir_all(f.path("demos"));
            }
        },
    );
    let why = &report.failed[0].why;
    assert!(why.contains("can't be reached"), "{why}");
}

/// `\\srv\media` can hold the folder that `\\srv\demos` shares.
#[test]
fn a_place_that_is_the_demos_folder_in_another_share_is_refused() {
    let f = Folders::new("two_shares");
    let demo = f.write("media/demos/a.dem", &long_demo(1));
    f.link_folder("share", "media/demos");
    // As a second share would name it: no canonical path leads to the first.
    let share = Root {
        canonical: f.path("share"),
        ..Root::new(&f.path("share"))
    };
    let seen = f.path("share/a.dem");
    let request = CopyRequest {
        demos: vec![text(&seen)],
        folders: vec![text(&f.path("share"))],
        backup: text(&f.path("media")),
    };
    let mut apart = |_: &Pair<'_>| of_trees(Answer::Apart);
    let mut tools = CopyTools {
        free: &|_| None,
        in_cloud: &mut |_| false,
        own: OwnFolders::new(&mut apart),
        cache: &mut KeyCache::default(),
        cache_file: &f.cache_file(),
        cancel: &AtomicBool::new(false),
        progress: &mut |_| {},
    };
    // The copy goes to `media/share`; make that the demos' folder too.
    f.link_folder("media/share", "media/demos");
    let backup = [Root::new(&f.path("media"))];
    let report = copy_demos_with(&request, &[share], &backup, &mut tools);
    assert!(report.failed[0].why.contains("another path"), "{report:?}");
    let there: Vec<_> = fs::read_dir(demo.parent().unwrap()).unwrap().collect();
    assert_eq!(there.len(), 1);
}

#[test]
fn a_cancel_is_heard_to_the_end_of_a_scan() {
    let f = Folders::new("late_cancel");
    f.write("demos/a.dem", b"HLDEMO one");
    f.write("demos/b.dem", b"HLDEMO second");
    let request = ScanRequest {
        folders: vec![text(&f.path("demos"))],
        backups: vec![text(&f.path("backup"))],
    };
    // Asked about the first demo once everything is compared.
    let cancel = AtomicBool::new(false);
    let mut in_cloud = |_: &Path| {
        cancel.store(true, Ordering::Relaxed);
        false
    };
    let scan = f
        .scan_with(
            &request,
            &mut in_cloud,
            &mut |_| of_trees(Answer::Apart),
            &cancel,
        )
        .unwrap();
    assert!(scan.cancelled);
    assert_eq!(scan.demos, []);
}

#[test]
fn a_demo_whose_folder_is_gone_says_so() {
    let f = Folders::new("folder_gone");
    let here = f.write("demos/a.dem", b"HLDEMO one");
    let away = f.path("usb/b.dem");
    let mut request = f.request(&[&away, &here]);
    request.folders.push(text(&f.path("usb")));
    let report = f.copy_with(&request, None, &AtomicBool::new(false), &mut |_| {});
    assert!(
        report.failed[0].why.contains("can't be reached"),
        "{report:?}"
    );
    assert_eq!(report.copied.len(), 1);
}

/// Else the first folder's demos would go to `dod` while the other's drive is
/// away and to `one/dod` once it is back.
#[test]
fn a_folder_that_is_not_there_still_counts_for_the_names() {
    let f = Folders::new("names");
    let demo = f.write("one/dod/a.dem", b"HLDEMO one");
    let mut request = f.request(&[&demo]);
    request.folders = ["one/dod", "two/dod"].map(|p| text(&f.path(p))).to_vec();
    f.copy_with(&request, None, &AtomicBool::new(false), &mut |_| {});
    assert_eq!(f.backup_files(), ["backup/one/dod/a.dem"]);
}

#[test]
fn demos_and_copies_only_in_the_cloud_are_told_apart() {
    let f = Folders::new("cloud_scan");
    f.write("demos/far.dem", b"HLDEMO far away");
    f.write("demos/here.dem", b"HLDEMO here");
    let copy = f.write("backup/old name.dem", b"HLDEMO size");
    let request = ScanRequest {
        folders: vec![text(&f.path("demos"))],
        backups: vec![text(&f.path("backup"))],
    };
    let mut in_cloud = |path: &Path| path == copy || path.ends_with("far.dem");
    let no_cancel = AtomicBool::new(false);
    let scan = f
        .scan_with(
            &request,
            &mut in_cloud,
            &mut |_| of_trees(Answer::Apart),
            &no_cancel,
        )
        .unwrap();
    let [far, here] = &scan.demos[..] else {
        panic!("two demos, not {scan:?}");
    };
    assert!(far.in_cloud && far.copies.is_empty());
    assert!(!here.in_cloud);
    assert_eq!(here.copies[0].likeness, Likeness::SizeOnly);
}

#[test]
fn a_file_in_the_cloud_under_the_copys_name_is_not_opened() {
    let f = Folders::new("cloud_copy");
    let demo = f.write("demos/a.dem", &long_demo(1));
    // The same demo, which only opening it would show.
    let there = f.write("backup/demos/a.dem", &long_demo(1));
    let report = f.copy_in_cloud(
        &f.request(&[&demo]),
        None,
        &mut |path| path == there,
        &AtomicBool::new(false),
        &mut |p| assert_ne!(p.step, CopyStep::Comparing),
    );
    assert_eq!(report.copied[0].to, text(&f.path("backup/demos/a (2).dem")));
}

#[test]
fn a_partial_copy_an_ended_studio_left_is_cleared() {
    let f = Folders::new("left_behind");
    let demo = f.write("demos/a.dem", b"HLDEMO one");
    let left = f.write(&format!("backup/demos/a.dem.77{PARTIAL_SUFFIX}"), b"HLD");
    let fresh = f.write(&format!("backup/demos/b.dem.88{PARTIAL_SUFFIX}"), b"HLD");
    let hours_ago = SystemTime::now() - Duration::from_secs(3 * 60 * 60);
    let file = fs::OpenOptions::new().write(true).open(&left).unwrap();
    file.set_modified(hours_ago).unwrap();
    drop(file);
    f.copy(&[&demo]);
    assert!(!left.exists());
    assert!(fresh.exists(), "another Studio may be writing it");
}

/// The game holds the demo it records open to write.
#[cfg(windows)]
#[test]
fn a_demo_still_being_recorded_is_not_backed_up() {
    let f = Folders::new("recording");
    let demo = f.write("demos/a.dem", b"HLDEMO half");
    let recording = fs::OpenOptions::new().append(true).open(&demo).unwrap();
    let report = f.copy(&[&demo]);
    assert!(report.failed[0].why.contains("being written"), "{report:?}");
    assert_eq!(f.backup_files(), Vec::<String>::new());
    drop(recording);
    assert!(f.copy(&[&demo]).copied[0].made);
}

/// The next scan says it was compared whole, as it was.
#[test]
fn a_file_found_already_there_is_remembered_as_compared_whole() {
    let f = Folders::new("already_remembered");
    let demo = f.write("demos/a.dem", &long_demo(1));
    f.write("backup/demos/a.dem", &long_demo(1));
    let report = f.copy(&[&demo]);
    assert!(!report.copied[0].made, "{report:?}");
    assert_eq!(f.scan().demos[0].copies[0].likeness, Likeness::Whole);
}

/// `\\nas\demos` and `\\nas\media\demos` can be one folder whose files have
/// other numbers in each share.
#[test]
fn a_demo_seen_through_a_second_share_is_not_its_own_backup() {
    let f = Folders::new("second_share");
    f.write("demos/league/a.dem", &long_demo(1));
    f.write("backup/media/league/a.dem", &long_demo(1));
    let one = |pair: &Pair<'_>| match pair {
        Pair::Files { .. } => Answer::One,
        Pair::Folders(..) | Pair::Renamed { .. } => Answer::Apart,
    };
    assert_eq!(
        f.scan_told(one),
        Err(BackupError::OneFolder {
            folder: f.path("demos"),
            backup: f.path("backup/media"),
            is_inside: false,
        })
    );
    // An empty backup folder that is the demos' own is refused as well.
    fs::remove_dir_all(f.path("backup/media")).unwrap();
    assert!(matches!(
        f.scan_told(|_| Answer::One),
        Err(BackupError::OneFolder { .. })
    ));
}

#[test]
fn where_the_drives_do_not_tell_a_match_may_be_the_demo() {
    let f = Folders::new("own_doubt");
    f.write("demos/a.dem", &long_demo(1));
    f.write("backup/a.dem", &long_demo(1));
    // Under another name, but in the folder that may be the demos' own.
    f.write("backup/copy.dem", &long_demo(1));
    let copies = |told| {
        let scan = f.scan_told(move |_| told).unwrap();
        let copies = scan.demos[0].copies.iter();
        copies.map(|c| c.may_be_demo).collect::<Vec<_>>()
    };
    assert_eq!(copies(Answer::Apart), [false, false]);
    assert_eq!(copies(Answer::CantTell), [true, true]);
}

/// One demo shared between two Google accounts, read in full through both.
#[test]
fn a_demo_two_accounts_show_is_never_its_own_sure_backup() {
    let f = Folders::new("own_accounts");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let shown = [
        f.write("backup/other/a.dem", &long_demo(1)),
        f.write("backup/a (1).dem", &long_demo(1)),
    ];
    let mut cache = audit_keys::load(&f.cache_file());
    for file in shown.iter().chain([&demo]) {
        let read = ReadWhole::of(file, &AtomicBool::new(false), &mut |_| {});
        read.unwrap().remember(file, &mut cache);
    }
    audit_keys::save(&mut cache, &f.cache_file());
    let copies = |told| {
        let scan = f.scan_told(move |_| told).unwrap();
        let copies = scan.demos[0].copies.iter();
        copies
            .map(|c| (c.likeness, c.may_be_demo))
            .collect::<Vec<_>>()
    };
    assert_eq!(copies(Answer::CantTell), [(Likeness::Whole, true); 2]);
    assert_eq!(copies(Answer::Apart), [(Likeness::Whole, false); 2]);
}

#[test]
fn a_file_in_the_way_that_is_or_may_be_the_demo_is_no_copy() {
    let f = Folders::new("own_in_the_way");
    let demo = f.write("demos/a.dem", &long_demo(1));
    f.write("backup/demos/a.dem", &long_demo(1));
    for (told, why) in [
        (Answer::One, "another path"),
        (Answer::CantTell, "may be the demo itself"),
    ] {
        let report = f.copy_told(&[&demo], told, &mut KeyCache::default());
        assert_eq!(report.copied, []);
        assert!(report.failed[0].why.contains(why), "{report:?}");
    }
    assert_eq!(f.backup_files(), ["backup/demos/a.dem"]);
}

/// `a.dem` is on a disk, and `b.dem` in a Google account whose files the backup
/// folder may show.
#[test]
fn a_file_found_for_one_demo_is_no_copy_of_the_one_it_may_be() {
    let f = Folders::new("own_twin");
    let a = f.write("demos/a.dem", &long_demo(1));
    let b = f.write("demos/team/b.dem", &long_demo(1));
    f.write("backup/demos/a.dem", &long_demo(1));
    let mut ask = |pair: &Pair<'_>| match pair {
        Pair::Files { demo, .. } | Pair::Renamed { demo, .. } if demo.ends_with("b.dem") => {
            MAY_BE_IT
        }
        _ => Told {
            folders: Answer::Apart,
            holds: Holds::ThisPair,
        },
    };
    let report = f.copy_asking(&[&a, &b], &mut ask, &mut KeyCache::default());
    let made: Vec<_> = report.copied.iter().map(|c| c.made).collect();
    assert_eq!(made, [false, true], "{report:?}");
    assert_eq!(
        f.backup_files(),
        ["backup/demos/a.dem", "backup/demos/team/b.dem"]
    );
}

const MAY_BE_IT: Told = Told {
    folders: Answer::CantTell,
    holds: Holds::ThisPair,
};

#[test]
fn a_copy_this_job_made_serves_a_second_demo_where_no_drive_tells() {
    let f = Folders::new("own_twin_made");
    let a = f.write("demos/a.dem", &long_demo(1));
    let b = f.write("demos/team/b.dem", &long_demo(1));
    let report = f.copy_asking(&[&a, &b], &mut |_| MAY_BE_IT, &mut KeyCache::default());
    let made: Vec<_> = report.copied.iter().map(|c| c.made).collect();
    assert_eq!(made, [true, false], "{report:?}");
    assert_eq!(f.backup_files(), ["backup/demos/a.dem"]);
}

#[test]
fn a_demo_linked_to_a_file_found_for_another_gets_its_own_copy() {
    let f = Folders::new("own_twin_link");
    let a = f.write("demos/a.dem", &long_demo(1));
    let there = f.write("backup/demos/a.dem", &long_demo(1));
    let b = f.path("demos/team/b.dem");
    fs::create_dir_all(b.parent().unwrap()).unwrap();
    fs::hard_link(there, &b).unwrap();
    let report = f.copy_told(&[&a, &b], Answer::Apart, &mut KeyCache::default());
    let made: Vec<_> = report.copied.iter().map(|c| c.made).collect();
    assert_eq!(made, [false, true], "{report:?}");
}

#[cfg(unix)]
#[test]
fn a_demo_with_a_broken_name_keeps_its_doubt() {
    use std::os::unix::ffi::OsStrExt;
    let f = Folders::new("own_broken_name");
    fs::create_dir_all(f.path("demos")).unwrap();
    let name = std::ffi::OsStr::from_bytes(b"a\xFF.dem");
    fs::write(f.path("demos").join(name), long_demo(1)).unwrap();
    f.write("backup/a.dem", &long_demo(1));
    let request = ScanRequest {
        folders: vec![text(&f.path("demos"))],
        backups: vec![text(&f.path("backup"))],
    };
    let cancel = AtomicBool::new(false);
    let scan = f
        .scan_with(&request, &mut |_| false, &mut |_| MAY_BE_IT, &cancel)
        .unwrap();
    assert!(scan.demos[0].copies[0].may_be_demo);
}

#[test]
fn a_backup_folder_on_the_drive_of_the_demos_is_named() {
    let f = Folders::new("same_drive");
    f.write("demos/a.dem", b"HLDEMO one");
    assert_eq!(f.scan().same_drive, [text(&f.path("backup"))]);
}

/// Demos on a share this user can only read: nothing tells their folder from
/// the backup's, but the copy is a new file that Studio made.
#[test]
fn a_copy_studio_made_is_sure_where_the_drives_do_not_tell() {
    let f = Folders::new("own_sure");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = || {
        let mut cache = audit_keys::load(&f.cache_file());
        f.copy_told(&[&demo], Answer::CantTell, &mut cache)
    };
    assert!(copy().copied[0].made);
    let scan = f.scan_told(|_| Answer::CantTell).unwrap();
    let found = &scan.demos[0].copies[0];
    assert_eq!(
        (found.likeness, found.may_be_demo),
        (Likeness::Whole, false)
    );
    // Asked for again, it is used as it is.
    let again = copy();
    assert_eq!(again.copied.len(), 1, "{again:?}");
    assert!(!again.copied[0].made);
    // Of another demo with the same contents it says nothing.
    f.write("demos/old/a.dem", &long_demo(1));
    let scan = f.scan_told(|_| Answer::CantTell).unwrap();
    let in_doubt: Vec<_> = scan.demos.iter().map(|d| d.copies[0].may_be_demo).collect();
    assert_eq!(in_doubt, [false, true]);
}

/// Either path can lead elsewhere since: the demos' share set to the backup's
/// folder, or the backup's letter to the demos'.
#[test]
fn a_copy_studio_made_that_is_the_demo_by_now_is_refused() {
    let f = Folders::new("own_by_now");
    let demo = f.write("demos/a.dem", &long_demo(1));
    let beside = f.write("demos/b.dem", &long_demo(2));
    assert_eq!(f.copy(&[&demo, &beside]).copied.len(), 2);
    let one = |pair: &Pair<'_>| match pair {
        Pair::Files { .. } => Answer::One,
        Pair::Folders(..) | Pair::Renamed { .. } => Answer::Apart,
    };
    assert_eq!(
        f.scan_told(one),
        Err(BackupError::OneFolder {
            folder: f.path("demos"),
            backup: f.path("backup/demos"),
            is_inside: false,
        })
    );
    let mut cache = audit_keys::load(&f.cache_file());
    let report = f.copy_told(&[&demo, &beside], Answer::One, &mut cache);
    assert_eq!((report.copied.len(), report.failed.len()), (0, 2));
    assert!(report.failed[1].why.contains("another path"), "{report:?}");
}

#[test]
fn a_hard_link_to_the_demo_is_no_copy_even_if_studio_made_it() {
    let f = Folders::new("own_hard_link");
    let demo = f.write("demos/a.dem", &long_demo(1));
    f.copy(&[&demo]);
    assert_eq!(f.backed_up(), [("demos/a.dem".into(), true)]);
    // Put back as a link to its backup, as some tools do to save room.
    fs::remove_file(&demo).unwrap();
    fs::hard_link(f.path("backup/demos/a.dem"), &demo).unwrap();
    assert_eq!(f.backed_up(), [("demos/a.dem".into(), false)]);
}

/// Copies the demo again where the drives can't tell, with `backup/demos/a.dem`
/// in the way, remembered as made from `made_from` on the drive `then` names.
fn copy_with_proof(tag: &str, made_from: &str, then: fn(&Path) -> Option<u32>) -> CopyReport {
    let f = Folders::new(tag);
    let demo = f.write("demos/a.dem", &long_demo(1));
    let copy = f.write("backup/demos/a.dem", &long_demo(1));
    let mut hasher = hl_demo_auditor::ContentHasher::new(long_demo(1).len() as u64);
    hasher.update(&long_demo(1));
    let mut before = KeyCache::default().by_drive(then);
    before.remember_copy_of(
        &hl_demo_auditor::canonical_unopened(&copy),
        hl_demo_auditor::stamp_unopened(&copy).unwrap(),
        hasher.finish().unwrap(),
        &fs::canonicalize(f.path("demos")).unwrap().join(made_from),
    );
    before.save(&f.cache_file()).unwrap();
    let mut cache = KeyCache::load(&f.cache_file()).by_drive(|_| Some(1));
    f.copy_told(&[&demo], Answer::CantTell, &mut cache)
}

#[test]
fn the_proof_of_one_demo_is_none_for_another_when_copying() {
    let of_it = copy_with_proof("proof_own", "a.dem", |_| Some(1));
    assert_eq!(of_it.copied.len(), 1, "{of_it:?}");
    let of_another = copy_with_proof("proof_other", "old/a.dem", |_| Some(1));
    assert!(
        of_another.failed[0].why.contains("may be the demo itself"),
        "{of_another:?}"
    );
}

/// It may be of another stick that was at the backup's letter.
#[test]
fn a_proof_without_its_drive_is_none() {
    let report = copy_with_proof("proof_no_drive", "a.dem", |_| None);
    assert!(
        report.failed[0].why.contains("may be the demo itself"),
        "{report:?}"
    );
}

#[test]
fn a_folder_inside_the_demos_is_named_as_such() {
    let f = Folders::new("own_inside");
    f.write("demos/league/a.dem", &long_demo(1));
    f.write("backup/a.dem", &long_demo(1));
    let one = |pair: &Pair<'_>| match pair {
        Pair::Files { .. } => Answer::One,
        Pair::Folders(..) | Pair::Renamed { .. } => Answer::Apart,
    };
    assert_eq!(
        f.scan_told(one),
        Err(BackupError::OneFolder {
            folder: f.path("demos/league"),
            backup: f.path("backup"),
            is_inside: true,
        })
    );
}

/// `docs/pr_rules.md`: a test's copy of a player's demo goes when it is done.
#[test]
fn a_test_demo_is_no_backup_of_a_players() {
    let f = Folders::new("test_backup");
    f.write("demos/a.dem", b"HLDEMO one");
    f.write("backup/dod/dstest/dstest_a.dem", b"HLDEMO one");
    let scan = f.scan();
    assert_eq!((&scan.demos[0].copies[..], scan.test_demos), (&[][..], 0));
    // Of demos in a picked test folder it is one.
    f.write("dstest/a.dem", b"HLDEMO one");
    let scan = f.scan_of(&["dstest"], &["backup"]).unwrap();
    assert_eq!(scan.demos[0].copies.len(), 1);
    // As in a picked test folder of backups.
    let scan = f.scan_of(&["demos"], &["backup/dod/dstest"]).unwrap();
    assert_eq!(scan.demos[0].copies.len(), 1);
}

#[test]
fn a_demo_changed_while_its_copy_is_compared_is_not_remembered() {
    let f = Folders::new("changed_compared");
    let demo = f.write("demos/a.dem", &long_demo(1));
    f.write("backup/demos/a.dem", &long_demo(1));
    let request = f.request(&[&demo]);
    // The demo is read first, with one call before its chunks; the call after
    // them starts the file in the backup.
    let calls_for_a_file = 1 + long_demo(1).len().div_ceil(CHUNK_BYTES);
    let mut calls = 0;
    let mut progress = |p: &CopyProgress| {
        assert_eq!(p.step, CopyStep::Comparing);
        calls += 1;
        if calls == calls_for_a_file + 1 {
            let mut other = long_demo(1);
            other[1024 * 1024] ^= 1;
            fs::write(&demo, &other).unwrap();
            let file = fs::File::options().write(true).open(&demo).unwrap();
            file.set_modified(SystemTime::now() + Duration::from_secs(60))
                .unwrap();
        }
    };
    let report = f.copy_with(&request, None, &AtomicBool::new(false), &mut progress);
    assert_eq!(report.copied, []);
    assert!(report.failed[0].why.contains("changed while"), "{report:?}");
}

#[test]
fn demos_of_studios_own_tests_are_counted_not_listed() {
    let f = Folders::new("test_demos");
    f.write("demos/a.dem", b"HLDEMO one");
    f.write("demos/dstest_split.dem", b"HLDEMO two");
    f.write("demos/dstest/b.dem", b"HLDEMO three");
    let scan = f.scan();
    let listed: Vec<_> = scan.demos.iter().map(|d| f.below(&d.path)).collect();
    assert_eq!(listed, ["demos/a.dem"]);
    assert_eq!(scan.test_demos, 2);
}

/// A copy of which it isn't sure saves no download.
#[test]
fn a_demo_in_the_cloud_with_only_a_doubtful_match_is_downloaded_to_copy() {
    let f = Folders::new("own_cloud");
    let demo = f.write("demos/a.dem", &long_demo(1));
    f.write("backup/a.dem", &long_demo(1));
    // Remembered, so it is compared though only in the cloud by now.
    f.scan();
    let request = ScanRequest {
        folders: vec![text(&f.path("demos"))],
        backups: vec![text(&f.path("backup"))],
    };
    for (told, in_cloud) in [(Answer::CantTell, true), (Answer::Apart, false)] {
        let cancel = AtomicBool::new(false);
        let mut ask = |_: &Pair<'_>| of_trees(told);
        let scan = f.scan_with(&request, &mut |path| path == demo, &mut ask, &cancel);
        assert_eq!(scan.unwrap().demos[0].in_cloud, in_cloud);
    }
}

#[test]
fn what_is_remembered_below_a_folder_left_out_stays() {
    let f = Folders::new("left_out_kept");
    let demo = f.write("demos/a.dem", b"HLDEMO one");
    // Deeper than a walk goes.
    let deep: PathBuf = std::iter::repeat_n("d", 33).collect();
    let deep = f.write(&format!("demos/{}/b.dem", deep.display()), b"HLDEMO two");
    let stamp = hl_demo_auditor::stamp_unopened(&deep).unwrap();
    let canonical = hl_demo_auditor::canonical_unopened(&deep);
    let mut cache = audit_keys::load(&f.cache_file());
    cache.put(&canonical, stamp, 7);
    audit_keys::save(&mut cache, &f.cache_file());
    let scan = f.scan();
    assert_eq!(scan.demos[0].path, text(&demo));
    assert_eq!(scan.left_out.len(), 1);
    let cache = audit_keys::load(&f.cache_file());
    assert!(cache.entry(&canonical, stamp).is_some());
}
