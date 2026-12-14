//! The folder the hook shares with Studio: Studio's `settings.json`, the
//! analyzer cache, the players table, the window layout, the Demos tab's
//! state, frame times and, unless `DOD_STUDIO_LOG_DIR` names another, the
//! hook log (#1923).
//!
//! Studio passes its own app data folder in [`DATA_DIR_ENV`] on every launch
//! (`native`'s `PatcherConfig::build_hlae_process`), so a game started by a
//! throwaway test Studio (`tools/agent-kit/studio_live`) uses that Studio's
//! folder rather than the user's. HLAE starts `hl.exe` with its own
//! environment, so the variable reaches the game the way `SteamAppId` does.
//! With nothing passed (a game started by hand, by `game_probe.py`, or by a
//! Studio from before #1923) the folder is `%APPDATA%\dod-studio`, as it
//! always was.

use std::ffi::OsString;
use std::path::PathBuf;

/// The environment variable Studio passes its data folder in. Mirrored in
/// `native::shared::paths::HOOK_DATA_DIR_ENV`; a test there checks they agree.
pub const DATA_DIR_ENV: &str = "DOD_STUDIO_DATA_DIR";

/// The app's folder under `%APPDATA%` (`native::shared::paths::APPDATA_DIR_NAME`).
const APP_DIR_NAME: &str = "dod-studio";

/// Where the data folder came from, and a passed value that was not used.
#[derive(Debug, PartialEq, Eq)]
struct Resolution {
    /// The folder; `None` when nothing was passed and `APPDATA` is unset.
    dir: Option<PathBuf>,
    /// Whether `dir` is the folder Studio passed.
    passed: bool,
    /// A passed value left unused because it is not an absolute path: a
    /// relative one would land under the game's working folder.
    refused: Option<PathBuf>,
}

/// The data folder: the one Studio passed, else `%APPDATA%\dod-studio`.
/// `None` when neither is set. Reads the environment on every call, which
/// costs nothing next to the file access every caller makes after it.
pub(crate) fn data_dir() -> Option<PathBuf> {
    resolve_from_environment().dir
}

/// Writes the data folder in use, and where it came from, to the hook log.
/// Called once at start-up.
pub(crate) fn report_in_use() {
    let line = describe(&resolve_from_environment());
    unsafe { crate::debug::report(&line) };
}

fn resolve_from_environment() -> Resolution {
    resolve(std::env::var_os(DATA_DIR_ENV), std::env::var_os("APPDATA"))
}

/// The data folder from Studio's `passed` value and `appdata` (`%APPDATA%`).
/// An empty value counts as unset.
fn resolve(passed: Option<OsString>, appdata: Option<OsString>) -> Resolution {
    let passed = passed.filter(|value| !value.is_empty()).map(PathBuf::from);
    let refused = match passed {
        Some(dir) if dir.is_absolute() => {
            return Resolution {
                dir: Some(dir),
                passed: true,
                refused: None,
            };
        }
        other => other,
    };
    let dir = appdata
        .filter(|value| !value.is_empty())
        .map(|value| PathBuf::from(value).join(APP_DIR_NAME));
    Resolution {
        dir,
        passed: false,
        refused,
    }
}

/// The hook log's line for `resolution`.
fn describe(resolution: &Resolution) -> String {
    let source = if resolution.passed {
        format!("passed by Studio in {DATA_DIR_ENV}")
    } else {
        format!("%APPDATA%\\{APP_DIR_NAME}, none passed in {DATA_DIR_ENV}")
    };
    let folder = resolution.dir.as_ref().map_or_else(
        || "none (APPDATA is not set)".to_string(),
        |dir| dir.display().to_string(),
    );
    let refused = resolution
        .refused
        .as_ref()
        .map_or_else(String::new, |value| {
            format!(
                "; ignored {DATA_DIR_ENV}={}: not an absolute path",
                value.display()
            )
        });
    format!("data folder: {folder} ({source}){refused}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(value: &str) -> Option<OsString> {
        Some(OsString::from(value))
    }

    #[test]
    fn the_folder_studio_passes_wins_over_appdata() {
        let got = resolve(
            os(r"G:\tests\live\dod-studio"),
            os(r"C:\Users\x\AppData\Roaming"),
        );
        assert_eq!(got.dir, Some(PathBuf::from(r"G:\tests\live\dod-studio")));
        assert!(got.passed);
        assert_eq!(got.refused, None);
    }

    #[test]
    fn with_nothing_passed_the_folder_is_appdata_dod_studio() {
        let got = resolve(None, os(r"C:\Users\x\AppData\Roaming"));
        assert_eq!(
            got.dir,
            Some(PathBuf::from(r"C:\Users\x\AppData\Roaming\dod-studio"))
        );
        assert!(!got.passed);
    }

    #[test]
    fn an_empty_passed_value_counts_as_none() {
        let got = resolve(os(""), os(r"C:\Roaming"));
        assert_eq!(got.dir, Some(PathBuf::from(r"C:\Roaming\dod-studio")));
        assert!(!got.passed);
        assert_eq!(got.refused, None);
    }

    #[test]
    fn a_relative_passed_value_is_refused_for_appdata() {
        let got = resolve(os(r"dod-studio"), os(r"C:\Roaming"));
        assert_eq!(got.dir, Some(PathBuf::from(r"C:\Roaming\dod-studio")));
        assert_eq!(got.refused, Some(PathBuf::from("dod-studio")));
        assert!(describe(&got).contains("ignored DOD_STUDIO_DATA_DIR=dod-studio"));
    }

    #[test]
    fn no_folder_without_a_passed_value_or_appdata() {
        assert_eq!(resolve(None, None).dir, None);
        assert_eq!(resolve(None, os("")).dir, None);
    }

    #[test]
    fn the_log_line_names_the_folder_and_where_it_came_from() {
        let passed = describe(&resolve(os(r"G:\live\dod-studio"), os(r"C:\Roaming")));
        assert_eq!(
            passed,
            r"data folder: G:\live\dod-studio (passed by Studio in DOD_STUDIO_DATA_DIR)"
        );
        let fallback = describe(&resolve(None, os(r"C:\Roaming")));
        assert_eq!(
            fallback,
            r"data folder: C:\Roaming\dod-studio (%APPDATA%\dod-studio, none passed in DOD_STUDIO_DATA_DIR)"
        );
    }
}
