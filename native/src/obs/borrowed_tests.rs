use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::super::ObsSession;
use super::super::client::ObsPreflight;
use super::super::fake_obs::{FakeObs, Reply, serve_all};
use super::super::provision::{self, GAME_AUDIO_SOURCE, GAME_CAPTURE_SOURCE};
use super::super::take_folders::TakeFolders;
use super::*;
use crate::patch::ObsConfig;
use crate::test_support::Scratch;

const MINE: &str = "Mine";
const LIVE: &str = "Live";
const DESKTOP: &str = "Desktop Audio";
const MIC: &str = "Mic/Aux";
const PICTURE: &str = "Logo";

/// An input as OBS lists it among a scene's items.
fn source(name: &str) -> serde_json::Value {
    json!({ "sourceName": name, "sourceType": "OBS_SOURCE_TYPE_INPUT", "isGroup": null })
}

/// A scene or a group in another scene.
fn scene_in_scene(name: &str, is_group: bool) -> serde_json::Value {
    json!({ "sourceName": name, "sourceType": "OBS_SOURCE_TYPE_SCENE", "isGroup": is_group })
}

/// The user's OBS as a fake keeps it between requests.
#[derive(Debug, Clone, PartialEq)]
struct State {
    /// OBS is running.
    open: bool,
    profile: String,
    collection: String,
    scenes: Vec<String>,
    scene: String,
    /// OBS's own sound inputs, by their place in Settings > Audio.
    own_sound: BTreeMap<&'static str, &'static str>,
    /// What is in each scene or group, as OBS lists it.
    items: BTreeMap<&'static str, Vec<serde_json::Value>>,
    muted: BTreeSet<String>,
    /// The inputs OBS won't mute, with its status code.
    stays_heard: BTreeMap<&'static str, u16>,
    /// OBS is gone right after it mutes an input, before it answers.
    gone_after_mute: bool,
    recording: bool,
    /// The user is streaming.
    streaming: bool,
    /// The connection drops, once, as this request comes.
    drops_at: Option<&'static str>,
    /// The user closes OBS as this request comes: it and every later one get
    /// "not ready" while `closing`, until OBS is gone.
    closes_at: Option<&'static str>,
    closing: bool,
    /// Requests OBS refuses.
    refuses: Vec<&'static str>,
    /// Profile settings that were written, by profile and name.
    settings: BTreeMap<(String, String), String>,
    /// How often OBS asked for a restart: at a switch between two profiles
    /// whose sound settings differ.
    restart_questions: usize,
    /// Nobody answers that question: the switch is made, but its request gets
    /// no answer, nor does any later one when this says `true`.
    unanswered: Option<bool>,
}

impl State {
    fn setting(&self, profile: &str, name: &str) -> String {
        let key = (profile.to_string(), name.to_string());
        self.settings.get(&key).cloned().unwrap_or_default()
    }
}

/// A user's own OBS: on their profile and scene, both sound inputs heard.
struct UsersObs {
    fake: FakeObs,
    state: Arc<Mutex<State>>,
}

impl UsersObs {
    fn new() -> Self {
        let state = Arc::new(Mutex::new(State {
            open: true,
            profile: MINE.into(),
            collection: "Untitled".into(),
            scenes: vec![LIVE.into(), "Break".into()],
            scene: LIVE.into(),
            own_sound: BTreeMap::from([("desktop1", DESKTOP), ("mic1", MIC)]),
            items: BTreeMap::from([(
                SCENE_NAME,
                vec![source(GAME_CAPTURE_SOURCE), source(GAME_AUDIO_SOURCE)],
            )]),
            muted: BTreeSet::new(),
            stays_heard: BTreeMap::new(),
            gone_after_mute: false,
            recording: false,
            streaming: false,
            drops_at: None,
            closes_at: None,
            closing: false,
            refuses: Vec::new(),
            settings: BTreeMap::new(),
            restart_questions: 0,
            unanswered: None,
        }));
        let obs = Arc::clone(&state);
        let fake = serve_all(move |kind, data| answer(&mut obs.lock().unwrap(), kind, data));
        remove_files(&fake.url);
        Self { fake, state }
    }

    fn now(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    /// The user (or OBS itself) changes something.
    fn change(&self, how: impl FnOnce(&mut State)) {
        how(&mut self.state.lock().unwrap());
    }

    fn config(&self) -> ObsConfig {
        let (host, port) = self
            .fake
            .url
            .trim_start_matches("ws://")
            .rsplit_once(':')
            .unwrap();
        ObsConfig {
            host: host.into(),
            port: port.parse().unwrap(),
            ..ObsConfig::default()
        }
    }

    /// Test Connection, as Studio's `obs_test_connection` runs it.
    fn check(&self) -> Result<(), ObsError> {
        let mut client = ObsClient::connect(&self.fake.url, "")?;
        provision::refuse_if_busy(&mut client, &self.fake.url, &AtomicBool::new(false))?;
        let address = (&*self.fake.url, "");
        let quality = Default::default();
        let found = provision::try_setup(&mut client, address, (1280, 720, 120), quality)?;
        assert_eq!(found.current_profile, PROFILE_NAME, "set up for the report");
        Ok(())
    }

    fn start_batch(&self) -> Result<ObsSession, ObsError> {
        self.start_batch_into(vec![PathBuf::from("unused")])
    }

    fn start_batch_into(&self, clips: Vec<PathBuf>) -> Result<ObsSession, ObsError> {
        self.start_batch_and_check(clips)
            .map(|(session, _)| session)
    }

    fn start_batch_and_check(
        &self,
        clips: Vec<PathBuf>,
    ) -> Result<(ObsSession, ObsPreflight), ObsError> {
        let folders = TakeFolders::by_demo(vec![clips]);
        let cancel = Arc::new(AtomicBool::new(false));
        ObsSession::start(&self.config(), folders, 1280, 720, 120, cancel)
    }

    /// A batch's session, OBS set up for it.
    fn batch(&self) -> ObsSession {
        let session = self.start_batch().expect("the batch starts");
        self.assert_set_up();
        session
    }

    /// OBS that closed is opened again.
    fn reopen(&self) {
        self.change(|o| (o.closes_at, o.closing) = (None, false));
    }

    /// OBS closed and came back on the user's own setup, `muted` as it was
    /// last saved, with Studio's connection dropping at its next `request`.
    fn restart_on_own_setup(&self, request: &'static str, muted: &[&str]) {
        self.change(|o| {
            (o.profile, o.scene) = (MINE.into(), LIVE.into());
            o.muted = muted.iter().map(|input| input.to_string()).collect();
            o.recording = false;
            o.drops_at = Some(request);
        });
    }

    fn assert_set_up(&self) {
        let now = self.now();
        assert_eq!((&*now.profile, &*now.scene), (PROFILE_NAME, SCENE_NAME));
        for own in now.own_sound.values() {
            assert!(now.muted.contains(*own), "{own} is muted");
        }
    }

    fn assert_own_setup(&self) {
        let now = self.now();
        assert_eq!((&*now.profile, &*now.scene), (MINE, LIVE));
        assert_eq!(now.muted, BTreeSet::new());
        assert_eq!(read_owed(&self.fake.url), Owed::default());
    }
}

impl Drop for UsersObs {
    fn drop(&mut self) {
        remove_files(&self.fake.url);
    }
}

fn answer(obs: &mut State, kind: &str, data: &serde_json::Value) -> Option<Reply> {
    if !obs.open {
        return None;
    }
    if obs.drops_at.take_if(|at| *at == kind).is_some() {
        return None;
    }
    obs.closing |= obs.closes_at == Some(kind);
    if obs.closing {
        return Some(Reply::not_ready());
    }
    if obs.refuses.contains(&kind) {
        return Some(Reply::err("refused"));
    }
    let text = |key: &str| data[key].as_str().unwrap_or_default().to_string();
    let input = text("inputName");
    let mut in_scenes = obs.items.values().flatten();
    let is_input = obs.own_sound.values().any(|own| *own == input)
        || in_scenes.any(|item| item["sourceName"] == *input && item["isGroup"].is_null());
    Some(match kind {
        "GetVersion" => Reply::ok(json!({
            "obsVersion": "30.0.0",
            "obsWebSocketVersion": "5.4.0",
            "availableRequests": super::super::client::REQUIRED_REQUESTS,
        })),
        "GetProfileList" => Reply::ok(json!({
            "profiles": [MINE, "Other", PROFILE_NAME],
            "currentProfileName": obs.profile,
        })),
        "SetCurrentProfile" => {
            let to = text("profileName");
            let sound = |profile: &str| match &*obs.setting(profile, "SampleRate") {
                "" => "48000".to_string(),
                rate => rate.to_string(),
            };
            let asks = sound(&obs.profile) != sound(&to);
            obs.restart_questions += usize::from(asks);
            obs.profile = to;
            if let Some(box_stays_up) = obs.unanswered.filter(|_| asks) {
                obs.open = !box_stays_up;
                return None;
            }
            Reply::ok(json!({}))
        }
        "GetProfileParameter" => {
            let name = text("parameterName");
            let default = match &*name {
                "SampleRate" => "48000",
                "ChannelSetup" => "Stereo",
                _ => "",
            };
            let value = obs.setting(&obs.profile, &name);
            Reply::ok(json!({ "parameterValue": value, "defaultParameterValue": default }))
        }
        "SetProfileParameter" => {
            let key = (obs.profile.clone(), text("parameterName"));
            obs.settings.insert(key, text("parameterValue"));
            Reply::ok(json!({}))
        }
        "GetSceneCollectionList" => Reply::ok(json!({
            "sceneCollections": ["Untitled", "Second"],
            "currentSceneCollectionName": obs.collection,
        })),
        "GetSceneList" => {
            let scenes = obs.scenes.iter().map(|s| json!({ "sceneName": s }));
            Reply::ok(json!({ "scenes": scenes.collect::<Vec<_>>() }))
        }
        "CreateScene" => {
            obs.scenes.push(text("sceneName"));
            Reply::ok(json!({}))
        }
        "GetCurrentProgramScene" => Reply::ok(json!({ "currentProgramSceneName": obs.scene })),
        "SetCurrentProgramScene" if obs.scenes.contains(&text("sceneName")) => {
            obs.scene = text("sceneName");
            Reply::ok(json!({}))
        }
        "SetCurrentProgramScene" => Reply::err("no such scene"),
        "GetSpecialInputs" => {
            let name = |place| (place, json!(obs.own_sound.get(place)));
            let places = ["desktop1", "desktop2", "mic1", "mic2", "mic3", "mic4"];
            Reply::ok(places.map(name).into_iter().collect())
        }
        "GetSceneItemList" | "GetGroupSceneItemList" => {
            let scene = text("sceneName");
            let mut in_scenes = obs.items.values().flatten();
            let is_group = in_scenes.any(|i| i["sourceName"] == *scene && i["isGroup"] == true);
            if is_group == (kind == "GetGroupSceneItemList") {
                Reply::ok(json!({ "sceneItems": obs.items.get(&*scene) }))
            } else {
                Reply::refused(602, "The specified source is of the other kind.")
            }
        }
        "GetInputMute" | "SetInputMute" if input == PICTURE => {
            Reply::refused(604, "The specified input does not support audio.")
        }
        "GetInputMute" if is_input => {
            Reply::ok(json!({ "inputMuted": obs.muted.contains(&input) }))
        }
        "SetInputMute" if obs.stays_heard.contains_key(&*input) => {
            Reply::refused(obs.stays_heard[&*input], "no")
        }
        "SetInputMute" if is_input => {
            if data["inputMuted"] == true {
                obs.muted.insert(input);
                if obs.gone_after_mute {
                    obs.open = false;
                    return None;
                }
            } else {
                obs.muted.remove(&input);
            }
            Reply::ok(json!({}))
        }
        "GetInputMute" | "SetInputMute" => Reply::err("no such input"),
        "GetRecordStatus" => Reply::ok(json!({ "outputActive": obs.recording })),
        "GetStreamStatus" => Reply::ok(json!({ "outputActive": obs.streaming })),
        "StartRecord" => {
            obs.recording = true;
            Reply::ok(json!({})).then_record_state("OBS_WEBSOCKET_OUTPUT_STARTED")
        }
        "StopRecord" => {
            obs.recording = false;
            Reply::ok(json!({ "outputPath": "no file" }))
                .then_record_state("OBS_WEBSOCKET_OUTPUT_STOPPED")
        }
        _ => Reply::ok(json!({})),
    })
}

/// Test Connection and batch after batch from one Studio: each ends with OBS
/// as the user had it.
#[test]
fn every_check_and_batch_gives_obs_back() {
    let obs = UsersObs::new();
    for _ in 0..2 {
        obs.check().expect("connects");
        obs.assert_own_setup();
        obs.batch().finish();
        obs.assert_own_setup();
    }
}

/// Its setup fails half way, or it ends before its game starts and drops its
/// session unfinished.
#[test]
fn a_batch_that_never_runs_gives_obs_back() {
    let obs = UsersObs::new();
    obs.change(|o| o.refuses = vec!["SetVideoSettings"]);
    obs.check().expect_err("OBS refused the video settings");
    assert!(obs.fake.sent("SetCurrentProfile") > 0, "OBS was changed");
    obs.assert_own_setup();
    obs.change(|o| o.refuses.clear());
    drop(obs.batch());
    obs.assert_own_setup();
}

#[test]
fn an_input_the_user_had_muted_stays_muted() {
    let obs = UsersObs::new();
    obs.change(|o| o.muted = BTreeSet::from([MIC.into()]));
    obs.batch().finish();
    let now = obs.now();
    assert_eq!(now.muted, BTreeSet::from([MIC.to_string()]));
    assert_eq!((&*now.profile, &*now.scene), (MINE, LIVE));
}

/// Every place in Settings > Audio is muted, whatever the user or an OBS in
/// another language calls it.
#[test]
fn every_sound_input_of_obs_is_muted_whatever_its_name() {
    let obs = UsersObs::new();
    let own = [
        ("desktop1", "Desktop-Audio"),
        ("desktop2", "Music"),
        ("mic1", "Blue Yeti"),
        ("mic2", "Mikrofon/AUX-Audio 2"),
        ("mic3", "Guest"),
        ("mic4", "Headset"),
    ];
    obs.change(|o| {
        o.own_sound = BTreeMap::from(own);
        o.muted = BTreeSet::from(["Headset".into()]);
    });
    let mut session = obs.batch();
    assert_eq!(
        obs.fake.sent("SetInputMute"),
        5,
        "not the one already muted"
    );
    session.finish();
    assert_eq!(obs.now().muted, BTreeSet::from(["Headset".to_string()]));
    assert_eq!(read_owed(&obs.fake.url), Owed::default());
}

/// A source the user put into DoD Studio's scene is heard in the clips, in a
/// group or another scene there too. It is muted like OBS's own sound, stays
/// where it is, and is heard again afterwards.
#[test]
fn a_sound_put_into_dod_studios_scene_is_muted_for_the_batch() {
    let obs = UsersObs::new();
    obs.change(|o| {
        let ours = o.items.get_mut(SCENE_NAME).unwrap();
        ours.extend([source("Music"), source(PICTURE), source("Quiet")]);
        ours.extend([scene_in_scene("Pack", true), scene_in_scene("Cam", false)]);
        o.items.insert("Pack", vec![source("Browser")]);
        // The same source again, and a scene that is looked into already.
        let cam = vec![
            source("Webcam"),
            source("Music"),
            scene_in_scene("Pack", true),
        ];
        o.items.insert("Cam", cam);
        o.items.insert(LIVE, vec![source("Alerts")]);
        o.muted = BTreeSet::from(["Quiet".into()]);
    });
    let before = obs.now();
    let mut session = obs.batch();
    let muted = [DESKTOP, MIC, "Music", "Quiet", "Browser", "Webcam"];
    assert_eq!(obs.now().muted, muted.map(String::from).into());
    assert_eq!(obs.now().items, before.items);
    session.finish();
    assert_eq!(obs.now().muted, before.muted);
    assert_eq!(read_owed(&obs.fake.url), Owed::default());
    assert_eq!(sound_warning(&obs), None, "the picture is no sound");
}

/// The game's sound is DoD Studio's own source: muted, every clip would be
/// silent, so it is unmuted for good.
#[test]
fn a_muted_game_audio_is_unmuted_and_stays_so() {
    let obs = UsersObs::new();
    obs.change(|o| o.muted = BTreeSet::from([GAME_AUDIO_SOURCE.into()]));
    let mut session = obs.batch();
    assert!(!obs.now().muted.contains(GAME_AUDIO_SOURCE));
    session.finish();
    obs.assert_own_setup();
}

/// The user's warning at a batch's start and at Test Connection, or neither.
fn sound_warning(obs: &UsersObs) -> Option<String> {
    let (session, found) = obs
        .start_batch_and_check(vec![PathBuf::from("unused")])
        .expect("the batch starts");
    drop(session);
    let mut client = ObsClient::connect(&obs.fake.url, "").unwrap();
    let address = (&*obs.fake.url, "");
    let quality = Default::default();
    let test = provision::try_setup(&mut client, address, (1280, 720, 120), quality).unwrap();
    let heard = found.own_sound_heard;
    assert_eq!(test.own_sound_heard, heard);
    if let Some(warning) = &heard {
        assert!(test.warnings.contains(warning), "Test Connection shows it");
    }
    heard
}

#[test]
fn a_sound_obs_will_not_mute_is_warned_about_and_the_batch_starts() {
    let obs = UsersObs::new();
    obs.change(|o| o.stays_heard = BTreeMap::from([(MIC, 500)]));
    let warning = sound_warning(&obs).expect("a warning");
    assert!(
        warning.contains(MIC) && !warning.contains(DESKTOP),
        "{warning}"
    );
    obs.assert_own_setup();
    obs.change(|o| o.stays_heard = BTreeMap::from([(MIC, 500), (DESKTOP, 703)]));
    let warning = sound_warning(&obs).expect("a warning");
    assert!(
        warning.contains("\"Desktop Audio\", \"Mic/Aux\""),
        "{warning}"
    );
    assert!(warning.contains("mute them in OBS"), "{warning}");
}

/// Told so, the user mutes it by hand: theirs, and it stays muted.
#[test]
fn a_mute_the_user_makes_after_the_warning_stays() {
    let obs = UsersObs::new();
    obs.change(|o| o.stays_heard = BTreeMap::from([(MIC, 500)]));
    let mut session = obs.start_batch().expect("the batch starts");
    obs.change(|o| {
        o.stays_heard.clear();
        o.muted.insert(MIC.into());
    });
    session.finish();
    assert_eq!(obs.now().muted, BTreeSet::from([MIC.to_string()]));
}

/// An input that is gone or of a kind this PC doesn't have, as in a scene
/// collection from a Mac: nothing of it is heard, and the others are muted.
#[test]
fn an_input_without_sound_is_no_warning() {
    for code in [600, 604] {
        let obs = UsersObs::new();
        obs.change(|o| o.stays_heard = BTreeMap::from([(DESKTOP, code)]));
        assert_eq!(sound_warning(&obs), None, "code {code}");
        let session = obs.start_batch().expect("the batch starts");
        assert_eq!(obs.now().muted, BTreeSet::from([MIC.to_string()]));
        drop(session);
        obs.assert_own_setup();
    }
}

#[test]
fn an_obs_that_will_not_list_its_sound_is_warned_about() {
    let obs = UsersObs::new();
    obs.change(|o| o.refuses = vec!["GetSpecialInputs"]);
    let warning = sound_warning(&obs).expect("a warning");
    assert_eq!(warning, obs_setup::OWN_SOUND_UNKNOWN);

    // What is in DoD Studio's scene is known all the same.
    obs.change(|o| {
        let ours = o.items.get_mut(SCENE_NAME).unwrap();
        ours.extend([source("Music"), source("Radio")]);
        o.stays_heard = BTreeMap::from([("Radio", 500)]);
    });
    let session = obs.start_batch().expect("the batch starts");
    assert_eq!(obs.now().muted, BTreeSet::from(["Music".to_string()]));
    drop(session);
    let warning = sound_warning(&obs).expect("a warning");
    assert!(warning.starts_with(obs_setup::OWN_SOUND_UNKNOWN));
    assert!(warning.contains("couldn't mute \"Radio\""), "{warning}");
}

/// It costs the sounds in that scene, not the batch, and the user is told.
#[test]
fn an_obs_that_will_not_list_a_scene_still_mutes_its_own_sound() {
    let obs = UsersObs::new();
    obs.change(|o| o.refuses = vec!["GetSceneItemList"]);
    let warning = sound_warning(&obs);
    assert_eq!(warning, Some(obs_setup::scene_sound_unknown(SCENE_NAME)));
    obs.batch().finish();
    obs.assert_own_setup();
}

#[test]
fn no_sound_of_its_own_or_all_of_it_muted_is_no_warning() {
    let obs = UsersObs::new();
    assert_eq!(sound_warning(&obs), None, "all of it muted by the batch");
    obs.change(|o| o.muted = BTreeSet::from([MIC.into(), DESKTOP.into()]));
    assert_eq!(sound_warning(&obs), None, "muted by the user");
    obs.change(|o| o.own_sound.clear());
    assert_eq!(sound_warning(&obs), None, "none switched on");
}

/// OBS closes while its sound is muted: the start fails at once, with OBS
/// owed what was changed, and no input more is asked.
#[test]
fn an_obs_that_closes_while_its_sound_is_muted_ends_the_start() {
    // The game's sound is asked about first.
    for (closes_at, asked) in [
        ("GetSpecialInputs", 1),
        ("GetSceneItemList", 1),
        ("SetInputMute", 2),
    ] {
        let obs = UsersObs::new();
        obs.change(|o| o.closes_at = Some(closes_at));
        assert!(obs.start_batch().is_err());
        assert_eq!(obs.fake.sent("GetInputMute"), asked, "{closes_at}");
        obs.reopen();
        obs.check().expect("connects");
        obs.assert_own_setup();
    }
}

/// OBS mutes an input and is gone before it says so: written down first, so
/// the input is heard again afterwards.
#[test]
fn a_mute_that_was_never_confirmed_is_put_back() {
    let obs = UsersObs::new();
    obs.change(|o| o.gone_after_mute = true);
    assert!(obs.start_batch().is_err());
    assert!(!obs.now().muted.is_empty(), "OBS did mute it");
    obs.change(|o| (o.open, o.gone_after_mute) = (true, false));
    obs.check().expect("connects");
    obs.assert_own_setup();
}

/// What the user changed during the batch is theirs, and stays.
#[test]
fn what_the_user_changed_during_a_batch_stays() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    obs.change(|o| {
        o.profile = "Other".into();
        o.scene = "Break".into();
        o.muted.remove(MIC);
    });
    obs.fake.requests.lock().unwrap().clear();
    session.finish();
    let now = obs.now();
    assert_eq!((&*now.profile, &*now.scene), ("Other", "Break"));
    assert_eq!(now.muted, BTreeSet::new());
    assert_eq!(obs.fake.sent("SetCurrentProfile"), 0);
    assert_eq!(obs.fake.sent("SetCurrentProgramScene"), 0);
    assert_eq!(obs.fake.sent("SetInputMute"), 1, "only the desktop sound");
    assert_eq!(read_owed(&obs.fake.url), Owed::default());
}

/// OBS no longer knows it by the name it was muted under, so the log says
/// which one to look for. The rest is put back.
#[test]
fn a_source_renamed_during_a_batch_is_named_in_the_log() {
    let obs = UsersObs::new();
    obs.change(|o| {
        o.own_sound.insert("mic1", "Old Mic Name");
    });
    let mut session = obs.batch();
    let log = || std::fs::read_to_string(crate::activity_log_path()).unwrap();
    // An earlier run's log may have the same line.
    let before = log().len();
    obs.change(|o| {
        o.own_sound.insert("mic1", "New Mic Name");
        o.muted.remove("Old Mic Name");
        o.muted.insert("New Mic Name".into());
    });
    session.finish();
    assert_eq!(obs.now().muted, BTreeSet::from(["New Mic Name".into()]));
    assert_eq!(read_owed(&obs.fake.url), Owed::default());
    let log = log();
    let mut added = log.get(before..).unwrap_or(&log).lines();
    let line = added.find(|line| line.contains("`Old Mic Name` again"));
    assert!(line.expect("a line for it").contains("If you renamed it"));
}

/// Between two batches the user moves to another profile and scene: the
/// second batch gives those back, not the first one's.
#[test]
fn a_later_batch_gives_back_what_the_user_moved_to() {
    let obs = UsersObs::new();
    obs.batch().finish();
    obs.change(|o| {
        o.profile = "Other".into();
        o.scene = "Break".into();
        o.muted.insert(MIC.into());
    });
    let before = obs.now();
    obs.batch().finish();
    assert_eq!(obs.now(), before);
}

/// OBS closed mid-batch and opened again comes up as it was closed. The next
/// connection, the check of a later batch or a Test Connection, puts it back.
#[test]
fn an_obs_closed_before_the_batch_ended_is_given_back_at_the_next_connection() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    obs.change(|o| o.open = false);
    let warning = session.finish().expect("a warning for the user");
    assert!(warning.contains("Before you stream"), "{warning}");
    assert_eq!(obs.now().profile, PROFILE_NAME);
    obs.change(|o| o.open = true);
    obs.check().expect("connects");
    obs.assert_own_setup();
}

/// OBS closed while a Test Connection or a batch's start still sets it up:
/// the error in the window says that the user's own setup isn't back, and
/// doesn't take a closing OBS for a recording one.
#[test]
fn a_setup_that_fails_as_obs_closes_says_what_is_not_back() {
    for is_batch in [false, true] {
        let obs = UsersObs::new();
        obs.change(|o| o.closes_at = Some("SetCurrentProgramScene"));
        let failed = if is_batch {
            obs.start_batch().map(drop)
        } else {
            obs.check()
        };
        let said = failed.expect_err("OBS closed").to_string();
        assert!(
            said.starts_with("OBS refused SetCurrentProgramScene"),
            "{said}"
        );
        assert!(said.contains("Before you stream"), "{said}");
        assert!(said.contains("OBS isn't ready: it is"), "{said}");
        assert!(!said.contains("recording or streaming"), "{said}");
        obs.reopen();
        obs.check().expect("connects");
        obs.assert_own_setup();
    }
}

/// OBS closed while it is being put back: "not ready" is no answer about the
/// scene or the mutes, so they stay owed.
#[test]
fn an_obs_closing_while_it_is_given_back_is_owed_the_rest() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    obs.change(|o| o.closes_at = Some("SetCurrentProgramScene"));
    assert!(session.finish().is_some(), "a warning for the user");
    obs.reopen();
    obs.check().expect("connects");
    obs.assert_own_setup();
}

/// An OBS that crashed can come up again on the user's own setup, its last
/// save: what was owed is dropped, and nothing is switched.
#[test]
fn an_obs_that_came_back_on_the_users_setup_is_left_as_it_is() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    obs.change(|o| {
        o.open = false;
        o.profile = "Other".into();
        o.scene = "Break".into();
        o.muted.clear();
    });
    session.finish();
    obs.change(|o| o.open = true);
    let before = obs.now();
    super::super::check_orphan(&obs.config()).expect("connects");
    assert_eq!(obs.now(), before);
    assert_eq!(read_owed(&obs.fake.url), Owed::default());
}

/// The connection drops while OBS runs on: OBS still gets its setup back,
/// over a new one.
#[test]
fn a_lost_connection_does_not_stop_the_giving_back() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    obs.change(|o| o.open = false);
    let handle = session.stop_handle();
    let mut guard = handle.lock().unwrap();
    assert!(guard.as_mut().unwrap().is_recording().is_err(), "it drops");
    drop(guard);
    obs.change(|o| o.open = true);
    session.finish();
    obs.assert_own_setup();
}

fn mark(session: &mut ObsSession, line: &str) {
    let line = format!("[dod-studio] {line}");
    session.on_marker(&super::super::log_tail::parse_marker(&line).unwrap());
}

/// OBS crashed, or was closed and opened again, in the middle of a batch. It
/// comes back on what it last saved: the next clip must not record that.
#[test]
fn an_obs_back_on_the_users_setup_is_set_up_again_before_it_records_on() {
    let both = [DESKTOP, MIC];
    // The connection is found dropped at a clip's start, or at its end. The
    // mutes may be saved while the scene isn't.
    for (request, muted) in [("GetRecordStatus", &[][..]), ("StopRecord", &both)] {
        let root = Scratch::new(format_args!("obs_set_up_again_{request}"));
        let obs = UsersObs::new();
        let clips = ["b0", "b1"].map(|clip| root.join(clip)).to_vec();
        let mut session = obs.start_batch_into(clips).expect("the batch starts");
        if request == "StopRecord" {
            mark(&mut session, "AUDIO_SYNC - Tick 900");
            obs.restart_on_own_setup(request, muted);
            mark(&mut session, "STOP_RECORD - Tick 1000");
            assert_eq!(session.take_salvaged(), [root.join("b0")]);
        } else {
            obs.restart_on_own_setup(request, muted);
        }
        let started = obs.fake.sent("StartRecord");
        mark(&mut session, "AUDIO_SYNC - Tick 1900");
        assert!(!session.is_dead(), "{request}: {:?}", session.skipped);
        assert_eq!(obs.fake.sent("StartRecord"), started + 1, "{request}");
        obs.assert_set_up();
        session.finish();
        obs.assert_own_setup();
    }
}

/// A sound that OBS won't mute costs no clip then either, and the log doesn't
/// call it muted.
#[test]
fn a_sound_obs_will_not_mute_does_not_end_a_batch_that_reconnected() {
    let root = Scratch::new("obs_set_up_again_heard");
    let obs = UsersObs::new();
    let mut session = obs.start_batch_into(vec![root.join("b0")]).expect("starts");
    obs.restart_on_own_setup("GetRecordStatus", &[]);
    obs.change(|o| o.stays_heard = BTreeMap::from([(MIC, 500)]));
    mark(&mut session, "AUDIO_SYNC - Tick 900");
    assert!(!session.is_dead(), "{:?}", session.skipped);
    assert_eq!(obs.fake.sent("StartRecord"), 1);
    assert_eq!(obs.now().muted, BTreeSet::from([DESKTOP.to_string()]));
    session.finish();
    obs.assert_own_setup();
    let warning = obs_setup::own_sound_heard(&[MIC.to_string()]);
    let line = obs_setup::set_up_again(Some(&warning));
    assert!(
        line.contains(MIC) && !line.contains("own sound muted"),
        "{line}"
    );
}

/// Once OBS is known to be set up, later clips don't ask again.
#[test]
fn obs_is_set_up_again_once_per_dropped_connection() {
    let root = Scratch::new("obs_set_up_again_once");
    let obs = UsersObs::new();
    let clips = ["b0", "b1"].map(|clip| root.join(clip)).to_vec();
    let mut session = obs.start_batch_into(clips).expect("the batch starts");
    assert_eq!(
        session.reconnect_within,
        super::super::reconnect::RECONNECT_WITHIN
    );
    let set_up = || obs.fake.sent("SetVideoSettings");
    assert_eq!(set_up(), 1);
    obs.change(|o| o.drops_at = Some("GetRecordStatus"));
    mark(&mut session, "AUDIO_SYNC - Tick 900");
    assert_eq!(set_up(), 2);
    mark(&mut session, "STOP_RECORD - Tick 1000");
    mark(&mut session, "AUDIO_SYNC - Tick 1900");
    assert_eq!(set_up(), 2);
}

/// Set up by nobody, OBS would record the wrong scene for the rest of the
/// batch: it ends, and says why.
#[test]
fn an_obs_that_cant_be_set_up_again_ends_the_batch() {
    let streams: fn(&mut State) = |o| o.streaming = true;
    let refuses: fn(&mut State) = |o| o.refuses = vec!["SetCurrentProgramScene"];
    let cases = [
        (streams, "OBS is streaming"),
        (refuses, "OBS refused SetCurrentProgramScene"),
    ];
    for (now, why) in cases {
        let root = Scratch::new("obs_not_set_up_again");
        let obs = UsersObs::new();
        let clip = root.join("b0");
        let mut session = obs.start_batch_into(vec![clip.clone()]).expect("starts");
        obs.restart_on_own_setup("GetRecordStatus", &[]);
        obs.change(now);
        mark(&mut session, "AUDIO_SYNC - Tick 900");
        assert!(session.is_dead());
        let refused = session.refused().expect("a reason of its own");
        assert!(refused.contains("dropped and came back"), "{refused}");
        assert!(refused.contains(why), "{refused}");
        assert_eq!(obs.fake.sent("StartRecord"), 0);
        assert_eq!(session.take_unrecorded(), [clip]);
        obs.change(|o| (o.streaming, o.refuses) = (false, Vec::new()));
        session.finish();
        obs.assert_own_setup();
    }
}

/// A Test Connection pressed between two clips, or in a second Studio, must
/// not take OBS away from the batch, nor judge a setup that isn't its own.
#[test]
fn a_check_during_a_batch_leaves_obs_to_the_batch() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    obs.fake.requests.lock().unwrap().clear();
    assert!(matches!(obs.check(), Err(ObsError::InUse)));
    assert_eq!(obs.fake.requests.lock().unwrap().len(), 0);
    let now = obs.now();
    assert_eq!((&*now.profile, &*now.scene), (PROFILE_NAME, SCENE_NAME));
    assert!(now.muted.contains(MIC));
    // Nor tell the user to stop the batch's recording.
    obs.change(|o| o.recording = true);
    assert!(matches!(obs.check(), Err(ObsError::InUse)));
    obs.change(|o| o.recording = false);
    session.finish();
    obs.assert_own_setup();
}

/// An installed Studio started beside a dev build that is running a batch.
#[test]
fn a_studio_starting_up_leaves_obs_to_another_studios_batch() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    super::super::check_orphan(&obs.config()).expect("connects");
    assert_eq!(obs.now().profile, PROFILE_NAME);
    session.finish();
    obs.assert_own_setup();
}

/// A killed Studio's lock can outlive it by a moment: the next start waits for
/// it rather than leave the user's OBS as the batch had it.
#[test]
fn a_start_up_waits_for_a_lock_let_go_of_late() {
    let obs = UsersObs::new();
    let killed = lock_file(&obs.fake.url).unwrap();
    killed.try_lock().unwrap();
    let let_go = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        killed.unlock().unwrap();
    });
    assert!(Loan::take(&obs.fake.url, "").is_none());
    assert!(Loan::take_within(&obs.fake.url, "", LOCK_LET_GO_WAIT).is_some());
    let_go.join().unwrap();
}

/// One that is really in use is given up on.
#[test]
fn a_start_up_gives_up_on_an_obs_in_use() {
    let obs = UsersObs::new();
    let _in_use = Loan::take(&obs.fake.url, "").unwrap();
    assert!(Loan::take_within(&obs.fake.url, "", Duration::from_millis(120)).is_none());
}

#[test]
fn a_batch_is_refused_while_a_check_has_obs() {
    let obs = UsersObs::new();
    let check = Loan::take(&obs.fake.url, "").unwrap();
    assert!(matches!(obs.start_batch(), Err(ObsError::InUse)));
    drop(check);
    obs.batch().finish();
    obs.assert_own_setup();
}

/// The lock is the running Studio's, not the file: one left behind by a
/// Studio that crashed refuses nothing.
#[test]
fn a_lock_file_left_behind_refuses_nothing() {
    let obs = UsersObs::new();
    drop(lock_file(&obs.fake.url).unwrap());
    obs.check().expect("connects");
    obs.batch().finish();
    obs.assert_own_setup();
}

/// A recording OBS is still running blocks a profile's canvas: nothing is
/// switched under it, and it is owed on.
#[test]
fn nothing_is_put_back_under_a_running_recording() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    obs.change(|o| o.recording = true);
    let warning = session.finish().expect("a warning for the user");
    assert!(
        warning.contains("back yet (OBS is recording or streaming)"),
        "{warning}"
    );
    let now = obs.now();
    assert_eq!((&*now.profile, &*now.scene), (PROFILE_NAME, SCENE_NAME));
    obs.change(|o| o.recording = false);
    // As Studio's start-up check does after a crash.
    super::super::check_orphan(&obs.config()).expect("connects");
    obs.assert_own_setup();
}

/// Another scene collection has its own scenes and inputs, under the same
/// names: those are left alone, and the first collection's wait for it.
#[test]
fn another_scene_collection_is_left_alone_until_the_first_is_back() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    let first = obs.now();
    obs.change(|o| {
        o.collection = "Second".into();
        o.scenes = vec!["Theirs".into()];
        o.scene = "Theirs".into();
    });
    session.finish();
    let now = obs.now();
    assert_eq!((&*now.profile, &*now.scene), (MINE, "Theirs"));
    assert!(now.muted.contains(MIC), "muted there by the user");
    obs.change(|o| {
        *o = State {
            profile: MINE.into(),
            ..first
        }
    });
    super::super::check_orphan(&obs.config()).expect("connects");
    obs.assert_own_setup();
}

/// A scene deleted during the batch can't come back; the rest still does.
#[test]
fn a_scene_deleted_since_does_not_hold_up_the_rest() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    obs.change(|o| o.scenes.retain(|s| s != LIVE));
    session.finish();
    let now = obs.now();
    assert_eq!((&*now.profile, &*now.scene), (MINE, SCENE_NAME));
    assert_eq!(now.muted, BTreeSet::new());
    assert_eq!(read_owed(&obs.fake.url), Owed::default());
}

/// An OBS with nothing owed isn't connected to again.
#[test]
fn an_unused_loan_never_connects() {
    let obs = UsersObs::new();
    drop(Loan::take(&obs.fake.url, "").unwrap());
    assert!(obs.fake.requests.lock().unwrap().is_empty());
}

/// OBS asks for a restart, and answers nothing until the user does, when it
/// switches between profiles whose sound settings differ: that must not come
/// back at every batch.
#[test]
fn only_the_first_switch_can_make_obs_ask_for_a_restart() {
    let obs = UsersObs::new();
    let rate = (MINE.to_string(), "SampleRate".to_string());
    obs.change(|o| drop(o.settings.insert(rate, "44100".into())));
    obs.check().expect("connects");
    assert_eq!(obs.now().setting(PROFILE_NAME, "SampleRate"), "44100");
    obs.batch().finish();
    assert_eq!(obs.now().restart_questions, 1);
}

/// The question left open fails that one use, and is the only one: neither
/// the way back asks, nor the next use when the box keeps OBS from being given
/// back until then.
#[test]
fn an_unanswered_restart_question_does_not_come_back() {
    for box_stays_up in [false, true] {
        let obs = UsersObs::new();
        let rate = (MINE.to_string(), "SampleRate".to_string());
        obs.change(|o| {
            o.settings.insert(rate, "44100".into());
            o.unanswered = Some(box_stays_up);
        });
        obs.check().expect_err("the switch is never answered");
        obs.change(|o| o.open = true);
        obs.check().expect("connects");
        obs.assert_own_setup();
        assert_eq!(obs.now().restart_questions, 1, "{box_stays_up}");
    }
}

/// OBS closed before the batch ended, and the user set it right by hand. A
/// mic they mute after that is theirs.
#[test]
fn a_mic_the_user_muted_after_taking_obs_back_stays_muted() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    obs.change(|o| o.open = false);
    session.finish();
    obs.change(|o| {
        o.open = true;
        o.profile = MINE.into();
        o.scene = LIVE.into();
        o.muted = BTreeSet::from([MIC.into()]);
    });
    let before = obs.now();
    obs.change(|o| o.refuses = vec!["GetProfileList"]);
    obs.check().expect_err("refused");
    assert_eq!(obs.now().muted, before.muted, "after a check that failed");
    obs.change(|o| o.refuses.clear());
    super::super::check_orphan(&obs.config()).expect("connects");
    assert_eq!(obs.now().muted, before.muted, "at Studio's start");
    obs.check().expect("connects");
    assert_eq!(obs.now().muted, before.muted, "after a check");
}

/// Without the collection's name the scene and mutes could not be put back.
#[test]
fn a_setup_that_cannot_read_the_scene_collection_changes_nothing() {
    let obs = UsersObs::new();
    obs.change(|o| o.refuses = vec!["GetSceneCollectionList"]);
    obs.check().expect_err("refused");
    obs.assert_own_setup();
}

/// A full drive, or a folder that can't be written.
#[test]
fn obs_is_given_back_when_nothing_can_be_written_down() {
    let obs = UsersObs::new();
    let path = file(&obs.fake.url, "json");
    std::fs::create_dir_all(&path).unwrap();
    obs.batch().finish();
    let _ = std::fs::remove_dir(&path);
    obs.assert_own_setup();
}

/// A Studio killed while it wrote.
#[test]
fn a_file_that_cannot_be_read_is_deleted() {
    let obs = UsersObs::new();
    let path = file(&obs.fake.url, "json");
    make_folder(&path).unwrap();
    std::fs::write(&path, r#"{"profile": "Mi"#).unwrap();
    super::super::check_orphan(&obs.config()).expect("connects");
    assert!(!path.exists());
}

/// Every switch of profile rebuilds OBS's outputs and can make it ask.
#[test]
fn a_batch_switches_profile_only_there_and_back() {
    let obs = UsersObs::new();
    obs.check().expect("connects");
    obs.fake.requests.lock().unwrap().clear();
    obs.batch().finish();
    assert_eq!(obs.fake.sent("SetCurrentProfile"), 2);
}

/// An OBS that takes the connection and then answers nothing (a box of its
/// own is up) can't hold up the batch's end.
#[test]
fn an_obs_that_never_answers_does_not_hold_up_the_end() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("ws://{}", listener.local_addr().unwrap());
    remove_files(&address);
    let mut loan = Loan::take(&address, "").unwrap();
    loan.leaving_profile(MINE, Vec::new());
    let since = Instant::now();
    assert!(loan.give_back_within(Duration::from_millis(300)).is_some());
    assert!(since.elapsed() < Duration::from_secs(5));
    assert_eq!(read_owed(&address).profile.unwrap().name, MINE);
    drop(loan);
    remove_files(&address);
}
