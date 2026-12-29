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

    fn look(&self, demo: &ProjectDemo, read_starts: bool) -> Lookup {
        other_copies(
            &self.file(),
            &self.rosters(),
            std::slice::from_ref(demo),
            read_starts,
        )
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
    let stamp = hl_demo_auditor::stamp(&full).unwrap();
    let scanned = |size: u64| ProjectDemo {
        file_key: Some(format!("{size}-abc")),
        modified_unix_secs: Some(stamp.modified_ns / 1_000_000_000),
        scan: Some(whole()),
        ..row(&full)
    };

    library.look(&scanned(stamp.size + 1), true);
    assert_eq!(library.beside(&cut)[0].scan, None, "another file's scan");
    library.look(&scanned(stamp.size), true);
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
fn a_demo_only_find_by_player_read_is_found_by_its_directorys_length() {
    let library = Library::new("known_demos_rosters");
    let folder = library.dir.path().join("Old League");
    std::fs::create_dir(&folder).unwrap();
    let full = library.demo("Old League/Whole.dem", None);
    let cut = library.demo("stick.dem", Some(CUT_AT));
    let request = crate::player_search::SearchRequest {
        folders: vec![folder],
        query: crate::player_search::matching::PlayerQuery::Name("nobody".into()),
        kinds: Vec::new(),
        read_cloud_only: false,
    };
    crate::player_search::search(
        &request,
        &library.rosters(),
        &AtomicBool::new(false),
        &|_| {},
    );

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
