use std::time::{Duration, SystemTime};

use super::*;
use crate::test_support::Scratch;
use crate::utils::demo_hasher::{DemoEnd, demo_key_text};

/// A "Drive" folder with demos and a folder on this PC to copy them to.
struct Folders {
    dir: Scratch,
    drive: PathBuf,
    local: PathBuf,
}

impl Folders {
    fn new(tag: &str) -> Self {
        let dir = Scratch::new(format_args!("local_copies_{tag}"));
        let (drive, local) = (dir.join("drive"), dir.join("dod"));
        fs::create_dir_all(&drive).unwrap();
        fs::create_dir_all(&local).unwrap();
        Self { dir, drive, local }
    }

    fn demo(&self, name: &str, contents: &[u8]) -> KnownDemo {
        let path = self.drive.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        KnownDemo {
            file_key: demo_key_text(&path).unwrap(),
            file_tail: DemoEnd::of(&path).map(|end| end.text().to_string()),
            path: text(&path),
            cut_off: false,
        }
    }

    fn request(&self, demos: &[KnownDemo]) -> CopyRequest {
        CopyRequest {
            demos: demos.to_vec(),
            folder: self.local.clone(),
            taken: demos.iter().map(|d| d.path.clone()).collect(),
        }
    }

    /// The names in the local folder, sorted.
    fn local_names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.local)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn copy(request: &CopyRequest) -> CopyReport {
    copy_demos_with(request, &|_| None, &AtomicBool::new(false), &mut |_| {})
}

/// More than two chunks, with a different byte in each part.
fn long_demo() -> Vec<u8> {
    (0..2 * CHUNK_BYTES + 77).map(|i| (i / 999) as u8).collect()
}

#[test]
fn a_copy_has_the_name_the_bytes_and_the_date_of_its_original() {
    let f = Folders::new("whole");
    let demo = f.demo("carp.dem", &long_demo());
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let file = OpenOptions::new().write(true).open(&demo.path).unwrap();
    file.set_modified(old).unwrap();
    drop(file);

    let report = copy(&f.request(std::slice::from_ref(&demo)));

    let to = f.local.join("carp.dem");
    assert_eq!(
        report,
        CopyReport {
            copied: vec![CopiedDemo {
                from: demo.path.clone(),
                to: text(&to),
                made: true
            }],
            ..CopyReport::default()
        }
    );
    assert_eq!(fs::read(&to).unwrap(), long_demo());
    assert_eq!(fs::metadata(&to).unwrap().modified().unwrap(), old);
    assert_eq!(f.local_names(), ["carp.dem"]);
    assert!(Path::new(&demo.path).is_file(), "the original stays");
}

#[test]
fn an_identical_file_already_there_is_used_as_it_is() {
    let f = Folders::new("already_there");
    let demo = f.demo("carp.dem", &long_demo());
    fs::write(f.local.join("carp.dem"), long_demo()).unwrap();
    let report = copy(&f.request(&[demo]));
    assert_eq!(report.copied[0].to, text(&f.local.join("carp.dem")));
    assert!(!report.copied[0].made);
    assert_eq!(f.local_names(), ["carp.dem"]);
}

/// #2059: a copy made by hand that stopped has its full size and zeros past
/// the point it got to. Its first 64 KB, and so its key, are the demo's.
#[test]
fn a_file_of_the_same_size_and_start_but_cut_off_is_not_used() {
    let f = Folders::new("cut_off");
    let demo = f.demo("carp.dem", &long_demo());
    let mut cut = long_demo();
    cut[CHUNK_BYTES..].fill(0);
    let there = f.local.join("carp.dem");
    fs::write(&there, &cut).unwrap();
    assert_eq!(demo_key_text(&there).unwrap(), demo.file_key);
    let report = copy(&f.request(&[demo]));
    let to = f.local.join("carp (2).dem");
    assert_eq!(report.copied[0].to, text(&to));
    assert_eq!(fs::read(&to).unwrap(), long_demo());
    assert_eq!(fs::read(&there).unwrap(), cut, "left alone");
}

#[test]
fn another_demo_of_the_name_is_left_alone_and_the_copy_gets_the_next_name() {
    let f = Folders::new("other_demo");
    let demo = f.demo("half.one.dem", b"HLDEMO mine");
    fs::write(f.local.join("half.one.dem"), b"HLDEMO other").unwrap();
    fs::write(f.local.join("half.one (2).dem"), b"HLDEMO third").unwrap();
    let report = copy(&f.request(&[demo]));
    assert_eq!(report.copied[0].to, text(&f.local.join("half.one (3).dem")));
    assert_eq!(
        fs::read(f.local.join("half.one.dem")).unwrap(),
        b"HLDEMO other"
    );
}

#[test]
fn two_demos_of_one_name_get_a_copy_each() {
    let f = Folders::new("same_name");
    let demos = [
        f.demo("a/half1.dem", b"HLDEMO one"),
        f.demo("b/half1.dem", b"HLDEMO two"),
        // The same bytes as the first: a row of its own needs a file of its own.
        f.demo("c/half1.dem", b"HLDEMO one"),
    ];
    let report = copy(&f.request(&demos));
    let to: Vec<&str> = report.copied.iter().map(|c| c.to.as_str()).collect();
    let local = |name: &str| text(&f.local.join(name));
    assert_eq!(
        to,
        [
            local("half1.dem"),
            local("half1 (2).dem"),
            local("half1 (3).dem")
        ]
    );
}

#[test]
fn a_file_another_row_uses_is_never_taken_for_the_copy() {
    let f = Folders::new("taken");
    let demo = f.demo("carp.dem", b"HLDEMO mine");
    let theirs = f.local.join("carp.dem");
    fs::write(&theirs, b"HLDEMO mine").unwrap();
    let mut request = f.request(&[demo]);
    request.taken.push(text(&theirs).to_uppercase());
    let report = copy(&request);
    assert_eq!(report.copied[0].to, text(&f.local.join("carp (2).dem")));
}

#[test]
fn a_cancel_keeps_the_finished_copies_and_nothing_of_the_one_under_way() {
    let f = Folders::new("cancel");
    let demos = [
        f.demo("first.dem", b"HLDEMO first"),
        f.demo("second.dem", &long_demo()),
        f.demo("third.dem", b"HLDEMO third"),
    ];
    let cancel = AtomicBool::new(false);
    let report = copy_demos_with(&f.request(&demos), &|_| None, &cancel, &mut |p| {
        // Partway through the second.
        if p.demo == 2 && p.done_bytes > CHUNK_BYTES as u64 {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    assert!(report.cancelled);
    assert_eq!(report.copied.len(), 1);
    assert_eq!(report.failed, []);
    assert_eq!(f.local_names(), ["first.dem"]);
}

#[test]
fn a_demo_the_drive_has_no_room_for_fails_and_writes_nothing() {
    let f = Folders::new("no_room");
    let demo = f.demo("carp.dem", b"HLDEMO");
    let report = copy_demos_with(
        &f.request(&[demo]),
        &|_| Some(FREE_SPACE_HEADROOM_BYTES + 5),
        &AtomicBool::new(false),
        &mut |_| {},
    );
    assert_eq!(report.copied, []);
    assert!(
        report.failed[0].why.contains("GB free"),
        "{:?}",
        report.failed
    );
    assert_eq!(f.local_names(), Vec::<String>::new());
}

#[test]
fn a_demo_that_is_gone_fails_and_the_others_are_copied() {
    let f = Folders::new("gone");
    let gone = f.demo("gone.dem", b"HLDEMO gone");
    fs::remove_file(&gone.path).unwrap();
    let there = f.demo("there.dem", b"HLDEMO there");
    let report = copy(&f.request(&[gone.clone(), there]));
    assert_eq!(report.failed[0].path, gone.path);
    assert_eq!(report.copied.len(), 1);
    assert!(!report.cancelled);
}

#[test]
fn an_original_replaced_since_its_scan_is_not_copied() {
    let f = Folders::new("replaced");
    let demo = f.demo("carp.dem", b"HLDEMO scanned");
    fs::write(&demo.path, b"HLDEMO another").unwrap();
    let report = copy(&f.request(std::slice::from_ref(&demo)));
    assert!(
        report.failed[0].why.contains("not the demo this project"),
        "{:?}",
        report.failed
    );
    assert_eq!(f.local_names(), Vec::<String>::new());

    // A project from before keys were saved can't tell.
    let keyless = KnownDemo {
        file_key: String::new(),
        ..demo
    };
    assert_eq!(copy(&f.request(&[keyless])).copied.len(), 1);
}

/// #1972: its size and first 64 KB are still the demo's.
#[test]
fn an_original_replaced_by_a_damaged_copy_is_not_copied() {
    let f = Folders::new("damaged");
    let demo = f.demo("carp.dem", &long_demo());
    let mut damaged = long_demo();
    *damaged.last_mut().unwrap() ^= 1;
    fs::write(&demo.path, &damaged).unwrap();
    assert_eq!(demo_key_text(Path::new(&demo.path)).unwrap(), demo.file_key);
    let report = copy(&f.request(std::slice::from_ref(&demo)));
    assert_eq!((report.copied.len(), report.failed.len()), (0, 1));
    assert!(report.failed[0].why.contains("not the demo this project"));
    assert_eq!(f.local_names(), Vec::<String>::new());

    // Nor is a file already in the folder with the damaged one's bytes used.
    fs::write(f.local.join("carp.dem"), &damaged).unwrap();
    assert_eq!(copy(&f.request(&[demo])).copied.len(), 0);
}

#[test]
fn an_original_written_to_while_it_is_copied_fails() {
    let f = Folders::new("changed");
    let demo = f.demo("carp.dem", &long_demo());
    let path = demo.path.clone();
    let mut appended = false;
    let report = copy_demos_with(
        &f.request(&[demo]),
        &|_| None,
        &AtomicBool::new(false),
        &mut |p| {
            if p.done_bytes > 0 && !appended {
                appended = true;
                let mut file = OpenOptions::new().append(true).open(&path).unwrap();
                file.write_all(b"more").unwrap();
            }
        },
    );
    assert!(
        report.failed[0].why.contains("changed while"),
        "{:?}",
        report.failed
    );
    assert_eq!(f.local_names(), Vec::<String>::new());
}

#[test]
fn progress_goes_from_nothing_to_all_the_bytes_and_names_each_demo() {
    let f = Folders::new("progress");
    let demos = [
        f.demo("a.dem", &long_demo()),
        f.demo("b.dem", b"HLDEMO there"),
    ];
    fs::write(f.local.join("b.dem"), b"HLDEMO there").unwrap();
    let mut seen: Vec<CopyProgress> = Vec::new();
    copy_demos_with(
        &f.request(&demos),
        &|_| None,
        &AtomicBool::new(false),
        &mut |p| seen.push(p.clone()),
    );
    let total = long_demo().len() as u64 + 12;
    assert!(seen.is_sorted_by_key(|p| p.done_bytes), "{seen:?}");
    assert_eq!((seen[0].done_bytes, seen[0].file.as_str()), (0, "a.dem"));
    assert!(seen.iter().all(|p| p.total_bytes == total && p.demos == 2));
    assert!(
        seen.iter()
            .any(|p| p.step == CopyStep::Comparing && p.file == "b.dem" && p.demo == 2)
    );
    assert_eq!(seen.last().unwrap().done_bytes, total);
}

#[test]
fn a_compare_moves_the_progress_and_a_file_that_differs_gives_it_back() {
    let f = Folders::new("compare_progress");
    let demo = f.demo("carp.dem", &long_demo());
    let mut other = long_demo();
    *other.last_mut().unwrap() ^= 1;
    fs::write(f.local.join("carp.dem"), other).unwrap();
    let mut seen: Vec<(CopyStep, u64)> = Vec::new();
    copy_demos_with(
        &f.request(&[demo]),
        &|_| None,
        &AtomicBool::new(false),
        &mut |p| seen.push((p.step, p.done_bytes)),
    );
    let chunk = CHUNK_BYTES as u64;
    assert_eq!(
        seen[..5],
        [
            (CopyStep::Comparing, 0),
            (CopyStep::Comparing, chunk),
            (CopyStep::Comparing, 2 * chunk),
            (CopyStep::Copying, 0),
            (CopyStep::Copying, chunk),
        ]
    );
    assert_eq!(seen.last().unwrap().1, long_demo().len() as u64);
}

/// Stores an analyzer cache entry for `demo` as it is now.
fn store_entry(root: &Path, demo: &Path) {
    let info = analysis::cache::FileInfo::of(demo).unwrap();
    analysis::cache::store(
        root,
        demo,
        &analysis::cache::DemoRead::now(demo, &info).unwrap(),
        &analysis::Analysis::default(),
    )
    .unwrap();
}

#[test]
fn a_copy_gets_its_originals_cache_entry_unless_that_is_another_files() {
    let f = Folders::new("cache_entry");
    let root = f.dir.join("cache");
    let demos = [
        f.demo("a.dem", b"HLDEMO one"),
        f.demo("b.dem", b"HLDEMO two"),
    ];
    for demo in &demos {
        store_entry(&root, Path::new(&demo.path));
    }
    // Replaced since by another file of its size.
    fs::write(&demos[1].path, b"HLDEMO new").unwrap();
    let later = SystemTime::now() + Duration::from_secs(60);
    let file = OpenOptions::new().write(true).open(&demos[1].path).unwrap();
    file.set_modified(later).unwrap();
    drop(file);
    let keyless = demos.map(|d| KnownDemo {
        file_key: String::new(),
        ..d
    });
    let report = copy(&f.request(&keyless));
    give_cache_entries(&root, &report.copied);
    let fresh = |name: &str| analysis::cache::is_fresh(&root, &f.local.join(name));
    assert_eq!((fresh("a.dem"), fresh("b.dem")), (true, false));
}

#[test]
fn only_an_old_partial_copy_is_cleared_away() {
    let f = Folders::new("left_behind");
    let part = |name: &str, age_secs: u64| {
        let file = File::create(f.local.join(name)).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(age_secs))
            .unwrap();
    };
    part("old.dem.12.dodstudio-part", 7200);
    part("new.dem.12.dodstudio-part", 60);
    part("mine.dem", 7200);
    remove_left_behind(&f.local);
    assert_eq!(f.local_names(), ["mine.dem", "new.dem.12.dodstudio-part"]);
}

#[test]
fn demos_are_listed_in_order_with_their_sizes_and_a_gone_one_left_out() {
    let f = Folders::new("listed");
    let a = f.demo("a.dem", b"12345");
    let b = f.demo("b.dem", b"123");
    let gone = text(&f.drive.join("gone.dem"));
    let paths = [b.path.clone(), gone, a.path.clone()];
    let listed = demos_where(&paths, |_| true);
    assert_eq!(
        listed,
        [
            DriveDemo {
                path: b.path.clone(),
                bytes: 3
            },
            DriveDemo {
                path: a.path,
                bytes: 5
            }
        ]
    );
    assert_eq!(demos_where(&paths, |_| false), []);
    // A folder on a local disk.
    assert_eq!(demos_on_google_drive(&[b.path]), []);
}

#[test]
fn the_room_counts_only_demos_the_folder_does_not_have() {
    let f = Folders::new("room");
    let a = f.demo("a.dem", b"12345");
    let b = f.demo("b.dem", b"123");
    fs::write(f.local.join("a.dem"), b"54321").unwrap();
    let paths = [a.path, b.path];
    let room = copy_room(&f.local, &paths, &[]);
    assert!(room.exists && !room.on_google_drive);
    assert_eq!(room.needed_bytes, 3);
    assert_eq!(room.headroom_bytes, FREE_SPACE_HEADROOM_BYTES);
    let missing = copy_room(&f.local.join("not there"), &paths, &[]);
    assert!(!missing.exists);
    assert_eq!(missing.needed_bytes, 8);
}

#[test]
fn the_room_counts_a_finished_numbered_copy_as_there() {
    let f = Folders::new("room_numbered");
    let demo = f.demo("x.dem", b"12345");
    fs::write(f.local.join("x.dem"), b"another demo").unwrap();
    let needed = || copy_room(&f.local, std::slice::from_ref(&demo.path), &[]).needed_bytes;
    assert_eq!(needed(), 5);
    fs::write(f.local.join("x (2).dem"), b"12345").unwrap();
    assert_eq!(needed(), 0);
}

#[test]
fn a_folder_that_takes_no_file_is_said_by_the_demos_own_name() {
    let f = Folders::new("refused_name");
    let demo = f.demo("carp.dem", b"HLDEMO");
    let mut request = f.request(&[demo]);
    // No folder of that name, so no file can be made in it.
    request.folder = f.local.join("gone");
    let report = copy(&request);
    let why = &report.failed[0].why;
    assert!(why.contains("carp.dem could not be written"), "{why}");
    assert!(!why.contains("dodstudio-part"), "{why}");
}

#[test]
fn the_room_counts_a_demo_whose_file_there_is_a_rows_or_another_demos() {
    let f = Folders::new("room_taken");
    let one = f.demo("a/x.dem", b"12345");
    let two = f.demo("b/x.dem", b"12345");
    let there = f.local.join("x.dem");
    fs::write(&there, b"54321").unwrap();
    let paths = [one.path, two.path];
    let needed = |taken: &[String]| copy_room(&f.local, &paths, taken).needed_bytes;
    assert_eq!(needed(&[]), 5, "one file is there for one of them");
    assert_eq!(needed(&[text(&there).to_uppercase()]), 10);
}
