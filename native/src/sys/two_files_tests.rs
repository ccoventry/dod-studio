use super::*;
use crate::test_support::Scratch;
use std::fs;

/// [`super::are_two_files`] with nothing asked yet.
fn are_two_files(a: &Path, b: &Path) -> Result<bool, Doubt> {
    super::are_two_files(a, b, &mut KnownFolders::default())
}

/// [`super::is_one_in_one_folder`] with nothing asked yet.
fn is_one_in_one_folder(a: &Path, b: &Path) -> Option<bool> {
    super::is_one_in_one_folder(a, b, &mut KnownFolders::default())
}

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
    let cloud = |name: &str| Place::Cloud(name.into());
    let program = |name: &str| Place::Foreign(name.into());
    let (share, dav) = (Place::Share, Place::Unguarded);
    use Judged::{AskByHolding, AskFoldersFirst, MayBeOne, One, Two};
    let (folders, folders_or_hold) = (
        AskFoldersFirst { must_tell: true },
        AskFoldersFirst { must_tell: false },
    );
    // The answer when they last changed at two times, and when that doesn't
    // tell them apart: a copy can have its original's time, FAT32 keeps none.
    let table = [
        (disk("c"), disk("c"), Two, Two),
        (disk("c"), disk("d"), Two, folders_or_hold),
        (disk("c"), cloud("g"), Two, AskByHolding),
        (cloud("g"), cloud("g"), Two, Two),
        // A program can number one file by each path to it, and make up times.
        (program("p"), program("p"), MayBeOne, MayBeOne),
        // Another program's drive can show the very place it is compared
        // with, and say another time.
        (disk("c"), program("p"), MayBeOne, MayBeOne),
        // One cloud file can be in the drives of two accounts.
        (cloud("g"), cloud("h"), MayBeOne, MayBeOne),
        (program("p"), program("q"), MayBeOne, MayBeOne),
        (cloud("g"), program("p"), MayBeOne, MayBeOne),
        (share.clone(), program("p"), MayBeOne, MayBeOne),
        (share.clone(), share.clone(), AskByHolding, folders),
        (share.clone(), disk("c"), AskByHolding, AskByHolding),
        (share.clone(), cloud("g"), AskByHolding, AskByHolding),
        // WebDAV and NFS don't know our holds.
        (dav.clone(), dav.clone(), MayBeOne, MayBeOne),
        (dav.clone(), share.clone(), MayBeOne, MayBeOne),
        (dav.clone(), disk("c"), MayBeOne, MayBeOne),
        (dav.clone(), program("p"), MayBeOne, MayBeOne),
    ];
    for (a, b, apart, otherwise) in &table {
        for (a, b) in [(a, b), (b, a)] {
            let at =
                |one_time, other_time| judge(&side(a, one, one_time), &side(b, other, other_time));
            assert_eq!(at(Some(1), Some(2)), *apart, "{a:?} {b:?}");
            for (one_time, other_time) in [
                (Some(1), Some(1)),
                (None, None),
                (Some(1), None),
                (None, Some(1)),
            ] {
                let judged = at(one_time, other_time);
                assert_eq!(
                    judged, *otherwise,
                    "{a:?} {b:?} {one_time:?} {other_time:?}"
                );
            }
        }
    }
    // One number, by a share and by the disk.
    let same_number = |a: &Place, b: &Place| judge(&side(a, one, Some(1)), &side(b, one, Some(1)));
    assert_eq!(same_number(&disk("c"), &disk("c")), One);
    assert_eq!(same_number(&share, &disk("c")), One);
    assert_eq!(same_number(&share, &share), One);
    assert_eq!(same_number(&share, &dav), One);
    // A cloned disk has its original's numbers.
    assert_eq!(same_number(&disk("c"), &disk("d")), folders_or_hold);
    let numberless = judge(
        &side(&disk("c"), None, Some(1)),
        &side(&disk("c"), other, Some(2)),
    );
    assert_eq!(numberless, AskByHolding);
    assert_eq!(same_number(&program("p"), &program("p")), One);
}

/// A server that shows one folder as two, whatever it answers of the files.
#[test]
fn one_name_in_one_folder_is_one_file_by_any_way_there() {
    let dir = Scratch::new("two_files_folders");
    for folder in ["a", "b"] {
        fs::create_dir_all(dir.join(folder)).unwrap();
        fs::write(dir.join(folder).join("x.dem"), b"HLDEMO").unwrap();
    }
    fs::write(dir.join("a").join("y.dem"), b"HLDEMO").unwrap();
    let at = |folder: &str, name: &str| dir.join(folder).join(name);
    let x = at("a", "x.dem");
    assert_eq!(is_one_in_one_folder(&x, &at("b/../a", "x.dem")), Some(true));
    // A server that knows both names has two files; that costs one refusal.
    assert_eq!(is_one_in_one_folder(&x, &at("a", "X.DEM")), Some(true));
    assert_eq!(is_one_in_one_folder(&x, &at("a", "y.dem")), Some(false));
    assert_eq!(is_one_in_one_folder(&x, &at("b", "x.dem")), Some(false));
    assert_eq!(is_one_in_one_folder(&x, &at("gone", "x.dem")), None);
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
    use crate::sys::streaming_drive::{DriveKind, StreamingDrives};
    let dir = Scratch::new("two_files_share");
    let (file, copy) = (dir.join("a.dem"), dir.join("copy.dem"));
    fs::write(&file, b"HLDEMO").unwrap();
    // Windows gives it the original's time of the last change.
    fs::copy(&file, &copy).unwrap();
    let copies = dir.join("copies");
    fs::create_dir(&copies).unwrap();
    let same_name = copies.join("a.dem");
    fs::copy(&file, &same_name).unwrap();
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
    for path in [&file, &copy, &same_name].into_iter().flat_map(|f| ways(f)) {
        println!("{path:?}: {:?}", Side::of(&path));
        let share = fs::canonicalize(&path)
            .ok()
            .and_then(|p| system::share_of(&p));
        println!(
            "{share:?}: {:?}",
            share.as_deref().map(system::network_type)
        );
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
            // And the folders alone, as on one that keeps two holds.
            assert_eq!(is_one_in_one_folder(a, b), Some(true), "{i} {j}");
        }
        for (j, b) in ways(&copy).iter().chain(&ways(&same_name)).enumerate() {
            let answer = are_two_files(a, b);
            assert!(matches!(answer, Ok(true)), "{i} {j}: {answer:?}");
            assert!(opens_beside(a, b).unwrap(), "{i} {j}");
            assert_eq!(is_one_in_one_folder(a, b), Some(false), "{i} {j}");
        }
    }
    for host in ["localhost", "127.0.0.1"] {
        let served = on_own_share(&file, host);
        let share = system::share_of(&served).unwrap();
        let name = share.to_string_lossy();
        assert!(name.starts_with(&format!(r"\\{host}\")), "{name}");
        assert_eq!(system::network_type(&share).unwrap(), system::SMB, "{host}");
        // No disk driver of this PC serves it.
        let kind = StreamingDrives::installed().kind_of(served.parent().unwrap());
        assert_eq!(kind, Some(DriveKind::OtherProgram), "{host}");
        assert_eq!(system::place_of(&served).unwrap(), Place::Share, "{host}");
        assert!(is_on_windows_share(served.parent().unwrap()), "{host}");
    }
}

/// Only Windows' own network folders are known to keep to a hold.
#[cfg(windows)]
#[test]
fn a_network_folder_of_another_kind_is_not_trusted() {
    // WebDAV, NFS, and one that no network knows.
    let (dav, nfs) = (0x002e, 0x0042);
    let smb = system::SMB;
    let place = |by_file, by_name| system::network_place(by_file, || by_name);
    assert_eq!(place(Some(smb), None), Place::Share);
    assert_eq!(place(None, Some(smb)), Place::Share);
    // One name can be a folder of both kinds: the file itself says which.
    for other in [dav, nfs] {
        assert_eq!(place(Some(other), Some(smb)), Place::Unguarded);
        assert_eq!(place(None, Some(other)), Place::Unguarded);
    }
    assert_eq!(place(None, None), Place::Unguarded);
    assert_eq!(system::share_of(Path::new(r"\\?\C:\a.dem")), None);
    let real = system::share_of(Path::new(r"\\?\UNC\nas\demos\x\a.dem"));
    assert_eq!(real.unwrap(), *r"\\nas\demos");
}

#[cfg(windows)]
#[test]
fn only_a_drive_that_windows_serves_is_a_disk() {
    use crate::sys::streaming_drive::DriveKind::{Disk, GoogleDrive, OtherProgram};
    let place = |kind| system::drive_place(kind, "x".into());
    assert_eq!(place(Some(Disk)), Place::Disk("x".into()));
    assert_eq!(place(Some(GoogleDrive)), Place::Cloud("x".into()));
    for unsure in [Some(OtherProgram), None] {
        assert_eq!(place(unsure), Place::Foreign("x".into()));
    }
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
    assert!(matches!(place, Place::Cloud(_)), "{place:?}");
}

/// Another program that looks at the other file for a moment is no sign that
/// the two are one.
#[cfg(windows)]
#[test]
fn one_refusal_is_no_answer_and_two_are() {
    let refused = || Err(io::Error::from_raw_os_error(32));
    let answers = |mut given: Vec<io::Result<()>>| {
        given.reverse();
        opens_while_held(|| Ok(()), || given.pop().unwrap())
    };
    assert!(answers(vec![refused(), Ok(()), Ok(())]).unwrap());
    assert!(!answers(vec![refused(), Ok(()), refused(), Ok(())]).unwrap());
    let in_use = answers(vec![refused(), refused()]);
    assert!(matches!(in_use, Err(Doubt::InUse(_))), "{in_use:?}");
}

/// A virus scan that holds the first file for a moment is waited out.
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
