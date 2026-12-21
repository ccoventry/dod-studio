//! The hold watcher's view of a running batch (#861): what it reads of the
//! drive, the renders and the game's hold, and what it does about them (the
//! activity log, the Capture footer, take clean-up, the batch's stop).
//! `capture_room_watch.rs`'s `run_watch` decides; this acts for it.

use super::lines::{
    drive_gone_moved_lines, drive_label, moved_lines, partial_on, room_look, stuck_reason,
};
use super::watch::{self, Asked, Check, HoldState, Look, Stuck, WatchEnv};
use super::{CaptureRoom, HOLD_POLL, RoomBlock, existing_ancestor, route, windows_drive_note};
use crate::render_manager::RenderManager;
use crate::take_cleanup_manager::Shortfall;
use native::hlcr::take_cleanup::format_gb;
use native::log_markdown;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};

/// The hold watcher's view of a running batch: its drive, its renders and
/// the game's hold (`watch::run_watch` decides).
impl WatchEnv for CaptureRoom {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn pause(&self) {
        std::thread::sleep(HOLD_POLL);
    }

    fn is_over(&self) -> bool {
        self.cancel.load(Ordering::Relaxed) || !self.hold.load(Ordering::Relaxed)
    }

    fn watching(&self) -> Option<usize> {
        self.lock().watching
    }

    fn take_slipped(&self) -> Vec<usize> {
        self.lock().take_slipped()
    }

    /// Logs [`moved_lines`]; then, with a clip left to hold for, puts the
    /// renders of takes on block `next`'s drive first. Past the last block
    /// nothing is left to hold for: the next look finds no clip and lets the
    /// batch go.
    fn send_moved(
        &self,
        from: usize,
        slipped: &[usize],
        next: usize,
        last: Option<&Check>,
        drive_gone: bool,
    ) {
        let blocks = self.blocks();
        let lines = if drive_gone {
            drive_gone_moved_lines(&blocks, from, slipped, next)
        } else {
            moved_lines(&blocks, from, slipped, next, last)
        };
        for line in lines {
            log_markdown(&line);
        }
        // After a gone drive, the first look at the new boundary picks the
        // drive (`send_boundary`).
        let volume = blocks
            .get(next)
            .map(|block| block.volume.clone())
            .filter(|_| !drive_gone);
        self.app.state::<RenderManager>().set_room_volume(volume);
    }

    fn send_boundary(&self, next: usize, check: &Check) {
        let blocks = self.blocks();
        let Some(block) = blocks.get(next) else {
            return;
        };
        log_markdown(&crate::messages::capture::room_hold_boundary(
            next + 1,
            room_look(check, &block.folder),
        ));
        self.favour_drive_of(next, Some(check));
    }

    fn send_boundary_drive_gone(&self, next: usize) {
        if let Some(block) = self.blocks().get(next) {
            log_markdown(&crate::messages::capture::room_hold_boundary_drive_gone(
                next + 1,
                &drive_label(&block.folder),
            ));
        }
    }

    fn send_drive_back(&self, next: usize) {
        if let Some(block) = self.blocks().get(next) {
            log_markdown(&crate::messages::capture::room_drive_back(
                next + 1,
                &drive_label(&block.folder),
            ));
        }
        self.favour_drive_of(next, None);
    }

    fn send_drive_gone_status(&self, next: usize, held: bool, stops_in: Option<Duration>) {
        self.emit_drive_gone_status(next, held, stops_in);
    }

    fn forget_free_space(&self) {
        native::sys::disk::forget_free_space();
    }

    fn look(&self, next: usize) -> Look {
        self.learn_ratio();
        self.router().look(next)
    }

    /// Under the state lock, as [`WatchEnv::release`]: a clip that started
    /// meanwhile moved the watch on, and `send_moved` picks its drive.
    fn send_drive_changed(&self, next: usize, check: &Check) {
        let blocks = self.blocks();
        let Some(block) = blocks.get(next) else {
            return;
        };
        {
            let state = self.lock();
            if state.watching != Some(next) || !state.room_volume_is_ours() {
                return;
            }
            self.app
                .state::<RenderManager>()
                .set_room_volume(Some(check.volume(&block.volume).to_string()));
        }
        // A hold about to end puts nothing first.
        if !check.resume() {
            log_markdown(&crate::messages::capture::room_renders_first(&drive_label(
                check.folder(&block.folder),
            )));
        }
    }

    fn try_other_drives(&self, next: usize) -> bool {
        self.lock().first_note(next, route::RouteNote::NeverFits)
    }

    /// `take_cleanup_manager::make_room` itself does nothing unless take
    /// cleanup waits for need to delete.
    fn make_room(&self, next: usize, check: &Check, said: Option<Shortfall>) -> Asked {
        use crate::take_cleanup_manager::{RoomFor, ShortReport, make_room};
        let blocks = self.blocks();
        let block = &blocks[next];
        let began = Instant::now();
        let made = make_room(
            &self.app,
            RoomFor::Capture,
            space_need(check, &block.folder),
            Some(&self.cancel),
            ShortReport::UnlessSaid(said),
            |_, _, _| {},
        );
        self.lock()
            .kept
            .asked_for(check, &block.volume, began, made)
    }

    /// The room volume clears before the hold lifts, so a hold starting
    /// right after keeps its own drive. Under the state lock, so a
    /// `START_RECORD` either moves the watch first (`State::end_watch`
    /// refuses) or comes after and is checked by `clip_started` itself.
    /// The clip is still to start: its drive is watched again until it does
    /// (`State::release_watch`, #2014).
    fn release(&self, next: usize) -> bool {
        let mut state = self.lock();
        if !state.release_watch(next) {
            return false;
        }
        self.app.state::<RenderManager>().set_room_volume(None);
        self.hold.store(false, Ordering::Relaxed);
        true
    }

    fn has_pending_renders(&self) -> bool {
        self.app.state::<RenderManager>().has_pending_renders()
    }

    fn send_going_on(&self, next: usize, free_bytes: u64, waited: Duration) {
        log_markdown(&crate::messages::capture::room_going_on(
            next + 1,
            format_gb(free_bytes),
            waited.as_secs_f64(),
        ));
    }

    fn send_going_on_without_spare(&self, next: usize, free_bytes: u64, waited: Duration) {
        log_markdown(&crate::messages::capture::room_going_on_without_spare(
            next + 1,
            format_gb(free_bytes),
            waited.as_secs_f64(),
        ));
    }

    fn send_released_unmeasured(&self, next: usize, waited: Duration) {
        let waited_secs = waited.as_secs_f64();
        let blocks = self.blocks();
        log_markdown(&match blocks.get(next) {
            Some(block) => crate::messages::capture::room_hold_unreadable(
                next + 1,
                &drive_label(&block.folder),
                waited_secs,
            ),
            None => crate::messages::capture::room_hold_nothing_left(blocks.len(), waited_secs),
        });
    }

    fn stop_batch(&self, next: usize, check: &Check, why: Stuck) {
        let blocks = self.blocks();
        let block = &blocks[next];
        let partial = self.lock().partial.clone();
        let why = stuck_reason(next + 1, &block.folder, check, why)
            + stop_hint(block)
            + &partial_on(&blocks, &partial, check.volume(&block.volume))
            + &windows_drive_note(check.folder(&block.folder));
        // Under the state lock, which `finish` takes to end the batch: a
        // watcher that outlives its batch must not stop the next one (#1685).
        let state = self.lock();
        if !stop_allowed(state.finished, &self.cancel) {
            return;
        }
        log_markdown(&crate::messages::capture::room_stopping_batch(
            next + 1,
            &why,
        ));
        stop_with(
            &self.stop_cause,
            &self.cancel,
            native::capture_engine::StopReason::Room {
                clip: next + 1,
                why,
            },
        );
    }

    fn stop_batch_drive_gone(&self, next: usize) {
        let blocks = self.blocks();
        let Some(block) = blocks.get(next) else {
            return;
        };
        let why = crate::messages::capture::room_drive_gone_reason(
            next + 1,
            &drive_label(&block.folder),
            watch::DRIVE_GONE_LIMIT.as_secs(),
        );
        // Under the state lock, as `stop_batch` (#1685).
        let state = self.lock();
        if !stop_allowed(state.finished, &self.cancel) {
            return;
        }
        log_markdown(&crate::messages::capture::room_stopping_batch(
            next + 1,
            &why,
        ));
        stop_with(
            &self.stop_cause,
            &self.cancel,
            native::capture_engine::StopReason::DriveGone {
                clip: next + 1,
                why,
            },
        );
    }

    fn send_status(&self, state: HoldState, short_bytes: u64, eta_secs: Option<f64>) {
        self.emit_status(state, Some((short_bytes, eta_secs)));
    }

    /// After `finish` the room volume is not this batch's to clear: `finish`
    /// cleared it, and a batch started since may have set its own.
    fn end_unreleased(&self) {
        let mut state = self.lock();
        state.watching = None;
        if state.room_volume_is_ours() {
            self.app.state::<RenderManager>().set_room_volume(None);
        }
    }

    /// Under the state lock: a hold that `clip_started` begins after this
    /// watch ended either set `watching` first (and this clears nothing,
    /// leaving its "holding" line) or sends its line after this clear.
    fn send_cleared(&self) {
        let state = self.lock();
        if !state.hold_line_is_stale() {
            return;
        }
        let _ = self
            .app
            .emit("capture_room_status", serde_json::Value::Null);
    }
}

/// What a hold asks take clean-up for: [`Check::cleanup_pieces`] on the
/// drive `check` is for, the clip's own (its folder there `own`) or another
/// it will record to once there is room (#1489).
pub(super) fn space_need(check: &Check, own: &Path) -> native::hlcr::take_cleanup::SpaceNeed {
    let (pieces, fallback_pieces) = check.cleanup_pieces();
    native::hlcr::take_cleanup::SpaceNeed {
        targets: vec![existing_ancestor(check.folder(own)).to_path_buf()],
        pieces,
        fallback_pieces,
        headroom_bytes: native::sys::disk::MIN_DRIVE_HEADROOM_BYTES,
    }
}

/// Whether the room watch may still stop its batch: not once the batch ended,
/// and not once the cancel flag is up, which is the user's Cancel (or an
/// earlier stop) and must not get a room reason after the fact (#1685).
pub(super) fn stop_allowed(finished: bool, cancel: &AtomicBool) -> bool {
    !finished && !cancel.load(Ordering::Relaxed)
}

/// Ends the batch for `reason` (#1685): the reason goes in before the cancel
/// flag goes up, so the engine and the end-of-batch toast report it as a
/// stop for room, or for a gone drive (#2014), not as the user's Cancel.
/// Nothing is set when the flag is already up.
pub(super) fn stop_with(
    stop_cause: &native::capture_engine::StopCause,
    cancel: &AtomicBool,
    reason: native::capture_engine::StopReason,
) {
    if cancel.load(Ordering::Relaxed) {
        return;
    }
    stop_cause.set(reason);
    cancel.store(true, Ordering::Relaxed);
}

/// What a batch stopped for room adds to its reason: how the clips left
/// can still be captured. A clip with a link of its own (#1489) already
/// looked at every capture drive, so starting again finds no other.
pub(super) fn stop_hint(block: &RoomBlock) -> &'static str {
    if block.link.is_some() {
        crate::messages::capture::ROOM_NO_DRIVE_HINT
    } else {
        crate::messages::capture::ROOM_REPLAN_HINT
    }
}
