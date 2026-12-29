//! Activity-log lines for putting the user's own OBS setup back
//! (`obs::borrowed`).

use std::fmt::Display;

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

pub fn not_given_back_yet(e: impl Display) -> String {
    format!(
        "⚠️ **OBS** — couldn't put your own profile, scene and sound back yet ({e}). DoD Studio \
         does it the next time it connects to OBS. Before you stream or record with OBS, check \
         that it is on your profile and scene and that your sound isn't muted."
    )
}

pub fn waits_for_collection(collection: &str) -> String {
    format!(
        "🎬 **OBS** — the scene and sound of your scene collection `{collection}` go back the \
         next time DoD Studio connects with that collection open."
    )
}

pub fn part_refused(e: impl Display) -> String {
    format!("⚠️ **OBS** — couldn't put part of your own setup back: {e}")
}

pub fn file_failed(file: impl Display, err: impl Display) -> String {
    format!(
        "⚠️ **OBS** — couldn't use `{file}` ({err}), which holds your own OBS profile, scene and \
         sound while DoD Studio uses OBS, so they may not be put back."
    )
}
