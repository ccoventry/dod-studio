//! Reading the settings file at start-up: missing (a fresh install), read,
//! or there but unreadable, which starts Studio with a fresh install's
//! settings (but for the few `defaults_for_existing_install` names) and says
//! so in the activity log and a toast (#1820).
//! `AppSettings::load_or_default` acts on what this finds.

use crate::messages::settings as msg;
use crate::settings_manager::AppSettings;
use std::path::Path;
use std::time::Duration;
use std::{fs, io};

/// What [`read_file`] found.
pub(crate) enum Loaded {
    /// No settings file: a fresh install.
    Missing,
    /// A file that exists but couldn't be read, with the activity-log line
    /// that says so.
    Unreadable(String),
    Read(Box<AppSettings>),
}

/// How often, and how far apart, a file that can't be opened is tried again at
/// start-up: a backup program or a virus scanner that has it open lets go in
/// moments, and the settings would be reset for it.
const READ_TRIES: u32 = 5;
const READ_GAP: Duration = Duration::from_millis(100);

/// What `read` gives, asked again after each of up to [`READ_TRIES`] - 1 calls
/// of `wait` while it fails. A missing file is an answer.
fn read_patiently(
    mut read: impl FnMut() -> io::Result<Vec<u8>>,
    mut wait: impl FnMut(),
) -> io::Result<Vec<u8>> {
    let mut answer = read();
    for _ in 1..READ_TRIES {
        match &answer {
            Err(e) if e.kind() != io::ErrorKind::NotFound => wait(),
            _ => break,
        }
        answer = read();
    }
    answer
}

/// The settings file at `path`, as this build reads it.
pub(crate) fn read_file(path: &Path) -> Loaded {
    let bytes = match read_patiently(|| fs::read(path), || std::thread::sleep(READ_GAP)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Loaded::Missing,
        // Not readable at all: the save's copy reads the file the same way,
        // so it makes none.
        Err(e) => return Loaded::Unreadable(unreadable(path, e, None)),
    };
    if let Some(settings) = std::str::from_utf8(&bytes)
        .ok()
        .and_then(crate::settings_keep::read)
    {
        return Loaded::Read(Box::new(settings));
    }
    let copy = crate::settings_backup::copied_as_unreadable(&bytes)
        .then(|| crate::settings_backup::unreadable_copy(path));
    Loaded::Unreadable(unreadable(
        path,
        msg::NOT_A_SETTINGS_OBJECT,
        copy.as_deref(),
    ))
}

/// The log line for a file that can't be read, with the copy that still holds
/// the user's settings.
fn unreadable(path: &Path, why: impl std::fmt::Display, copy: Option<&Path>) -> String {
    use crate::settings_backup::{last_good_copy, this_version};
    let last_good = last_good_copy(path, &this_version()).ok().flatten();
    msg::file_unreadable_reset(path, why, copy, last_good.as_deref())
}

/// What stands in for saved settings that can't be read: a fresh install's,
/// except what only a truly fresh install starts with: "Finish clips
/// automatically" (#440), BT.709 render colours (#2128) and Setup's question
/// about what Studio is for. The file says this install already existed, and it
/// may have had the first off, or clips in the old colours.
pub(crate) fn defaults_for_existing_install() -> AppSettings {
    AppSettings {
        finish_clips_after_batch: false,
        render_colours: crate::settings_manager::colours_before_the_choice(),
        setup_use: crate::settings_manager::setup_use_of_existing_install(),
        ..AppSettings::default()
    }
}

/// [`defaults_for_existing_install`] for a file that exists but couldn't be
/// read at all: the toast at start-up says so.
pub(crate) fn fresh_after_unreadable() -> AppSettings {
    let mut settings = defaults_for_existing_install();
    settings.kept.mark_reset();
    settings
}

/// A fresh install's settings, for a start with no settings file. Studio may
/// have run here before all the same (a virus scanner took the file, or the
/// user removed it), so a copy beside it is kept from the first save.
pub(crate) fn fresh_without_file() -> AppSettings {
    let mut settings = AppSettings::default();
    settings.kept.mark_copy_due();
    settings
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `answers`, one per read, and how often it was waited between them.
    fn read_with(answers: &[io::Result<()>]) -> (io::Result<Vec<u8>>, u32) {
        let mut waits = 0;
        let mut left = answers.iter();
        let read = || match left.next().expect("one read too many") {
            Ok(()) => Ok(b"{}".to_vec()),
            Err(e) => Err(io::Error::from(e.kind())),
        };
        let answer = read_patiently(read, || waits += 1);
        (answer, waits)
    }

    fn held() -> io::Result<()> {
        Err(io::ErrorKind::PermissionDenied.into())
    }

    #[test]
    fn a_file_another_program_lets_go_of_is_read_after_all() {
        let (answer, waits) = read_with(&[held(), held(), Ok(())]);
        assert_eq!((answer.unwrap(), waits), (b"{}".to_vec(), 2));
    }

    #[test]
    fn a_file_that_stays_held_is_given_up_on() {
        let (answer, waits) = read_with(&[held(), held(), held(), held(), held()]);
        assert_eq!(answer.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(waits, READ_TRIES - 1);
    }

    /// A real hold: Windows refuses the read while the file is open with no
    /// sharing, which is no `PermissionDenied`.
    #[cfg(windows)]
    #[test]
    fn a_settings_file_held_for_a_moment_is_read() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = crate::test_support::Scratch::new("settings_held_for_a_moment");
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"language": "de"}"#).unwrap();
        let mut alone = fs::OpenOptions::new();
        let held = alone.read(true).share_mode(0).open(&path).unwrap();
        assert!(fs::read(&path).is_err(), "the file is held");
        let holder = std::thread::spawn(move || {
            std::thread::sleep(READ_GAP * 3 / 2);
            drop(held);
        });
        assert!(matches!(read_file(&path), Loaded::Read(_)));
        holder.join().unwrap();
    }

    #[test]
    fn a_missing_file_is_not_waited_for() {
        let (answer, waits) = read_with(&[Err(io::ErrorKind::NotFound.into())]);
        assert_eq!(answer.unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(waits, 0);
    }
}
