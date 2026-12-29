//! Activity-log lines and errors of the Repair tab's protocol-47 convert
//! (#1553): `protocol47_convert_manager.rs`. Each demo's own failure is
//! logged by `native::patch::protocol47_files`.

use native::patch::protocol47_files::UndoWhich;
use native::utils::plural::{counted, plural};
use std::fmt::Display;

/// A second Convert or Undo while one runs.
pub const BUSY: &str = "a protocol-47 convert or undo is already running: wait for it to end";

/// A Convert or Undo asked while Studio's own check of earlier converts
/// (at start-up, or before a Find) runs.
pub const RECOVERING: &str =
    "Studio is finishing an earlier convert that was cut short: try again in a moment";

/// A Convert, Undo or Forget refused: another Studio holds the record lock,
/// or the lock could not be taken.
pub fn refused(why: &str) -> String {
    format!("[protocol 47] refused: {why}")
}

pub fn scan_started(folder: impl Display, recursive: bool) -> String {
    let sub = if recursive { " and its subfolders" } else { "" };
    format!("[protocol 47] looking for protocol-47 demos in {folder}{sub}")
}

pub fn scan_failed(why: &str) -> String {
    format!("[protocol 47] search failed: {why}")
}

pub fn scan_ended(
    found: usize,
    with_twin: usize,
    converted: usize,
    took: &str,
    cancelled: bool,
) -> String {
    let how = if cancelled { "cancelled" } else { "done" };
    format!(
        "[protocol 47] search {how} in {took}: {found} protocol-47 {}, {with_twin} with a converted copy found, {converted} converted {} Undo can put back",
        plural(found, "demo", "demos"),
        plural(converted, "one", "ones")
    )
}

pub fn convert_started(count: usize) -> String {
    format!(
        "[protocol 47] converting {} in place",
        counted(count, "demo", "demos")
    )
}

pub fn convert_ended(
    converted: usize,
    adopted: usize,
    skipped: usize,
    took: &str,
    record: Option<impl Display>,
    cancelled: bool,
) -> String {
    let record = record
        .map(|r| format!(", undo record {r}"))
        .unwrap_or_default();
    let how = if cancelled { " (cancelled)" } else { "" };
    format!(
        "[protocol 47] converted {} in {took}{how} ({adopted} by taking an existing converted copy), {skipped} skipped{record}",
        counted(converted, "demo", "demos")
    )
}

pub fn forgotten(count: usize) -> String {
    format!(
        "[protocol 47] Undo no longer offered for {count} converted {}; their files stay as they are",
        plural(count, "demo", "demos")
    )
}

pub fn forget_failed(err: impl Display) -> String {
    format!("[protocol 47] could not stop offering Undo: the record could not be saved: {err}")
}

pub fn record_not_started(dir: impl Display, err: impl Display) -> String {
    format!("[protocol 47] nothing converted: the undo record could not be started in {dir}: {err}")
}

pub fn undo_started(which: &UndoWhich) -> String {
    match which {
        UndoWhich::LastBatch => "[protocol 47] undoing the last convert".to_string(),
        UndoWhich::Demos(rows) => {
            format!(
                "[protocol 47] putting back {} converted {}",
                rows.len(),
                plural(rows.len(), "demo", "demos")
            )
        }
    }
}

pub fn undo_ended(done: usize, skipped: usize, took: &str, cancelled: bool) -> String {
    let how = if cancelled { " (cancelled)" } else { "" };
    format!(
        "[protocol 47] put back {} in {took}{how}, {skipped} left as they are",
        counted(done, "demo", "demos")
    )
}

pub fn undo_leftover(path: impl Display) -> String {
    format!(
        "[protocol 47] the converted copy {path} could not be removed after Undo; it is Studio's own, safe to delete"
    )
}

pub fn review_marks_not_carried(err: &str) -> String {
    format!("[protocol 47] review marks did not follow the converted demos: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_convert_logs_its_counts_and_record() {
        assert_eq!(
            convert_ended(3, 1, 2, "1.2 s", Some("r.json"), false),
            "[protocol 47] converted 3 demos in 1.2 s (1 by taking an existing converted copy), 2 skipped, undo record r.json"
        );
    }
}
