//! Whether two paths are surely two files, asked before one of them is deleted
//! because the other stays. A NAS reached by its name and by its address, or a
//! local folder and its own share, show one file at two paths, and comparing
//! it with itself finds a perfect copy.

use std::io;
use std::path::Path;

use super::file_identity::{FileIdentity, is_same_file};

/// Whether `a` and `b` are two files, so that deleting `a` leaves `b`. An error
/// when that can't be told: treat it as no.
///
/// Files on two disks of this PC, or two on one, are told apart by what the
/// drive says of them. A network server may give one file a number per share,
/// or none, so there `a` is held open for this program alone for a moment: the
/// server then refuses to open `b` as well if it is the same file.
///
/// Two accounts of a cloud service can show one shared file on two drives of
/// their own; nothing here can see that.
pub fn are_two_files(a: &Path, b: &Path) -> io::Result<bool> {
    if is_same_file(a, b) {
        return Ok(false);
    }
    let known = |path: &Path| FileIdentity::of(path).is_some() && is_on_own_disk(path);
    if known(a) && known(b) {
        return Ok(true);
    }
    opens_beside(a, b)
}

/// Whether `path` is on a disk of this PC, which gives each file one number,
/// links followed. Everywhere but on Windows the system does so for any path.
fn is_on_own_disk(path: &Path) -> bool {
    if cfg!(not(windows)) {
        return true;
    }
    std::fs::canonicalize(path)
        .ok()
        .and_then(|real| super::disk::volume_key(&real))
        .is_some_and(|key| key.starts_with(r"\\?\volume{"))
}

/// Whether `b` still opens while nobody else may open `a`.
#[cfg(windows)]
fn opens_beside(a: &Path, b: &Path) -> io::Result<bool> {
    use super::file_in_use::{is_in_use, retry_while_in_use};
    use std::fs::{File, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt;

    // A virus scan may hold it for a moment.
    let alone = retry_while_in_use(|| OpenOptions::new().read(true).share_mode(0).open(a))?;
    let beside = File::open(b);
    drop(alone);
    match beside {
        Ok(_) => Ok(true),
        // Refused by the hold on `a`, unless another program holds `b`.
        Err(e) if is_in_use(&e) => File::open(b).map(|_| false),
        Err(e) => Err(e),
    }
}

/// Without Windows' locks an unknown file can't be told from another.
#[cfg(not(windows))]
fn opens_beside(_: &Path, _: &Path) -> io::Result<bool> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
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
        assert!(are_two_files(&file, &dir.join("gone.dem")).is_err());
    }

    /// `path` as this PC's own administrator share shows it.
    #[cfg(windows)]
    fn on_own_share(path: &Path) -> std::path::PathBuf {
        let real = fs::canonicalize(path).unwrap();
        let text = real.to_string_lossy().replace(r"\\?\", "");
        let (letter, rest) = text.split_once(':').unwrap();
        format!(r"\\localhost\{letter}${rest}").into()
    }

    /// The share needs admin rights. CI has them, so only there must it work.
    #[cfg(windows)]
    #[test]
    fn a_file_on_its_own_share_is_one_file_and_a_copy_there_is_two() {
        let dir = Scratch::new("two_files_share");
        let file = dir.join("a.dem");
        fs::write(&file, b"HLDEMO").unwrap();
        fs::copy(&file, dir.join("copy.dem")).unwrap();
        let shared = on_own_share(&file);
        if !shared.is_file() {
            assert!(std::env::var_os("CI").is_none(), "no share in CI");
            eprintln!("skipped: this user can't open the PC's own share");
            return;
        }
        // What the delete went by before: two canonical paths, one file.
        assert_ne!(
            fs::canonicalize(&file).unwrap(),
            fs::canonicalize(&shared).unwrap()
        );
        assert!(!are_two_files(&file, &shared).unwrap());
        assert!(!are_two_files(&shared, &file).unwrap());
        let shared_copy = on_own_share(&dir.join("copy.dem"));
        assert!(are_two_files(&file, &shared_copy).unwrap());
        // The hold alone, as on a server that numbers its shares apart.
        assert!(!opens_beside(&shared, &file).unwrap());
        assert!(!opens_beside(&file, &shared).unwrap());
        assert!(opens_beside(&shared, &shared_copy).unwrap());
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
        assert!(opens_beside(&a, &b).is_err());
        assert!(opens_beside(&b, &a).is_err());
        drop(held);
        assert!(opens_beside(&b, &a).unwrap());
    }
}
