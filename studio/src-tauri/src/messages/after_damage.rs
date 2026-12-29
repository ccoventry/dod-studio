//! Activity-log lines of the look for highlights after a demo's damage
//! (#2299): `after_damage_cmd.rs`.

use native::utils::plural::counted;
use std::fmt::Display;

pub fn started(path: impl Display) -> String {
    format!(
        "[repair] looking for highlights after the damage in {path} (a repair in memory, nothing is written)"
    )
}

pub fn found(path: impl Display, highlights: usize, took: &str) -> String {
    format!(
        "[repair] {path}: Repair would bring back {} after the damage, found in {took}",
        counted(highlights, "highlight", "highlights")
    )
}

/// Repair has no gap to cut out, nothing reads after the break, or the
/// repaired copy failed its checks.
pub fn unreadable(path: impl Display, took: &str) -> String {
    format!("[repair] {path}: nothing after the damage can be read, tried in {took}")
}

pub fn failed(path: impl Display, err: impl Display, took: &str) -> String {
    format!("[repair] {path}: could not look after the damage, stopped after {took}: {err}")
}

pub fn cancelled(path: impl Display, took: &str) -> String {
    format!("[repair] {path}: stopped looking after the damage, after {took}")
}
