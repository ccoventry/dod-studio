use super::*;
use crate::test_support::Scratch;
use hl_demo_auditor::find_duplicates_cached;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

/// [`super::check_same_contents`] with nothing asked yet.
fn check_same_contents(copy: &Path, keep: &Path) -> Result<(), Refusal> {
    super::check_same_contents(copy, keep, &mut KnownFolders::default())
}

/// `bytes` as file `name` in `dir`.
fn file(dir: &Scratch, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Same size and first 64 KiB, so the audit groups them, but not the
/// same demo past that.
fn demo_bytes(tail: u8) -> Vec<u8> {
    let mut bytes = vec![7u8; COMPARE_CHUNK + 70_000];
    *bytes.last_mut().unwrap() = tail;
    bytes
}

#[test]
fn a_byte_for_byte_copy_can_be_deleted() {
    let s = Scratch::new("audit_delete_same");
    let keep = file(&s, "keep.dem", &demo_bytes(1));
    let copy = file(&s, "copy.dem", &demo_bytes(1));
    assert_eq!(check_same_contents(&copy, &keep), Ok(()));
}

#[test]
fn a_copy_that_differs_past_the_key_is_not_deleted() {
    let s = Scratch::new("audit_delete_differs");
    let keep = file(&s, "keep.dem", &demo_bytes(1));
    let copy = file(&s, "copy.dem", &demo_bytes(2));
    let Err(Refusal::NotACopy(err)) = check_same_contents(&copy, &keep) else {
        panic!("a different file must be refused as not a copy");
    };
    let last = (COMPARE_CHUNK + 70_000 - 1).to_string();
    assert!(err.contains(&format!("differ from byte {last}")), "{err}");
    let failure = Refusal::NotACopy(err).into_failure("copy.dem".into());
    assert!(failure.not_a_copy);
}

#[test]
fn a_copy_of_another_size_is_not_deleted() {
    let s = Scratch::new("audit_delete_size");
    let keep = file(&s, "keep.dem", b"abcdef");
    let copy = file(&s, "copy.dem", b"abc");
    let Err(Refusal::NotACopy(err)) = check_same_contents(&copy, &keep) else {
        panic!("another size must be refused as not a copy");
    };
    assert!(err.contains("differ from byte 3"), "{err}");
}

/// A copy found different is remembered, and the next scan lists it
/// apart from the copy it was grouped with (#888).
#[test]
fn a_copy_found_different_is_not_grouped_again() {
    let s = Scratch::new("audit_delete_remember");
    let keep = file(&s, "keep.dem", &demo_bytes(1));
    let copy = file(&s, "copy.dem", &demo_bytes(1));
    // Same first and last bytes as keep: only the middle differs.
    let mut middle = demo_bytes(1);
    middle[COMPARE_CHUNK / 2] = 9;
    let odd = file(&s, "odd.dem", &middle);
    let files = vec![keep.clone(), copy.clone(), odd.clone()];
    let never = AtomicBool::new(false);
    let mut cache = KeyCache::default();
    let before = find_duplicates_cached(files.clone(), &never, &None, &mut cache);
    assert_eq!(before.groups.len(), 1);
    assert_eq!(before.groups[0].files.len(), 3, "the ends match");

    assert!(matches!(
        check_same_contents(&odd, &keep),
        Err(Refusal::NotACopy(_))
    ));
    remember_differing(&mut cache, &odd, &keep);
    let after = find_duplicates_cached(files, &never, &None, &mut cache);
    assert_eq!(after.groups.len(), 1);
    let names: Vec<_> = after.groups[0]
        .files
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["copy.dem", "keep.dem"]);

    // Files of two sizes are never grouped: nothing to remember.
    let short = file(&s, "short.dem", b"abc");
    let mut untouched = KeyCache::default();
    remember_differing(&mut untouched, &short, &keep);
    assert!(!untouched.has_changes());
}

#[test]
fn the_kept_copy_itself_or_a_missing_one_is_never_a_reason_to_delete() {
    let s = Scratch::new("audit_delete_self");
    let keep = file(&s, "keep.dem", b"abc");
    let Err(Refusal::MayBeKept(err)) = check_same_contents(&keep, &keep) else {
        panic!("the kept file itself must be refused");
    };
    assert!(err.contains("is the copy being kept"), "{err}");
    let gone = s.join("gone.dem");
    let Err(Refusal::Other(err)) = check_same_contents(&keep, &gone) else {
        panic!("a missing kept copy must be refused");
    };
    assert!(err.contains("no longer there"), "{err}");
    assert!(!Refusal::Other(err).into_failure("x".into()).not_a_copy);
}

/// One file at two paths, as a NAS listed by its name and by its address
/// shows it, is a perfect copy of itself: deleting it deletes the demo.
#[test]
fn the_kept_copy_by_another_path_is_never_deleted() {
    let s = Scratch::new("audit_delete_one_file");
    let keep = file(&s, "keep.dem", &demo_bytes(1));
    let same = s.join("same.dem");
    std::fs::hard_link(&keep, &same).unwrap();
    let Err(Refusal::MayBeKept(err)) = check_same_contents(&same, &keep) else {
        panic!("the kept file by another path must be refused");
    };
    let failure = Refusal::MayBeKept(err.clone()).into_failure("same.dem".into());
    assert!(failure.may_be_kept && !failure.not_a_copy);
    assert!(err.contains("is the copy being kept"), "{err}");
}

#[test]
fn a_copy_whose_kept_one_is_ticked_too_is_refused_and_the_rest_go_on() {
    let s = Scratch::new("audit_delete_check_copies");
    let [a, b, c, other] = ["a.dem", "b.dem", "c.dem", "other.dem"].map(|name| {
        let last = u8::from(name == "other.dem");
        file(&s, name, &demo_bytes(last))
    });
    let pair = |path: &Path, keep: &Path| DeleteCopy {
        path: path.to_string_lossy().into_owned(),
        keep: keep.to_string_lossy().into_owned(),
    };
    // `a` is kept for `b` and is to go itself, spelled in capitals.
    let a_again = PathBuf::from(a.to_string_lossy().to_uppercase());
    let copies = [pair(&b, &a_again), pair(&a, &c), pair(&other, &c)];
    let done = std::cell::Cell::new(0);
    let mut cache = KeyCache::default();
    let (deletable, refused) =
        check_copies(&copies, &mut cache, check_same_contents, |n| done.set(n));
    assert_eq!(deletable, [CopyAndKept::look(&a, &c)]);
    assert!(refused[0].error.contains("is ticked to be deleted too"));
    assert!(!refused[0].not_a_copy);
    assert!(refused[1].not_a_copy);
    assert_eq!((refused.len(), done.get()), (2, 3));
    assert!(cache.has_changes(), "what differs is remembered");
}

/// The game still records one of them while the two are compared.
#[test]
fn a_file_written_to_during_the_compare_is_seen_as_changed() {
    let s = Scratch::new("audit_delete_written");
    let [copy, keep] = ["copy.dem", "keep.dem"].map(|name| file(&s, name, b"HLDEMO"));
    let copies = [DeleteCopy {
        path: copy.to_string_lossy().into_owned(),
        keep: keep.to_string_lossy().into_owned(),
    }];
    let compare = |_: &Path, keep: &Path| {
        std::fs::write(keep, b"HLDEMO and more").unwrap();
        Ok(())
    };
    let (pairs, _) = check_copies(&copies, &mut KeyCache::default(), compare, |_| {});
    assert_eq!(pairs.len(), 1);
    assert!(!pairs[0].is_unchanged());
}

#[test]
fn only_demo_files_are_deletable() {
    let dir = crate::test_support::Scratch::new("audit_delete_audit_deletable");
    let demo = dir.path().join("a.dem");
    let other = dir.path().join("a.txt");
    std::fs::write(&demo, b"x").unwrap();
    std::fs::write(&other, b"x").unwrap();
    assert!(check_deletable(&demo).is_ok());
    assert!(check_deletable(&other).is_err());
    assert!(check_deletable(dir.path()).is_err());
    let err = check_deletable(&dir.path().join("gone.dem")).unwrap_err();
    assert!(
        err.contains(&dir.path().join("gone.dem").display().to_string()),
        "{err}"
    );
}
