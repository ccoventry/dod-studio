// messages/sound_export.rs
// Whether a batch's takes record sound (`game_config::sound_export`, #2300):
// the one activity-log line each batch writes. Each function returns the text
// only.

use std::fmt::Display;

/// Where a value came from, for a value Initial Commands state.
pub const INITIAL_COMMANDS: &str = "Initial Commands";

/// Where a value came from, for a config the game runs.
pub fn config_line(file: impl Display, line: usize) -> String {
    format!("`{file}` line {line}")
}

/// Nothing stated a value, so Studio sent its own.
pub fn on_by_studio(cvar: &str, value: &str) -> String {
    format!(
        "🔊 **Sound**: on. Nothing in Initial Commands or the game's configs sets `{cvar}`, so Studio sends `{cvar} {value}` and each take gets its `sound.wav`."
    )
}

/// The user's own value turns sound export on.
pub fn on_as_stated(cvar: &str, value: &str, source: impl Display) -> String {
    format!("🔊 **Sound**: on, from `{cvar} {value}` in {source}.")
}

/// The user's own value turns sound export off, and Studio keeps it.
pub fn off(cvar: &str, value: &str, source: impl Display) -> String {
    format!(
        "⚠️ **No sound in this batch's takes**: `{cvar} {value}` in {source} turns HLAE's sound \
         export off, so no take gets a `sound.wav`, and Render Studio lists only takes with \
         sound. Studio keeps the value as set. To record sound, remove that line or set it to 1."
    )
}
