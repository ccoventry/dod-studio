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

/// How long after the first try another is still started. What follows a
/// reconnect must still fit in the game's wait for the next clip's recording
/// (`stop_retry_tests`).
pub(super) const RECONNECT_WITHIN: Duration = Duration::from_secs(10);

/// How much longer the last try gets: one that nothing listens to takes about
/// 2 s, since Windows tries a refused local connection again itself.
pub(super) const LAST_TRY_ENDS_WITHIN: Duration = Duration::from_secs(2);

const PAUSE_BETWEEN_TRIES: Duration = Duration::from_millis(500);

/// A new connection to the OBS of `cfg`, tried at least once and again for
/// `within`, until `cancel`. An OBS that refuses the password isn't asked
/// again; one that hangs up during the sign-in is just going down or starting.
///
/// The caller has closed the old connection: OBS's server, once told to stop,
/// waits for that before it is off, and only then can it be switched on.
pub(super) fn connect_again(
    cfg: &ObsConfig,
    within: Duration,
    cancel: &AtomicBool,
) -> Result<ObsClient, ObsError> {
    let since = Instant::now();
    let give_up_at = Some(since + within + LAST_TRY_ENDS_WITHIN);
    let mut said = false;
    loop {
        let failed = match ObsClient::connect_until(&cfg.address(), &cfg.password, give_up_at) {
            Ok(mut client) => {
                client.give_up_at = None;
                return Ok(client);
            }
            Err(
                refused @ ObsError::Auth {
                    wrong_password: true,
                    ..
                },
            ) => return Err(refused),
            Err(e) => e,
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
