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
//! With nothing passed (a game started by hand, by a Studio from before
//! #1923, or by `game_probe.py --owner-data`) the folder is
//! `%APPDATA%\dod-studio`, as it always was; `game_probe.py` otherwise passes
//! a folder in its run's output (#2038).
//!
//! Each Studio keeps its own analyzer cache. A game whose Studio has gone,
//! or one started without `-dodstudio_pipe` (`game_probe.py`), asks
//! whichever Studio serves the plain pipe (`studio_pipe`), and that Studio
//! saves into its own folder: `streaks::after_asking` then analyses the demo
//! in the game.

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

/// The hook log's line for `resolution`. A refused value is named once, in
/// its own clause, so the source never also says nothing was passed.
fn describe(resolution: &Resolution) -> String {
    let none_passed = if resolution.refused.is_some() {
        String::new()
    } else {
        format!(", none passed in {DATA_DIR_ENV}")
    };
    let (folder, source) = match (&resolution.dir, resolution.passed) {
        (Some(dir), true) => (
            dir.display().to_string(),
            format!("passed by Studio in {DATA_DIR_ENV}"),
        ),
        (Some(dir), false) => (
            dir.display().to_string(),
            format!("%APPDATA%\\{APP_DIR_NAME}{none_passed}"),
        ),
        (None, _) => (
            "none".to_string(),
            format!("APPDATA is not set{none_passed}"),
        ),
    };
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
        assert_eq!(
            describe(&got),
            r"data folder: C:\Roaming\dod-studio (%APPDATA%\dod-studio); ignored DOD_STUDIO_DATA_DIR=dod-studio: not an absolute path"
        );
        assert_eq!(
            describe(&resolve(os("dod-studio"), None)),
            r"data folder: none (APPDATA is not set); ignored DOD_STUDIO_DATA_DIR=dod-studio: not an absolute path"
        );
    }

    /// Only a full path is taken: anything else would resolve against the
    /// game's working folder or the current drive.
    #[test]
    fn refused_values_fall_back_to_appdata() {
        for value in [
            "dod-studio",
            r"C:live",
            r"\live\dod-studio",
            r#""G:\live""#,
            r".\live",
        ] {
            let got = resolve(os(value), os(r"C:\Roaming"));
            assert_eq!(
                got.dir,
                Some(PathBuf::from(r"C:\Roaming\dod-studio")),
                "{value}"
            );
            assert_eq!(got.refused, Some(PathBuf::from(value)), "{value}");
        }
    }

    #[test]
    fn absolute_values_are_taken_as_given() {
        for value in [
            r"G:\live\dod-studio",
            r"G:\live dir é\dod-studio",
            r"G:\live\dod-studio\",
            r"\\server\share\dod-studio",
            "G:/live/dod-studio",
        ] {
            let got = resolve(os(value), os(r"C:\Roaming"));
            assert_eq!(got.dir, Some(PathBuf::from(value)), "{value}");
            assert!(got.passed, "{value}");
        }
        // A trailing separator still gives one separator before `logs`.
        let trailing = resolve(os(r"G:\live\dod-studio\"), None).dir.unwrap();
        assert_eq!(
            trailing.join("logs").as_os_str(),
            r"G:\live\dod-studio\logs"
        );
    }

    #[test]
    fn no_folder_without_a_passed_value_or_appdata() {
        assert_eq!(resolve(None, None).dir, None);
        assert_eq!(resolve(None, os("")).dir, None);
        assert_eq!(
            describe(&resolve(None, None)),
            "data folder: none (APPDATA is not set, none passed in DOD_STUDIO_DATA_DIR)"
        );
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
