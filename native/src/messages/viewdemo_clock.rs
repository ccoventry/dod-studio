//! Errors of mapping frames to `viewdemo` time (`patch/viewdemo_clock.rs`).

use std::fmt::Display;

/// A source demo whose scan has no `viewdemo` times for its kills.
pub fn no_demo_player_times(demo: impl Display) -> String {
    format!("{demo} has no demo-player times for its kills (scan it again)")
}
