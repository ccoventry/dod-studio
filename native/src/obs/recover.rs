//! Recovering an OBS recording that outlived the app.
//!
//! **Why this exists rather than a better cleanup path.** `CaptureCleanupGuard`
//! stops OBS on every exit path the process actually gets to run — a cancel, a
//! crashed game, a finished batch. It does not run on a panic: this workspace
//! builds release with `panic = "abort"` (`Cargo.toml`), so there is no
//! unwinding and no `Drop`. It also cannot run on a hard kill, an access
//! violation, a `tauri dev` restart, or a power cut.
//!
//! Those four are indistinguishable from the outside and no in-process
//! mechanism can cover them, because in all four the process is simply gone.
//! So the recovery is on the way back in rather than on the way out: ask OBS,
//! on start-up, whether it is still recording into a folder that could only be
//! ours.
//!
//! Without this, an orphaned recording runs until the disk fills. `preflight`
//! refuses to start a batch while OBS is already recording, so it surfaces
//! eventually — but "eventually" is the next time the user starts a batch, and
//! the disk does not wait.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::patch::ObsConfig;

use super::borrowed::{LOCK_LOOK_EVERY, give_back_leftovers, in_use};
use super::client::{ObsClient, ObsError};
use super::session::{STREAM_FOLDER, TAKE_FOLDER, fold_into_take};

/// What start-up found.
#[derive(Debug, Clone, serde::Serialize)]
pub struct OrphanReport {
    /// OBS is recording right now.
    pub recording: bool,
    /// Where it is writing.
    pub directory: String,
    /// Whether it is a recording a Studio that is gone left behind: into a
    /// folder of ours (`looks_like_ours`), with no Studio using this OBS now.
    pub ours: bool,
}

/// Whether a record directory could only have been set by this app.
///
/// The test is the path shape, not a configured root, and that is deliberate:
/// take folders are handed out by the export pool and can land on any drive it
/// routes to, so there is no single root to compare against. What every one of
/// them does share is the tail `<take folder>/take0000/all`, written by
/// `ObsSession::begin_block` and by nothing else. OBS's own default is the
/// user's Videos folder, which cannot collide with that shape by accident.
///
/// Being wrong in the cautious direction only costs a missed recovery. Being
/// wrong the other way would mean stopping somebody's unrelated recording,
/// which is why nothing here acts on a directory that fails this test.
fn looks_like_ours(dir: &Path) -> bool {
    let mut parts = dir.components().rev().filter_map(|c| match c {
        std::path::Component::Normal(s) => Some(s.to_string_lossy().to_lowercase()),
        _ => None,
    });
    let Some(stream) = parts.next() else {
        return false;
    };
    let Some(take) = parts.next() else {
        return false;
    };
    // A third component has to exist: the take folder itself. A bare
    // `C:\take0000\all` is not something this app would ever produce.
    stream == STREAM_FOLDER && take == TAKE_FOLDER && parts.next().is_some()
}

/// Asks OBS whether it is still recording one of our takes. When it isn't
/// recording, puts back what a Studio that was killed left changed in OBS
/// (`borrowed`); changes nothing otherwise.
///
/// While a Studio captures, its loan has this OBS and the recording is its
/// clip, not a leftover: a second window mustn't offer to stop it. The loan's
/// lock goes with a Studio that was killed, so its recording is still found
/// and what it changed still put back, after up to [`LOCK_LET_GO`]: run this
/// off the main thread.
pub fn check(cfg: &ObsConfig) -> Result<OrphanReport, ObsError> {
    check_within(cfg, LOCK_LET_GO)
}

/// How long the lock of a Studio that was killed is waited for: Windows may
/// let go of it only a while after the process is gone, and Studio may be open
/// again by then.
const LOCK_LET_GO: Duration = Duration::from_secs(5);

/// [`check`], giving up on that lock after `limit`. Each look asks OBS again
/// too, since a Studio that is still there may end its batch meanwhile.
pub(super) fn check_within(cfg: &ObsConfig, limit: Duration) -> Result<OrphanReport, ObsError> {
    let mut client = ObsClient::connect(&cfg.address(), &cfg.password)?;
    let give_up_at = Instant::now() + limit;
    loop {
        if !client.is_recording()? {
            give_back_leftovers(&mut client, &cfg.address(), &cfg.password, give_up_at);
            return Ok(OrphanReport {
                recording: false,
                directory: String::new(),
                ours: false,
            });
        }
        let directory = client.record_directory()?;
        let shaped_like_ours = looks_like_ours(Path::new(&directory));
        let others = shaped_like_ours && in_use(&cfg.address());
        if others && Instant::now() < give_up_at {
            std::thread::sleep(LOCK_LOOK_EVERY);
            continue;
        }
        if others {
            crate::log_markdown(crate::messages::obs_setup::RECORDING_OF_OTHER_STUDIO);
        }
        return Ok(OrphanReport {
            recording: true,
            directory,
            ours: shaped_like_ours && !others,
        });
    }
}

/// Stops an orphaned recording, folds its file into the take folder and puts
/// back what the Studio that started it left changed in OBS.
///
/// Refuses anything that does not pass `looks_like_ours`, so a user who
/// happened to be recording something of their own when they opened dod-studio
/// keeps their recording, and anything a Studio is recording now ([`check`]).
pub fn recover(cfg: &ObsConfig) -> Result<Option<PathBuf>, ObsError> {
    let mut client = ObsClient::connect(&cfg.address(), &cfg.password)?;
    if !client.is_recording()? {
        return Ok(None);
    }
    let directory = client.record_directory()?;
    let dest = PathBuf::from(&directory);
    if !looks_like_ours(&dest) {
        return Err(ObsError::Request {
            request: "StopRecord".into(),
            detail: format!(
                "OBS is recording into {directory}, which is not a dod-studio take folder. \
                 Leaving it alone."
            ),
        });
    }
    if in_use(&cfg.address()) {
        return Err(ObsError::InUse);
    }
    let path = client.stop_record()?;
    let video = fold_into_take(Path::new(&path), &dest).map_err(|detail| ObsError::Request {
        request: "StopRecord".into(),
        detail,
    });
    // After the user's video has its name, since this can wait on OBS.
    give_back_leftovers(&mut client, &cfg.address(), &cfg.password, Instant::now());
    video.map(Some)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::json;

    use super::super::Loan;
    use super::super::borrowed::remove_files;
    use super::super::fake_obs::{FakeObs, Reply, serve};
    use super::*;
    use crate::test_support::Scratch;

    /// An OBS that records `video.mkv` into `dest`, a take folder of ours,
    /// until it is told to stop.
    fn recording_into(dest: &Path) -> (FakeObs, ObsConfig) {
        std::fs::create_dir_all(dest).unwrap();
        let file = dest.join("2026-01-01 12-00-00.mkv");
        std::fs::write(&file, b"video").unwrap();
        let recording = Arc::new(Mutex::new(true));
        let dest = dest.to_path_buf();
        let fake = serve(move |kind, _| match kind {
            "GetVersion" => Reply::ok(json!({
                "obsVersion": "30.0.0",
                "obsWebSocketVersion": "5.4.0",
                "availableRequests": super::super::client::REQUIRED_REQUESTS,
            })),
            "GetRecordStatus" => Reply::ok(json!({ "outputActive": *recording.lock().unwrap() })),
            "GetRecordDirectory" => Reply::ok(json!({ "recordDirectory": dest })),
            "StopRecord" => {
                *recording.lock().unwrap() = false;
                Reply::ok(json!({ "outputPath": file }))
                    .then_record_state("OBS_WEBSOCKET_OUTPUT_STOPPED")
            }
            _ => Reply::ok(json!({})),
        });
        remove_files(&fake.url);
        let (host, port) = fake
            .url
            .trim_start_matches("ws://")
            .rsplit_once(':')
            .unwrap();
        let config = ObsConfig {
            host: host.into(),
            port: port.parse().unwrap(),
            ..ObsConfig::default()
        };
        (fake, config)
    }

    /// While the Studio that captures has this OBS, a second window leaves its
    /// recording alone; once that Studio is gone, however it went, the same
    /// recording is offered and stopped.
    #[test]
    fn a_recording_another_studio_is_making_is_not_a_leftover() {
        let root = Scratch::new("obs_recover_second_studio");
        let dest = root.path().join("chain_01_b0").join("take0000").join("all");
        let (fake, config) = recording_into(&dest);

        let first_studio = Loan::take(&config.address(), "").expect("no one has this OBS");
        let found = check_within(&config, Duration::ZERO).unwrap();
        assert!(found.recording && !found.ours, "{found:?}");
        assert!(matches!(recover(&config), Err(ObsError::InUse)));
        assert_eq!(fake.sent("StopRecord"), 0);

        drop(first_studio);
        assert!(check(&config).unwrap().ours);
        let video = recover(&config).unwrap().expect("the video is kept");
        assert!(video.is_file(), "{}", video.display());
        assert_eq!(fake.sent("StopRecord"), 1);
        remove_files(&fake.url);
    }

    /// Windows lets go of a dead Studio's lock late: one that opens right after
    /// a crash waits for it and offers the recording.
    #[test]
    fn a_recording_is_offered_when_its_dead_studios_lock_goes_late() {
        let root = Scratch::new("obs_recover_late_lock");
        let dest = root.path().join("chain_01_b0").join("take0000").join("all");
        let (fake, config) = recording_into(&dest);
        let dead_studio = Loan::take(&config.address(), "").expect("no one has this OBS");
        std::thread::scope(|threads| {
            threads.spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                drop(dead_studio);
            });
            let found = check(&config).unwrap();
            assert!(found.recording && found.ours, "{found:?}");
        });
        remove_files(&fake.url);
    }

    /// The shape `begin_block` writes, and the only one recovery acts on.
    #[test]
    fn recognises_a_take_folder() {
        assert!(looks_like_ours(Path::new(
            r"D:\dod-studio\exports\dodstudio_chain_01_b0\take0000\all"
        )));
        assert!(looks_like_ours(Path::new(
            "/mnt/exports/dodstudio_chain_01_b0/take0000/all"
        )));
    }

    /// Case is not meaningful on Windows and the path comes back from OBS, not
    /// from us, so it is not ours to assume.
    #[test]
    fn is_case_insensitive() {
        assert!(looks_like_ours(Path::new(
            r"D:\Exports\Chain_01_b0\Take0000\All"
        )));
    }

    /// Anything else is somebody's own recording. Getting this wrong stops a
    /// stream or a session the user cared about.
    #[test]
    fn refuses_everything_else() {
        for path in [
            r"C:\Users\someone\Videos",
            r"C:\Users\someone\Videos\take0000",
            // The stream folder without a take folder above it.
            r"C:\all",
            // Right names, wrong order.
            r"D:\exports\block\all\take0000",
            // A take folder with no take root above it.
            r"C:\take0000\all",
        ] {
            assert!(!looks_like_ours(Path::new(path)), "should refuse {path}");
        }
    }
}
