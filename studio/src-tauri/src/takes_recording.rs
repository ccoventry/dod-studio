//! Which takes a capture may be writing now, from what this Studio knows: its
//! own batch's markers, and the manifests of the batches a running game may
//! be capturing (`native::hlcr::take_writing` decides). Scan for Takes leaves
//! those takes out, and take clean-up leaves them alone.

use crate::capture_manager::{CaptureManager, CaptureManifest, Records};
use lock_recover::lock_or_recover;
use native::hlcr::take_writing::{BatchOf, CaptureLook, ClosedBy, WatchedBlocks};
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;
use tauri::{AppHandle, Manager};

/// What the batch this Studio runs is writing, by its markers.
static WATCHED: WatchedBlocks = WatchedBlocks::new();

/// A new batch has claimed the running flag: what the last one left is over.
pub(crate) fn batch_claimed() {
    WATCHED.clear();
}

/// `DEMO_START`: ends a clip the last demo left recording.
pub(crate) fn demo_started() {
    WATCHED.stopped(ClosedBy::Time, Instant::now());
}

/// `START_RECORD`, already counted in `records`: `manifest` says which
/// block's.
pub(crate) fn clip_started(manifest: &Mutex<Option<CaptureManifest>>, records: Records) {
    let manifest = lock_or_recover(manifest);
    let block = manifest
        .as_ref()
        .and_then(|m| Some(&m.blocks[crate::clip_verdicts::recording_block(m, records)?]));
    if let Some(block) = block {
        WATCHED.started(&block.take_folder);
    }
}

/// `STOP_RECORD`. `settles`: Render While Capturing waits for the take to
/// stop changing and then calls [`clip_settled`].
pub(crate) fn clip_stopped(settles: bool) {
    let closed_by = if settles {
        ClosedBy::Settling
    } else {
        ClosedBy::Time
    };
    WATCHED.stopped(closed_by, Instant::now());
}

/// Render While Capturing is done waiting for the take in `block_folder`,
/// which stopped changing (`closed`) or didn't.
pub(crate) fn clip_settled(block_folder: &Path, closed: bool) {
    if closed {
        WATCHED.settled(block_folder);
    }
}

/// What captures may be writing now. Lists the running games and, with one
/// that may be capturing, reads the planned manifests. Blocking.
pub(crate) fn look(app: &AppHandle) -> CaptureLook {
    let capture = app.state::<CaptureManager>();
    // Read once: past the end of the batch its last marker says nothing.
    let running = capture.is_running();
    let mut look = CaptureLook::new(if running {
        WATCHED.at(Instant::now())
    } else {
        Vec::new()
    });
    if !crate::take_delete_manager::a_capture_may_be_running(app) {
        return look;
    }
    let own_session = lock_or_recover(&capture.last_manifest)
        .as_ref()
        .filter(|_| running)
        .map(|m| m.session_id.clone());
    let dir = crate::manifest_file::manifests_dir();
    for batch in crate::manifest_file::read_planned_in(&dir) {
        let batch_of = if own_session.as_ref() == Some(&batch.session_id) {
            BatchOf::ThisStudio
        } else {
            BatchOf::Elsewhere
        };
        look.add_batch(&batch.blocks, batch.capture_fps, batch_of);
    }
    look
}
