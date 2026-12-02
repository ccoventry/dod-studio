//! The folders earlier in-app updates left in the temp folder (#1595).
//!
//! Tauri's updater plugin unpacks each update into
//! `<temp>/<app name>-<version>-updater-<random>` and keeps that folder on
//! purpose: the installer runs from it after DoD Studio has closed. Nothing
//! removes it afterwards, so every update left ~10 MB behind on a player's
//! PC. By the time Studio starts again the installer that used it is done,
//! so each start removes the ones there; one still locked (an installer
//! still exiting) is tried again at the next start.

use std::path::Path;
use std::time::Instant;

/// Whether `name` is one of the updater's folders for `app_name`.
fn is_update_folder(name: &str, app_name: &str) -> bool {
    name.strip_prefix(app_name)
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(|rest| rest.contains("-updater-"))
}

/// Removes every update folder of `app_name` in `temp`, and says how many
/// went and how many could not.
fn remove_in(temp: &Path, app_name: &str) -> (usize, usize) {
    let Ok(entries) = std::fs::read_dir(temp) else {
        return (0, 0);
    };
    let mut removed = 0;
    let mut failed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        if !is_dir || !is_update_folder(&name.to_string_lossy(), app_name) {
            continue;
        }
        match std::fs::remove_dir_all(entry.path()) {
            Ok(()) => removed += 1,
            Err(e) => {
                failed += 1;
                native::log_markdown(&crate::messages::update::leftover_not_removed(
                    &entry.path(),
                    e,
                ));
            }
        }
    }
    (removed, failed)
}

/// Removes the update folders earlier updates left, on a thread of its own.
pub fn clean_at_start(app_name: String) {
    std::thread::spawn(move || {
        let started = Instant::now();
        let temp = std::env::temp_dir();
        let (removed, failed) = remove_in(&temp, &app_name);
        if removed + failed > 0 {
            native::log_markdown(&crate::messages::update::leftovers_removed(
                removed,
                failed,
                &temp,
                started.elapsed(),
            ));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_apps_update_folders_match() {
        assert!(is_update_folder(
            "DoD Studio-0.2.1-updater-AbC123",
            "DoD Studio"
        ));
        assert!(is_update_folder(
            "DoD Studio-0.2.2-19-updater-x",
            "DoD Studio"
        ));
        assert!(!is_update_folder("DoD Studio-0.2.1", "DoD Studio"));
        assert!(!is_update_folder("Other App-1.0-updater-x", "DoD Studio"));
        assert!(!is_update_folder(
            "DoD Studio Beta-1.0-updater-x",
            "DoD Studio"
        ));
        assert!(!is_update_folder("playwright-artifacts-x", "DoD Studio"));
    }

    #[test]
    fn removes_the_update_folders_and_nothing_else() {
        let temp = crate::test_support::Scratch::new("update_leftovers");
        for name in [
            "DoD Studio-0.2.0-updater-a",
            "DoD Studio-0.2.1-updater-b",
            "DoD Studio-notes",
        ] {
            std::fs::create_dir_all(temp.join(name).join("inner")).unwrap();
        }
        // A file with the folder's name is left alone.
        std::fs::write(temp.join("DoD Studio-0.1-updater-file"), b"x").unwrap();
        assert_eq!(remove_in(&temp, "DoD Studio"), (2, 0));
        assert!(!temp.join("DoD Studio-0.2.0-updater-a").exists());
        assert!(temp.join("DoD Studio-notes").exists());
        assert!(temp.join("DoD Studio-0.1-updater-file").exists());
    }
}
