//! Activity-log lines for switching OBS to DoD Studio's own setup
//! (`obs::provision`) and putting the user's back (`obs::borrowed`).

use std::fmt::Display;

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

pub const SET_UP_AGAIN: &str = "🎬 **OBS** — checked after the dropped connection: on DoD Studio's \
     profile and scene, with your own sound muted, for the clips that follow.";

/// `ObsError::NotSetUpAgain`.
pub fn not_set_up_again(why: impl Display) -> String {
    format!(
        "the connection to OBS dropped and came back, but DoD Studio couldn't make sure that OBS \
         records the game again ({why})"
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
