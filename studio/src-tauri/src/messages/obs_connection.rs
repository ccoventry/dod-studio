//! Why Studio couldn't connect to OBS when it is asked to check
//! (`obs_manager.rs`).

use std::fmt::Display;

pub fn not_reachable(host: impl Display, port: u16) -> String {
    format!(
        "OBS is running, but dod-studio can't reach it at {host}:{port}. Check Tools -> WebSocket Server Settings is enabled and the port matches."
    )
}

pub const NOT_RUNNING: &str =
    "OBS isn't running. Launch it (or use Launch OBS above), then try again.";
