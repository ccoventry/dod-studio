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

/// What an English OBS calls the two a new scene collection starts with: the
/// guess when it can't say which they are.
const USUAL_NAMES: [&str; 2] = ["Desktop Audio", "Mic/Aux"];

/// Mutes every sound input of OBS's own that is heard, written down in `loan`
/// first. One the user has muted stays theirs. Best effort: a clip with too
/// much sound still beats no clip, so what couldn't be muted is only logged.
pub(super) fn mute(client: &mut ObsClient, loan: &mut Loan, collection: &str) {
    let (inputs, known) = match names(client) {
        Ok(inputs) => (inputs, true),
        Err(e) => {
            log_markdown(&obs_setup::own_sound_not_listed(e, &USUAL_NAMES.join(", ")));
            (USUAL_NAMES.map(String::from).to_vec(), false)
        }
    };
    if inputs.is_empty() {
        return log_markdown(obs_setup::NO_OWN_SOUND);
    }
    let mut muted = Vec::new();
    for input in inputs {
        let done = client.input_muted(&input).and_then(|already| {
            if !already {
                loan.muting(collection, &input);
                client.set_input_mute(&input, true)?;
                muted.push(input.clone());
            }
            Ok(())
        });
        // A guessed name that is refused most likely isn't there.
        if let Err(e) = done
            && (known || e.is_transport())
        {
            log_markdown(&obs_setup::own_sound_not_muted(&input, e));
        }
    }
    if !muted.is_empty() {
        log_markdown(&obs_setup::own_sound_muted(muted.join(", ")));
    }
}

/// The names OBS has for its own sound inputs, empty with all of them
/// switched off.
fn names(client: &mut ObsClient) -> Result<Vec<String>, ObsError> {
    let inputs = client.request("GetSpecialInputs", json!({}))?;
    let named = |place: &&str| inputs[*place].as_str().map(str::to_string);
    Ok(PLACES.iter().filter_map(named).collect())
}
