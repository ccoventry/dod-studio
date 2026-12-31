//! Reading the settings file at start-up: missing (a fresh install), read,
//! or there but unreadable, which starts Studio with a fresh install's
//! settings (but for the few `defaults_for_existing_install` names) and says
//! so in the activity log and a toast (#1820).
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
/// read at all: the toast at start-up says so. Once saved they read back as
/// anyone's, so what older projects start from waits as on a new PC (#1085).
pub(crate) fn fresh_after_unreadable() -> AppSettings {
    let mut settings = AppSettings {
        snapshot_waits_for_project: true,
        ..defaults_for_existing_install()
    };
    settings.kept.mark_reset();
    settings
}
