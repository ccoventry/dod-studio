//! A copy of `settings.json` the first time another version saves it (#1580):
//! `settings.<version that wrote it>.json` beside it, so a downgrade, or an
//! older build from before [`crate::settings_keep`], can be undone by hand.
//! Each save stamps the file with the version that wrote it; a file without
//! the stamp was written by a build from before this, and its copy is
//! `settings.older.json`.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// The field naming the version that last saved the file.
pub const SAVED_BY: &str = "saved_by_version";

/// The name a file without [`SAVED_BY`] is copied under.
const OLDER: &str = "older";

/// How many copies stay; the oldest beyond this are removed.
const KEEP: usize = 3;

/// This build's version, as the release workflows set it in Cargo.toml.
pub fn this_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Stamps `out` (the file about to be written) with `version`.
pub fn stamp(out: &mut Value, version: &str) {
    if let Some(map) = out.as_object_mut() {
        map.insert(SAVED_BY.to_string(), Value::String(version.to_string()));
    }
}

/// Copies the file at `path` before `version` first writes over another
/// version's file, and trims the copies to [`KEEP`]. The copy's path when
/// one was made. Nothing when the file is absent, unreadable as JSON, or
/// already this version's.
pub fn before_save(path: &Path, version: &str) -> std::io::Result<Option<PathBuf>> {
    let Ok(text) = fs::read_to_string(path) else {
        return Ok(None);
    };
    let Ok(Value::Object(on_disk)) = serde_json::from_str::<Value>(&text) else {
        return Ok(None);
    };
    let wrote_it = on_disk
        .get(SAVED_BY)
        .and_then(Value::as_str)
        .unwrap_or(OLDER);
    if wrote_it == version {
        return Ok(None);
    }
    let copy = path.with_file_name(format!("settings.{}.json", file_safe(wrote_it)));
    fs::write(&copy, text)?;
    trim_copies(path, &copy);
    Ok(Some(copy))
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

/// Whether `name` is one of the copies: `settings.<digit...>.json` or
/// [`OLDER`]'s, never `settings.json` or another file.
fn is_copy(name: &str) -> bool {
    name.strip_prefix("settings.")
        .and_then(|rest| rest.strip_suffix(".json"))
        .is_some_and(|v| v == OLDER || v.starts_with(|c: char| c.is_ascii_digit()))
}

/// Keeps the newest [`KEEP`] copies beside `settings`; `just_made` always
/// stays.
fn trim_copies(settings: &Path, just_made: &Path) {
    let Some(dir) = settings.parent() else { return };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut copies: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(is_copy))
        .filter(|e| e.path() != just_made)
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    copies.sort_by_key(|c| std::cmp::Reverse(c.0));
    for (_, old) in copies.into_iter().skip(KEEP - 1) {
        let _ = fs::remove_file(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    fn write_settings(dir: &Path, version: Option<&str>) -> PathBuf {
        let path = dir.join("settings.json");
        let mut v = serde_json::json!({ "language": "en" });
        if let Some(version) = version {
            stamp(&mut v, version);
        }
        fs::write(&path, v.to_string()).unwrap();
        path
    }

    #[test]
    fn another_versions_file_is_copied_once_under_its_version() {
        let dir = Scratch::new("settings_backup_once");
        let path = write_settings(dir.path(), Some("0.2.2"));
        let copy = before_save(&path, "0.2.0").unwrap().expect("a copy");
        assert_eq!(copy, dir.path().join("settings.0.2.2.json"));
        assert_eq!(
            fs::read_to_string(&copy).unwrap(),
            fs::read_to_string(&path).unwrap()
        );
        // Once this version has saved, no more copies.
        write_settings(dir.path(), Some("0.2.0"));
        assert_eq!(before_save(&path, "0.2.0").unwrap(), None);
    }

    #[test]
    fn a_file_from_before_the_stamp_is_copied_as_older() {
        let dir = Scratch::new("settings_backup_older");
        let path = write_settings(dir.path(), None);
        let copy = before_save(&path, "0.2.2").unwrap().expect("a copy");
        assert_eq!(copy, dir.path().join("settings.older.json"));
    }

    #[test]
    fn no_file_or_a_broken_one_makes_no_copy() {
        let dir = Scratch::new("settings_backup_none");
        let path = dir.path().join("settings.json");
        assert_eq!(before_save(&path, "0.2.2").unwrap(), None);
        fs::write(&path, "not json").unwrap();
        assert_eq!(before_save(&path, "0.2.2").unwrap(), None);
    }

    #[test]
    fn only_the_newest_copies_stay_and_other_files_are_left_alone() {
        let dir = Scratch::new("settings_backup_trim");
        let other = dir.path().join("settings.notes.json");
        fs::write(&other, "{}").unwrap();
        let path = dir.path().join("settings.json");
        for v in ["0.1.0", "0.1.1", "0.1.2", "0.1.3", "0.1.4"] {
            write_settings(dir.path(), Some(v));
            before_save(&path, "9.9.9").unwrap();
            // Distinct modified times on file systems with coarse clocks.
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let mut left: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "settings.0.1.2.json",
                "settings.0.1.3.json",
                "settings.0.1.4.json",
                "settings.json",
                "settings.notes.json"
            ]
        );
    }

    #[test]
    fn a_version_is_made_safe_for_a_file_name() {
        assert_eq!(file_safe("0.2.1-18+h3"), "0.2.1-18+h3");
        assert_eq!(file_safe("a/b:c"), "a_b_c");
    }
}
