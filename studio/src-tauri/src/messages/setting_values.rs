// messages/setting_values.rs
// Activity-log lines of the setting values view (`setting_values_cmd.rs`,
// #478).

use std::fmt::Display;

/// The view was asked for.
pub const STARTED: &str = "[settings values] Listing every setting and where its value comes from";

/// The running game answered with `count` settings.
pub fn listed_live(count: usize, pid: u32, ms: u128) -> String {
    format!("[settings values] Listed {count} setting(s) live from the game (pid {pid}) in {ms} ms")
}

/// The values came from the config files and Studio's lists; `why` says
/// why a running game didn't give them, empty when none runs.
pub fn listed_from_files(count: usize, why: impl Display, ms: u128) -> String {
    format!(
        "[settings values] Listed {count} setting(s) from the config files and Studio's lists in {ms} ms{why}"
    )
}

/// Why a running game didn't answer, for [`listed_from_files`].
pub fn not_live(why: impl Display) -> String {
    format!(" (game running, not asked live: {why})")
}

/// The view's work failed outright.
pub fn failed(err: impl Display) -> String {
    format!("Listing the setting values failed: {err}")
}
