//! Errors of opening and parsing a demo file for analysis or highlight
//! patching (`lib.rs`, `patch/highlevel.rs`).

use std::fmt::Display;

/// The analysis could not open the demo file.
pub fn analysis_could_not_open(path: impl Display, err: impl Display) -> String {
    format!("Could not open {path}: {err}")
}

/// The analysis could not read the demo file.
pub fn analysis_could_not_read(path: impl Display, err: impl Display) -> String {
    format!("Could not read {path}: {err}")
}

/// The highlight patcher could not parse the demo.
pub fn highlight_demo_not_parsed(err: impl Display) -> String {
    format!("Could not parse demo file: {err}")
}

/// The demo's directory has no Playback entry to patch.
pub fn no_playback_entry() -> String {
    "Could not find Playback entry in demo directory".to_string()
}
