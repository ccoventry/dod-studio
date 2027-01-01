//! Tells Studio when a capture batch's game freezes, and when it comes back
//! (#2388).
//!
//! Studio's frame-sequence mode has no stall check once a batch's first
//! marker has arrived, so a frozen game showed nothing until someone looked;
//! OBS mode ends the batch after minutes, with a message that can't say why.
//! The watchdog already knows (a `HANG:` block in the hook log), so the same
//! moment goes to Studio over the events pipe: `GAME_FROZEN`, a tab, the
//! seconds without a frame, then `GAME_RESUMED` and the stall's whole length
//! if frames come back. The pipe has a thread of its own, so the lines get
//! out while the engine thread is stuck. Studio warns and nothing more: the
//! batch waits and the game stays open.
//!
//! Only a hang the watchdog reports is told, so what it already keeps quiet
//! stays quiet here: a long load still loading textures (`SLOW-LOAD:`, the
//! first HD map, #1557), a debugger, a crash dump being written, and the
//! watchdog turned off (`ds_debug_hang_report_seconds 0`). A held batch and
//! an unfocused or minimised game still draw frames (the module notes in
//! `hang.rs`), so they never get this far. Two more are left out here:
//!
//! - a freeze `ds_debug_hang_test` makes on purpose, which is a test of the
//!   log, not news for Studio (the command is refused in a batch anyway);
//! - a freeze, or its end, while Studio is not reading the pipe: a game left
//!   open between batches (#725) keeps its pipe lines until the next batch's
//!   Studio connects, and an old freeze at the menu, or the end of one a
//!   cancelled batch stopped reading, must not reach that batch. A freeze
//!   still going on when it connects is told then. Studio reads the pipe for
//!   the whole of a batch, with Seek Between Clips on (the hook's batch) or
//!   off (patched demos), and for a review, whose reader skips lines it
//!   doesn't know.

use std::time::Duration;

/// The label of the line that says frames have stopped. Studio reads both
/// labels in `native`'s `capture_engine/markers/game_freeze.rs`, whose test
/// reads them out of this file.
const FROZEN: &str = "GAME_FROZEN";
/// The label of the line that says they came back.
const RESUMED: &str = "GAME_RESUMED";

/// Whether the hang now running is news for Studio, and whether the Studio
/// reading the pipe has been told of it, so its end is told only after its
/// start. A Studio that goes and another that comes between two looks count as
/// one.
#[derive(Debug, Default)]
pub(super) struct FreezeNotice {
    running: bool,
    told: bool,
}

/// What the watchdog knows about a hang it is about to report.
#[derive(Debug, Clone, Copy)]
pub(super) struct Hang {
    /// How long no frame has been drawn.
    pub stalled: Duration,
    /// `ds_debug_hang_test` made it on purpose.
    pub on_purpose: bool,
    /// Studio is reading the events pipe.
    pub studio_listening: bool,
}

impl FreezeNotice {
    /// The label to send for a hang the watchdog reports, if Studio is to
    /// hear of it.
    pub(super) fn on_hang(&mut self, hang: Hang) -> Option<String> {
        self.running = !hang.on_purpose;
        self.told = false;
        self.still_hung(hang.stalled, hang.studio_listening)
    }

    /// The label to send while a reported hang goes on, once per Studio that
    /// reads the pipe: a batch can start on a game that is already frozen.
    pub(super) fn still_hung(
        &mut self,
        stalled: Duration,
        studio_listening: bool,
    ) -> Option<String> {
        let new_reader = studio_listening && !self.told;
        self.told = studio_listening;
        (self.running && new_reader).then(|| label(FROZEN, stalled))
    }

    /// The label to send when frames come back after a reported hang that
    /// lasted `stalled`, if Studio was told of its start and is still
    /// reading the pipe. A batch cancelled during the freeze leaves a game
    /// it borrowed open (#725); an end sent then would wait in the pipe and
    /// reach the next batch's Studio as news of a freeze it never had.
    pub(super) fn on_resumed(
        &mut self,
        stalled: Duration,
        studio_listening: bool,
    ) -> Option<String> {
        let hang = std::mem::take(self);
        (hang.running && hang.told && studio_listening).then(|| label(RESUMED, stalled))
    }
}

fn label(head: &str, stalled: Duration) -> String {
    format!("{head}\t{:.1}", stalled.as_secs_f32())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hang(stalled: u64) -> Hang {
        Hang {
            stalled: Duration::from_secs(stalled),
            on_purpose: false,
            studio_listening: true,
        }
    }

    #[test]
    fn a_hang_mid_batch_is_told_and_then_its_end() {
        let mut notice = FreezeNotice::default();
        assert_eq!(
            notice.on_hang(hang(20)).as_deref(),
            Some("GAME_FROZEN\t20.0")
        );
        assert_eq!(
            notice
                .on_resumed(Duration::from_millis(40_300), true)
                .as_deref(),
            Some("GAME_RESUMED\t40.3")
        );
        // Told once: frames that keep coming say nothing more.
        assert_eq!(notice.on_resumed(Duration::from_secs(1), true), None);
    }

    #[test]
    fn the_hang_test_is_never_told_nor_its_end() {
        let mut notice = FreezeNotice::default();
        let test = Hang {
            on_purpose: true,
            ..hang(20)
        };
        assert_eq!(notice.on_hang(test), None);
        assert_eq!(notice.still_hung(Duration::from_secs(21), true), None);
        assert_eq!(notice.on_resumed(Duration::from_secs(22), true), None);
    }

    #[test]
    fn a_hang_studio_is_not_reading_is_not_told() {
        let mut notice = FreezeNotice::default();
        let idle = Hang {
            studio_listening: false,
            ..hang(25)
        };
        assert_eq!(notice.on_hang(idle), None);
        assert_eq!(notice.still_hung(Duration::from_secs(26), false), None);
        assert_eq!(notice.on_resumed(Duration::from_secs(30), true), None);
        // Over before Studio came back: nothing is left to tell.
        assert_eq!(notice.still_hung(Duration::from_secs(1), true), None);
    }

    #[test]
    fn a_batch_started_on_a_frozen_game_is_told_once() {
        let mut notice = FreezeNotice::default();
        let idle = Hang {
            studio_listening: false,
            ..hang(20)
        };
        assert_eq!(notice.on_hang(idle), None);
        assert_eq!(
            notice.still_hung(Duration::from_secs(47), true).as_deref(),
            Some("GAME_FROZEN\t47.0")
        );
        assert_eq!(notice.still_hung(Duration::from_secs(48), true), None);
        assert_eq!(
            notice.on_resumed(Duration::from_secs(60), true).as_deref(),
            Some("GAME_RESUMED\t60.0")
        );
    }

    #[test]
    fn the_next_batch_on_the_same_frozen_game_is_told_too() {
        let mut notice = FreezeNotice::default();
        assert!(notice.on_hang(hang(20)).is_some());
        assert_eq!(notice.still_hung(Duration::from_secs(30), false), None);
        assert!(notice.still_hung(Duration::from_secs(40), true).is_some());
    }

    /// A hang the watchdog did not report (a debugger, a crash dump being
    /// written) never reached `on_hang`, so its end says nothing either.
    #[test]
    fn an_end_with_no_start_told_is_quiet() {
        let mut notice = FreezeNotice::default();
        assert_eq!(notice.on_resumed(Duration::from_secs(30), true), None);
    }

    /// A batch cancelled during the freeze (#725's open game stays open):
    /// the end has no reader, so it is not sent to wait for the next batch,
    /// and a later end says nothing either.
    #[test]
    fn a_resume_studio_is_no_longer_reading_is_not_told() {
        let mut notice = FreezeNotice::default();
        assert!(notice.on_hang(hang(20)).is_some());
        assert_eq!(notice.on_resumed(Duration::from_secs(40), false), None);
        assert_eq!(notice.on_resumed(Duration::from_secs(5), true), None);
    }
}
