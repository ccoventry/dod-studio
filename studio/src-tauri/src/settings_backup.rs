//! Copies of `settings.json` beside it (#1580), so a downgrade can be undone
//! by hand:
//!
//! - `settings.<version>.json`: the file as this version last saved it,
//!   refreshed on each save. An older build that drops what it doesn't know
//!   damages only `settings.json`: this copy is never replaced by one that
//!   lacks a field it has.
//! - `settings.older.json`: the file a build from before the stamp wrote,
//!   copied before this build first saves over it (same rule).
//! - `settings.unreadable.json`: a file that isn't a JSON object, copied
//!   before a save replaces it.
//!
//! Each save stamps the file with the version that wrote it. The three
//! newest version copies stay; the oldest are removed and logged. A name
//! that isn't one of these (a copy someone made by hand) is never touched.
//! The copies hold everything the settings do, the OBS password included.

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

/// How many version copies stay.
const KEEP: usize = 3;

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

/// Before a save replaces `on_disk` (the file at `path` now): copies a file
/// from a build before the stamp, or one that isn't a JSON object. A
/// stamped file is covered by its version's own copy. The copy's path when
/// one was made.
pub fn before_save(path: &Path, on_disk: &str) -> Result<Option<PathBuf>, String> {
    if on_disk.trim().is_empty() {
        return Ok(None);
    }
    let copy = match serde_json::from_str::<Value>(on_disk) {
        Ok(Value::Object(map)) if map.contains_key(SAVED_BY) => return Ok(None),
        Ok(Value::Object(map)) => {
            let copy = copy_path(path, OLDER);
            if drops_a_field(&map, &copy) {
                return Ok(None);
            }
            copy
        }
        _ => copy_path(path, UNREADABLE),
    };
    replace_file(&copy, on_disk)?;
    Ok(Some(copy))
}

/// After a save of `written` (the file's text, `out` its JSON) by
/// `version`: refreshes that version's copy, unless the copy has a field
/// the file lost (an older build dropped it), and trims the copies. False
/// when the copy was kept as it was for that reason.
pub fn after_save(path: &Path, out: &Value, written: &str, version: &str) -> Result<bool, String> {
    let copy = copy_path(path, &file_safe(version));
    let refreshed = match out.as_object() {
        Some(map) if drops_a_field(map, &copy) => false,
        _ => {
            replace_file(&copy, written)?;
            true
        }
    };
    trim_copies(path, &copy);
    Ok(refreshed)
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

/// Whether `name` is a version copy this code writes:
/// `settings.<major>.<minor>.<patch>[-pre][+build].json`.
fn is_version_copy(name: &str) -> bool {
    let Some(version) = name
        .strip_prefix("settings.")
        .and_then(|rest| rest.strip_suffix(".json"))
    else {
        return false;
    };
    let (core, build) = version.split_once('+').unwrap_or((version, ""));
    let (core, pre) = core.split_once('-').unwrap_or((core, ""));
    let label = |s: &str| {
        s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    };
    let numbers: Vec<&str> = core.split('.').collect();
    numbers.len() == 3
        && numbers
            .iter()
            .all(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        && label(pre)
        && label(build)
}

/// Keeps the newest [`KEEP`] version copies beside `settings`; `just_made`
/// always stays. Each removal, or a failed one, is logged.
fn trim_copies(settings: &Path, just_made: &Path) {
    let Some(dir) = settings.parent() else { return };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut copies: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(is_version_copy))
        .filter(|e| e.path() != just_made)
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    copies.sort_by_key(|c| std::cmp::Reverse(c.0));
    for (_, old) in copies.into_iter().skip(KEEP - 1) {
        match fs::remove_file(&old) {
            Ok(()) => native::log_markdown(&msg::copy_removed(&old)),
            Err(e) => native::log_markdown(&msg::copy_not_removed(&old, e)),
        }
    }
}

#[cfg(test)]
#[path = "settings_backup_tests.rs"]
mod tests;
