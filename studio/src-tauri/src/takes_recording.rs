//! Which takes a capture may be writing now, from what this Studio knows: its
//! own batch's markers, and the manifests of the batches a running game may
//! be capturing (`native::hlcr::take_writing` decides). Scan for Takes leaves
//! those takes out, and take clean-up leaves them alone.

use crate::capture_manager::{CaptureManager, CaptureManifest, Records};
use lock_recover::lock_or_recover;
use native::hlcr::take_writing::{BatchOf, CaptureLook, WatchedBlocks};
use std::path::{Path, PathBuf};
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
    WATCHED.stopped(Instant::now());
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

/// `STOP_RECORD`.
pub(crate) fn clip_stopped() {
    WATCHED.stopped(Instant::now());
}

/// Render While Capturing, told of that stop after [`clip_stopped`], starts to
/// wait for the take in `block_folder` to stop changing. It then calls
/// [`clip_settled`] or [`clip_never_settled`].
pub(crate) fn clip_settling(block_folder: &Path) {
    WATCHED.settling(block_folder);
}

/// Render While Capturing saw the take in `block_folder` stop changing.
pub(crate) fn clip_settled(block_folder: &Path) {
    WATCHED.settled(block_folder);
}

/// Render While Capturing gave up on the take in `block_folder`.
pub(crate) fn clip_never_settled(block_folder: &Path) {
    WATCHED.never_settled(block_folder, Instant::now());
}

/// The batch this Studio runs, at one moment.
struct OwnBatch {
    /// The blocks it is writing ([`WATCHED`]).
    watched: Vec<PathBuf>,
    /// Its session, once its manifest is made.
    session_id: Option<String>,
}

/// What captures may be writing now. Lists the running games and, with one
/// that may be capturing, reads the planned manifests. Blocking.
pub(crate) fn look(app: &AppHandle) -> CaptureLook {
    let capture = app.state::<CaptureManager>();
    // Asked once: past the end of the batch its last marker and its manifest
    // say nothing.
    let own = capture.is_running().then(|| OwnBatch {
        watched: WATCHED.at(Instant::now()),
        session_id: lock_or_recover(&capture.last_manifest)
            .as_ref()
            .map(|m| m.session_id.clone()),
    });
    let planned = if crate::take_delete_manager::a_capture_may_be_running(app) {
        crate::manifest_file::read_planned_in(&crate::manifest_file::manifests_dir())
    } else {
        Vec::new()
    };
    look_from(own, &planned)
}

/// [`look`] from what it read: `own`, and the `planned` manifests of the
/// batches that may be running, `own`'s among them.
fn look_from(own: Option<OwnBatch>, planned: &[CaptureManifest]) -> CaptureLook {
    let (watched, own_session) = own
        .map(|own| (own.watched, own.session_id))
        .unwrap_or_default();
    let mut look = CaptureLook::new(watched);
    for batch in planned {
        let batch_of = if own_session.as_ref() == Some(&batch.session_id) {
            BatchOf::ThisStudio
        } else {
            BatchOf::Elsewhere
        };
        look.add_batch(&batch.blocks, batch.capture_fps, batch_of);
    }
    look
}

#[cfg(test)]
#[path = "takes_recording_tests.rs"]
mod tests;
