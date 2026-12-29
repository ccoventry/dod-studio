use super::*;
use crate::test_support::Scratch;
use std::cell::{Cell, RefCell};

const MIB: usize = 1 << 20;

fn whole() -> Vec<u8> {
    (0..3 * MIB).map(|i| (i * 7 % 251) as u8).collect()
}

/// [`whole`] with one byte in its middle wrong: its size, start and end stay.
fn damaged() -> Vec<u8> {
    let mut bytes = whole();
    bytes[3 * MIB / 2] ^= 1;
    bytes
}

fn file(dir: &Scratch, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

const GO_ON: &dyn Fn() -> bool = &|| false;

fn none_in_cloud(dir: &Scratch) -> WholeFiles<'static> {
    WholeFiles::with_cloud(dir.path().join("keys.json"), GO_ON, Box::new(|_| false))
}

#[test]
fn damage_in_the_middle_is_seen_and_each_file_is_read_once() {
    let dir = Scratch::new("whole_files");
    let a = file(&dir, "a.dem", &whole());
    let copy = file(&dir, "copy.dem", &whole());
    let bad = file(&dir, "bad.dem", &damaged());
    let mut files = none_in_cloud(&dir);
    assert_eq!(files.compare(&a, &copy), Some(Held::Same));
    assert_eq!(files.compare(&a, &bad), Some(Held::OtherAfter));
    assert_eq!(files.compare(&copy, &bad), Some(Held::OtherAfter));
    let reads = files.finish();
    assert_eq!((reads.files, reads.bytes), (3, 9 * MIB as u64));

    // The next one goes by what this one read, until a file changes.
    let mut files = none_in_cloud(&dir);
    assert_eq!(files.compare(&a, &bad), Some(Held::OtherAfter));
    assert_eq!(files.reads, Reads::default());
    std::fs::write(&bad, whole()).unwrap();
    let later = std::time::SystemTime::now() + Duration::from_secs(5);
    let written = std::fs::File::options().write(true).open(&bad).unwrap();
    written.set_modified(later).unwrap();
    assert_eq!(files.compare(&a, &bad), Some(Held::Same));
    assert_eq!(files.finish().files, 1);
}

#[test]
fn a_demo_only_in_the_cloud_is_never_read_nor_the_other_one_for_it() {
    let dir = Scratch::new("whole_files_cloud");
    let (local, cloud) = (
        file(&dir, "local.dem", &whole()),
        file(&dir, "cloud.dem", &damaged()),
    );
    let asked = RefCell::new(Vec::new());
    let mut files = WholeFiles::with_cloud(
        dir.path().join("keys.json"),
        GO_ON,
        Box::new(|path| {
            asked.borrow_mut().push(path.to_path_buf());
            path == cloud
        }),
    );
    assert_eq!(files.compare(&local, &cloud), None);
    assert_eq!(files.compare(&cloud, &local), None);
    assert_eq!(files.finish(), Reads::default());
    assert!(asked.borrow().contains(&cloud));

    // One read while it was here is known by that.
    let mut before = none_in_cloud(&dir);
    assert_eq!(before.compare(&local, &cloud), Some(Held::OtherAfter));
    before.finish();
    let mut files = WholeFiles::with_cloud(
        dir.path().join("keys.json"),
        GO_ON,
        Box::new(|path| path == cloud),
    );
    assert_eq!(files.compare(&local, &cloud), Some(Held::OtherAfter));
    assert_eq!(files.finish(), Reads::default());
}

#[test]
fn a_missing_file_tells_nothing_and_one_that_starts_otherwise_is_said_to() {
    let dir = Scratch::new("whole_files_untold");
    let a = file(&dir, "a.dem", &whole());
    let mut other_start = whole();
    other_start[0] ^= 1;
    let other = file(&dir, "other.dem", &other_start);
    let mut files = none_in_cloud(&dir);
    assert_eq!(files.compare(&a, &other), Some(Held::OtherStart));
    assert_eq!(files.compare(&a, &dir.path().join("gone.dem")), None);
}

#[test]
fn a_cancel_ends_the_read_under_way_and_nothing_is_remembered() {
    let dir = Scratch::new("whole_files_cancel");
    let (a, b) = (file(&dir, "a.dem", &whole()), file(&dir, "b.dem", &whole()));
    let asked = Cell::new(0);
    let stop = || {
        asked.set(asked.get() + 1);
        asked.get() > 1
    };
    let mut files =
        WholeFiles::with_cloud(dir.path().join("keys.json"), &stop, Box::new(|_| false));
    assert_eq!(files.compare(&a, &b), None);
    let reads = files.finish();
    assert_eq!((reads.files, reads.bytes), (1, MIB as u64));
    assert_eq!(none_in_cloud(&dir).remembered(&a), None);
}
