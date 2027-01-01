// messages/update.rs
// Activity-log lines of the in-app updater (`updater_manager.rs`): the check
// on a channel and the download and install of what it found (#237). Each
// function returns the line only; the caller still writes it to the log.

use std::fmt::Display;

/// The update folders earlier updates left in the temp folder, removed at
/// start (`update_leftovers.rs`, #1595).
pub fn leftovers_removed(
    removed: usize,
    failed: usize,
    temp: &std::path::Path,
    took: std::time::Duration,
) -> String {
    format!(
        "[update] removed {} earlier updates left in {} ({failed} could not be removed) in {} ms",
        native::utils::plural::counted(removed, "folder", "folders"),
        temp.display(),
        took.as_millis()
    )
}

/// One of those folders that could not be removed; the next start tries again.
pub fn leftover_not_removed(path: &std::path::Path, err: impl Display) -> String {
    format!(
        "[update] could not remove {} (Studio tries again at its next start): {err}",
        path.display()
    )
}

/// The temp folder could not be listed, so no update folder was looked at.
pub fn leftovers_unreadable(temp: &std::path::Path, err: impl Display) -> String {
    format!(
        "[update] could not list {} to remove earlier updates' folders: {err}",
        temp.display()
    )
}

/// An update check that could not read the channel's feed.
pub fn update_check_failed(channel: &str, err: impl Display) -> String {
    format!("[update] check on {channel} failed: {err}")
}

/// A finished update check: the versions when one was found.
pub fn update_check_result(channel: &str, found: Option<(&str, &str)>) -> String {
    match found {
        Some((current, new)) => {
            format!("[update] {channel} channel: {new} is available (running {current})")
        }
        None => format!("[update] {channel} channel: up to date"),
    }
}

/// A release older than the running one, refused so it can't roll the build
/// back (#2163). The check then says up to date.
pub fn older_update_refused(channel: &str, remote: impl Display, current: impl Display) -> String {
    format!("[update] {channel} channel: {remote} is older than the running {current}, not offered")
}

/// The download of `version` starting.
pub fn update_downloading(version: &str) -> String {
    format!("[update] downloading {version}")
}

/// The download failed.
pub fn update_download_failed(err: impl Display) -> String {
    format!("[update] download failed: {err}")
}

/// The download is whole and the installer is next.
pub const UPDATE_DOWNLOADED_INSTALLING: &str = "[update] downloaded, installing";

/// The install failed.
pub fn update_install_failed(err: impl Display) -> String {
    format!("[update] install failed: {err}")
}

/// Why an update isn't installed while `others` more windows of this Studio
/// are open.
pub fn other_windows_open(others: usize) -> String {
    use native::utils::plural::{counted, plural};
    format!(
        "{} of DoD Studio {} open too, and the installer would close {} without asking. Save your work there, close {}, then press Download & Install again",
        counted(others, "more window", "more windows"),
        plural(others, "is", "are"),
        plural(others, "it", "them"),
        plural(others, "it", "them"),
    )
}

/// The same, for the activity log.
pub fn other_windows_open_log(others: usize) -> String {
    format!(
        "[update] not installed: {} of this DoD Studio open",
        native::utils::plural::counted(others, "more window", "more windows")
    )
}

/// Studio's own path can't be read, so its other windows can't be told.
pub fn other_windows_unknown(err: impl Display) -> String {
    format!("[update] could not look for other windows of this DoD Studio: {err}")
}

/// The install failed after Studio's window was hidden for it, and the window
/// could not be shown again (#2080).
pub fn window_not_shown_again(err: impl Display) -> String {
    format!("[update] could not show Studio's window again: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_lines_match_their_original_inline_text() {
        assert_eq!(
            update_check_failed("stable", "timeout"),
            "[update] check on stable failed: timeout"
        );
        assert_eq!(
            update_check_result("dev", Some(("1.0.0", "1.1.0"))),
            "[update] dev channel: 1.1.0 is available (running 1.0.0)"
        );
        assert_eq!(
            update_check_result("dev", None),
            "[update] dev channel: up to date"
        );
        assert_eq!(
            older_update_refused("stable", "0.2.0", "0.2.1"),
            "[update] stable channel: 0.2.0 is older than the running 0.2.1, not offered"
        );
        assert_eq!(update_downloading("1.1.0"), "[update] downloading 1.1.0");
        assert_eq!(update_download_failed("x"), "[update] download failed: x");
        assert_eq!(update_install_failed("x"), "[update] install failed: x");
        assert_eq!(
            UPDATE_DOWNLOADED_INSTALLING,
            "[update] downloaded, installing"
        );
    }
}
