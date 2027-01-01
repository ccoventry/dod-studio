//! Copies of `settings.json` beside it (#1580), so a downgrade can be undone
//! by hand:
//!
//! - `settings.<version>.json`: the file as this version last saved it,
//!   refreshed on each save.
//! - `settings.<version>.before-<other>.<n>.json`: that copy as it was when
//!   this version came back to a file another version (`older` for one from
//!   before the stamp) had saved without a field the copy has, which is
//!   what an older build does to what it doesn't know. Moved aside before
//!   the save refreshes the copy; `n` counts up, and the last three per
//!   version stay, so going back down twice keeps the full one. When the
//!   move fails, that save leaves the copy as it is.
//! - `settings.<version>.before-reset.<n>.json`: that copy as it was when
//!   Studio started with a settings file it couldn't read, and so on a new
//!   install's settings (#1820): moved aside before their first save, or the
//!   copy would hold them too and nothing would hold the user's.
//! - `settings.older.json`: the file a build from before the stamp wrote,
//!   copied before this build first saves over it. Never replaced by a
//!   later such file that lacks a field it has, so it stays the first one.
//! - `settings.unreadable.json`: a file that isn't a JSON object, copied
//!   before a save replaces it.
//!
//! Each save stamps the file with the version that wrote it. The three
//! newest version copies stay (with their set-aside copies); the oldest
//! are removed and logged, with their set-aside copies except the newest
//! set-aside copy of all, which always stays. Only a copy whose name and stamp agree is ever
//! removed: a copy someone made by hand is never touched. The copies hold
//! everything the settings do, the OBS password included.

use crate::file_replace::replace_file;
use crate::messages::settings as msg;
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// The field naming the version that last saved the file.
pub const SAVED_BY: &str = "saved_by_version";

/// The copy of a file without [`SAVED_BY`].
const OLDER: &str = "older";
/// The copy of a file that isn't a JSON object.
const UNREADABLE: &str = "unreadable";
/// What a copy set aside before a reset's first save is named for, where
/// another version's name goes.
const RESET: &str = "reset";

/// How many version copies stay.
const KEEP: usize = 3;
/// How many set-aside copies stay per version.
const KEEP_ASIDES: usize = 3;

/// This build's version, as the release workflows set it in Cargo.toml. A
/// debug build says `-dev`, so a local build and an installed one of the
/// same number keep apart copies, and its copy isn't read as a release's.
pub fn this_version() -> String {
    let version = env!("CARGO_PKG_VERSION");
    if cfg!(debug_assertions) {
        format!("{version}-dev")
    } else {
        version.to_string()
    }
}

/// Stamps `out` (the file about to be written) with `version`.
pub fn stamp(out: &mut Value, version: &str) {
    if let Some(map) = out.as_object_mut() {
        map.insert(SAVED_BY.to_string(), Value::String(version.to_string()));
    }
}

fn copy_path(settings: &Path, name: &str) -> PathBuf {
    settings.with_file_name(format!("settings.{name}.json"))
}

/// The start of `version`'s set-aside copies' names.
fn aside_prefix(version: &str) -> String {
    format!("settings.{}.before-", file_safe(version))
}

/// `on_disk` as a JSON object, or `None` when it isn't one.
fn as_object(on_disk: &[u8]) -> Option<Map<String, Value>> {
    match serde_json::from_slice::<Value>(on_disk) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

/// Before `version` saves over `on_disk` (the file at `path` now, as read):
/// sets this version's copy aside when another version saved the file
/// without a field the copy has. An error means the copy wasn't moved, and
/// this save must not refresh it.
pub fn set_aside_if_dropped(path: &Path, on_disk: &[u8], version: &str) -> Result<(), String> {
    let Some(map) = as_object(on_disk) else {
        return Ok(());
    };
    let saved_by = map.get(SAVED_BY).and_then(Value::as_str);
    if saved_by == Some(version) {
        return Ok(());
    }
    let own = copy_path(path, &file_safe(version));
    if drops_a_field(&map, &own) {
        let aside = move_aside(path, &own, version, saved_by.unwrap_or(OLDER))?;
        native::log_markdown(&msg::copy_set_aside(&aside));
    }
    Ok(())
}

/// Before `version` first saves the settings that stand in for a file it
/// couldn't read: sets this version's copy, the last one with the user's own,
/// aside. An error means the copy wasn't moved, and this save must not
/// refresh it.
pub fn set_aside_before_reset(path: &Path, version: &str) -> Result<(), String> {
    let own = copy_path(path, &file_safe(version));
    if !own.exists() {
        return Ok(());
    }
    let aside = move_aside(path, &own, version, RESET)?;
    native::log_markdown(&msg::copy_kept_from_reset(&aside));
    Ok(())
}

/// Where [`before_save`] copies a settings file at `path` that isn't a JSON
/// object.
pub fn unreadable_copy(path: &Path) -> PathBuf {
    copy_path(path, UNREADABLE)
}

/// Whether [`before_save`] copies `on_disk` to [`unreadable_copy`] before a
/// save replaces it: text that isn't a JSON object, blank text aside.
pub fn copied_as_unreadable(on_disk: &[u8]) -> bool {
    !on_disk.iter().all(u8::is_ascii_whitespace) && as_object(on_disk).is_none()
}

/// Before a save over `on_disk` (the file at `path` now, as read): copies a
/// file from a build before the stamp, or one that isn't a JSON object.
/// Each copy made is logged.
pub fn before_save(path: &Path, on_disk: &[u8]) -> Result<(), String> {
    if on_disk.iter().all(u8::is_ascii_whitespace) {
        return Ok(());
    }
    let Some(map) = as_object(on_disk) else {
        let copy = unreadable_copy(path);
        fs::write(&copy, on_disk).map_err(|e| msg::copy_not_written(&copy, e))?;
        native::log_markdown(&msg::backed_up(&copy));
        return Ok(());
    };
    if !map.contains_key(SAVED_BY) {
        let older = copy_path(path, OLDER);
        if !drops_a_field(&map, &older) {
            // Parsed as a JSON object above, so the text is UTF-8.
            replace_file(&older, &String::from_utf8_lossy(on_disk))?;
            native::log_markdown(&msg::backed_up(&older));
        }
    }
    Ok(())
}

/// Moves `own` to the version's next set-aside copy, then removes its
/// set-aside copies beyond the last [`KEEP_ASIDES`]. Returns where it went.
/// Nothing is removed when the move fails.
fn move_aside(path: &Path, own: &Path, version: &str, other: &str) -> Result<PathBuf, String> {
    let next = asides(path, version).first().map_or(1, |(n, _)| n + 1);
    let aside = path.with_file_name(format!(
        "{}{}.{next}.json",
        aside_prefix(version),
        file_safe(other)
    ));
    fs::rename(own, &aside).map_err(|e| msg::copy_not_written(&aside, e))?;
    for (_, old) in asides(path, version).into_iter().skip(KEEP_ASIDES) {
        remove_logged(&old);
    }
    Ok(aside)
}

/// `version`'s set-aside copies beside `settings`, newest (highest `n`)
/// first. Only files: a folder of that name is no copy.
fn asides(settings: &Path, version: &str) -> Vec<(u64, PathBuf)> {
    let Some(dir) = settings.parent() else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let prefix = aside_prefix(version);
    let mut found: Vec<(u64, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let n = aside_number(name.strip_prefix(&prefix)?)?;
            Some((n, e.path()))
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found
}

/// The `n` of `<other>.<n>.json`, the end of a set-aside copy's name.
fn aside_number(rest: &str) -> Option<u64> {
    let (_, n) = rest.strip_suffix(".json")?.rsplit_once('.')?;
    n.parse().ok()
}

/// The newest set-aside copy of any version beside `settings`.
fn newest_aside(settings: &Path) -> Option<PathBuf> {
    let dir = settings.parent()?;
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            e.file_name().to_str().is_some_and(|n| {
                n.starts_with("settings.")
                    && n.split_once(".before-")
                        .is_some_and(|(_, rest)| aside_number(rest).is_some())
            })
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max_by_key(|(time, _)| *time)
        .map(|(_, path)| path)
}

/// After a save of `written` (the file's text) by `version`: refreshes that
/// version's copy and trims the copies.
pub fn after_save(path: &Path, written: &str, version: &str) -> Result<(), String> {
    let copy = copy_path(path, &file_safe(version));
    replace_file(&copy, written)?;
    trim_copies(path, &copy);
    Ok(())
}

/// Whether the copy at `copy` has a top-level field `map` lacks.
fn drops_a_field(map: &Map<String, Value>, copy: &Path) -> bool {
    let Ok(text) = fs::read_to_string(copy) else {
        return false;
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(old)) => old.keys().any(|k| k != SAVED_BY && !map.contains_key(k)),
        _ => false,
    }
}

/// Characters a version may hold in a file name; anything else is `_`.
fn file_safe(version: &str) -> String {
    version
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._+-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// The version a copy's name says, when it has the shape this code writes:
/// `settings.<major>.<minor>.<patch>[-pre][+build].json`.
fn named_version(name: &str) -> Option<&str> {
    let version = name.strip_prefix("settings.")?.strip_suffix(".json")?;
    let (core, build) = version.split_once('+').unwrap_or((version, ""));
    let (core, pre) = core.split_once('-').unwrap_or((core, ""));
    let label = |s: &str| {
        s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    };
    let numbers: Vec<&str> = core.split('.').collect();
    let shaped = numbers.len() == 3
        && numbers
            .iter()
            .all(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        && label(pre)
        && label(build);
    shaped.then_some(version)
}

/// The version of the copy at `path` when this code wrote it: its name has
/// a version's shape and the stamp inside names that version.
fn written_copy(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let version = named_version(name)?;
    let text = fs::read_to_string(path).ok()?;
    let file = serde_json::from_str::<Value>(&text).ok()?;
    let saved_by = file.get(SAVED_BY)?.as_str()?;
    (file_safe(saved_by) == version).then(|| version.to_string())
}

/// Removes `version`'s set-aside copies but `spare`, logging each.
fn remove_asides(settings: &Path, version: &str, spare: Option<&Path>) {
    for (_, aside) in asides(settings, version) {
        if Some(aside.as_path()) != spare {
            remove_logged(&aside);
        }
    }
}

fn remove_logged(path: &Path) {
    match fs::remove_file(path) {
        Ok(()) => native::log_markdown(&msg::copy_removed(path)),
        Err(e) => native::log_markdown(&msg::copy_not_removed(path, e)),
    }
}

/// Keeps the newest [`KEEP`] version copies beside `settings`, each with
/// its set-aside copies; `just_made` and the newest set-aside copy of all
/// always stay. Each removal, or a failed
/// one, is logged.
fn trim_copies(settings: &Path, just_made: &Path) {
    let Some(dir) = settings.parent() else { return };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut copies: Vec<(std::time::SystemTime, PathBuf, String)> = entries
        .flatten()
        .filter(|e| e.path() != just_made)
        .filter_map(|e| {
            let version = written_copy(&e.path())?;
            Some((e.metadata().ok()?.modified().ok()?, e.path(), version))
        })
        .collect();
    copies.sort_by_key(|c| std::cmp::Reverse(c.0));
    let newest_aside = newest_aside(settings);
    for (_, old, version) in copies.into_iter().skip(KEEP - 1) {
        remove_logged(&old);
        remove_asides(settings, &version, newest_aside.as_deref());
    }
}

#[cfg(test)]
#[path = "settings_backup_tests.rs"]
mod tests;
