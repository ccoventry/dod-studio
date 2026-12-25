//! The activity log's lines for a game that stopped drawing frames mid-batch
//! and for its frames coming back (#2388, `capture_engine/markers/game_freeze.rs`).
//! The warning on the Capture page is the frontend's (`freeze_warning.js`).

use std::time::Duration;

/// The hook saw no frame for `stalled`.
pub fn frozen(stalled: Duration) -> String {
    format!(
        "[HLAE] The game has drawn no frame for {:.0} s and may be frozen; the batch is waiting (the hook log's HANG: block says where it is stuck)",
        stalled.as_secs_f32().floor()
    )
}

/// Frames came back after a freeze of `stalled`.
pub fn resumed(stalled: Duration) -> String {
    format!(
        "[HLAE] The game is drawing frames again, after {:.0} s without one",
        stalled.as_secs_f32().round()
    )
}
