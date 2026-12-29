//! The activity log's line for a problem the hook met during a batch (#1602,
//! `capture_engine/markers/game_problem.rs`).

/// `text` is the hook's own line.
pub fn hook_said(text: &str) -> String {
    format!("[HLAE] The game: {text}")
}
