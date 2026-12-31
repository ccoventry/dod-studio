//! Errors of mapping frames to `viewdemo` time (`patch/viewdemo_clock.rs`).

use std::fmt::Display;

/// A source demo whose scan has no `viewdemo` times for its kills. Also shown
/// as why a batch can't jump to its clips, like `seek_route`'s.
pub fn no_demo_player_times(demo: impl Display) -> String {
    format!("the highlights of {demo} have no clip times yet (scan it again)")
}
