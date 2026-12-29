use super::*;
use crate::test_support::Scratch;
use std::fs;

#[test]
fn a_copy_is_a_second_file_and_a_hard_link_is_not() {
    let dir = Scratch::new("two_files");
    let file = dir.join("a.dem");
    fs::write(&file, b"HLDEMO").unwrap();
    fs::copy(&file, dir.join("copy.dem")).unwrap();
    fs::hard_link(&file, dir.join("link.dem")).unwrap();
    assert!(are_two_files(&file, &dir.join("copy.dem")).unwrap());
    assert!(!are_two_files(&file, &dir.join("link.dem")).unwrap());
    let gone = are_two_files(&file, &dir.join("gone.dem"));
    assert!(matches!(gone, Err(Doubt::Unreadable(_))));
}

/// The copy and its kept one have different numbers in every row, or none.
#[test]
fn only_a_sure_answer_is_two_files() {
    let side = |place: &Place, has_number, changed| Side {
        place: place.clone(),
        has_number,
        changed,
    };
    let disk = |name: &str| Place::Disk(name.into());
    let cloud = |name: &str| Place::Virtual(name.into());
    let (share, unknown) = (Place::Share, Place::Unknown);
    let judged = |a: &Place, b: &Place| judge(&side(a, true, Some(1)), &side(b, true, Some(2)));

    assert_eq!(judged(&disk("c"), &disk("c")), Judged::Two);
    assert_eq!(judged(&disk("c"), &disk("d")), Judged::Two);
    assert_eq!(judged(&cloud("g"), &cloud("g")), Judged::Two);
    // A copy on a disk and one in the cloud.
    assert_eq!(judged(&disk("c"), &cloud("g")), Judged::Two);
    // One cloud file in the drives of two accounts.
    assert_eq!(judged(&cloud("g"), &cloud("h")), Judged::MayBeOne);
    // A NAS over WebDAV or NFS keeps to no hold of ours.
    for place in [&share, &disk("c"), &cloud("g"), &unknown] {
        assert_eq!(judged(&unknown, place), Judged::MayBeOne);
        assert_eq!(judged(place, &unknown), Judged::MayBeOne);
    }
    for place in [&share, &disk("c"), &cloud("g")] {
        assert_eq!(judged(&share, place), Judged::AskByHolding);
        assert_eq!(judged(place, &share), Judged::AskByHolding);
        // A server that shows one folder as two, with a hold on each its own:
        // the file changed at one instant.
        for (a, b) in [(Some(1), Some(1)), (None, Some(1)), (None, None)] {
            let same = judge(&side(&share, true, a), &side(place, true, b));
            assert_eq!(same, Judged::MayBeOne);
        }
    }
    // A disk that gives a file no number.
    let numberless = side(&disk("c"), false, None);
    let beside = |place| judge(&numberless, &side(&place, true, None));
    assert_eq!(beside(disk("c")), Judged::MayBeOne);
    assert_eq!(beside(disk("d")), Judged::Two);
}

/// `path` as this PC's own administrator share shows it to `host`.
#[cfg(windows)]
fn on_own_share(path: &Path, host: &str) -> std::path::PathBuf {
    let real = fs::canonicalize(path).unwrap();
    let text = real.to_string_lossy().replace(r"\\?\", "");
    let (letter, rest) = text.split_once(':').unwrap();
    format!(r"\\{host}\{letter}${rest}").into()
}

/// The share needs admin rights. CI has them, so only there must it work.
#[cfg(windows)]
fn has_own_share(path: &Path) -> bool {
    let there = on_own_share(path, "localhost").is_file();
    if !there {
        assert!(std::env::var_os("CI").is_none(), "no share in CI");
        eprintln!("skipped: this user can't open the PC's own share");
    }
    there
}

/// A NAS listed by its name and by its address, and a folder of this PC beside
/// its own share.
#[cfg(windows)]
#[test]
fn one_file_by_a_name_an_address_and_its_local_path_is_one_file() {
    let dir = Scratch::new("two_files_share");
    let (file, copy) = (dir.join("a.dem"), dir.join("copy.dem"));
    fs::write(&file, b"HLDEMO").unwrap();
    // Told apart by when they changed, too.
    std::thread::sleep(std::time::Duration::from_millis(50));
    fs::copy(&file, &copy).unwrap();
    if !has_own_share(&file) {
        return;
    }
    let ways = |path: &Path| {
        [
            path.to_path_buf(),
            on_own_share(path, "localhost"),
            on_own_share(path, "127.0.0.1"),
        ]
    };
    for (i, a) in ways(&file).iter().enumerate() {
        for (j, b) in ways(&file).iter().enumerate() {
            if i == j {
                continue;
            }
            // What a delete can't go by: two canonical paths, one file.
            assert_ne!(fs::canonicalize(a).unwrap(), fs::canonicalize(b).unwrap());
            assert!(!are_two_files(a, b).unwrap(), "{i} {j}");
            // The hold alone, as on a server that numbers its shares apart.
            assert!(!opens_beside(a, b).unwrap(), "{i} {j}");
        }
        for (j, b) in ways(&copy).iter().enumerate() {
            assert!(are_two_files(a, b).unwrap(), "{i} {j}");
            assert!(opens_beside(a, b).unwrap(), "{i} {j}");
        }
    }
    assert_eq!(
        system::place_of(&on_own_share(&file, "127.0.0.1")).unwrap(),
        Place::Share
    );
    assert_eq!(
        system::changed_at(&file),
        system::changed_at(&on_own_share(&file, "localhost"))
    );
    assert_ne!(system::changed_at(&file), system::changed_at(&copy));
}

#[cfg(windows)]
#[test]
fn a_local_file_is_on_a_disk() {
    let dir = Scratch::new("two_files_disk");
    let file = dir.join("a.dem");
    fs::write(&file, b"HLDEMO").unwrap();
    let place = system::place_of(&file).unwrap();
    assert!(matches!(place, Place::Disk(_)), "{place:?}");
}

#[cfg(windows)]
#[test]
fn a_file_another_program_holds_is_no_answer() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("two_files_held");
    let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
    fs::write(&a, b"HLDEMO").unwrap();
    fs::write(&b, b"HLDEMO").unwrap();
    assert!(opens_beside(&a, &b).unwrap());
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&b)
        .unwrap();
    for (one, other) in [(&a, &b), (&b, &a)] {
        let answer = opens_beside(one, other);
        assert!(matches!(answer, Err(Doubt::InUse(_))), "{answer:?}");
    }
    drop(held);
    assert!(opens_beside(&b, &a).unwrap());
}
