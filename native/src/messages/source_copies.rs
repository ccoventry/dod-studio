//! Why the copies of source demos next to the game can't be made
//! (`patch/source_copies.rs`).

use std::fmt::Display;

/// A planned demo's size could not be read.
pub fn cant_read(path: impl Display, err: impl Display) -> String {
    format!("can't read {path}: {err}")
}

/// The game's drive can't hold the copies and the headroom.
pub fn drive_too_full(free_gb: f64, needed_gb: f64, headroom_gb: f64) -> String {
    format!(
        "the game's drive has {free_gb:.1} GB free, and copying the demos there needs {needed_gb:.1} GB plus {headroom_gb:.0} GB to spare"
    )
}

/// One demo could not be copied.
pub fn could_not_copy(from: impl Display, to: impl Display, err: impl Display) -> String {
    format!("could not copy {from} to {to}: {err}")
}
