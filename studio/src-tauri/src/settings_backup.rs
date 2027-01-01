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
//! - `settings.<version>.before-reset.<n>.json`: the user's settings from
//!   before Studio started with no settings file it could read, and so on a
//!   new install's settings (#1820), which the first save would put over this
//!   version's copy too. That copy, or the newest version's when this one has
//!   none yet; and the file itself when it is whole again by that save and not
//!   the same. The first two of them and the newest two stay: the first reset
//!   can leave two, which hold the user's settings when more resets follow.
//! - `settings.older.json`: the file a build from before the stamp wrote,
//!   copied before this build first saves over it. Never replaced by a
//!   later such file that lacks a field it has, so it stays the first one.
//! - `settings.unreadable.json`: a file that isn't a JSON object, copied
//!   before a save replaces it.
//!
//! Each save stamps the file with the version that wrote it. The three
//! newest version copies stay (with their set-aside copies); the oldest
//! are removed and logged, with their set-aside copies except the newest
//! set-aside copy of all and each version's first two from a reset, which
//! always stay. Only a copy whose name and stamp agree is ever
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
/// What a copy kept from a reset is named for, where another version's name
/// goes.
const RESET: &str = "reset";

/// How many version copies stay.
const KEEP: usize = 3;
/// How many set-aside copies stay per version.
const KEEP_ASIDES: usize = 3;
/// How many copies kept from resets stay per version, of the first and of the
/// newest ones.
const KEEP_RESETS: usize = 2;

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
        move_aside(path, &own, version, saved_by.unwrap_or(OLDER))?;
    }
    Ok(())
}

/// The copy beside `path` that holds the user's settings when the file can't
/// be read: `version`'s, else the newest version's.
pub fn last_good_copy(path: &Path, version: &str) -> Result<Option<PathBuf>, String> {
    let own = copy_path(path, &file_safe(version));
    match own.try_exists() {
        Ok(true) => Ok(Some(own)),
        Ok(false) => Ok(version_copies(path).into_iter().next().map(|c| c.path)),
        Err(e) => Err(msg::copy_not_read(&own, e)),
    }
}

/// Before `version` saves the settings that stand in for a file it couldn't
/// read: keeps the user's own from that save, each set of settings once.
/// `on_disk` is the file now, when it isn't what this Studio saved itself. An
/// error means this version's copy is still in the way, and this save must not
/// refresh it.
pub fn keep_from_reset(path: &Path, on_disk: &[u8], version: &str) -> Result<(), String> {
    let copy_kept = last_good_copy(path, version).and_then(|good| match good {
        Some(good) => keep_last_good(path, &good, version),
        None => Ok(()),
    });
    if as_object(on_disk).is_some() && !keep_again_if_held(path, on_disk, version) {
        let aside = next_aside(path, version, RESET);
        // An object, so the text is UTF-8. A failure is no reason to hold
        // back the refresh of this version's copy.
        native::log_markdown(
            &match replace_file(&aside, &String::from_utf8_lossy(on_disk)) {
                Ok(()) => msg::file_kept_from_reset(&aside),
                Err(e) => msg::backup_failed(e),
            },
        );
    }
    let kept = asides(path, version, Aside::Reset);
    let between = kept.len().saturating_sub(2 * KEEP_RESETS);
    for (_, old) in kept.into_iter().skip(KEEP_RESETS).take(between) {
        remove_logged(&old);
    }
    copy_kept
}

/// Keeps `good` ([`last_good_copy`]) as a copy of `version`'s from a reset.
fn keep_last_good(path: &Path, good: &Path, version: &str) -> Result<(), String> {
    let text = fs::read(good).map_err(|e| msg::copy_not_read(good, e))?;
    if keep_again_if_held(path, &text, version) {
        return Ok(());
    }
    let aside = next_aside(path, version, RESET);
    // The newest version's copy stays where it is, for that version. This
    // one's is copied too when a program that reads it stops the move.
    let moved = good == copy_path(path, &file_safe(version)) && fs::rename(good, &aside).is_ok();
    if !moved {
        fs::write(&aside, &text).map_err(|e| {
            // A full disk leaves part of it, which would be kept as a copy.
            let _ = fs::remove_file(&aside);
            msg::copy_not_written(&aside, e)
        })?;
    }
    native::log_markdown(&msg::copy_kept_from_reset(&aside));
    Ok(())
}

/// True when a copy `version` kept from a reset holds the settings in `text`:
/// one more would push out an older one that holds others. One between the
/// first and the newest is renamed to be the newest: it was in use again (put
/// back by hand), and is the next to go otherwise.
fn keep_again_if_held(path: &Path, text: &[u8], version: &str) -> bool {
    let Some(settings) = as_object(text) else {
        return false;
    };
    let kept = asides(path, version, Aside::Reset);
    let holds =
        |copy: &Path| fs::read(copy).is_ok_and(|b| as_object(&b).as_ref() == Some(&settings));
    let Some(at) = kept.iter().position(|(_, copy)| holds(copy)) else {
        return false;
    };
    if at > 0 && at + KEEP_RESETS < kept.len() {
        let (old, newest) = (&kept[at].1, next_aside(path, version, RESET));
        if let Err(e) = fs::rename(old, &newest) {
            // Kept as a copy of its own instead.
            native::log_markdown(&msg::backup_failed(msg::copy_not_written(&newest, e)));
            return false;
        }
        native::log_markdown(&msg::copy_kept_from_reset(&newest));
    }
    true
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

/// Where `version`'s next set-aside copy goes, named for `other`.
fn next_aside(path: &Path, version: &str, other: &str) -> PathBuf {
    let next = asides(path, version, Aside::Any)
        .first()
        .map_or(1, |(n, _)| n + 1);
    path.with_file_name(format!(
        "{}{}.{next}.json",
        aside_prefix(version),
        file_safe(other)
    ))
}

/// Moves `own` to the version's next set-aside copy, then removes its
/// set-aside copies beyond the last [`KEEP_ASIDES`]. Nothing is removed
/// when the move fails.
fn move_aside(path: &Path, own: &Path, version: &str, other: &str) -> Result<(), String> {
    let aside = next_aside(path, version, other);
    fs::rename(own, &aside).map_err(|e| msg::copy_not_written(&aside, e))?;
    native::log_markdown(&msg::copy_set_aside(&aside));
    for (_, old) in asides(path, version, Aside::OtherVersion)
        .into_iter()
        .skip(KEEP_ASIDES)
    {
        remove_logged(&old);
    }
    Ok(())
}

/// Which set-aside copies [`asides`] lists.
#[derive(Clone, Copy, PartialEq)]
enum Aside {
    Any,
    /// Set aside after another version saved the file.
    OtherVersion,
    /// Kept from a reset.
    Reset,
}

/// `version`'s set-aside copies of a kind beside `settings`, newest (highest
/// `n`) first. Only files: a folder of that name is no copy.
fn asides(settings: &Path, version: &str, kind: Aside) -> Vec<(u64, PathBuf)> {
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
            let rest = name.strip_prefix(&prefix)?;
            let n = aside_number(rest)?;
            let is_reset = rest.strip_prefix(RESET).is_some_and(|r| r.starts_with('.'));
            let wanted = kind == Aside::Any || is_reset == (kind == Aside::Reset);
            wanted.then(|| (n, e.path()))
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

/// Removes `version`'s set-aside copies but `spare` and the first ones kept
/// from a reset, logging each.
fn remove_asides(settings: &Path, version: &str, spare: Option<&Path>) {
    let resets = asides(settings, version, Aside::Reset);
    let first = &resets[resets.len().saturating_sub(KEEP_RESETS)..];
    for aside in asides(settings, version, Aside::Any) {
        if !first.contains(&aside) && Some(aside.1.as_path()) != spare {
            remove_logged(&aside.1);
        }
    }
}

fn remove_logged(path: &Path) {
    match fs::remove_file(path) {
        Ok(()) => native::log_markdown(&msg::copy_removed(path)),
        Err(e) => native::log_markdown(&msg::copy_not_removed(path, e)),
    }
}

/// A version copy this code wrote.
struct VersionCopy {
    saved_at: std::time::SystemTime,
    path: PathBuf,
    version: String,
}

/// The version copies beside `settings`, newest first.
fn version_copies(settings: &Path) -> Vec<VersionCopy> {
    let Some(Ok(entries)) = settings.parent().map(fs::read_dir) else {
        return Vec::new();
    };
    let mut copies: Vec<VersionCopy> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            Some(VersionCopy {
                version: written_copy(&path)?,
                saved_at: e.metadata().ok()?.modified().ok()?,
                path,
            })
        })
        .collect();
    copies.sort_by_key(|c| std::cmp::Reverse(c.saved_at));
    copies
}

/// Keeps the newest [`KEEP`] version copies beside `settings`, each with
/// its set-aside copies; `just_made`, the newest set-aside copy of all and
/// each version's first two from a reset always stay. Each removal, or a failed
/// one, is logged.
fn trim_copies(settings: &Path, just_made: &Path) {
    let newest_aside = newest_aside(settings);
    let others = version_copies(settings)
        .into_iter()
        .filter(|c| c.path != just_made);
    for old in others.skip(KEEP - 1) {
        remove_logged(&old.path);
        remove_asides(settings, &old.version, newest_aside.as_deref());
    }
}

#[cfg(test)]
#[path = "settings_backup_tests.rs"]
mod tests;
