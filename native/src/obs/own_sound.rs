//! Muting every sound but the game's while DoD Studio uses OBS.
//!
//! Settings > Audio gives OBS up to two desktop sounds and four microphones.
//! They are the user's own, but belong to the whole scene collection, so they
//! are heard in every scene and would be mixed into the clips. The user can
//! give each any name, and OBS names them in its own language, so OBS is
//! asked which they are.
//!
//! A source the user put into DoD Studio's own scene is heard in the clips
//! too. It is treated the same, and stays in the scene: it is theirs.

use serde_json::json;

use super::borrowed::Loan;
use super::client::{ObsClient, ObsError};
use super::provision::{GAME_AUDIO_SOURCE, GAME_CAPTURE_SOURCE, SCENE_NAME};
use crate::log_markdown;
use crate::messages::obs_setup;

/// `GetSpecialInputs`'s fields: each input's name, or null for one that is
/// switched off.
const PLACES: [&str; 6] = ["desktop1", "desktop2", "mic1", "mic2", "mic3", "mic4"];

/// Mutes every sound input of the user's that the clips would hold, written
/// down in `loan` first. One the user has muted stays theirs.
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
    let mut warnings = Vec::new();
    let own = match names(client) {
        Err(e) if refused(&e) => {
            log_markdown(&obs_setup::own_sound_not_listed(e));
            warnings.push(obs_setup::OWN_SOUND_UNKNOWN.to_string());
            Vec::new()
        }
        Ok(own) if own.is_empty() => {
            log_markdown(obs_setup::NO_OWN_SOUND);
            own
        }
        own => own?,
    };
    let mut added = added_to_our_scene(client, &mut warnings)?;
    added.retain(|input| !own.contains(input));
    let (mut muted, mut heard) = (Vec::new(), Vec::new());
    for input in own.iter().chain(&added).cloned() {
        match mute_one(client, loan, collection, &input) {
            Ok(true) => muted.push(input),
            Ok(false) => {}
            // A picture or a text, most likely.
            Err(e) if makes_no_sound(&e) && added.contains(&input) => {}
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
    if !heard.is_empty() {
        warnings.push(obs_setup::own_sound_heard(&heard));
    }
    Ok((!warnings.is_empty()).then(|| warnings.join(" ")))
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

/// Unmutes `input`. Whether it had to: `false` for one that isn't muted.
pub(super) fn unmute(client: &mut ObsClient, input: &str) -> Result<bool, ObsError> {
    let muted = client.input_muted(input)?;
    if muted {
        client.set_input_mute(input, false)?;
    }
    Ok(muted)
}

/// The names OBS has for its own sound inputs, empty with all of them
/// switched off.
fn names(client: &mut ObsClient) -> Result<Vec<String>, ObsError> {
    let inputs = client.request("GetSpecialInputs", json!({}))?;
    let named = |place: &&str| inputs[*place].as_str().map(str::to_string);
    Ok(PLACES.iter().filter_map(named).collect())
}

/// The inputs in DoD Studio's scene that aren't its own, each once, with
/// those in the groups and other scenes put into it. `warnings` gets each of
/// these that OBS won't list.
fn added_to_our_scene(
    client: &mut ObsClient,
    warnings: &mut Vec<String>,
) -> Result<Vec<String>, ObsError> {
    let mut inputs = Vec::new();
    // Each with the request that lists it, looked into in turn.
    let mut scenes = vec![("GetSceneItemList", SCENE_NAME.to_string())];
    let mut next = 0;
    while let Some((request, scene)) = scenes.get(next).cloned() {
        next += 1;
        let items = match client.request(request, json!({ "sceneName": scene })) {
            Err(e) if refused(&e) => {
                log_markdown(&obs_setup::scene_sources_not_listed(&scene, e));
                warnings.push(obs_setup::scene_sound_unknown(&scene));
                continue;
            }
            items => items?,
        };
        for item in items["sceneItems"].as_array().into_iter().flatten() {
            let Some(name) = item["sourceName"].as_str().map(str::to_string) else {
                continue;
            };
            if item["sourceType"] == "OBS_SOURCE_TYPE_SCENE" {
                let request = match item["isGroup"].as_bool() {
                    Some(true) => "GetGroupSceneItemList",
                    _ => "GetSceneItemList",
                };
                if !scenes.iter().any(|(_, seen)| *seen == name) {
                    scenes.push((request, name));
                }
            } else if ![GAME_CAPTURE_SOURCE, GAME_AUDIO_SOURCE].contains(&&*name)
                && !inputs.contains(&name)
            {
                inputs.push(name);
            }
        }
    }
    Ok(inputs)
}

/// OBS is there and said no.
fn refused(e: &ObsError) -> bool {
    !e.is_transport() && !e.is_not_ready()
}

/// Whether OBS refused because there is no input by that name (its status
/// code 600), or it "does not support audio" (604): a microphone of a kind
/// this PC doesn't have, or a picture.
fn makes_no_sound(e: &ObsError) -> bool {
    matches!(e, ObsError::Request { detail, .. }
        if detail.ends_with("(code 600)") || detail.ends_with("(code 604)"))
}
