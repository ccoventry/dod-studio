//! Reconnecting to an OBS whose connection dropped mid-batch.
//!
//! One try isn't enough: OBS's WebSocket server switched off and on in its
//! own settings window only goes off once Studio next uses the connection,
//! so the drop is noticed right as the server goes and it is back some
//! seconds later (4 s measured, #2585), as is an OBS that is opened again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::client::{ObsClient, ObsError};
use crate::log_markdown;
use crate::patch::ObsConfig;

/// How long after the first try another is still started. The last one can
/// take some 2 s more where nothing listens (Windows tries a refused local
/// connection again itself), and what follows a reconnect must still fit in
/// the game's wait for the next clip's recording (`stop_retry_tests`).
pub(super) const RECONNECT_WITHIN: Duration = Duration::from_secs(10);

const PAUSE_BETWEEN_TRIES: Duration = Duration::from_millis(500);

/// A new connection to the OBS of `cfg`, tried at least once and again for
/// `within`, until `cancel`. An OBS that answers and refuses (its password was
/// changed) isn't asked again.
pub(super) fn connect_again(
    cfg: &ObsConfig,
    within: Duration,
    cancel: &AtomicBool,
) -> Result<ObsClient, ObsError> {
    let since = Instant::now();
    let mut said = false;
    loop {
        let failed = match ObsClient::connect(&cfg.address(), &cfg.password) {
            Err(e) if e.is_transport() => e,
            answered => return answered,
        };
        if since.elapsed() + PAUSE_BETWEEN_TRIES > within || cancel.load(Ordering::Relaxed) {
            return Err(failed);
        }
        if !said {
            let line = crate::messages::obs_setup::trying_to_reconnect(within.as_secs());
            log_markdown(&line);
            said = true;
        }
        std::thread::sleep(PAUSE_BETWEEN_TRIES);
    }
}

#[cfg(test)]
#[path = "reconnect_tests.rs"]
mod tests;
