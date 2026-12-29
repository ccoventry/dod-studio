//! What went wrong while a batch ran, for the activity log: what the hook's
//! batch said (#2025, `capture_engine/markers/batch_problem.rs`), and what
//! Studio saw itself.

use std::fmt::Display;

/// The hook skipped a demo, or could not start its batch: `line` is the
/// hook's own (`demo 2 of 5 skipped: <why>`).
pub fn hook_said(line: &str) -> String {
    format!("[HLAE] The game's batch: {line}")
}

/// A `BATCH_` line from a hook DLL newer than this Studio: kept, not dropped.
pub fn unknown_label(label: &str) -> String {
    format!(
        "[HLAE] The game's batch sent a line this version of DoD Studio does not read: `{}`",
        label.replace('\t', " ")
    )
}

/// Studio ended the batch for a problem it saw itself; `why` is its sentence.
pub fn stopped(after: impl Display, why: &str) -> String {
    format!("[HLAE] {why} (After {after}.)")
}
