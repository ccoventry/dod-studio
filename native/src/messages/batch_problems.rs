//! What went wrong while a batch ran, for the activity log: what the hook's
//! batch said (#2025, `capture_engine/markers/batch_problem.rs`), and what
//! Studio saw itself.

use std::fmt::Display;

/// The hook skipped a demo, or could not start its batch: `line` is the
/// hook's own (`demo 2 of 5 skipped: <why>`).
pub fn hook_said(line: &str) -> String {
    format!("[HLAE] The game's batch: {line}")
}

/// The hook could not use the batch's file, so no demo was started: `why` is
/// its own line (`line 4: the time must be 0 or more`).
pub fn refused_reason(why: &str) -> String {
    format!("the game could not start this batch: {why}")
}

/// The activity log's line as Studio ends a batch the hook refused, `after`
/// this long.
pub fn refused_log(after: impl std::fmt::Display) -> String {
    format!(
        "[HLAE] Ending the batch after {after}: the hook DLL refused its batch file, so no demo will play"
    )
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
