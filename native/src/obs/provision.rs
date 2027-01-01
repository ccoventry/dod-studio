//! Auto-provisions and repairs dod-studio' own OBS profile/scene/sources.
//!
//! **Why a dedicated, dod-studio-owned profile and scene rather than letting
//! the user point at their own.** An earlier design had scene/profile pickers
//! — dropdowns over whatever the user already had — and switched into
//! whichever one was chosen for the batch. That still left the batch
//! rewriting *that* profile's canvas/output resolution and recording
//! directory out from under it, which is exactly the kind of clobbering
//! `cfg_scan.rs`'s "detect and warn, never write" policy exists to prevent
//! for the game's own `.cfg` files. A profile/scene dod-studio creates and
//! names itself sidesteps the whole problem: nothing it writes here can ever
//! touch a setting or source the user actually built for something else.
//! What it does change of theirs is live state: which profile and scene OBS
//! is on, and the mute of every sound input but ours that the clips would
//! hold (`own_sound`). That is written down and put back (`borrowed`).
//!
//! **Re-verified and repaired on every connect, not created once.** Nothing
//! stops a user opening the dod-studio profile/scene in OBS's own UI and
//! poking around — a setting drifting back is corrected the next time this
//! runs rather than trusted to have stayed put.
//!
//! **The window target.** `HL_WINDOW` was read directly off a real, working
//! OBS scene collection (`%APPDATA%\obs-studio\basic\scenes\*.json`) rather
//! than guessed — the window class in particular (`SDL_app`) is not
//! discoverable from documentation. Game/Window Capture sources re-resolve
//! their target on every tick, which is why this can be set before hl.exe has
//! ever launched: it's the same mechanism that lets a source configured once
//! keep finding the game across every later relaunch.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use serde_json::json;

use super::borrowed::{Loan, in_use};
use super::client::{
    ObsClient, ObsError, ObsPreflight, RECORD_SETTLE_TIMEOUT, SETTLE_WAIT_WORTH_LOGGING,
};
use super::encoder::{self, AdvancedEncoder, ObsRecordingQuality};
use crate::log_markdown;

/// The profile dod-studio owns. Never the user's own — see module docs.
pub const PROFILE_NAME: &str = "[DoD-Studio]";
/// The scene dod-studio owns, inside whatever scene collection is current.
/// Deliberately not a dedicated scene collection of its own — a collection is
/// the coarser "which show am I running" concept; adding one scene to
/// whatever the user already has open is the smaller, less disruptive move.
pub const SCENE_NAME: &str = "[DoD-Studio] Capture";
// Bracket-prefixed to match PROFILE_NAME/SCENE_NAME's convention, and to
// keep these from colliding with a source someone already made by hand —
// source names are global across a whole scene collection, not scoped to
// one scene, so an unprefixed "Game Capture" is exactly the kind of name a
// manual setup would already be using. ensure_scene_item below still covers
// a collision if one somehow happens anyway (reuses/re-places the existing
// source rather than failing), this just makes it far less likely to.
pub(super) const GAME_CAPTURE_SOURCE: &str = "[DoD-Studio] Game Capture";
pub(super) const GAME_AUDIO_SOURCE: &str = "[DoD-Studio] Game Audio";
/// `title:class:executable` — DoD 1.3's hl.exe window, confirmed empirically
/// (see module docs). If a future engine/launcher build changes any of the
/// three, this stops matching and needs re-capturing the same way.
const HL_WINDOW: &str = "Day of Defeat:SDL_app:hl.exe";

/// The profile settings OBS asks for a restart over when it switches between
/// two profiles that differ in them (measured, OBS 33.0.3).
const SOUND_SETTINGS: [&str; 2] = ["SampleRate", "ChannelSetup"];

/// [`ObsClient::refuse_if_busy`] for the OBS at `address`, with a long wait
/// logged. One that another [`Loan`] has is in use, and asked nothing: its
/// recording is not the user's to stop.
pub fn refuse_if_busy(
    client: &mut ObsClient,
    address: &str,
    cancel: &AtomicBool,
) -> Result<(), ObsError> {
    if in_use(address) {
        return Err(ObsError::InUse);
    }
    let waited = client.refuse_if_busy(cancel)?;
    if let Some(waited) = waited.filter(|w| *w >= SETTLE_WAIT_WORTH_LOGGING) {
        log_markdown(&crate::messages::obs_waited_before_batch(
            waited.as_millis(),
        ));
    }
    Ok(())
}

/// Test Connection: [`set_up`] as for a batch, and OBS put back.
///
/// Callers must call [`refuse_if_busy`] first, as for
/// [`ensure_dod_studio_setup`].
pub fn try_setup(
    client: &mut ObsClient,
    address: (&str, &str),
    size: (i32, i32, i32),
    quality: ObsRecordingQuality,
) -> Result<ObsPreflight, ObsError> {
    let (loan, mut found) = set_up(client, address, size, quality)?;
    found.warnings.extend(loan.give_back());
    Ok(found)
}

/// Takes the OBS at `address` (with its password), sets it up for recording
/// and checks it, for as long as the [`Loan`] is held. While another loan has
/// OBS it fails: what is there may be the user's own, and not to be judged.
/// When the set-up fails, OBS is put back first, and the error says so if
/// that has to wait.
pub(super) fn set_up(
    client: &mut ObsClient,
    (address, password): (&str, &str),
    (width, height, fps): (i32, i32, i32),
    quality: ObsRecordingQuality,
) -> Result<(Loan, ObsPreflight), ObsError> {
    let mut loan = Loan::take(address, password).ok_or(ObsError::InUse)?;
    // A profile bundles the video settings, so switching it changes what the
    // check is about to look at.
    let found = ensure_dod_studio_setup(client, &mut loan, width, height, fps, quality).and_then(
        |own_sound_heard| {
            let mut found = client.preflight(width, height)?;
            found.warnings.extend(own_sound_heard.clone());
            found.own_sound_heard = own_sound_heard;
            Ok(found)
        },
    );
    match found {
        Ok(found) => Ok((loan, found)),
        Err(e) => Err(loan.give_back_after(e)),
    }
}

/// [`set_up`] once more for the batch that has the `loan`, after its
/// connection dropped. OBS may have closed and come back on what it last
/// saved: another profile or scene, or the user's sound heard again. Nothing
/// says whether it did, so all of it is made sure of, before the next
/// recording. Fails, with OBS left as it is, while something records or
/// streams: the user's own, since the batch's last clip gets as long to
/// finish as before any start.
///
/// Gives `own_sound::mute`'s warning, as the first set-up does.
pub(super) fn set_up_again(
    client: &mut ObsClient,
    loan: &mut Loan,
    (width, height, fps): (i32, i32, i32),
    quality: ObsRecordingQuality,
    cancel: &AtomicBool,
) -> Result<Option<String>, ObsError> {
    client.refuse_if_busy_within(cancel, RECORD_SETTLE_TIMEOUT)?;
    ensure_dod_studio_setup(client, loan, width, height, fps, quality)
}

/// Ensures the dod-studio-owned profile, scene, sources, video settings and
/// mute state all exist and are correct — creating anything missing,
/// repairing anything drifted — then switches into the profile and scene.
/// What it changes of the user's is put back when `loan` ends. Gives
/// `own_sound::mute`'s warning.
///
/// `width`/`height`/`fps` are the game's own capture
/// resolution and the OBS-mode output rate (the same "Capture FPS" field
/// frame-sequence mode uses) — canvas and output both get set to the game's
/// resolution, avoiding the double-scale `ObsClient::preflight` otherwise
/// warns about.
///
/// Callers must make sure first that OBS isn't busy
/// ([`ObsClient::refuse_if_busy`]) — this function assumes that's already
/// been checked and switches live state unconditionally.
fn ensure_dod_studio_setup(
    client: &mut ObsClient,
    loan: &mut Loan,
    width: i32,
    height: i32,
    fps: i32,
    quality: ObsRecordingQuality,
) -> Result<Option<String>, ObsError> {
    let roots = encoder::config_roots();
    setup_with_config_roots(client, loan, width, height, fps, quality, &roots)
}

/// [`ensure_dod_studio_setup`], looking for OBS's profile folders under
/// `roots` (tests point it at a temporary folder).
fn setup_with_config_roots(
    client: &mut ObsClient,
    loan: &mut Loan,
    width: i32,
    height: i32,
    fps: i32,
    quality: ObsRecordingQuality,
    roots: &[PathBuf],
) -> Result<Option<String>, ObsError> {
    // First, while nothing has changed: without the collection's name, its
    // scene and mutes could not be put back.
    let collection = loan.check_leftovers(client)?;
    let previous_profile = ensure_profile(client, loan)?;
    // Before the video settings: rebuilding the outputs (see
    // ensure_recording_settings) switches profiles, which reloads the
    // profile's own canvas and frame rate. Best-effort: OBS still records if
    // these can't be set, just at whatever quality the profile was left on.
    if let Err(e) = ensure_recording_settings(client, previous_profile.as_deref(), quality, roots) {
        log_markdown(&crate::messages::obs_recording_quality_not_set(
            PROFILE_NAME,
            e,
        ));
        // A failure between the rebuild's two switches leaves OBS on the
        // other profile, often the user's own, and everything below writes to
        // whichever profile is current.
        ensure_on_own_profile(client)?;
    }
    client.set_video_settings(width, height, fps, 1)?;
    ensure_scene_and_sources(client, loan, &collection, width, height)?;
    super::own_sound::mute(client, loan, &collection)
}

/// Puts OBS on our profile, made first if it isn't there, and gives the one
/// it was on when that was another.
fn ensure_profile(client: &mut ObsClient, loan: &mut Loan) -> Result<Option<String>, ObsError> {
    let (profiles, current) = client.profile_list()?;
    // Ahead of the create, which switches OBS to the new profile itself.
    if current != PROFILE_NAME {
        loan.leaving_profile(&current, sound_settings(client));
    } else if loan.owed_sound().is_none() {
        log_markdown(&crate::messages::obs_setup::already_on_ours(PROFILE_NAME));
    }
    if !profiles.iter().any(|p| p == PROFILE_NAME) {
        client.create_profile(PROFILE_NAME)?;
        log_markdown(&crate::messages::obs_setup::profile_created(PROFILE_NAME));
    }
    let left = (current != PROFILE_NAME).then_some(current);
    if left.is_some() {
        client.set_profile(PROFILE_NAME)?;
        log_markdown(&crate::messages::obs_setup::profile_switched(PROFILE_NAME));
    }
    if let Some(users) = loan.owed_sound() {
        share_sound_settings(client, users);
    }
    Ok(left)
}

/// Gives our profile, the current one, the sound settings of the user's.
///
/// OBS's question holds a switch up until the user answers it, which fails
/// the check or batch. With the same settings in both profiles only the very
/// first switch can ask, not the way back or any later one. Best-effort: at
/// worst OBS asks.
pub(super) fn share_sound_settings(client: &mut ObsClient, users: &[String]) {
    let ours = sound_settings(client);
    for (name, (users, ours)) in SOUND_SETTINGS.iter().zip(users.iter().zip(&ours)) {
        if users != ours {
            let _ = client.set_profile_parameter("Audio", name, users);
        }
    }
}

/// The current profile's [`SOUND_SETTINGS`], none when OBS won't tell.
fn sound_settings(client: &mut ObsClient) -> Vec<String> {
    let mut read = |name| effective_setting(client, "Audio", name);
    let read: Result<_, _> = SOUND_SETTINGS.iter().map(|name| read(name)).collect();
    read.unwrap_or_default()
}

/// A setting of the current profile: OBS's default where none is set.
fn effective_setting(
    client: &mut ObsClient,
    category: &str,
    name: &str,
) -> Result<String, ObsError> {
    let (current, default) = client.profile_parameter(category, name)?;
    Ok(if current.is_empty() { default } else { current })
}

/// Switches back to `PROFILE_NAME` if OBS is on any other profile, and fails
/// if it can't: provisioning must never write the user's own profile.
fn ensure_on_own_profile(client: &mut ObsClient) -> Result<(), ObsError> {
    let (_, current) = client.profile_list()?;
    if current != PROFILE_NAME {
        client.set_profile(PROFILE_NAME)?;
    }
    Ok(())
}

/// The recording settings DoD Studio's profile records with (#645, #1060),
/// as `(category, name, value)` for `SetProfileParameter`.
///
/// - **Advanced output mode with a fast NVENC setup** when `advanced` is
///   given (see `encoder`): Simple mode's NVENC setup can't keep up with
///   120 fps at 1440p. Its encoder settings live in `recordEncoder.json`,
///   which `encoder` writes; the rest is here: standard recording (custom
///   FFmpeg output ignores `SetRecordDirectory`), track 1, no split files.
/// - **Otherwise Simple output mode at "Indistinguishable quality"** (`HQ`):
///   constant QP (16 on NVENC at 2560x1440, read from OBS 32.2.2's log). A
///   new profile records "Same as stream" instead: 6 Mbps CBR, a sixtieth of
///   that for the same clip. Simple mode's settings are written in both
///   cases, so a switch back to it finds them right.
/// - **The encoder OBS picked for this PC** (`default_encoder`, OBS's own
///   default for a new profile): the hardware encoder when there is one.
///   Setting it back undoes a change to x264, which can't keep up with a
///   high-rate capture on most CPUs.
/// - **Hybrid MP4** where OBS has it (30.2 and later): a file OBS was killed
///   while writing still plays to the moment it died, and the finished file is
///   a plain MP4 every editor opens. Older OBS keeps whatever it had.
/// - **No replay buffer**: it would hold the recording output.
/// - **Rec. 709, limited range, NV12** (I444 for the 4:4:4 choice): OBS's own defaults, and what the
///   render step and video editors assume of an H.264/HEVC file. Full range
///   or an HDR colour space here would give washed-out or crushed blacks in
///   an editor that reads the file as limited-range Rec. 709.
fn recording_settings(
    obs_version: &str,
    default_encoder: &str,
    advanced: Option<&AdvancedEncoder>,
) -> Vec<(&'static str, &'static str, String)> {
    let mode = if advanced.is_some() {
        "Advanced"
    } else {
        "Simple"
    };
    let mut wanted = vec![
        ("Output", "Mode", mode.to_string()),
        ("SimpleOutput", "RecQuality", "HQ".to_string()),
        ("SimpleOutput", "RecRB", "false".to_string()),
        (
            "Video",
            "ColorFormat",
            advanced.map_or("NV12", |a| a.color_format).to_string(),
        ),
        ("Video", "ColorSpace", "709".to_string()),
        ("Video", "ColorRange", "Partial".to_string()),
    ];
    if !default_encoder.is_empty() {
        wanted.push(("SimpleOutput", "RecEncoder", default_encoder.to_string()));
    }
    let hybrid = version_at_least(obs_version, (30, 2));
    if hybrid {
        wanted.push(("SimpleOutput", "RecFormat2", "hybrid_mp4".to_string()));
    }
    if let Some(enc) = advanced {
        wanted.extend([
            ("AdvOut", "RecType", "Standard".to_string()),
            ("AdvOut", "RecEncoder", enc.id.to_string()),
            ("AdvOut", "RecTracks", "1".to_string()),
            ("AdvOut", "RecRB", "false".to_string()),
            ("AdvOut", "RecSplitFile", "false".to_string()),
        ]);
        if hybrid {
            wanted.push(("AdvOut", "RecFormat2", "hybrid_mp4".to_string()));
        }
    }
    wanted
}

/// Whether `version` (`32.2.2`, `30.2.0-beta1`) is at least `min`.
pub(super) fn version_at_least(version: &str, min: (u32, u32)) -> bool {
    let mut parts = version
        .split(|c: char| !c.is_ascii_digit())
        .map(|p| p.parse::<u32>().unwrap_or(0));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    (major, minor) >= min
}

/// Puts the profile's recording settings to [`recording_settings`], on the
/// profile that is current (ours: called right after `ensure_profile`).
///
/// OBS reads them only when it rebuilds its outputs, and a write through
/// obs-websocket doesn't rebuild them: measured on OBS 32.2.2, changing the
/// quality preset that way made the next `StartRecord` fail with an error box
/// in OBS. A profile switch rebuilds them, so after any change this switches
/// to another profile and straight back. Nothing is written when everything
/// already matches, which is every connect after the first.
fn ensure_recording_settings(
    client: &mut ObsClient,
    previous_profile: Option<&str>,
    quality: ObsRecordingQuality,
    roots: &[PathBuf],
) -> Result<(), ObsError> {
    let version = client.obs_version()?;
    let (_, default_encoder) = client.profile_parameter("SimpleOutput", "RecEncoder")?;
    let mut changed = Vec::new();
    let advanced = encoder::advanced_encoder(quality, &default_encoder, &version)
        .and_then(|enc| write_encoder_file(client, &enc, roots, &mut changed).then_some(enc));
    for (category, name, value) in recording_settings(&version, &default_encoder, advanced.as_ref())
    {
        let effective = effective_setting(client, category, name)?;
        if effective != value {
            client.set_profile_parameter(category, name, &value)?;
            changed.push(format!("{name} {effective} → {value}"));
        }
    }
    if changed.is_empty() {
        return Ok(());
    }
    let (profiles, _) = client.profile_list()?;
    let other = previous_profile
        .map(str::to_string)
        .or_else(|| profiles.into_iter().find(|p| p != PROFILE_NAME));
    match other {
        Some(other) => {
            client.set_profile(&other)?;
            client.set_profile(PROFILE_NAME)?;
        }
        None => log_markdown(&crate::messages::obs_only_profile_applies_next_start(
            PROFILE_NAME,
        )),
    }
    log_markdown(&crate::messages::obs_recording_settings_set(
        PROFILE_NAME,
        changed.join(", "),
    ));
    Ok(())
}

/// The `basic.ini` key `write_encoder_file` marks the profile with.
const MARKER_CATEGORY: &str = "DoDStudio";
const MARKER_KEY: &str = "ProvisionMarker";

/// Writes `enc`'s settings into the current profile's `recordEncoder.json`
/// and says whether Advanced mode can use them. False, logged, when the
/// profile's folder can't be found or written: Simple mode then records as
/// before #1060, never Advanced mode on whatever encoder settings happen to
/// be there (OBS's NVENC defaults are 10 Mbps CBR).
///
/// The folder is found by a fresh marker written through obs-websocket,
/// which saves `basic.ini` on every write.
fn write_encoder_file(
    client: &mut ObsClient,
    enc: &AdvancedEncoder,
    roots: &[PathBuf],
    changed: &mut Vec<String>,
) -> bool {
    let marker = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default()
        .to_string();
    let dir = client
        .set_profile_parameter(MARKER_CATEGORY, MARKER_KEY, &marker)
        .ok()
        .and_then(|()| encoder::find_profile_dir(roots, MARKER_KEY, &marker));
    let Some(dir) = dir else {
        log_markdown(&crate::messages::obs_profile_folder_not_found(PROFILE_NAME));
        return false;
    };
    match encoder::write_record_encoder(&dir, &enc.settings) {
        Ok(true) => {
            changed.push(format!("encoder settings → {}", enc.settings));
            true
        }
        Ok(false) => true,
        Err(e) => {
            log_markdown(&crate::messages::obs_encoder_file_not_written(
                dir.join("recordEncoder.json").display(),
                e,
                PROFILE_NAME,
            ));
            false
        }
    }
}

fn ensure_scene_and_sources(
    client: &mut ObsClient,
    loan: &mut Loan,
    collection: &str,
    width: i32,
    height: i32,
) -> Result<(), ObsError> {
    let scenes = client.scene_names()?;
    if !scenes.iter().any(|s| s == SCENE_NAME) {
        client.create_scene(SCENE_NAME)?;
        log_markdown(&crate::messages::obs_setup::scene_created(SCENE_NAME));
    }

    ensure_game_capture_source(client, width, height)?;
    ensure_game_audio_source(client)?;

    let current = client.current_scene()?;
    if current == SCENE_NAME {
        return Ok(());
    }
    loan.leaving_scene(collection, &current);
    client.set_scene(SCENE_NAME)?;
    log_markdown(&crate::messages::obs_setup::scene_switched(SCENE_NAME));
    Ok(())
}

fn ensure_game_capture_source(
    client: &mut ObsClient,
    width: i32,
    height: i32,
) -> Result<(), ObsError> {
    let settings = json!({
        "window": HL_WINDOW,
        "capture_mode": "window",
        "priority": 0,
        "anti_cheat_hook": false,
    });
    let existed = client
        .input_names()?
        .iter()
        .any(|i| i == GAME_CAPTURE_SOURCE);
    if existed {
        client.set_input_settings(GAME_CAPTURE_SOURCE, settings)?;
    } else {
        client.create_input(SCENE_NAME, GAME_CAPTURE_SOURCE, "game_capture", settings)?;
    }
    ensure_scene_item(client, GAME_CAPTURE_SOURCE, existed)?;
    // Best-effort: a canvas already matching the game's resolution (set just
    // above, in ensure_dod_studio_setup) makes this a no-op in practice, and a
    // source that's now in the scene is worth more than failing provisioning
    // over its bounding box specifically.
    if let Ok(item_id) = client.scene_item_id(SCENE_NAME, GAME_CAPTURE_SOURCE) {
        let _ = client.set_scene_item_bounds(SCENE_NAME, item_id, width as f64, height as f64);
    }
    Ok(())
}

fn ensure_game_audio_source(client: &mut ObsClient) -> Result<(), ObsError> {
    let settings = json!({
        "window": HL_WINDOW,
        "priority": 0,
    });
    let existed = client.input_names()?.iter().any(|i| i == GAME_AUDIO_SOURCE);
    if existed {
        client.set_input_settings(GAME_AUDIO_SOURCE, settings)?;
    } else {
        client.create_input(
            SCENE_NAME,
            GAME_AUDIO_SOURCE,
            "wasapi_process_output_capture",
            settings,
        )?;
    }
    ensure_scene_item(client, GAME_AUDIO_SOURCE, existed)?;
    unmute_game_audio(client);
    // Best-effort, like the bounds above: a clip a quarter second out of sync
    // still beats no clip.
    let target = super::GAME_AUDIO_SYNC_OFFSET_MS;
    match super::audio_sync::set_offset(client, GAME_AUDIO_SOURCE, target) {
        Ok(true) => log_markdown(&crate::messages::obs_audio_offset_set(
            GAME_AUDIO_SOURCE,
            target,
        )),
        Ok(false) => {}
        Err(e) => log_markdown(&crate::messages::obs_audio_offset_not_set(
            GAME_AUDIO_SOURCE,
            e,
        )),
    }
    Ok(())
}

/// Muted, it would make every clip silent. It is ours, so the mute isn't
/// written down to be put back. Best-effort, like its offset.
fn unmute_game_audio(client: &mut ObsClient) {
    match super::own_sound::unmute(client, GAME_AUDIO_SOURCE) {
        Ok(true) => log_markdown(&crate::messages::obs_setup::game_audio_unmuted(
            GAME_AUDIO_SOURCE,
        )),
        Ok(false) => {}
        Err(e) => log_markdown(&crate::messages::obs_setup::game_audio_not_unmuted(
            GAME_AUDIO_SOURCE,
            e,
        )),
    }
}

/// Makes sure `source` is actually placed in `SCENE_NAME` — only relevant
/// when the input `existed` already (inputs are global objects in
/// obs-websocket's model, so `create_input` above never ran for one, and
/// never added it to *this* scene). Confirmed necessary, not theoretical: an
/// input matching one of these exact names from an earlier manual setup
/// left `[DoD-Studio] Capture` created with no sources in it at all, since
/// `set_input_settings` repairs a global input's settings but places it
/// nowhere.
fn ensure_scene_item(client: &mut ObsClient, source: &str, existed: bool) -> Result<(), ObsError> {
    if !existed {
        return Ok(()); // create_input already added it to SCENE_NAME
    }
    if client.scene_item_id(SCENE_NAME, source).is_ok() {
        return Ok(()); // already placed here, nothing to do
    }
    client.create_scene_item(SCENE_NAME, source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::obs::borrowed;
    use crate::obs::fake_obs::{FakeObs, Reply, serve};
    use std::sync::{Arc, Mutex};

    /// Provisions `obs` at 1440p120 with `quality`, looking for the profile
    /// folder under `roots`. Gives the profile OBS is to go back to; the going
    /// back is `borrowed_tests.rs`'s.
    fn setup_with(
        obs: &FakeObs,
        quality: ObsRecordingQuality,
        roots: &[PathBuf],
    ) -> Result<Option<String>, ObsError> {
        let mut client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        let mut loan = Loan::take(&obs.url, "").expect("nothing else uses the fake");
        let done = setup_with_config_roots(&mut client, &mut loan, 2560, 1440, 120, quality, roots);
        let previous_profile = loan.owed_profile_of_test();
        borrowed::remove_files(&obs.url);
        done.map(|_| previous_profile)
    }

    /// Provisions at 1440p120 Standard, finding no profile folder.
    fn setup(obs: &FakeObs) -> Result<Option<String>, ObsError> {
        setup_with(obs, ObsRecordingQuality::Standard, &[])
    }

    fn recording_settings_simple(
        version: &str,
        encoder: &str,
    ) -> Vec<(&'static str, &'static str, String)> {
        recording_settings(version, encoder, None)
    }

    /// An OBS 33 on our profile with NVENC, whose profile folder lives under
    /// `root` (when given) and gets the marker the way OBS saves `basic.ini`.
    /// Gives the `SetProfileParameter` writes as `category/name=value`.
    fn nvenc_obs(root: Option<PathBuf>) -> (FakeObs, Arc<Mutex<Vec<String>>>) {
        let params = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&params);
        let obs = serve(move |kind, data| match kind {
            "GetProfileList" => Reply::ok(json!({
                "profiles": ["Mine", PROFILE_NAME],
                "currentProfileName": PROFILE_NAME,
            })),
            "GetVersion" => Reply::ok(json!({ "obsVersion": "33.0.0" })),
            "GetProfileParameter" => {
                let default = match data["parameterName"].as_str() {
                    Some("RecEncoder") => "nvenc",
                    _ => "",
                };
                Reply::ok(json!({ "parameterValue": "", "defaultParameterValue": default }))
            }
            "SetProfileParameter" => {
                let (cat, name, value) = (
                    data["parameterCategory"].as_str().unwrap_or_default(),
                    data["parameterName"].as_str().unwrap_or_default(),
                    data["parameterValue"].as_str().unwrap_or_default(),
                );
                log.lock().unwrap().push(format!("{cat}/{name}={value}"));
                if let Some(root) = &root {
                    let ini = root.join("basic/profiles/DoDStudio/basic.ini");
                    let mut text = std::fs::read_to_string(&ini).unwrap_or_default();
                    text.push_str(&format!("{name}={value}\n"));
                    std::fs::write(ini, text).unwrap();
                }
                Reply::ok(json!({}))
            }
            _ => Reply::ok(json!({})),
        });
        (obs, params)
    }

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "dodstudio-obs-provision-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("basic/profiles/DoDStudio")).unwrap();
        std::fs::create_dir_all(root.join("basic/profiles/Mine")).unwrap();
        root
    }

    /// With NVENC, the profile records in Advanced mode with the fast
    /// encoder settings written into its own folder (#1060), and OBS rebuilds
    /// its outputs to read them.
    #[test]
    fn nvenc_records_in_advanced_mode_with_the_fast_settings_file() {
        let root = temp_root("nvenc");
        let (obs, params) = nvenc_obs(Some(root.clone()));
        setup_with(
            &obs,
            ObsRecordingQuality::Standard,
            std::slice::from_ref(&root),
        )
        .expect("provisions");
        let params = params.lock().unwrap().clone();
        assert!(params.contains(&"Output/Mode=Advanced".to_string()));
        assert!(params.contains(&"AdvOut/RecEncoder=obs_nvenc_h264_tex".to_string()));
        assert!(params.contains(&"AdvOut/RecType=Standard".to_string()));
        let file: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("basic/profiles/DoDStudio/recordEncoder.json"))
                .expect("recordEncoder.json written in our profile's folder"),
        )
        .unwrap();
        assert_eq!(file["multipass"], "disabled");
        assert!(!root.join("basic/profiles/Mine/recordEncoder.json").exists());
        // Switched away and back so OBS reads the new file.
        assert_eq!(obs.sent("SetCurrentProfile"), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// No profile folder found: Simple mode, never Advanced mode on whatever
    /// encoder settings happen to be there.
    #[test]
    fn no_profile_folder_keeps_simple_mode() {
        let (obs, params) = nvenc_obs(None);
        setup(&obs).expect("provisions");
        let params = params.lock().unwrap().clone();
        assert!(params.contains(&"Output/Mode=Simple".to_string()));
        assert!(!params.iter().any(|p| p.starts_with("AdvOut/")));
    }

    /// The "OBS's own" choice switches a profile back to Simple mode.
    #[test]
    fn obs_simple_choice_switches_back_to_simple_mode() {
        let root = temp_root("simple");
        let (obs, params) = nvenc_obs(Some(root.clone()));
        setup_with(
            &obs,
            ObsRecordingQuality::ObsSimple,
            std::slice::from_ref(&root),
        )
        .expect("provisions");
        assert!(
            params
                .lock()
                .unwrap()
                .contains(&"Output/Mode=Simple".to_string())
        );
        assert!(
            !root
                .join("basic/profiles/DoDStudio/recordEncoder.json")
                .exists()
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// An OBS on the user's own profile, with ours recording "Same as
    /// stream", whose switch back to ours fails `failed_returns` times. Gives
    /// the profile each `SetVideoSettings` landed on.
    fn obs_whose_switch_back_fails(failed_returns: usize) -> (FakeObs, Arc<Mutex<Vec<String>>>) {
        let video_writes = Arc::new(Mutex::new(Vec::new()));
        let writes = Arc::clone(&video_writes);
        let mut current = "Mine".to_string();
        let mut switches_to_ours = 0;
        let obs = serve(move |kind, data| match kind {
            "GetProfileList" => Reply::ok(json!({
                "profiles": ["Mine", PROFILE_NAME],
                "currentProfileName": current,
            })),
            "SetCurrentProfile" => {
                let to = data["profileName"].as_str().unwrap_or_default();
                if to == PROFILE_NAME {
                    switches_to_ours += 1;
                    // The first is ensure_profile's; the rest come back from
                    // the rebuild's switch away.
                    if switches_to_ours > 1 && switches_to_ours - 1 <= failed_returns {
                        return Reply::err("profile switch failed");
                    }
                }
                current = to.to_string();
                Reply::ok(json!({}))
            }
            "GetVersion" => Reply::ok(json!({ "obsVersion": "32.2.2" })),
            "GetProfileParameter" => {
                let value = match data["parameterName"].as_str() {
                    Some("RecQuality") => "Stream",
                    _ => "",
                };
                Reply::ok(json!({ "parameterValue": value, "defaultParameterValue": "" }))
            }
            "SetVideoSettings" => {
                writes.lock().unwrap().push(current.clone());
                Reply::ok(json!({}))
            }
            _ => Reply::ok(json!({})),
        });
        (obs, video_writes)
    }

    /// The quality rebuild switches to the user's profile and back; when the
    /// way back fails, the video settings must still land on ours.
    #[test]
    fn a_failed_switch_back_never_writes_the_users_profile() {
        let (obs, video_writes) = obs_whose_switch_back_fails(1);
        let previous_profile = setup(&obs).expect("provisions");
        assert_eq!(previous_profile.as_deref(), Some("Mine"));
        assert_eq!(
            *video_writes.lock().unwrap(),
            vec![PROFILE_NAME.to_string()]
        );

        let (obs, video_writes) = obs_whose_switch_back_fails(usize::MAX);
        assert!(setup(&obs).is_err());
        assert!(video_writes.lock().unwrap().is_empty());
    }

    /// The settings that changed are written, then OBS switches away and
    /// back so it rebuilds its outputs with them.
    #[test]
    fn changed_settings_are_written_and_applied_by_a_round_trip() {
        let (obs, video_writes) = obs_whose_switch_back_fails(0);
        setup(&obs).expect("provisions");
        assert_eq!(
            *video_writes.lock().unwrap(),
            vec![PROFILE_NAME.to_string()]
        );
        assert_eq!(obs.sent("SetCurrentProfile"), 3);
        assert!(obs.sent("SetProfileParameter") >= 1);
        // The fake reads the offset as 0, so it goes through -1 first
        // (`audio_sync::steps`).
        assert_eq!(obs.sent("GetInputAudioSyncOffset"), 1);
        assert_eq!(obs.sent("SetInputAudioSyncOffset"), 2);
    }

    fn value<'a>(wanted: &'a [(&str, &str, String)], name: &str) -> Option<&'a str> {
        wanted
            .iter()
            .find(|(_, n, _)| *n == name)
            .map(|(_, _, v)| v.as_str())
    }

    /// "Same as stream" (a new profile's default) is 6 Mbps CBR: the profile
    /// must ask for the constant-quality preset instead, in Simple mode,
    /// whose settings obs-websocket can write.
    #[test]
    fn records_at_constant_quality_in_simple_mode() {
        let wanted = recording_settings_simple("32.2.2", "nvenc");
        assert_eq!(value(&wanted, "Mode"), Some("Simple"));
        assert_eq!(value(&wanted, "RecQuality"), Some("HQ"));
        assert_eq!(value(&wanted, "RecRB"), Some("false"));
    }

    /// The encoder is whatever OBS picked for this PC, never one named here.
    #[test]
    fn keeps_the_encoder_obs_picked_for_this_pc() {
        let amd = recording_settings_simple("32.2.2", "amd");
        assert_eq!(value(&amd, "RecEncoder"), Some("amd"));
        let unknown = recording_settings_simple("32.2.2", "");
        assert_eq!(value(&unknown, "RecEncoder"), None);
    }

    /// Hybrid MP4 arrived in OBS 30.2; an older OBS keeps its container.
    #[test]
    fn hybrid_mp4_only_where_obs_has_it() {
        assert_eq!(
            value(&recording_settings_simple("30.2.0", "nvenc"), "RecFormat2"),
            Some("hybrid_mp4")
        );
        assert_eq!(
            value(
                &recording_settings_simple("31.0.0-beta1", "nvenc"),
                "RecFormat2"
            ),
            Some("hybrid_mp4")
        );
        assert_eq!(
            value(&recording_settings_simple("30.1.2", "nvenc"), "RecFormat2"),
            None
        );
        assert_eq!(
            value(&recording_settings_simple("29.1.3", "nvenc"), "RecFormat2"),
            None
        );
        assert_eq!(
            value(&recording_settings_simple("?", "nvenc"), "RecFormat2"),
            None
        );
    }
}
