//! Reading the settings file at start-up: missing (a fresh install), read,
//! or there but unreadable, which starts Studio with a fresh install's
//! settings and says so in the activity log and a toast (#1820).
//! `AppSettings::load_or_default` acts on what this finds.

use crate::messages::settings as msg;
use crate::settings_manager::AppSettings;
use std::fs;
use std::path::Path;

/// What [`read_file`] found.
pub(crate) enum Loaded {
    /// No settings file: a fresh install.
    Missing,
    /// A file that exists but couldn't be read, with the activity-log line
    /// that says so.
    Unreadable(String),
    Read(Box<AppSettings>),
}

/// The settings file at `path`, as this build reads it.
pub(crate) fn read_file(path: &Path) -> Loaded {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Loaded::Missing,
        // Not readable at all: the save's copy reads the file the same way,
        // so it makes none.
        Err(e) => return Loaded::Unreadable(msg::file_unreadable_reset(path, e, None)),
    };
    if let Some(settings) = std::str::from_utf8(&bytes)
        .ok()
        .and_then(crate::settings_keep::read)
    {
        return Loaded::Read(Box::new(settings));
    }
    let copy = crate::settings_backup::copied_as_unreadable(&bytes)
        .then(|| crate::settings_backup::unreadable_copy(path));
    Loaded::Unreadable(msg::file_unreadable_reset(
        path,
        msg::NOT_A_SETTINGS_OBJECT,
        copy.as_deref(),
    ))
}

/// A new PC's settings, for a missing file.
pub(crate) fn fresh_install() -> AppSettings {
    AppSettings {
        snapshot_waits_for_project: true,
        ..AppSettings::default()
    }
}

/// A fresh install's settings, standing in for a file that exists but
/// couldn't be read: the toast at start-up says so. Once saved they read back
/// as anyone's, so what older projects start from waits as on a new PC.
pub(crate) fn fresh_after_unreadable() -> AppSettings {
    let mut settings = fresh_install();
    settings.kept.mark_reset();
    settings
}
