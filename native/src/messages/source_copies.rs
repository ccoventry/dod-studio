//! Why the copies of source demos next to the game can't be made
//! (`patch/source_copies.rs`), and the batch's demos there removed again
//! before its game started (`patch/prepared_demos.rs`).

use crate::utils::plural::counted;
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

/// A batch ended before its game started, and the demos it had written into
/// the game's folder went with it.
pub fn unplayed_demos_removed(count: usize) -> String {
    format!(
        "🧹 **Batch ended before the game started** — removed {} it had written into the game folder",
        counted(count, "demo", "demos")
    )
}
