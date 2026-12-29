use super::*;
use crate::test_support::Scratch;
use std::sync::atomic::AtomicBool;

/// A folder with the memory's file and Find by Player's cache, neither there yet.
struct Library {
    root: PathBuf,
    /// Deletes the folder when the test ends.
    _dir: Scratch,
}

impl Library {
    fn new(tag: &str) -> Self {
        let dir = Scratch::new(tag);
        Self {
            // The temp folder can come in its short 8.3 form, which no demo's path has.
            root: plain_canonical(dir.path()).unwrap(),
            _dir: dir,
        }
    }

    fn file(&self) -> PathBuf {
        self.root.join("app").join("known_demos.json")
    }

    fn rosters(&self) -> PathBuf {
        self.root.join("app").join("player_search.json")
    }

    /// Writes `ci_fixture.dem`, or its first `bytes` (a copy cut off there).
    fn demo(&self, name: &str, bytes: Option<usize>) -> PathBuf {
        let fixture = crate::test_support::ci_fixture();
        let path = self.root.join(name);
        std::fs::write(&path, &fixture[..bytes.unwrap_or(fixture.len())]).unwrap();
        path
    }

    /// Has a scan read the demo at `path` as `scan`.
    fn scanned(&self, path: &Path, scan: ScannedAs) {
        let opened = KnownDemos::load(&self.file()).opened(path, scan).unwrap();
        remember(&self.file(), vec![opened]).unwrap();
    }

    fn stores(&self) -> Stores {
        Stores {
            known: self.file(),
            rosters: self.rosters(),
            own_folders: vec![self.root.join("own")],
        }
    }

    fn look(&self, demo: &ProjectDemo, opened: bool) -> Lookup {
        self.look_with(demo, opened, &|_| false)
    }

    fn look_with(
        &self,
        demo: &ProjectDemo,
        opened: bool,
        online_only: &dyn Fn(&Path) -> bool,
    ) -> Lookup {
        look(
            &self.stores(),
            std::slice::from_ref(demo),
            opened,
            online_only,
        )
    }

    /// Has Find by Player search the whole folder.
    fn search(&self) {
        let request = crate::player_search::SearchRequest {
            folders: vec![self.root.clone()],
            query: crate::player_search::matching::PlayerQuery::Name("nobody".into()),
            kinds: Vec::new(),
            read_cloud_only: false,
        };
        let never = AtomicBool::new(false);
        crate::player_search::search(&request, &self.rosters(), &never, &|_| {});
    }

    /// The other copies of the demo at `path`, its start read when it isn't known.
    fn beside(&self, path: &Path) -> Vec<OtherCopy> {
        self.look(&row(path), true).copies.remove(0)
    }
}

/// Bytes past the recording key's last message in `ci_fixture.dem`, and short of its end.
const CUT_AT: usize = 1_000_000;

/// The row of a demo that an older version scanned.
fn row(path: &Path) -> ProjectDemo {
    ProjectDemo {
        path: path.display().to_string(),
        file_key: None,
        modified_unix_secs: None,
        scan: None,
    }
}

fn whole() -> ScannedAs {
    ScannedAs {
        length_secs: Some(1500.0),
        maps: vec!["dod_anzio".into()],
        ..ScannedAs::default()
    }
}

/// The row of the demo at `path` as this version scanned it.
fn scanned_row(path: &Path, scan: ScannedAs) -> ProjectDemo {
    let stamp = hl_demo_auditor::stamp(path).unwrap();
    ProjectDemo {
        file_key: Some(format!("{}-abc", stamp.size)),
        modified_unix_secs: Some(stamp.modified_ns / 1_000_000_000),
        scan: Some(scan),
        ..row(path)
    }
}

fn names(copies: &[OtherCopy]) -> Vec<String> {
    copies
        .iter()
        .map(|c| {
            let name = Path::new(&c.path).file_name().unwrap();
            name.to_string_lossy().into_owned()
        })
        .collect()
}

#[test]
fn a_cut_off_copy_is_told_of_the_whole_demo_a_scan_read_before() {
    let library = Library::new("known_demos_found");
    let full = library.demo("Whole.dem", None);
    let cut = library.demo("stick.dem", Some(CUT_AT));
    library.scanned(&full, whole());

    let copies = library.beside(&cut);

    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].path, full.display().to_string());
    assert_eq!(copies[0].scan, Some(whole()));
    assert_eq!(copies[0].size, std::fs::metadata(&full).unwrap().len());
    assert!(!copies[0].drive_gone);
}

#[test]
fn a_demo_nobody_opened_is_read_only_when_it_is_opened() {
    let library = Library::new("known_demos_reads");
    let full = library.demo("whole.dem", None);
    let cut = library.demo("stick.dem", Some(CUT_AT));
    library.scanned(&full, whole());

    assert!(library.look(&row(&cut), false).copies[0].is_empty());
    assert_eq!(library.beside(&cut).len(), 1);
    // Known from then on.
    assert_eq!(library.look(&row(&cut), false).copies[0].len(), 1);
}

#[test]
fn an_opened_demo_is_remembered_with_what_its_row_says_while_its_file_is_the_one_scanned() {
    let library = Library::new("known_demos_row");
    let full = library.demo("whole.dem", None);
    let cut = library.demo("stick.dem", Some(CUT_AT));
    let now = scanned_row(&full, whole());
    let later = now.modified_unix_secs.map(|secs| secs + 1);
    let others = [
        ProjectDemo {
            file_key: Some("7-abc".into()),
            ..now.clone()
        },
        ProjectDemo {
            modified_unix_secs: later,
            ..now.clone()
        },
    ];

    for other in others {
        library.look(&other, true);
        assert_eq!(library.beside(&cut)[0].scan, None, "another file's scan");
    }
    library.look(&now, true);
    assert_eq!(library.beside(&cut)[0].scan, Some(whole()));
    // Opened again from a project an older version scanned: what is known stays.
    library.look(&row(&full), true);
    assert_eq!(library.beside(&cut)[0].scan, Some(whole()));
}

#[test]
fn a_file_that_is_gone_or_changed_is_forgotten() {
    let library = Library::new("known_demos_gone");
    let cut = library.demo("stick.dem", Some(CUT_AT));
    let gone = library.demo("gone.dem", None);
    let changed = library.demo("changed.dem", None);
    library.scanned(&gone, whole());
    library.scanned(&changed, whole());
    std::fs::remove_file(&gone).unwrap();
    std::fs::write(&changed, b"another file").unwrap();

    let look = library.look(&row(&cut), true);

    assert!(look.copies[0].is_empty());
    assert_eq!(look.forgotten, 2);
    let known = KnownDemos::load(&library.file());
    assert_eq!(known.disk.files.len(), 1, "only the opened demo is left");
}

#[test]
fn a_file_on_a_drive_that_is_not_there_is_named_and_kept() {
    let library = Library::new("known_demos_drive");
    let cut = library.demo("stick.dem", Some(CUT_AT));
    let full = library.demo("whole.dem", None);
    let mut opened = KnownDemos::default().opened(&full, whole()).unwrap();
    // No PC of ours has a drive here, and none is made for the test.
    opened.path = PathBuf::from(r"\\?\Volume{00000000-0000-0000-0000-000000000000}\whole.dem");
    remember(&library.file(), vec![opened]).unwrap();

    for _ in 0..2 {
        let look = library.look(&row(&cut), true);
        assert_eq!(look.forgotten, 0);
        assert_eq!(names(&look.copies[0]), ["whole.dem"]);
        assert!(look.copies[0][0].drive_gone);
    }
}

#[test]
fn a_folder_that_is_not_there_forgets_nothing() {
    let library = Library::new("known_demos_folder_gone");
    let cut = library.demo("stick.dem", Some(CUT_AT));
    std::fs::create_dir(library.root.join("usb")).unwrap();
    let full = library.demo("usb/whole.dem", None);
    library.scanned(&full, whole());
    std::fs::rename(full.parent().unwrap(), library.root.join("away")).unwrap();

    let look = library.look(&row(&cut), true);

    assert!(look.copies[0].is_empty());
    assert_eq!(look.forgotten, 0);
    std::fs::rename(library.root.join("away"), full.parent().unwrap()).unwrap();
    assert_eq!(library.beside(&cut).len(), 1);
}

#[test]
fn a_scan_ending_during_a_lookup_waits_for_no_drive_and_loses_nothing() {
    let library = Library::new("known_demos_meanwhile");
    let cut = library.demo("stick.dem", Some(CUT_AT));
    let full = library.demo("whole.dem", None);
    library.scanned(&full, whole());
    std::fs::write(&full, b"another file").unwrap();
    // The lookup asks this between its reads and its write, as a slow drive would.
    let scan_ends = |_: &Path| {
        library.demo("whole.dem", None);
        library.scanned(&full, whole());
        false
    };

    let look = library.look_with(&row(&cut), true, &scan_ends);

    assert_eq!(look.not_saved.map(|e| e.to_string()), None);
    assert_eq!(library.beside(&cut).len(), 1);
}

#[test]
fn an_entry_written_since_it_was_seen_is_not_forgotten() {
    let library = Library::new("known_demos_forget");
    let full = library.demo("whole.dem", None);
    library.scanned(&full, whole());
    let mut known = KnownDemos::load(&library.file());
    let (key, now) = known.disk.files.iter().next().unwrap();
    let (key, now) = (key.clone(), now.clone());

    known.forget(
        &key,
        &Known {
            size: 1,
            ..now.clone()
        },
    );
    assert_eq!(known.disk.files.len(), 1);
    known.forget(&key, &now);
    assert!(known.disk.files.is_empty());
}

#[test]
fn a_demo_only_find_by_player_read_is_found_by_its_directorys_length() {
    let library = Library::new("known_demos_rosters");
    std::fs::create_dir(library.root.join("Old League")).unwrap();
    let full = library.demo("Old League/Whole.dem", None);
    let cut = library.demo("stick.dem", Some(CUT_AT));
    library.search();

    let copies = library.beside(&cut);

    assert_eq!(names(&copies), ["Whole.dem"], "as the disk writes it");
    assert_eq!(copies[0].scan, None);
    assert!(copies[0].length_secs.is_some_and(|secs| secs > 60.0));
    assert!(!copies[0].maps.is_empty());

    // A scan of it says more.
    library.scanned(&full, whole());
    let copies = library.beside(&cut);
    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].scan, Some(whole()));
}

/// A library with `stick.dem`, damaged in its middle, its backup, and `whole.dem`, all of
/// one size and read only by Find by Player; and `stick.dem`'s row.
fn with_a_backup(tag: &str) -> (Library, ProjectDemo) {
    let library = Library::new(tag);
    let mut bytes = crate::test_support::ci_fixture();
    library.demo("whole.dem", None);
    let middle = bytes.len() / 2;
    bytes[middle..middle + 100_000].fill(0);
    let stick = library.root.join("stick.dem");
    std::fs::write(&stick, &bytes).unwrap();
    std::fs::write(library.root.join("backup.dem"), &bytes).unwrap();
    library.search();
    let damaged = ScannedAs {
        damaged: true,
        ..whole()
    };
    let stick = scanned_row(&stick, damaged);
    (library, stick)
}

fn compared_with(library: &Library, demo: &ProjectDemo) -> Vec<(String, bool)> {
    let known = KnownDemos::load(&library.file());
    let entry = &known.disk.files[&comparable_path(Path::new(&demo.path))];
    let mut compared: Vec<_> = entry
        .compared
        .iter()
        .map(|(key, c)| (key.rsplit(['\\', '/']).next().unwrap().into(), c.is_same))
        .collect();
    compared.sort();
    compared
}

#[test]
fn an_identical_copy_nobody_scanned_is_no_other_copy_and_the_whole_one_is() {
    let (library, stick) = with_a_backup("known_demos_identical");
    let older = ProjectDemo {
        scan: None,
        ..stick.clone()
    };

    for row in [&stick, &older] {
        // On the list nothing is read, so neither can be told from the demo.
        let _ = std::fs::remove_file(library.file());
        assert!(library.look(row, false).copies[0].is_empty());
        let look = library.look(row, true);
        assert_eq!(names(&look.copies[0]), ["whole.dem"]);
        assert_eq!(
            compared_with(&library, row),
            [("backup.dem".into(), true), ("whole.dem".into(), false)]
        );
        // From then on the list knows it too.
        assert_eq!(names(&library.look(row, false).copies[0]), ["whole.dem"]);
    }
}

#[test]
fn a_file_is_compared_again_only_once_it_changed() {
    let (library, stick) = with_a_backup("known_demos_compared");
    library.look(&stick, true);
    // Asked before a file is read.
    let asked = std::cell::Cell::new(0);
    let count = |_: &Path| {
        asked.set(asked.get() + 1);
        false
    };

    library.look_with(&stick, true, &count);
    assert_eq!(asked.get(), 0);
    // A new scan of the same file changes nothing about that.
    let path = PathBuf::from(&stick.path);
    library.scanned(&path, whole());
    library.look_with(&stick, true, &count);
    assert_eq!(asked.get(), 0);

    let backup = library.root.join("backup.dem");
    let full = crate::test_support::ci_fixture();
    std::fs::write(&backup, &full).unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    let file = std::fs::File::options().write(true).open(&backup).unwrap();
    file.set_modified(later).unwrap();
    drop(file);
    library.search();
    let look = library.look_with(&stick, true, &count);
    assert!(asked.get() > 0);
    assert_eq!(names(&look.copies[0]), ["backup.dem", "whole.dem"]);
}

#[test]
fn a_comparison_of_a_file_that_changed_since_is_not_kept() {
    let (library, stick) = with_a_backup("known_demos_stale_outcome");
    library.look(&stick, true);
    let mut known = KnownDemos::load(&library.file());
    let path = Path::new(&stick.path);
    let stamp = hl_demo_auditor::stamp(path).unwrap();
    let outcome = Compared {
        modified_ns: 1,
        is_same: true,
    };

    let before = Stamp { size: 1, ..stamp };
    known.note_compared(path, before, "other".into(), outcome);
    assert_eq!(known.at(path, stamp).unwrap().compared.len(), 2);
    known.note_compared(path, stamp, "other".into(), outcome);
    assert_eq!(known.at(path, stamp).unwrap().compared.len(), 3);
}

/// On Windows an entry's key is in lower case.
#[cfg(windows)]
#[test]
fn a_cache_from_before_paths_were_kept_still_names_a_file_as_the_disk_does() {
    let library = Library::new("known_demos_older_cache");
    library.demo("Whole.dem", None);
    let cut = library.demo("stick.dem", Some(CUT_AT));
    library.search();
    let read = std::fs::read(library.rosters()).unwrap();
    let mut older: serde_json::Value = serde_json::from_slice(&read).unwrap();
    for file in older["files"].as_object_mut().unwrap().values_mut() {
        assert!(file.as_object_mut().unwrap().remove("path").is_some());
    }
    std::fs::write(library.rosters(), older.to_string()).unwrap();

    assert_eq!(names(&library.beside(&cut)), ["Whole.dem"]);
}

#[test]
fn an_undamaged_demo_is_compared_with_nothing() {
    let (library, stick) = with_a_backup("known_demos_undamaged");
    let sound = ProjectDemo {
        scan: Some(whole()),
        ..stick
    };

    let look = library.look(&sound, true);

    assert_eq!(names(&look.copies[0]), ["backup.dem", "whole.dem"]);
    assert_eq!(compared_with(&library, &sound), []);
}

#[test]
fn a_copy_of_its_size_is_not_read_from_the_cloud_and_is_named_when_its_drive_is_gone() {
    let (library, stick) = with_a_backup("known_demos_size_cloud");
    let in_the_cloud = |path: &Path| !path.ends_with("stick.dem");
    let itself: &dyn Fn(&Path) -> bool = &|path| !in_the_cloud(path);
    for online_only in [&in_the_cloud, itself] {
        let look = library.look_with(&stick, true, online_only);
        assert!(look.copies[0].is_empty());
        assert_eq!(compared_with(&library, &stick), []);
    }

    let mut away = KnownDemos::default()
        .opened(&library.root.join("whole.dem"), whole())
        .unwrap();
    away.scan = None;
    away.path = PathBuf::from(r"\\?\Volume{00000000-0000-0000-0000-000000000000}\away.dem");
    remember(&library.file(), vec![away]).unwrap();
    let look = library.look_with(&stick, true, &in_the_cloud);
    if cfg!(windows) {
        assert_eq!(names(&look.copies[0]), ["away.dem"]);
    }
}

#[test]
fn a_memory_that_cannot_be_read_just_now_is_not_written_over() {
    let library = Library::new("known_demos_unreadable");
    let full = library.demo("whole.dem", None);
    let opened = KnownDemos::default().opened(&full, whole()).unwrap();
    // A folder in its place can't be read, as a locked file can't.
    std::fs::create_dir_all(library.file()).unwrap();
    assert!(KnownDemos::load_to_change(&library.file()).is_err());

    assert!(remember(&library.file(), vec![opened]).is_err());
    assert!(library.file().is_dir());
    assert!(library.look(&row(&full), true).not_saved.is_some());
}

#[test]
fn a_file_only_in_the_cloud_is_never_read() {
    let library = Library::new("known_demos_cloud");
    let cut = library.demo("stick.dem", Some(CUT_AT));
    library.scanned(&library.demo("whole.dem", None), whole());

    let look = library.look_with(&row(&cut), true, &|_| true);

    assert!(look.copies[0].is_empty());
    assert_eq!(KnownDemos::load(&library.file()).disk.files.len(), 1);
}

#[test]
fn studios_own_working_copies_are_not_said() {
    let library = Library::new("known_demos_own");
    let cut = library.demo("stick.dem", Some(CUT_AT));
    std::fs::create_dir(library.root.join("own")).unwrap();
    library.scanned(&library.demo("own/whole_trimmed.dem", None), whole());

    assert!(library.beside(&cut).is_empty());
}

#[test]
fn a_scan_of_a_file_that_changed_reads_its_start_again() {
    let library = Library::new("known_demos_changed");
    let full = library.demo("whole.dem", None);
    library.scanned(&full, whole());
    std::fs::write(&full, b"no demo any more").unwrap();

    library.scanned(&full, whole());

    let known = KnownDemos::load(&library.file());
    assert_eq!(known.disk.files.values().next().unwrap().recording, None);
}

#[test]
fn another_recording_and_a_file_with_no_key_are_no_copies() {
    let library = Library::new("known_demos_other");
    let cut = library.demo("stick.dem", Some(CUT_AT));
    let keyless = library.demo("start only.dem", Some(2_000));
    library.scanned(&keyless, whole());

    assert!(library.beside(&cut).is_empty());
    assert!(library.beside(&keyless).is_empty());
}

#[test]
fn a_file_of_another_version_or_unreadable_starts_empty() {
    let library = Library::new("known_demos_version");
    let file = library.file();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    for text in [r#"{"version":999,"files":{}}"#, "not json"] {
        std::fs::write(&file, text).unwrap();
        assert!(KnownDemos::load(&file).disk.files.is_empty());
    }
    let full = library.demo("whole.dem", None);
    library.scanned(&full, whole());
    assert_eq!(KnownDemos::load(&file).disk.files.len(), 1);
}
