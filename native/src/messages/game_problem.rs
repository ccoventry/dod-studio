//! The activity log's line for a problem the hook met during a batch (#1602,
//! `capture_engine/markers/game_problem.rs`).

/// `text` is the hook's own line.
pub fn hook_said(text: &str) -> String {
    format!("[HLAE] The game: {text}")
}

/// The list of the patched copies' demos couldn't be written.
pub fn sources_not_written(e: std::io::Error) -> String {
    format!(
        "[capture] Couldn't list which demo each patched copy is of, so a problem the game meets names the copy: {e}"
    )
}
