// messages/setting_values.rs
// Activity-log lines of the setting values view (`setting_values_cmd.rs`,
// #478).

use native::utils::plural::counted;
use std::fmt::Display;

/// The view was asked for.
pub const STARTED: &str = "[settings values] Listing every setting and where its value comes from";

/// The running game answered with `count` settings.
pub fn listed_live(count: usize, pid: u32, ms: u128) -> String {
    format!(
        "[settings values] Listed {} live from the game (pid {pid}) in {ms} ms",
        counted(count, "setting", "settings")
    )
}

/// The values came from the config files and Studio's lists; `why` says
/// why a running game didn't give them, empty when none runs.
pub fn listed_from_files(count: usize, why: impl Display, ms: u128) -> String {
    format!(
        "[settings values] Listed {} from the config files and Studio's lists in {ms} ms{why}",
        counted(count, "setting", "settings")
    )
}

/// Why a running game wasn't asked, for [`listed_from_files`].
pub fn not_asked(why: impl Display) -> String {
    format!(" (game running, not asked: {why})")
}

/// Why a running game that was asked gave no values, for
/// [`listed_from_files`].
pub fn no_answer(why: impl Display) -> String {
    format!(" (game running, asked, no values: {why})")
}

/// The running game is another install's.
pub const OTHER_INSTALL: &str = "it is another install's game";
/// No `hl.exe` is set in Configuration.
pub const NO_PATH: &str = "no hl.exe is set in Configuration";
/// Windows didn't say which install the game is.
pub const UNKNOWN_INSTALL: &str = "Windows didn't say which install it is";
/// No game serves the pipe.
pub const NOT_LISTENING: &str = "it was not started by Studio, or its hook DLL is older";
/// The game ran no frame on its own thread in time.
pub const BUSY: &str = "it ran no frame in time (a map loading?)";
/// Asking failed without a reason.
pub const UNKNOWN_ERROR: &str = "unknown error";

/// The view's work failed outright.
pub fn failed(err: impl Display) -> String {
    format!("Listing the setting values failed: {err}")
}
