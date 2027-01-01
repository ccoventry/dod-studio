//! Puts back what a fast-forward to the next clip set when the batch leaves
//! the demo inside it.

use super::demo_end::NORMAL_SPEED_LINE;
use super::{Batch, FAST_FORWARD_LINE, run};

/// Whether the game is fast-forwarding once `line` has run, `now` whether it
/// was before.
pub(super) fn after(line: &str, now: bool) -> bool {
    match line {
        FAST_FORWARD_LINE => true,
        NORMAL_SPEED_LINE => false,
        _ => now,
    }
}

/// Ends a fast-forward still on as the batch skips the demo, ends or is
/// stopped. No clip's pre-roll may come after it to do that, a Watch in
/// Game's above all, and the game would be left drawing nothing
/// (`r_norefresh 1`), at the wrong speed (`host_framerate`) and with
/// `fps_max` and `gl_vsync`, which it saves to `config.cfg` as it closes.
/// Only the helper cfg's alias knows the user's own values. It clears the
/// console as at any pre-roll; the hook's log keeps what the batch said.
pub(super) fn undo(batch: &mut Batch) {
    if std::mem::take(&mut batch.fast_forwarding) {
        run(NORMAL_SPEED_LINE);
    }
}
