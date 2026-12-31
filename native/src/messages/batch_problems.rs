//! What went wrong while a batch ran, for the activity log: what the hook's
//! batch said (#2025, `capture_engine/markers/batch_problem.rs`), what the game
//! said of a patched demo that stopped (`markers/demo_end.rs`), and what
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

/// Why a patched batch ended whose demo stopped on damaged data. Reads after
/// "Capture aborted:", like the others here.
pub const DEMO_DAMAGED_REASON: &str = "a demo is damaged and stopped playing partway, so the \
    clips after that point weren't captured. DoD Studio can repair it: press Repair on its row";

pub const DEMO_ENTITY_LIMIT_REASON: &str = "a demo stopped playing partway: it shows more objects \
    at once than this version of the game can hold, so the clips after that point weren't captured";

/// A POV demo the game played as HLTV stopped (#2297); the file may be fine.
pub const DEMO_FORCED_HLTV_REASON: &str = "a demo stopped playing partway: the game couldn't \
    read the recording past that point, so the clips after it weren't captured";

/// `line` is the game's own console line (`Host_EndGame: Bad demo length.`).
pub fn demo_stopped_reason(line: &str) -> String {
    format!(
        "a demo stopped playing partway, so the clips after that point weren't captured. \
         The game said: {line}"
    )
}

/// The activity log's line as the game says that a patched demo stopped:
/// `said` is the hook's event or the game's console line.
pub fn demo_stopped_log(said: &str) -> String {
    format!(
        "[HLAE] The game stopped playing a demo: {}. The batch ends in a few minutes unless another demo starts",
        said.trim_end_matches('.').replace('\t', " ")
    )
}
