use super::*;
use crate::test_support::Scratch;
use std::sync::atomic::AtomicBool;

/// A folder with the memory's file and Find by Player's cache, neither there yet.
struct Library {
    dir: Scratch,
}

impl Library {
    fn new(tag: &str) -> Self {
        Self {
            dir: Scratch::new(tag),
        }
    }

    fn file(&self) -> PathBuf {
        self.dir.path().join("app").join("known_demos.json")
    }

    fn rosters(&self) -> PathBuf {
        self.dir.path().join("app").join("player_search.json")
    }

    /// Writes `ci_fixture.dem`, or its first `bytes` (a copy cut off there).
    fn demo(&self, name: &str, bytes: Option<usize>) -> PathBuf {
        let fixture = crate::test_support::ci_fixture();
        let path = self.dir.path().join(name);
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
            own_folders: vec![self.dir.path().join("own")],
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
            folders: vec![self.dir.path().to_path_buf()],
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
    std::fs::create_dir(library.dir.path().join("usb")).unwrap();
    let full = library.demo("usb/whole.dem", None);
    library.scanned(&full, whole());
    std::fs::rename(full.parent().unwrap(), library.dir.path().join("away")).unwrap();

    let look = library.look(&row(&cut), true);

    assert!(look.copies[0].is_empty());
    assert_eq!(look.forgotten, 0);
    std::fs::rename(library.dir.path().join("away"), full.parent().unwrap()).unwrap();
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
    std::fs::create_dir(library.dir.path().join("Old League")).unwrap();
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

#[test]
fn an_identical_copy_nobody_scanned_is_no_other_copy_and_one_damaged_elsewhere_is() {
    let library = Library::new("known_demos_identical");
    let damaged = ScannedAs {
        damaged: true,
        ..whole()
    };
    let mut bytes = crate::test_support::ci_fixture();
    let full = library.demo("whole.dem", None);
    let middle = bytes.len() / 2;
    bytes[middle..middle + 100_000].fill(0);
    let stick = library.dir.path().join("stick.dem");
    std::fs::write(&stick, &bytes).unwrap();
    let backup = library.dir.path().join("backup.dem");
    std::fs::write(&backup, &bytes).unwrap();
    library.search();
    let stick = scanned_row(&stick, damaged.clone());

    // On the list nothing is read, so neither can be told from the demo.
    assert!(library.look(&stick, false).copies[0].is_empty());
    let look = library.look(&stick, true);
    assert_eq!(names(&look.copies[0]), ["whole.dem"]);
    // The backup is as damaged as the demo, and known to be from then on.
    let known = KnownDemos::load(&library.file());
    let stamp = hl_demo_auditor::stamp(&backup).unwrap();
    let entry = known.at(&backup, stamp).unwrap();
    assert_eq!(entry.scan, Some(damaged));
    assert!(entry.recording.is_some());
    assert!(full.exists());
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
    std::fs::create_dir(library.dir.path().join("own")).unwrap();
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
