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

fn side(place: &Place, identity: Option<FileIdentity>, changed: Option<i64>) -> Side {
    Side {
        place: place.clone(),
        identity,
        changed,
    }
}

#[test]
fn only_a_sure_answer_is_two_files() {
    let dir = Scratch::new("two_files_judge");
    let number = |name: &str| {
        fs::write(dir.join(name), b"HLDEMO").unwrap();
        FileIdentity::of(&dir.join(name))
    };
    let (one, other) = (number("one"), number("other"));
    let disk = |name: &str| Place::Disk(name.into());
    let cloud = |name: &str| Place::Virtual(name.into());
    let (share, dav) = (Place::Share, Place::Unguarded);
    use Judged::{AskByHolding, MayBeOne, One, Two};
    let table = [
        // Two files of different numbers and times, the common case.
        (disk("c"), disk("c"), Two),
        (disk("c"), disk("d"), Two),
        (disk("c"), cloud("g"), Two),
        (cloud("g"), cloud("g"), Two),
        // One cloud file can be in the drives of two accounts.
        (cloud("g"), cloud("h"), MayBeOne),
        (share.clone(), share.clone(), AskByHolding),
        (share.clone(), disk("c"), AskByHolding),
        (share.clone(), cloud("g"), AskByHolding),
        // WebDAV and NFS don't know our holds.
        (dav.clone(), dav.clone(), MayBeOne),
        (dav.clone(), share.clone(), MayBeOne),
        (dav.clone(), disk("c"), MayBeOne),
    ];
    for (a, b, answer) in &table {
        for (a, b) in [(a, b), (b, a)] {
            let judged = judge(&side(a, one, Some(1)), &side(b, other, Some(2)));
            assert_eq!(judged, *answer, "{a:?} {b:?}");
            // FAT32 keeps no time of the last change: no reason to refuse.
            let timeless = judge(&side(a, one, None), &side(b, other, None));
            assert_eq!(timeless, *answer, "{a:?} {b:?}, no times");
        }
    }
    // Different numbers, changed at one instant: a server or a pool of disks
    // that shows one file as two.
    let together = |a: &Place, b: &Place| judge(&side(a, one, Some(1)), &side(b, other, Some(1)));
    assert_eq!(together(&disk("c"), &disk("c")), Two);
    assert_eq!(together(&disk("c"), &disk("d")), AskByHolding);
    assert_eq!(together(&disk("c"), &cloud("p")), AskByHolding);
    assert_eq!(together(&share, &share), MayBeOne);
    assert_eq!(together(&share, &disk("c")), MayBeOne);
    // One number, by a share and by the disk.
    let same_number = |a: &Place, b: &Place| judge(&side(a, one, Some(1)), &side(b, one, Some(1)));
    assert_eq!(same_number(&disk("c"), &disk("c")), One);
    assert_eq!(same_number(&share, &disk("c")), One);
    assert_eq!(same_number(&share, &dav), One);
    // A cloned disk has its original's numbers.
    assert_eq!(same_number(&disk("c"), &disk("d")), AskByHolding);
    let numberless = judge(
        &side(&disk("c"), None, Some(1)),
        &side(&disk("c"), other, Some(2)),
    );
    assert_eq!(numberless, AskByHolding);
}

/// A file of this PC that something else serves: a hold on the copy over
/// there stops nobody here.
#[test]
fn a_hold_that_one_side_ignores_is_found_from_the_other() {
    let (local, served) = (Path::new("local"), Path::new("served"));
    let only_local_holds = |held: &Path, _: &Path| Ok(held != local);
    for (a, b) in [(local, served), (served, local)] {
        assert!(!both_open_beside(a, b, only_local_holds).unwrap());
    }
    assert!(both_open_beside(local, served, |_, _| Ok(true)).unwrap());
}

#[test]
fn a_file_at_a_second_path_is_a_repeat() {
    let dir = Scratch::new("two_files_repeats");
    let [a, copy, link] = ["a.dem", "copy.dem", "link.dem"].map(|name| dir.join(name));
    fs::write(&a, b"HLDEMO").unwrap();
    fs::copy(&a, &copy).unwrap();
    fs::hard_link(&a, &link).unwrap();
    let gone = dir.join("gone.dem");
    let paths: [&Path; 5] = [&a, &copy, &link, &gone, &gone];
    assert_eq!(repeated_files(&paths), [false, false, true, false, false]);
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
    // Shown when a pair below fails.
    for path in ways(&file).iter().chain(&ways(&copy)) {
        println!("{path:?}: {:?}", Side::of(path));
    }
    for (i, a) in ways(&file).iter().enumerate() {
        for (j, b) in ways(&file).iter().enumerate() {
            if i == j {
                continue;
            }
            // What a delete can't go by: two canonical paths, one file.
            assert_ne!(fs::canonicalize(a).unwrap(), fs::canonicalize(b).unwrap());
            let answer = are_two_files(a, b);
            assert!(matches!(answer, Ok(false)), "{i} {j}: {answer:?}");
            // The hold alone, as on a server that numbers its shares apart.
            assert!(!opens_beside(a, b).unwrap(), "{i} {j}");
        }
        for (j, b) in ways(&copy).iter().enumerate() {
            let answer = are_two_files(a, b);
            assert!(matches!(answer, Ok(true)), "{i} {j}: {answer:?}");
            assert!(opens_beside(a, b).unwrap(), "{i} {j}");
        }
    }
    assert_eq!(
        system::place_of(&on_own_share(&file, "127.0.0.1")).unwrap(),
        Place::Share
    );
}

/// Google Drive's letter looks like a disk in every other way.
#[cfg(windows)]
#[test]
fn a_local_file_is_on_a_disk_and_a_streamed_one_is_not() {
    use crate::sys::streaming_drive::StreamingDrives;
    let dir = Scratch::new("two_files_disk");
    let file = dir.join("a.dem");
    fs::write(&file, b"HLDEMO").unwrap();
    let place = system::place_of(&file).unwrap();
    assert!(matches!(place, Place::Disk(_)), "{place:?}");
    let place = system::place_among(&file, &StreamingDrives::standing_in()).unwrap();
    assert!(matches!(place, Place::Virtual(_)), "{place:?}");
}

/// Another program that looks at the other file for a moment is no sign that
/// the two are one.
#[cfg(windows)]
#[test]
fn a_file_held_for_a_moment_is_asked_about_again() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("two_files_moment");
    let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
    fs::write(&a, b"HLDEMO").unwrap();
    fs::write(&b, b"HLDEMO").unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&a)
        .unwrap();
    let letting_go = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        drop(held);
    });
    let answer = opens_beside(&a, &b);
    letting_go.join().unwrap();
    assert!(matches!(answer, Ok(true)), "{answer:?}");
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
