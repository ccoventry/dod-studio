//! Activity-log lines for switching OBS to DoD Studio's own setup
//! (`obs::provision`) and putting the user's back (`obs::borrowed`).

use std::fmt::Display;

use crate::utils::plural::plural;

/// Why OBS can't be put back while an output runs.
pub const BUSY: &str = "OBS is recording or streaming";

/// `ObsError::InUse`.
pub const IN_USE: &str = "DoD Studio is still using this OBS (a Test Connection or a batch, or \
     another DoD Studio). Wait until it is done";

/// OBS's status code 207: it answers, but does nothing.
pub const NOT_READY: &str =
    "OBS isn't ready: it is starting, closing or changing its scene collection";

/// `still_there`: the request ran out of time with OBS still connected.
pub fn no_answer(request: &str, still_there: bool) -> String {
    let why = if still_there {
        ". OBS may be waiting for an answer in a box of its own"
    } else {
        ""
    };
    format!("{request}: no response{why}")
}

pub const LEFT_TO_OTHER_LOAN: &str = "🎬 **OBS** — DoD Studio is still using this OBS (a Test \
     Connection or a batch, or another DoD Studio), and puts your own profile, scene and sound \
     back when it is done.";

pub const RECORDING_OF_OTHER_STUDIO: &str = "🎬 **OBS** — another DoD Studio is using this OBS, so \
     the clip OBS is recording is left to it.";

pub fn profile_created(profile: &str) -> String {
    format!("🎬 **OBS** — created the `{profile}` profile (first run on this OBS install).")
}

pub fn profile_switched(profile: &str) -> String {
    format!("🎬 **OBS** — switched to profile `{profile}` (restored afterwards).")
}

pub fn scene_created(scene: &str) -> String {
    format!("🎬 **OBS** — created the `{scene}` scene (first run in this scene collection).")
}

pub fn scene_switched(scene: &str) -> String {
    format!("🎬 **OBS** — switched to scene `{scene}` (restored afterwards).")
}

/// OBS is ready to record on after a dropped connection. `sound_heard`: the
/// warning about OBS's own sound, when not all of it could be muted.
pub fn set_up_again(sound_heard: Option<&str>) -> String {
    let (muted, warning) = match sound_heard {
        None => (", with your own sound muted,", String::new()),
        Some(warning) => ("", format!(" ⚠️ {warning}")),
    };
    format!(
        "🎬 **OBS** — checked after the dropped connection: on DoD Studio's profile and \
         scene{muted} for the clips that follow.{warning}"
    )
}

/// `ObsError::NotSetUpAgain`.
pub fn not_set_up_again(why: impl Display) -> String {
    format!(
        "the connection to OBS dropped and came back, but DoD Studio couldn't make sure that OBS \
         records the game again ({why})"
    )
}

/// OBS's own desktop sounds and microphones, and what the user put into DoD
/// Studio's scene, muted while it is used.
pub fn own_sound_muted(inputs: impl Display) -> String {
    format!(
        "🎬 **OBS** — muted your own sound so it isn't in the clips: {inputs} (restored afterwards)."
    )
}

pub const NO_OWN_SOUND: &str =
    "🎬 **OBS** — has no desktop sound or microphone of its own switched on, so none was muted.";

pub fn own_sound_not_listed(why: impl Display) -> String {
    format!("⚠️ **OBS** — didn't say which desktop sounds and microphones it has: {why}")
}

pub fn scene_sources_not_listed(scene: &str, why: impl Display) -> String {
    format!("⚠️ **OBS** — didn't say what is in `{scene}`: {why}")
}

pub fn own_sound_not_muted(input: &str, why: impl Display) -> String {
    format!("⚠️ **OBS** — couldn't mute `{input}`: {why}")
}

pub fn game_audio_unmuted(source: &str) -> String {
    format!("🎬 **OBS** — `{source}` was muted, so the clips would have been silent: unmuted it.")
}

pub fn game_audio_not_unmuted(source: &str, why: impl Display) -> String {
    format!(
        "⚠️ **OBS** — couldn't make sure that `{source}` isn't muted, so the clips may be silent: \
         {why}"
    )
}

/// The window's warning, before a batch's first clip or at Test Connection.
pub const OWN_SOUND_UNKNOWN: &str = "DoD Studio couldn't find out which microphones and desktop \
     sounds OBS has, so they can be heard in your clips. To keep them out, mute them in OBS's \
     Audio Mixer.";

/// As [`OWN_SOUND_UNKNOWN`], for a scene or group whose sources OBS didn't name.
pub fn scene_sound_unknown(scene: &str) -> String {
    format!(
        "DoD Studio couldn't find out what is in \"{scene}\" in OBS, so a sound you put there can \
         be heard in your clips. To keep it out, mute it in OBS's Audio Mixer."
    )
}

/// As [`OWN_SOUND_UNKNOWN`], for the inputs that OBS did name.
pub fn own_sound_heard(inputs: &[String]) -> String {
    let (names, it) = (inputs.join("\", \""), plural(inputs.len(), "it", "them"));
    format!(
        "DoD Studio couldn't mute \"{names}\" in OBS, so you can hear {it} in your clips. To keep \
         {it} out, mute {it} in OBS's Audio Mixer."
    )
}

pub fn given_back(what: impl Display) -> String {
    format!("🎬 **OBS** — put your own setup back: {what}.")
}

pub fn given_profile(profile: &str) -> String {
    format!("profile `{profile}`")
}

pub fn given_scene(scene: &str) -> String {
    format!("scene `{scene}`")
}

pub fn given_sound(input: &str) -> String {
    format!("`{input}` unmuted")
}

/// OBS knows a source only by its name, so one renamed meanwhile isn't found.
pub fn sound_not_given_back(input: &str, why: impl Display) -> String {
    format!(
        "⚠️ **OBS** — couldn't unmute `{input}` again: {why}. If you renamed it while DoD Studio \
         used OBS, unmute it in OBS's Audio Mixer under its new name."
    )
}

/// The log's line for the warnings below and a failed Test Connection, which
/// the window shows too.
pub fn warning_line(warning: &str) -> String {
    format!("⚠️ **OBS** — {warning}")
}

pub fn not_given_back_yet(why: impl Display) -> String {
    format!(
        "Couldn't put your own OBS profile, scene and sound back yet ({why}). DoD Studio does it \
         the next time it uses OBS. Before you stream or record with OBS, check that it is on \
         your profile and scene and that your sound isn't muted."
    )
}

/// The set-up `failed`, and `warning` is why OBS isn't put back either.
pub fn failed_and_waits(failed: impl Display, warning: &str) -> String {
    format!("{failed}. {warning}")
}

pub fn waits_for_collection(collection: &str) -> String {
    format!(
        "The scene and sound of your OBS scene collection \"{collection}\" go back the next time \
         DoD Studio uses OBS with that collection open."
    )
}

pub fn trying_to_reconnect(within_seconds: u64) -> String {
    format!(
        "🔌 **OBS** — the connection dropped and OBS doesn't answer yet; trying again for up to \
         {within_seconds} s."
    )
}

pub fn reconnected(after: std::time::Duration) -> String {
    format!(
        "🔌 **OBS** — the connection dropped and was re-established after {:.1} s.",
        after.as_secs_f64()
    )
}

/// OBS was found on DoD Studio's profile with nothing written down.
pub fn already_on_ours(profile: &str) -> String {
    format!(
        "🎬 **OBS** — was already on DoD Studio's profile `{profile}`, probably since an earlier \
         version, so DoD Studio can't put your own back. Pick your profile and scene in OBS once, \
         and unmute your sound and mic if they are muted."
    )
}

pub fn left_muted(inputs: impl Display) -> String {
    format!(
        "🎬 **OBS** — you set OBS back yourself since DoD Studio used it, so what is muted now \
         stays muted: {inputs}."
    )
}

pub fn part_refused(e: impl Display) -> String {
    format!("⚠️ **OBS** — couldn't put part of your own setup back: {e}")
}

pub fn file_failed(file: impl Display, err: impl Display) -> String {
    format!(
        "⚠️ **OBS** — couldn't use `{file}` ({err}), which holds your own OBS profile, scene and \
         sound while DoD Studio uses OBS. If DoD Studio closes before it is done with OBS, they \
         may not be put back."
    )
}
