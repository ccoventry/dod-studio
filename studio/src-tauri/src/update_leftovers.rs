//! The folders earlier in-app updates left in the temp folder (#1595).
//!
//! Tauri's updater plugin unpacks each update into
//! `<temp>/<app name>-<version>-updater-<random>` and keeps that folder on
//! purpose: the installer runs from it after DoD Studio has closed. Nothing
//! removes it afterwards, so every update left ~10 MB behind on a player's
//! PC. Each start removes the ones there, except a folder changed in the last
//! few minutes: another copy of Studio may have just written its installer
//! there and not started it yet, and an installer still exiting after the
//! relaunch holds its files. Those go at a later start.
//!
//! The folder name comes from `make_temp_dir` in `tauri-plugin-updater`
//! (`{app name}-{version}-updater-<random>`, read in 2.14.1 for #1625): a
//! plugin bump rechecks it. If a later version keeps a downloaded update on
//! disk under that name for a later install, this would delete it. Both
//! installer kinds (NSIS `.exe`, and `.msi` run by `msiexec`) go through that
//! function in 2.14.1; whether a delete can succeed in the middle of an MSI
//! install is not checked, and `IN_USE_WINDOW` is what covers it.

use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

/// The names DoD Studio's updates have used: today's, and the one before the
/// rename to DoD Studio (#258), whose folders would otherwise stay for good.
const OLD_APP_NAMES: &[&str] = &["DoD Tools Studio"];

/// A folder changed this recently may belong to an update still under way.
const IN_USE_WINDOW: Duration = Duration::from_secs(10 * 60);

/// What one sweep did.
#[derive(Debug, Default, PartialEq)]
struct Sweep {
    removed: usize,
    failed: usize,
    /// Changed within IN_USE_WINDOW, left for a later start.
    recent: usize,
}

/// Whether `name` is one of the updater's folders for `app_name`.
fn is_update_folder(name: &str, app_name: &str) -> bool {
    name.strip_prefix(app_name)
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(|rest| rest.contains("-updater-"))
}

/// Removes every update folder of `app_names` in `temp` changed before
/// `cutoff`.
fn remove_in(temp: &Path, app_names: &[&str], cutoff: SystemTime) -> Sweep {
    let mut sweep = Sweep::default();
    let entries = match std::fs::read_dir(temp) {
        Ok(entries) => entries,
        Err(e) => {
            native::log_markdown(&crate::messages::update::leftovers_unreadable(temp, e));
            return sweep;
        }
    };
    // An entry that can't be read is skipped: it is checked again next start.
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        if !is_dir || !app_names.iter().any(|app| is_update_folder(&name, app)) {
            continue;
        }
        let changed = entry.metadata().and_then(|m| m.modified());
        if changed.is_ok_and(|t| t > cutoff) {
            sweep.recent += 1;
            continue;
        }
        match std::fs::remove_dir_all(entry.path()) {
            Ok(()) => sweep.removed += 1,
            Err(e) => {
                sweep.failed += 1;
                native::log_markdown(&crate::messages::update::leftover_not_removed(
                    &entry.path(),
                    e,
                ));
            }
        }
    }
    sweep
}

/// Removes the update folders earlier updates left, on a thread of its own.
pub fn clean_at_start(app_name: String) {
    std::thread::spawn(move || {
        let started = Instant::now();
        let temp = std::env::temp_dir();
        let mut names = vec![app_name.as_str()];
        names.extend(OLD_APP_NAMES.iter().filter(|n| **n != app_name));
        let cutoff = SystemTime::now()
            .checked_sub(IN_USE_WINDOW)
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let sweep = remove_in(&temp, &names, cutoff);
        if sweep.removed + sweep.failed > 0 {
            native::log_markdown(&crate::messages::update::leftovers_removed(
                sweep.removed,
                sweep.failed,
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
            "DoD Tools Studio-0.1.9-updater-b",
            "DoD Studio-notes",
        ] {
            std::fs::create_dir_all(temp.join(name).join("inner")).unwrap();
        }
        // A file with the folder's name is left alone.
        std::fs::write(temp.join("DoD Studio-0.1-updater-file"), b"x").unwrap();
        let sweep = remove_in(
            &temp,
            &["DoD Studio", "DoD Tools Studio"],
            SystemTime::now(),
        );
        assert_eq!(
            sweep,
            Sweep {
                removed: 2,
                failed: 0,
                recent: 0
            }
        );
        assert!(!temp.join("DoD Studio-0.2.0-updater-a").exists());
        assert!(!temp.join("DoD Tools Studio-0.1.9-updater-b").exists());
        assert!(temp.join("DoD Studio-notes").exists());
        assert!(temp.join("DoD Studio-0.1-updater-file").exists());
    }

    /// Another copy of Studio may have just written its installer there.
    #[test]
    fn a_folder_changed_recently_is_left_for_a_later_start() {
        let temp = crate::test_support::Scratch::new("update_leftovers_recent");
        std::fs::create_dir_all(temp.join("DoD Studio-0.2.3-updater-c")).unwrap();
        let an_hour_ago = SystemTime::now() - Duration::from_secs(3600);
        let sweep = remove_in(&temp, &["DoD Studio"], an_hour_ago);
        assert_eq!(
            sweep,
            Sweep {
                removed: 0,
                failed: 0,
                recent: 1
            }
        );
        assert!(temp.join("DoD Studio-0.2.3-updater-c").exists());
    }
}
