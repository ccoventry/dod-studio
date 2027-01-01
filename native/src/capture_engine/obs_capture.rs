//! OBS capture mode's part of a batch: connecting before the game starts,
//! and stopping and reporting once the batch's loop ends.

use super::EngineEvent;
use super::workspace::CaptureCleanupGuard;
use crate::log_markdown;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, Sender},
};

/// Why `start` gave up.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum StartFailed {
    /// The batch was cancelled while the start waited on OBS.
    Cancelled,
    /// The text the batch aborts with.
    Problem(String),
}

/// Connects to OBS and starts its live drop rate, before the game is
/// spawned, on purpose: every failure here otherwise produces a batch that
/// runs to completion and captures nothing — the worst outcome this path
/// has, because it looks exactly like success until someone opens the
/// folder. The error says whether the batch was cancelled or why it aborts.
pub(super) fn start(
    config: &crate::patch::PatcherConfig,
    obs_take_folders: &crate::obs::TakeFolders,
    cancel_token: &Arc<AtomicBool>,
    tx: &Sender<EngineEvent>,
    cleanup: &mut CaptureCleanupGuard,
) -> Result<(crate::obs::ObsSession, Option<crate::obs::DropPoller>), StartFailed> {
    if obs_take_folders.all().is_empty() {
        return Err(StartFailed::Problem(
            crate::messages::OBS_NO_BLOCKS_PLANNED.into(),
        ));
    }
    match crate::obs::ObsSession::start(
        &config.obs,
        obs_take_folders.clone(),
        config.resolution_width,
        config.resolution_height,
        config.obs_capture_fps,
        Arc::clone(cancel_token),
    ) {
        Ok((session, preflight)) => {
            log_markdown(&crate::messages::obs_connected(
                preflight.obs_version,
                preflight.websocket_version,
                config.obs.redacted(),
                preflight.canvas_width,
                preflight.canvas_height,
                preflight.fps,
                preflight.current_scene,
            ));
            if let Some(warning) = preflight.own_sound_heard {
                let _ = tx.send(EngineEvent::ObsWarning(warning));
            }
            // Hand the connection to the guard first, so that from
            // this point on every exit path stops the recorder.
            cleanup.obs = Some(session.stop_handle());
            // The live drop rate (#172), on its own connection so
            // it never holds up a start or stop. Advice only: a
            // poller that can't start just means no figure.
            let drop_tx = tx.clone();
            let drop_poller = crate::obs::DropPoller::spawn(
                config.obs.clone(),
                obs_take_folders.all().to_vec(),
                config.obs_capture_fps,
                Arc::clone(cancel_token),
                move |report| {
                    let _ = drop_tx.send(EngineEvent::ObsDropRate(report));
                },
            )
            .ok();
            Ok((session, drop_poller))
        }
        // Cancel pressed while the start waited on OBS's last recording
        // (#2027): the user's cancel, not OBS failing.
        Err(crate::obs::ObsError::Cancelled) => Err(StartFailed::Cancelled),
        Err(e) => Err(StartFailed::Problem(crate::messages::obs_could_not_start(
            e,
        ))),
    }
}

/// Feeds one marker to the OBS session and sends what it reports: a late
/// start (#1109), each take salvaged after its stop failed (#2066), then
/// each clip whose recording did not start (#2271).
/// Called before the marker's own event is sent, so a clip's salvage
/// reaches the listener ahead of its `ClipRecorded`, whether the marker
/// came while the batch ran or late, after its loop ended.
pub(super) fn feed_marker(
    session: &mut crate::obs::ObsSession,
    marker: &crate::obs::Marker,
    tx: &Sender<EngineEvent>,
) {
    if let Some(late) = session.on_marker(marker) {
        let _ = tx.send(EngineEvent::ObsStartedLate(late));
    }
    for folder in session.take_salvaged() {
        let _ = tx.send(EngineEvent::ObsSalvaged(folder));
    }
    for folder in session.take_unrecorded() {
        let _ = tx.send(EngineEvent::ObsNotRecorded(folder));
    }
}

/// Stops anything still recording and puts the scene back before the
/// teardown starts removing junctions. The readers are stopped first, so
/// the markers still queued are the last; they reach the session before it
/// finishes. The late markers already did (`feed_marker`).
pub(super) fn finish(
    mut session: crate::obs::ObsSession,
    marker_rx: &Receiver<crate::obs::Marker>,
    tail_cancel: &AtomicBool,
    drop_poller: Option<crate::obs::DropPoller>,
    tx: &Sender<EngineEvent>,
) {
    tail_cancel.store(true, Ordering::Relaxed);
    let rest: Vec<_> = marker_rx.try_iter().collect();
    for marker in &rest {
        feed_marker(&mut session, marker, tx);
    }
    let setup_waits = session.finish();
    for folder in session.take_salvaged() {
        let _ = tx.send(EngineEvent::ObsSalvaged(folder));
    }
    if let Some(warning) = setup_waits {
        let _ = tx.send(EngineEvent::ObsWarning(warning));
    }
    // Before the batch reports it ended, so the last clip's
    // totals reach the Last Batch panel.
    if let Some(poller) = drop_poller {
        poller.stop_and_wait();
    }
    log_markdown(&crate::messages::obs_blocks_summary(
        session.recorded.len(),
        session.skipped.len(),
    ));
    for problem in &session.skipped {
        log_markdown(&crate::messages::obs_problem(problem));
    }
    for block in &session.recorded {
        // The duration is wall-clock, which tracks the file on a
        // clean stop and overstates it on a salvaged one — the
        // recording was cut off, so the seconds after that are not
        // in the file. Said out loud rather than silently printed
        // as if it were a length.
        log_markdown(&crate::messages::obs_recorded_block(
            block.take_folder.display(),
            crate::utils::duration_text::duration_text(block.seconds),
            block.salvaged,
            block.video.display(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::obs::client::REQUIRED_REQUESTS;
    use crate::obs::fake_obs::{Reply, serve};
    use serde_json::json;

    /// The warnings a batch sends the window as it starts, with an OBS whose
    /// one microphone is `muted` already, or can't be muted.
    fn warnings_at_start(muted: bool) -> Vec<String> {
        let obs = serve(move |kind, _| match kind {
            "GetVersion" => Reply::ok(json!({ "availableRequests": REQUIRED_REQUESTS })),
            "GetSpecialInputs" => Reply::ok(json!({ "desktop1": null, "mic1": "Blue Yeti" })),
            "GetInputMute" => Reply::ok(json!({ "inputMuted": muted })),
            "SetInputMute" => Reply::err("no"),
            _ => Reply::ok(json!({})),
        });
        let (host, port) = obs.url["ws://".len()..].split_once(':').unwrap();
        let mut config = crate::patch::PatcherConfig::default();
        (config.obs.host, config.obs.port) = (host.into(), port.parse().unwrap());
        let folders = crate::obs::TakeFolders::by_demo(vec![vec!["unused".into()]]);
        let (tx, rx) = std::sync::mpsc::channel();
        let nowhere = crate::test_support::Scratch::new(format!("obs_start_{muted}"));
        let scratch = crate::shared::paths::ScratchClear::default();
        let mut cleanup = CaptureCleanupGuard::new(nowhere.join("a"), nowhere.join("b"), scratch);
        let cancel = Arc::new(AtomicBool::new(false));
        let (session, poller) = start(&config, &folders, &cancel, &tx, &mut cleanup)
            .unwrap_or_else(|e| panic!("the batch starts: {e:?}"));
        cancel.store(true, Ordering::Relaxed);
        drop((session, cleanup));
        if let Some(poller) = poller {
            poller.stop_and_wait();
        }
        let warnings = rx.try_iter().filter_map(|event| match event {
            EngineEvent::ObsWarning(warning) => Some(warning),
            _ => None,
        });
        warnings.collect()
    }

    #[test]
    fn a_microphone_that_stays_on_is_told_once_as_the_batch_starts() {
        let warnings = warnings_at_start(false);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("Blue Yeti"), "{warnings:?}");
        assert_eq!(warnings_at_start(true), Vec::<String>::new());
    }
}
