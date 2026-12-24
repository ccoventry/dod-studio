//! A duplicate group is keyed by size and the first 64 KiB only
//! (`hl_demo_auditor`), so two different demos can share one. Before the
//! Demo Auditor's Duplicates delete or Consolidate recycles a copy, it is
//! compared byte for byte with the copy its group keeps (#871, #872).

use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::sys::file_identity::{FileIdentity, identity_of, is_network_path};
use crate::sys::file_in_use::{is_in_use, retry_while_in_use};

/// A path as Explorer shows it, without the audit's `\\?\` prefix: the
/// messages here use it, and so does Studio's delete error. The other two
/// are for Studio's compare with a kept copy inside a zip (#929).
pub use crate::messages::consolidate::{copy_compare_failed, kept_copy_missing, shown};

use crate::messages::consolidate::{plain_reason, raw_error};

/// Why [`check_same_contents`] refused a copy.
#[derive(Debug, PartialEq)]
pub enum Refusal {
    /// The bytes differ: a different demo. The table marks it
    /// "Not an exact copy".
    NotACopy(String),
    /// Anything else: the kept copy is gone, is the same file, can't be read.
    Other(String),
}

impl Refusal {
    /// The plain-words reason, and whether it's a different demo.
    pub fn into_parts(self) -> (String, bool) {
        match self {
            Refusal::NotACopy(e) => (e, true),
            Refusal::Other(e) => (e, false),
        }
    }
}

/// The refusal's text when a file can't be read: plain words, with Windows'
/// own in the activity log.
fn compare_failed(copy: &Path, keep: &Path, e: &std::io::Error) -> String {
    crate::log_markdown(&raw_error(copy, format!("against {}: {e}", shown(keep))));
    copy_compare_failed(copy, keep, plain_reason(e))
}

/// Bytes read from each file per comparison step.
const COMPARE_CHUNK: usize = 1 << 20;

/// Fills `buf` from `file` until it is full or the file ends; how many bytes.
fn read_chunk(file: &mut dyn Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

/// Whether `copy` is a true copy of `keep`: another file with every byte
/// the same. The audit's key reads only the first 64 KiB, so two different
/// demos can share a group; this keeps a delete from trusting that. One file
/// reached by two paths (`C:\Demos` and the same folder as `\\MYPC\Demos`) is
/// refused too: deleting that copy would delete the only one.
pub fn check_same_contents(copy: &Path, keep: &Path) -> Result<(), Refusal> {
    use crate::messages::consolidate::{copy_is_the_kept_copy, copy_not_told_apart};
    let kept_is_there = keep.symlink_metadata().is_ok_and(|m| m.is_file());
    if !kept_is_there {
        return Err(Refusal::Other(kept_copy_missing(copy, keep)));
    }
    let real = (std::fs::canonicalize(copy), std::fs::canonicalize(keep));
    // A path that can't be resolved may be a network one, so it counts as one.
    let on_network = match &real {
        (Ok(a), Ok(b)) if a == b => return Err(Refusal::Other(copy_is_the_kept_copy(copy))),
        (Ok(a), Ok(b)) => is_network_path(a) || is_network_path(b),
        _ => true,
    };
    let unreadable = |e: std::io::Error| Refusal::Other(compare_failed(copy, keep, &e));
    let (mut a, mut b) = if on_network {
        open_apart(copy, keep)
            .map_err(unreadable)?
            .ok_or_else(|| Refusal::Other(copy_not_told_apart(copy, keep)))?
    } else {
        (
            File::open(copy).map_err(unreadable)?,
            File::open(keep).map_err(unreadable)?,
        )
    };
    check_two_files(copy, keep, (identity_of(&a), identity_of(&b)))?;
    let (len_a, len_b) = (
        a.metadata().map_err(unreadable)?.len(),
        b.metadata().map_err(unreadable)?.len(),
    );
    compare_readers(copy, keep, (&mut a, len_a), (&mut b, len_b))
}

/// Refuses `copy` unless the identities of the two open files say that it is
/// another file than `keep`. Without both it is refused too, on a local drive
/// as well: on a file system that numbers no files (NTFS, FAT and exFAT number
/// theirs) nothing says that two paths are two files.
fn check_two_files(
    copy: &Path,
    keep: &Path,
    identities: (Option<FileIdentity>, Option<FileIdentity>),
) -> Result<(), Refusal> {
    use crate::messages::consolidate::{copy_is_the_kept_copy, copy_not_told_apart};
    match identities {
        (Some(a), Some(b)) if a != b => Ok(()),
        (Some(_), Some(_)) => Err(Refusal::Other(copy_is_the_kept_copy(copy))),
        _ => Err(Refusal::Other(copy_not_told_apart(copy, keep))),
    }
}

/// Opens `copy` and `keep` where one may be on a network drive, or `None`
/// when they may be one file. A server can number its files its own way, so
/// two different identities prove little there. `copy` is opened so that
/// nothing else can open it meanwhile, which the file's own system enforces
/// whatever path is used: when `keep` then can't be opened for being in use,
/// it may be the same file.
fn open_apart(copy: &Path, keep: &Path) -> std::io::Result<Option<(File, File)>> {
    let copy = retry_while_in_use(|| open_alone(copy))?;
    match File::open(keep) {
        Ok(keep) => Ok(Some((copy, keep))),
        Err(e) if is_in_use(&e) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Opens `path` for reading, refusing every other open of it until it closes.
#[cfg(windows)]
fn open_alone(path: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    File::options().read(true).share_mode(0).open(path)
}

/// Other systems have no such open; there the identity is all there is.
#[cfg(not(windows))]
fn open_alone(path: &Path) -> std::io::Result<File> {
    File::open(path)
}

/// Whether `a` (the copy, `len_a` bytes) and `b` (the kept copy) hold the
/// same bytes; `copy` and `keep` only name them in the refusal. Studio also
/// uses it with a zip's entry as `b` (#929).
pub fn compare_readers(
    copy: &Path,
    keep: &Path,
    (a, len_a): (&mut dyn Read, u64),
    (b, len_b): (&mut dyn Read, u64),
) -> Result<(), Refusal> {
    use crate::messages::consolidate::copy_differs_from_kept;
    let unreadable = |e: std::io::Error| Refusal::Other(compare_failed(copy, keep, &e));
    let differs = |at: u64| Refusal::NotACopy(copy_differs_from_kept(copy, keep, at));
    if len_a != len_b {
        return Err(differs(len_a.min(len_b)));
    }
    let mut buf_a = vec![0u8; COMPARE_CHUNK];
    let mut buf_b = vec![0u8; COMPARE_CHUNK];
    let mut offset: u64 = 0;
    loop {
        let n_a = read_chunk(a, &mut buf_a).map_err(unreadable)?;
        let n_b = read_chunk(b, &mut buf_b).map_err(unreadable)?;
        if let Some(i) = buf_a[..n_a.min(n_b)]
            .iter()
            .zip(&buf_b[..n_a.min(n_b)])
            .position(|(x, y)| x != y)
        {
            return Err(differs(offset + i as u64));
        }
        if n_a != n_b {
            // The file changed size while it was read.
            return Err(differs(offset + n_a.min(n_b) as u64));
        }
        if n_a == 0 {
            return Ok(());
        }
        offset += n_a as u64;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::test_support::Scratch;

    /// Same size and first 64 KiB, so the audit groups them, but not the
    /// same demo past that.
    pub(crate) fn demo_bytes(tail: u8) -> Vec<u8> {
        let mut bytes = vec![7u8; COMPARE_CHUNK + 70_000];
        *bytes.last_mut().unwrap() = tail;
        bytes
    }

    fn file(dir: &Scratch, name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn messages_show_paths_without_the_verbatim_prefix() {
        assert_eq!(
            crate::messages::consolidate::copy_is_the_kept_copy(Path::new(r"\\?\C:\d\a.dem")),
            r"Left where it is: C:\d\a.dem is the copy being kept"
        );
        assert_eq!(shown(Path::new(r"\\?\UNC\nas\d\a.dem")), r"\\nas\d\a.dem");
    }

    #[test]
    fn a_byte_for_byte_copy_can_be_deleted() {
        let s = Scratch::new("compare_same");
        let keep = file(&s, "keep.dem", &demo_bytes(1));
        let copy = file(&s, "copy.dem", &demo_bytes(1));
        assert_eq!(check_same_contents(&copy, &keep), Ok(()));
    }

    /// Two paths that don't resolve to one another, one file: a hard link
    /// stands in for a folder that is also shared on the network.
    #[test]
    fn one_file_under_two_paths_is_not_a_copy_of_itself() {
        let s = Scratch::new("compare_one_file");
        let keep = file(&s, "keep.dem", &demo_bytes(1));
        let copy = s.path().join("other_name.dem");
        std::fs::hard_link(&keep, &copy).unwrap();
        let Err(Refusal::Other(err)) = check_same_contents(&copy, &keep) else {
            panic!("the kept file under another path must be refused");
        };
        assert!(err.contains("is the copy being kept"), "{err}");
    }

    #[test]
    fn a_file_without_an_identity_is_not_told_from_the_kept_one() {
        let s = Scratch::new("compare_no_identity");
        let keep = file(&s, "keep.dem", b"abc");
        let copy = file(&s, "copy.dem", b"abc");
        let id = |p: &Path| identity_of(&File::open(p).unwrap());
        let check = |a, b| check_two_files(&copy, &keep, (a, b));
        assert_eq!(check(id(&copy), id(&keep)), Ok(()));
        for (a, b) in [(None, id(&keep)), (id(&copy), None), (None, None)] {
            let Err(Refusal::Other(err)) = check(a, b) else {
                panic!("nothing says they are two files");
            };
            assert!(err.contains("may be the same file"), "{err}");
        }
    }

    /// The open that tells a network path's file from the kept one without
    /// its identity.
    #[cfg(windows)]
    #[test]
    fn files_that_may_be_one_are_not_opened_apart() {
        let s = Scratch::new("compare_open_apart");
        let keep = file(&s, "keep.dem", b"abc");
        let copy = file(&s, "copy.dem", b"abc");
        let link = s.path().join("link.dem");
        std::fs::hard_link(&keep, &link).unwrap();
        assert!(open_apart(&copy, &keep).unwrap().is_some());
        assert!(open_apart(&link, &keep).unwrap().is_none());
    }

    /// The real thing: this PC's own disk, reached as a network share.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs an administrator account, which can open this PC's C$ share"]
    fn a_file_reached_through_this_pcs_own_share_is_not_a_copy() {
        let s = Scratch::new("compare_own_share");
        let keep = file(&s, "keep.dem", &demo_bytes(1));
        let plain = shown(&std::fs::canonicalize(&keep).unwrap());
        let shared = format!(r"\\localhost\{}", plain.replacen(':', "$", 1));
        let shared = Path::new(&shared);
        assert!(shared.is_file(), "{} can't be opened", shared.display());
        for (copy, keep) in [(shared, keep.as_path()), (keep.as_path(), shared)] {
            assert!(matches!(
                check_same_contents(copy, keep),
                Err(Refusal::Other(_))
            ));
        }
    }

    #[test]
    fn a_copy_that_differs_past_the_key_is_not_deleted() {
        let s = Scratch::new("compare_differs");
        let keep = file(&s, "keep.dem", &demo_bytes(1));
        let copy = file(&s, "copy.dem", &demo_bytes(2));
        let Err(Refusal::NotACopy(err)) = check_same_contents(&copy, &keep) else {
            panic!("a different file must be refused as not a copy");
        };
        let last = (COMPARE_CHUNK + 70_000 - 1).to_string();
        assert!(err.contains(&format!("differ from byte {last}")), "{err}");
        assert!(Refusal::NotACopy(err).into_parts().1);
    }

    #[test]
    fn a_copy_of_another_size_is_not_deleted() {
        let s = Scratch::new("compare_size");
        let keep = file(&s, "keep.dem", b"abcdef");
        let copy = file(&s, "copy.dem", b"abc");
        let Err(Refusal::NotACopy(err)) = check_same_contents(&copy, &keep) else {
            panic!("another size must be refused as not a copy");
        };
        assert!(err.contains("differ from byte 3"), "{err}");
    }

    #[test]
    fn the_kept_copy_itself_or_a_missing_one_is_never_a_reason_to_delete() {
        let s = Scratch::new("compare_self");
        let keep = file(&s, "keep.dem", b"abc");
        let Err(Refusal::Other(err)) = check_same_contents(&keep, &keep) else {
            panic!("the kept file itself must be refused");
        };
        assert!(err.contains("is the copy being kept"), "{err}");
        let gone = s.path().join("gone.dem");
        let Err(Refusal::Other(err)) = check_same_contents(&keep, &gone) else {
            panic!("a missing kept copy must be refused");
        };
        assert!(err.contains("no longer there"), "{err}");
        assert!(!Refusal::Other(err).into_parts().1);
    }
}
