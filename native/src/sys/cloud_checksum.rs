//! The checksum Google Drive for desktop keeps of each file on its streaming
//! drive (#1331): the MD5 of all of it, without a download.
//!
//! Drive shows it as a stream of the file named `user.drive.md5`, 32 hex digits
//! long. Google documents the same value for its web service (`md5Checksum`),
//! but not this name, so a later version can drop it. Any answer that is no MD5
//! counts as none, and the file is then matched by its size, as before.
//!
//! Measured 2026-12-29 with Google Drive for desktop on Windows 11: right for
//! 341 of 341 demos compared with their contents, about 4 ms each and no
//! download, also for demos nothing had opened. For a new file it is empty until
//! Drive has one (7 to 12 s). For a file that changed Drive goes on telling the
//! old one: 7 s for 8 MB with nothing else to upload, and most likely until the
//! new contents are uploaded, so for as long as a big demo or a slow, paused or
//! missing connection takes. So nothing is asked of a file that changed in the
//! last day, and `KeyCache::is_told_of_it_now` doubts a checksum that stayed the
//! same when the file didn't.
//!
//! What neither can see, until the upload is done and the next check asks again:
//! a file overwritten by one that keeps its own old date (as Explorer copies
//! do), before Studio first asked about the file or while Drive still uploads an
//! earlier change of it; and one overwritten with its size and date as before.
//!
//! Only a file on Drive's own volume is asked: a stream of that name on another
//! disk is whatever a program left there.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use hl_demo_auditor::Md5;

#[cfg(windows)]
use super::file_move::long_path_form;

const STREAM: &str = ":user.drive.md5";
/// More than an MD5 takes, to tell a longer answer from one.
const MOST_BYTES: u64 = 64;

/// How long Drive may still tell the checksum of before a change. By a clock that
/// far ahead a file has no date to go by.
const CHANGED_LATELY: Duration = Duration::from_secs(24 * 60 * 60);

/// The checksum of `file`, which is on Google Drive's streaming drive. `None` for
/// one that changed lately too.
pub(super) fn google_drive_md5(file: &Path) -> Option<Md5> {
    let about = std::fs::symlink_metadata(file).ok()?;
    let dates = (about.modified().ok()?, about.created().ok());
    match is_changed_lately(dates, SystemTime::now()) {
        true => None,
        false => read_answer(file).ok()?.parse().ok(),
    }
}

/// Whether a file with these dates changed in the last day. One that is older
/// than its place on the drive was put there as it is: Drive tells nothing of it
/// until it knows.
fn is_changed_lately(
    (modified, created): (SystemTime, Option<SystemTime>),
    now: SystemTime,
) -> bool {
    let is_put_there = created.is_some_and(|created| modified <= created);
    let away = match now.duration_since(modified) {
        Ok(age) => age,
        Err(ahead) => ahead.duration(),
    };
    !is_put_there && away < CHANGED_LATELY
}

fn read_answer(file: &Path) -> io::Result<String> {
    #[cfg(windows)]
    let mut name = OsString::from(long_path_form(file));
    #[cfg(not(windows))]
    let mut name = OsString::from(file);
    name.push(STREAM);
    let mut answer = String::new();
    File::open(PathBuf::from(name))?
        .take(MOST_BYTES)
        .read_to_string(&mut answer)?;
    Ok(answer.trim_matches(['\0', ' ', '\r', '\n']).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_changed_in_the_last_day_is_told_from_a_new_one() {
        const HOUR: u64 = 60 * 60;
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000 * HOUR);
        let ago = |seconds| now - Duration::from_secs(seconds);
        for (modified, created, expected) in [
            (ago(HOUR), Some(ago(500 * HOUR)), true),
            (ago(24 * HOUR - 1), Some(ago(500 * HOUR)), true),
            (ago(24 * HOUR), Some(ago(500 * HOUR)), false),
            (ago(10), Some(ago(10)), false),
            (ago(10), Some(ago(11)), true),
            // A copy keeps its date.
            (ago(500 * HOUR), Some(ago(10)), false),
            (ago(HOUR), None, true),
            (ago(500 * HOUR), None, false),
            // Made on a PC with another clock.
            (now + Duration::from_secs(HOUR), Some(ago(HOUR)), true),
            (
                now + Duration::from_secs(500 * HOUR),
                Some(ago(HOUR)),
                false,
            ),
        ] {
            let dates = (modified, created);
            assert_eq!(is_changed_lately(dates, now), expected, "{dates:?}");
        }
    }

    /// NTFS keeps such a stream too, and elsewhere it is a file of that name.
    #[test]
    fn only_an_md5_is_an_answer() {
        let dir = crate::test_support::Scratch::new("cloud_checksum");
        let demo = dir.join("a.dem");
        std::fs::write(&demo, b"HLDEMO").unwrap();
        let date = |at| {
            let file = std::fs::File::options().write(true).open(&demo).unwrap();
            file.set_modified(at).unwrap();
        };
        let long_ago = || date(SystemTime::now() - 2 * CHANGED_LATELY);
        long_ago();
        assert_eq!(google_drive_md5(&demo), None);
        let stream = dir.join(format!("a.dem{STREAM}"));
        let md5 = "d41d8cd98f00b204e9800998ecf8427e";
        for (answer, is_one) in [
            (md5.to_string(), true),
            (format!("{md5}\0"), true),
            (String::new(), false),
            (format!("{md5}{md5}"), false),
            ("pending".to_string(), false),
        ] {
            std::fs::write(&stream, &answer).unwrap();
            // NTFS dates the file by a write to its stream.
            long_ago();
            let expected = is_one.then(|| md5.parse().unwrap());
            assert_eq!(google_drive_md5(&demo), expected, "{answer:?}");
        }
        std::fs::write(&stream, md5).unwrap();
        date(SystemTime::now() + Duration::from_secs(60));
        assert_eq!(google_drive_md5(&demo), None, "changed since it was made");
    }
}
