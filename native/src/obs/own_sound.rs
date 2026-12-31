//! Muting OBS's own sound while DoD Studio uses it.
//!
//! Settings > Audio gives OBS up to two desktop sounds and four microphones.
//! They are the user's own, but belong to the whole scene collection, so they
//! are heard in every scene and would be mixed into the clips. The user can
//! give each any name, and OBS names them in its own language, so OBS is
//! asked which they are.

use serde_json::json;

use super::borrowed::Loan;
use super::client::{ObsClient, ObsError};
use crate::log_markdown;
use crate::messages::obs_setup;

/// `GetSpecialInputs`'s fields: each input's name, or null for one that is
/// switched off.
const PLACES: [&str; 6] = ["desktop1", "desktop2", "mic1", "mic2", "mic3", "mic4"];

/// Mutes every sound input of OBS's own that is heard, written down in `loan`
/// first. One the user has muted stays theirs.
///
/// Gives the warning for the user when OBS refuses one that makes sound: a
/// clip with too much sound still beats no clip, but they have to know. An
/// error means that OBS is gone or not ready, so nothing can be recorded
/// either.
pub(super) fn mute(
    client: &mut ObsClient,
    loan: &mut Loan,
    collection: &str,
) -> Result<Option<String>, ObsError> {
    let inputs = match names(client) {
        Err(e) if refused(&e) => {
            log_markdown(&obs_setup::own_sound_not_listed(e));
            return Ok(Some(obs_setup::OWN_SOUND_UNKNOWN.to_string()));
        }
        inputs => inputs?,
    };
    if inputs.is_empty() {
        log_markdown(obs_setup::NO_OWN_SOUND);
    }
    let (mut muted, mut heard) = (Vec::new(), Vec::new());
    for input in inputs {
        match mute_one(client, loan, collection, &input) {
            Ok(true) => muted.push(input),
            Ok(false) => {}
            Err(e) if refused(&e) => {
                log_markdown(&obs_setup::own_sound_not_muted(&input, &e));
                if !makes_no_sound(&e) {
                    heard.push(input);
                }
            }
            Err(e) => return Err(e),
        }
    }
    if !muted.is_empty() {
        log_markdown(&obs_setup::own_sound_muted(muted.join(", ")));
    }
    Ok((!heard.is_empty()).then(|| obs_setup::own_sound_heard(&heard)))
}

/// Whether it did: `false` for an input that is muted already.
fn mute_one(
    client: &mut ObsClient,
    loan: &mut Loan,
    collection: &str,
    input: &str,
) -> Result<bool, ObsError> {
    if client.input_muted(input)? {
        return Ok(false);
    }
    loan.muting(collection, input);
    let done = client.set_input_mute(input, true);
    if done.as_ref().is_err_and(refused) {
        // A mute from here on is the user's own.
        loan.not_muted(collection, input);
    }
    done.map(|()| true)
}

/// The names OBS has for its own sound inputs, empty with all of them
/// switched off.
fn names(client: &mut ObsClient) -> Result<Vec<String>, ObsError> {
    let inputs = client.request("GetSpecialInputs", json!({}))?;
    let named = |place: &&str| inputs[*place].as_str().map(str::to_string);
    Ok(PLACES.iter().filter_map(named).collect())
}

/// OBS is there and said no.
fn refused(e: &ObsError) -> bool {
    !e.is_transport() && !e.is_not_ready()
}

/// Whether OBS refused because there is no input by that name (its status
/// code 600), or it "does not support audio" (604): a microphone of a kind
/// this PC doesn't have.
fn makes_no_sound(e: &ObsError) -> bool {
    matches!(e, ObsError::Request { detail, .. }
        if detail.ends_with("(code 600)") || detail.ends_with("(code 604)"))
}
